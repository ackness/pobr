//! Private immutable staged calculation kernel.
//!
//! Pipeline order (strictly forward; downstream stages never mutate upstream):
//! `BuildSpec -> ResolvedBuild -> ActorInputs -> HandHits -> Rates -> AilmentsDot -> Survival`

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

mod ailments;
mod hit;
mod minions;
mod survival;

pub use minions::MinionSpec;

use crate::plugins::{PostHitInput, run_post_hit_plugin};
use crate::rules::{
    AggMode, BindingRegistry, BoundEffect, ConditionKey, CoverageGate, EffectOp, PluginId,
    ScenarioVar, Scope, StageId, StatKey, TargetSel,
};
use crate::types::{DamageType, SlotKind, SourceDomain, SourcePacket, StatOrigin};

pub const SERVER_TICK_S: f64 = 0.033;

/// Generic spell hit baseline resolved from `GamePack.skill_levels` (`cast_time_ms` + `level_stats`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SpellSpec {
    pub base_phys: f64,
    pub base_fire: f64,
    pub base_cold: f64,
    pub base_lightning: f64,
    pub base_chaos: f64,
    pub base_cast_rate: f64,
    pub base_crit_pct: f64,
}

/// Dual-wield cadence model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DualWieldMode {
    #[default]
    Alternating,
    Simultaneous,
}

/// Base weapon parameters for one hand (prior to local item modifiers).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeaponSpec {
    pub slot: SlotKind,
    pub base_phys_min: f64,
    pub base_phys_max: f64,
    pub base_aps: f64,
    pub base_crit_pct: f64,
    #[serde(default)]
    pub ignore_poison_cap: bool,
    /// Optional fixed settled poison DPS override for isolated cap-competition checks.
    #[serde(default)]
    pub base_poison_dps: f64,
}

/// Skill stat entry with explicit authored vs inherited vs ignored provenance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkillSetInput {
    pub effect_id: String,
    pub set_id: String,
    pub authored_stats: Vec<(String, f64)>,
    pub inherited_stats: Vec<(String, f64)>,
    pub ignored_stats: Vec<String>,
}

/// Triggered skill timing specification for tick quantization & shared-opportunity checks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TriggerSpec {
    pub skill_id: String,
    pub cooldown_s: f64,
    pub source_trigger_rate: f64,
}

/// Explicit combat scenario inputs (never guessed silently).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ScenarioInput {
    #[serde(default)]
    pub conditions: BTreeSet<ConditionKey>,
    #[serde(default)]
    pub vars: BTreeMap<ScenarioVar, f64>,
    #[serde(default)]
    pub is_panel_mode: bool,
    #[serde(default)]
    pub existing_chaos_dot_types: Vec<String>,
    #[serde(default)]
    pub explicit_enemy_poisoned: Option<bool>,
    #[serde(default)]
    pub incoming_chaos_hit: f64,
    #[serde(default)]
    pub chaos_no_double_es_loss: bool,
    #[serde(default)]
    pub enemy_armour: f64,
    #[serde(default)]
    pub enemy_level: Option<u16>,
    /// Optional base resistance penalty applied to Fire/Cold/Lightning/Chaos (PoB2 endgame = -60.0).
    #[serde(default)]
    pub base_resistance_penalty: f64,
    /// Optional enemy physical damage reduction overwhelm percentage (0..100).
    #[serde(default)]
    pub enemy_phys_overwhelm: f64,
    /// When true, applies PoE2 crit expectation (`1 + crit_chance * (crit_mult - 1)`) to `avg_hit`.
    #[serde(default)]
    pub apply_crit_average: bool,
    /// When true, armour mitigates elemental hits instead of physical hits (PoE2 keystone/mod).
    #[serde(default)]
    pub armour_applies_to_elem: bool,
    /// Enemy resistances by DamageType index `[Phys, Fire, Cold, Lightning, Chaos]` (%).
    #[serde(default)]
    pub enemy_resists: [f64; 5],
    /// Enemy accuracy rating used by PoE2 defensive evasion (`None` until supplied or resolved from `enemy_level`).
    #[serde(default)]
    pub enemy_accuracy: Option<f64>,
    /// Incoming enemy hit damage profile `[Phys, Fire, Cold, Lightning, Chaos]` required for EHP.
    #[serde(default)]
    pub enemy_hit_damage: Option<[f64; 5]>,
    /// Enemy ailment threshold for PoE2 threshold-derived Ignite/Shock chance (resolved from `enemy_level` when omitted).
    #[serde(default)]
    pub enemy_ailment_threshold: Option<f64>,
}

/// Support gem candidate or linked support in a build.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SupportSpec {
    pub id: String,
    pub packet: SourcePacket,
}

/// Minimal complete build specification consumed by `Session`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildSpec {
    pub level: u8,
    #[serde(default)]
    pub class_name: String,
    pub base_life: f64,
    pub base_mana: f64,
    pub base_es: f64,
    #[serde(default)]
    pub base_armour: f64,
    #[serde(default)]
    pub base_evasion: f64,
    #[serde(default)]
    pub base_block_chance: f64,
    /// Settled PoB item-header `(armour, evasion, es, block)` keyed by `(SlotKind, base_id)` so
    /// unequipping a base item cleanly invalidates its header override and slot defences.
    #[serde(default)]
    pub item_armour_overrides: Vec<(SlotKind, String, [f64; 4])>,
    /// Resolved per-slot base defences `[armour, evasion, es]` populated during `resolve_equipped_bases`
    /// so slot-specific modifiers (`body_armour_+%`, `energy_shield_from_focus_+%`, etc.) work with or without item headers.
    #[serde(skip)]
    pub resolved_slot_defences: Vec<(SlotKind, String, [f64; 3])>,
    /// When true, `resolve_base_items` skips `base.implicit_mods` defaults because explicit item
    /// text (including actual implicit rolls) was already decoded during build-code import.
    #[serde(default)]
    pub skip_base_implicits: bool,
    /// PoE2 passive tree attribute node selections (`graph_id -> "str"|"dex"|"int"`), applied only
    /// while `graph_id` remains in `allocated_passives`.
    #[serde(default)]
    pub passive_attribute_choices: Vec<(u32, String)>,
    /// Jewels socketed into passive tree nodes (`graph_id -> decoded packets`), applied only while
    /// `graph_id` remains in `allocated_passives`.
    #[serde(default)]
    pub socketed_jewels: Vec<(u32, Vec<SourcePacket>)>,
    #[serde(default)]
    pub socketed_jewel_anoints: Vec<(u32, Vec<u32>)>,
    /// Non-fatal unsupported/ambiguous entries surfaced during build-code import.
    #[serde(default)]
    pub import_unsupported: Vec<crate::rules::UnsupportedEntry>,
    #[serde(default)]
    pub weapon_quality: [f64; 2],
    #[serde(default)]
    pub dual_wield_mode: DualWieldMode,
    #[serde(default)]
    pub weapons: Vec<WeaponSpec>,
    #[serde(default)]
    pub packets: Vec<SourcePacket>,
    #[serde(default)]
    pub supports: Vec<SupportSpec>,
    #[serde(default)]
    pub skill_set: Option<SkillSetInput>,
    #[serde(default)]
    pub triggers: Vec<TriggerSpec>,
    #[serde(default)]
    pub skill_can_poison: bool,
    #[serde(default)]
    pub base_ignite_dps: f64,
    #[serde(default)]
    pub allocated_passives: Vec<u32>,
    #[serde(default)]
    pub equipped_bases: Vec<(SlotKind, String)>,
    #[serde(default)]
    pub skill_level: Option<(String, u16)>,
    #[serde(default)]
    pub linked_supports: Vec<String>,
    /// Enabled secondary buff/reservation/curse skills `(effect_id, level)` resolved from `GamePack`.
    #[serde(default)]
    pub active_buffs: Vec<(String, u16)>,
    #[serde(default)]
    pub skill_base_multiplier: Option<f64>,
    #[serde(default)]
    pub skill_attack_speed_multiplier: Option<f64>,
    #[serde(default)]
    pub skill_added_attack_time_ms: Option<f64>,
    #[serde(default)]
    pub spell_base: Option<SpellSpec>,
    #[serde(default)]
    pub minion: Option<MinionSpec>,
    /// Passive node variant overrides `(node_id, effect_id)` from `<Tree><Spec><Overrides><VariantOverride>`.
    #[serde(default)]
    pub passive_variant_overrides: Vec<(u32, u32)>,
    /// Resolved official `ActiveSkillTypes` of the active skill from `GamePack` (e.g. `"Projectile"`, `"Melee"`, `"Cold"`).
    #[serde(skip)]
    pub active_skill_types: Vec<String>,
    #[serde(default)]
    pub scenario: ScenarioInput,
}

impl Default for BuildSpec {
    fn default() -> Self {
        Self {
            level: 90,
            class_name: String::new(),
            base_life: 1000.0,
            base_mana: 300.0,
            base_es: 0.0,
            base_armour: 0.0,
            base_evasion: 0.0,
            base_block_chance: 0.0,
            item_armour_overrides: Vec::new(),
            resolved_slot_defences: Vec::new(),
            skip_base_implicits: false,
            passive_attribute_choices: Vec::new(),
            socketed_jewels: Vec::new(),
            socketed_jewel_anoints: Vec::new(),
            import_unsupported: Vec::new(),
            weapon_quality: [0.0, 0.0],
            dual_wield_mode: DualWieldMode::Alternating,
            weapons: vec![WeaponSpec {
                slot: SlotKind::WeaponMain,
                base_phys_min: 100.0,
                base_phys_max: 200.0,
                base_aps: 1.5,
                base_crit_pct: 5.0,
                ignore_poison_cap: false,
                base_poison_dps: 0.0,
            }],
            packets: Vec::new(),
            supports: Vec::new(),
            skill_set: None,
            triggers: Vec::new(),
            skill_can_poison: false,
            base_ignite_dps: 0.0,
            allocated_passives: Vec::new(),
            equipped_bases: Vec::new(),
            skill_level: None,
            linked_supports: Vec::new(),
            active_buffs: Vec::new(),
            skill_base_multiplier: None,
            skill_attack_speed_multiplier: None,
            skill_added_attack_time_ms: None,
            spell_base: None,
            minion: None,
            passive_variant_overrides: Vec::new(),
            active_skill_types: Vec::new(),
            scenario: ScenarioInput::default(),
        }
    }
}

/// Private modifier store indexed strictly by `(TargetSel, StatKey)` (zero string lookup).
#[derive(Debug, Default, Clone)]
struct ModStore {
    entries: BTreeMap<(TargetSel, StatKey), StatBucket>,
}

#[derive(Debug, Default, Clone)]
struct StatBucket {
    base: f64,
    inc: f64,
    more: Vec<f64>,
    grouped_more: BTreeMap<u16, f64>,
    override_val: Option<f64>,
    flag: bool,
}

impl ModStore {
    fn add(&mut self, target: TargetSel, stat: StatKey, mode: AggMode, val: f64) {
        let bucket = self.entries.entry((target, stat)).or_default();
        match mode {
            AggMode::Base => bucket.base += val,
            AggMode::Inc => bucket.inc += val,
            AggMode::More => bucket.more.push(val),
            AggMode::GroupedMore(group) => *bucket.grouped_more.entry(group).or_insert(0.0) += val,
            AggMode::Override => bucket.override_val = Some(val),
            AggMode::Flag => {
                if val != 0.0 {
                    bucket.flag = true;
                }
            }
            AggMode::Cap => bucket.base += val,
        }
    }

    fn eval(&self, target: TargetSel, stat: StatKey, base_default: f64) -> f64 {
        let Some(b) = self.entries.get(&(target, stat)) else {
            return base_default;
        };
        if let Some(ov) = b.override_val {
            return ov;
        }
        let mut val = (base_default + b.base) * (1.0 + b.inc / 100.0);
        for &m in &b.more {
            val *= 1.0 + m / 100.0;
        }
        for &g in b.grouped_more.values() {
            val *= 1.0 + g / 100.0;
        }
        val
    }

    fn base_sum(&self, target: TargetSel, stat: StatKey) -> f64 {
        self.entries.get(&(target, stat)).map_or(0.0, |b| b.base)
    }

    pub(crate) fn has_flag(&self, target: TargetSel, stat: StatKey) -> bool {
        self.entries.get(&(target, stat)).is_some_and(|b| b.flag)
    }

    fn inc_sum(&self, target: TargetSel, stat: StatKey) -> f64 {
        self.entries.get(&(target, stat)).map_or(0.0, |b| b.inc)
    }

    fn more_mult(&self, target: TargetSel, stat: StatKey) -> f64 {
        let Some(b) = self.entries.get(&(target, stat)) else {
            return 1.0;
        };
        let mut mult = 1.0;
        for &m in &b.more {
            mult *= 1.0 + m / 100.0;
        }
        for &g in b.grouped_more.values() {
            mult *= 1.0 + g / 100.0;
        }
        mult
    }
}

/// Stage 1 output: bound effects, provenance-filtered skill set, and coverage gate.
#[derive(Debug, Clone)]
pub(crate) struct ResolvedBuild {
    pub effects: Vec<(SlotKind, BoundEffect)>,
    pub plugins: Vec<(StageId, PluginId)>,
    pub active_skill_stats: BTreeMap<String, (f64, StatOrigin)>,
    pub coverage_gate: CoverageGate,
}

/// Stage 2 output: locally settled weapons, player/ally mod stores, and cross-actor snapshots.
#[derive(Debug, Clone)]
pub(crate) struct ActorInputs {
    pub settled_weapons: Vec<SettledWeapon>,
    player_mods: ModStore,
    pub global_added_spell: [f64; 5],
    pub conversion: hit::ConversionTable,
    pub ally_in_presence_bonus_damage: f64,
    pub ally_out_of_presence_bonus_damage: f64,
    pub unexecuted: Vec<crate::rules::UnsupportedEntry>,
}

#[derive(Debug, Clone)]
pub(crate) struct SettledWeapon {
    pub slot: SlotKind,
    /// Locally settled weapon physical damage alone (for Rally cross-actor snapshot).
    pub settled_weapon_phys: f64,
    /// Combined local + global attack base damage split by 5 DamageTypes.
    pub base_by_elem: [f64; 5],
    pub local_aps: f64,
    pub base_crit_pct: f64,
    pub ignore_poison_cap: bool,
    pub base_poison_dps: f64,
}

/// Stage 3 output: per-hand hit damage and PostHit plugin results.
#[derive(Debug, Clone)]
pub(crate) struct HandHits {
    pub hands: Vec<HandHit>,
    pub projectile_count: u32,
}

#[derive(Debug, Clone)]
pub(crate) struct HandHit {
    pub slot: SlotKind,
    pub avg_hit: f64,
    /// Scaled pre-mitigation per-type average damage indexed by `DamageType::idx()`.
    pub damaging_hit: [f64; 5],
    pub crit_chance: f64,
    pub crit_mult: f64,
    pub local_aps: f64,
    pub ignore_poison_cap: bool,
    pub base_poison_dps: f64,
}

/// Stage 4 output: action rates and tick-quantized trigger rates.
#[derive(Debug, Clone)]
pub(crate) struct Rates {
    pub combined_aps: f64,
    pub per_hand_aps: Vec<f64>,
    pub trigger_rates: BTreeMap<String, f64>,
    pub total_trigger_rate: f64,
}

/// Stage 5 output: per-hit Ignite, Bleed, Poison, and Shock calculations.
#[derive(Debug, Clone)]
pub(crate) struct AilmentsDot {
    pub ignite_dps: f64,
    pub ignite_mult: f64,
    pub ignite_chance: f64,
    pub bleed_dps: f64,
    pub bleed_chance: f64,
    pub poison_dps: f64,
    pub poison_chance: f64,
    pub shock_effect: f64,
    pub shock_chance: f64,
}

pub(crate) use minions::MinionSummary;
pub(crate) use survival::Survival;

/// Complete immutable result of all 6 forward stages.
#[derive(Debug, Clone)]
pub(crate) struct StageOutputs {
    pub resolved: ResolvedBuild,
    pub actors: ActorInputs,
    pub hits: HandHits,
    pub rates: Rates,
    pub ailments: AilmentsDot,
    pub survival: Survival,
    pub minion: MinionSummary,
    pub combined_dps: f64,
}

/// Runs the strictly forward 6-stage immutable pipeline.
pub(crate) fn evaluate_pipeline(build: &BuildSpec, registry: &BindingRegistry) -> StageOutputs {
    let mut resolved = stage1_resolve(build, registry);
    let actors = stage2_actor_inputs(build, &resolved);
    if !actors.unexecuted.is_empty() {
        resolved
            .coverage_gate
            .unsupported
            .extend(actors.unexecuted.clone());
    }
    let survival = survival::stage6_survival(build, &actors);
    let hits = stage3_hand_hits(build, &resolved, &actors, &survival);
    let rates = stage4_rates(build, &actors, &hits);
    let ailments = stage5_ailments_dot(build, &actors, &hits);
    let minion = minions::evaluate_minion(build, &actors);

    let hit_dps = if hits.hands.is_empty() {
        0.0
    } else if hits.hands.len() == 2 {
        match build.dual_wield_mode {
            DualWieldMode::Alternating => {
                hits.hands[0].avg_hit * rates.per_hand_aps[0]
                    + hits.hands[1].avg_hit * rates.per_hand_aps[1]
            }
            DualWieldMode::Simultaneous => {
                (hits.hands[0].avg_hit + hits.hands[1].avg_hit) * rates.combined_aps
            }
        }
    } else {
        hits.hands[0].avg_hit * rates.combined_aps
    };
    let raw_dps = hit_dps * f64::from(hits.projectile_count)
        + ailments.ignite_dps
        + ailments.bleed_dps
        + ailments.poison_dps;
    let combined_dps = if raw_dps.is_finite() {
        raw_dps
    } else {
        resolved
            .coverage_gate
            .unsupported
            .push(crate::rules::UnsupportedEntry {
                instance_id: crate::types::SourceInstanceId("calc".into()),
                stat_id: "combined_dps".into(),
                value: 0.0,
                reason: "non_finite_metric".into(),
            });
        0.0
    };

    StageOutputs {
        resolved,
        actors,
        hits,
        rates,
        ailments,
        survival,
        minion,
        combined_dps,
    }
}

fn stage1_resolve(build: &BuildSpec, registry: &BindingRegistry) -> ResolvedBuild {
    let mut effects = Vec::new();
    let mut plugins = Vec::new();
    let mut gate = CoverageGate::default();

    let all_packets = build
        .packets
        .iter()
        .chain(build.supports.iter().map(|s| &s.packet));
    let mut seen_instances = BTreeSet::new();

    for pkt in all_packets {
        if !seen_instances.insert(pkt.instance_id.clone()) {
            gate.unsupported.push(crate::rules::UnsupportedEntry {
                instance_id: pkt.instance_id.clone(),
                stat_id: String::new(),
                value: 0.0,
                reason: "duplicate_instance_id".into(),
            });
            continue;
        }
        let slot = match pkt.domain {
            SourceDomain::Item { slot, .. } | SourceDomain::Clipboard { slot, .. } => slot,
            _ => SlotKind::Unknown,
        };
        let (bound, pkt_gate) = registry.bind_packet(pkt);
        gate.merge(pkt_gate);
        for eff in bound {
            if let EffectOp::Plugin { id, stage } = eff.op {
                plugins.push((stage, id));
            }
            effects.push((slot, eff));
        }
    }

    // Preserve Blood Nova authored vs inherited vs ignored provenance:
    // ignored_stats only filter inherited parent stats, NEVER authored stats on the sub-set itself.
    let mut active_skill_stats = BTreeMap::new();
    if let Some(ss) = &build.skill_set {
        let ignored: BTreeSet<&str> = ss.ignored_stats.iter().map(String::as_str).collect();
        for (stat_id, val) in &ss.inherited_stats {
            if !ignored.contains(stat_id.as_str()) {
                active_skill_stats.insert(stat_id.clone(), (*val, StatOrigin::Inherited));
            }
        }
        for (stat_id, val) in &ss.authored_stats {
            active_skill_stats.insert(stat_id.clone(), (*val, StatOrigin::Authored));
        }
    }

    ResolvedBuild {
        effects,
        plugins,
        active_skill_stats,
        coverage_gate: gate,
    }
}

fn condition_holds(cond: ConditionKey, build: &BuildSpec) -> bool {
    match cond {
        ConditionKey::Always => true,
        ConditionKey::DualWielding => build.weapons.len() >= 2,
        ConditionKey::HasRage => build.scenario.vars.get(&ScenarioVar::Rage).map_or_else(
            || build.scenario.conditions.contains(&ConditionKey::HasRage),
            |&r| r >= 10.0,
        ),
        other => build.scenario.conditions.contains(&other),
    }
}

fn is_valid_positive_integer(val: f64) -> bool {
    val.is_finite() && val >= 1.0 && (val - val.round()).abs() < 1e-9
}

fn stage2_actor_inputs(build: &BuildSpec, resolved: &ResolvedBuild) -> ActorInputs {
    let mut mods = ModStore::default();
    let mut local_weapon_phys_pct: BTreeMap<SlotKind, f64> = BTreeMap::new();
    let mut local_weapon_no_phys: BTreeSet<SlotKind> = BTreeSet::new();
    let mut local_weapon_aps_pct: BTreeMap<SlotKind, f64> = BTreeMap::new();
    let mut local_weapon_crit_pct: BTreeMap<SlotKind, f64> = BTreeMap::new();
    let mut local_weapon_crit_flat: BTreeMap<SlotKind, f64> = BTreeMap::new();
    let mut local_weapon_added: BTreeMap<SlotKind, [f64; 5]> = BTreeMap::new();
    let mut global_added_attack = [0.0_f64; 5];
    let mut global_added_spell = [0.0_f64; 5];
    let mut conversion = hit::ConversionTable::default();
    let mut rally_ratios = Vec::new();
    let unexecuted = Vec::new();
    let is_spell = build.spell_base.is_some();

    let lookup_var = |var: ScenarioVar| -> f64 {
        match var {
            ScenarioVar::PlayerLevel => f64::from(build.level),
            ScenarioVar::PlayerMaxLife => build.base_life,
            ScenarioVar::PlayerMaxMana => build.base_mana,
            other => build.scenario.vars.get(&other).copied().unwrap_or(0.0),
        }
    };

    for (slot, bound) in &resolved.effects {
        match &bound.op {
            EffectOp::Mod {
                target,
                stat,
                mode,
                unit,
                expr,
                condition,
            } => {
                if !condition_holds(*condition, build) {
                    continue;
                }
                if let crate::rules::ValueExpr::BasePlusPerScenario { var, .. } = expr {
                    let count = lookup_var(*var);
                    if !build
                        .scenario
                        .conditions
                        .contains(&ConditionKey::EffectiveMode)
                        || !is_valid_positive_integer(count)
                    {
                        continue;
                    }
                }
                let val = unit.normalize(expr.eval(&bound.slot_values, lookup_var));
                if *target == TargetSel::SelfItem && slot.is_weapon() {
                    match stat {
                        StatKey::LocalWeaponPhysPct => {
                            *local_weapon_phys_pct.entry(*slot).or_default() += val;
                        }
                        StatKey::LocalWeaponNoPhys => {
                            local_weapon_no_phys.insert(*slot);
                        }
                        StatKey::LocalWeaponAttackSpeedPct => {
                            *local_weapon_aps_pct.entry(*slot).or_default() += val;
                        }
                        StatKey::LocalWeaponCritPct => {
                            *local_weapon_crit_pct.entry(*slot).or_default() += val;
                        }
                        StatKey::LocalWeaponCritFlat => {
                            *local_weapon_crit_flat.entry(*slot).or_default() += val;
                        }
                        _ => mods.add(*target, *stat, *mode, val),
                    }
                } else {
                    let eff_target = if *target == TargetSel::SupportedSkill {
                        TargetSel::Player
                    } else {
                        *target
                    };
                    mods.add(eff_target, *stat, *mode, val);
                }
            }
            EffectOp::AddDamageRange {
                target,
                scope,
                element,
                min_slot,
                max_slot,
                condition,
                per_scenario,
            } => {
                if !condition_holds(*condition, build) {
                    continue;
                }
                let min_v = bound.slot_values.get(*min_slot).map_or(0.0, |s| s.value);
                let max_v = bound.slot_values.get(*max_slot).map_or(0.0, |s| s.value);
                let mult = per_scenario.map_or(1.0, |v| lookup_var(v).floor().max(0.0));
                let avg = ((min_v + max_v) * 0.5) * mult;
                let idx = element.idx();
                if *target == TargetSel::SelfItem && slot.is_weapon() {
                    local_weapon_added.entry(*slot).or_default()[idx] += avg;
                } else if *target == TargetSel::Player {
                    if matches!(scope, Scope::Attack | Scope::All) {
                        global_added_attack[idx] += avg;
                    }
                    if matches!(scope, Scope::Spell | Scope::All) {
                        global_added_spell[idx] += avg;
                    }
                }
            }
            EffectOp::CrossActorSnapshot {
                from_target: TargetSel::SelfItem,
                to_target: TargetSel::AlliesInPresence,
                ratio_slot,
                condition,
                ..
            } => {
                if condition_holds(*condition, build) {
                    let pct = bound.slot_values.get(*ratio_slot).map_or(0.0, |s| s.value);
                    rally_ratios.push(pct / 100.0);
                }
            }
            EffectOp::ConvertOrGain {
                target,
                scope,
                from,
                to,
                pct_slot,
                is_gain,
                condition,
                per_scenario,
            } => {
                let scope_ok = *scope == Scope::All
                    || (*scope == Scope::Spell && is_spell)
                    || (*scope == Scope::Attack && !is_spell);
                if !condition_holds(*condition, build) || !scope_ok {
                    continue;
                }
                let pct = bound.slot_values.get(*pct_slot).map_or(0.0, |s| s.value);
                let mult = per_scenario.map_or(1.0, |v| lookup_var(v).floor().max(0.0));
                let eff_pct = (pct * mult).max(0.0);
                if *is_gain {
                    match from {
                        Some(src) => conversion.gains[src.idx()][to.idx()] += eff_pct,
                        None => conversion.gain_all_as[to.idx()] += eff_pct,
                    }
                } else if let Some(src) = from {
                    if *target == TargetSel::SupportedSkill {
                        conversion.skill[src.idx()][to.idx()] += eff_pct;
                    } else {
                        conversion.global[src.idx()][to.idx()] += eff_pct;
                    }
                }
            }
            EffectOp::CrossActorSnapshot { .. }
            | EffectOp::Plugin { .. }
            | EffectOp::NoCombatEffect => {}
        }
    }

    // Settle each weapon locally BEFORE computing cross-actor snapshots (Rally).
    let settled_weapons: Vec<SettledWeapon> = build
        .weapons
        .iter()
        .map(|w| {
            let phys_inc = local_weapon_phys_pct.get(&w.slot).copied().unwrap_or(0.0);
            let aps_inc = local_weapon_aps_pct.get(&w.slot).copied().unwrap_or(0.0);
            let crit_inc = local_weapon_crit_pct.get(&w.slot).copied().unwrap_or(0.0);
            let crit_flat = local_weapon_crit_flat.get(&w.slot).copied().unwrap_or(0.0);
            let local_add = local_weapon_added.get(&w.slot).copied().unwrap_or([0.0; 5]);
            let qual_pct = match w.slot {
                SlotKind::WeaponMain => build.weapon_quality[0],
                SlotKind::WeaponOff => build.weapon_quality[1],
                _ => 0.0,
            };
            let (settled_weapon_phys, by_elem) = hit::settle_weapon_base(
                w.base_phys_min,
                w.base_phys_max,
                local_add,
                phys_inc,
                qual_pct,
                local_weapon_no_phys.contains(&w.slot),
                global_added_attack,
            );
            SettledWeapon {
                slot: w.slot,
                settled_weapon_phys,
                base_by_elem: by_elem,
                local_aps: w.base_aps * (1.0 + aps_inc / 100.0),
                base_crit_pct: ((w.base_crit_pct + crit_flat) * (1.0 + crit_inc / 100.0).max(0.0))
                    .max(0.0),
                ignore_poison_cap: w.ignore_poison_cap,
                base_poison_dps: w.base_poison_dps,
            }
        })
        .collect();

    // Rally cross-actor snapshot reads settled MainHand weapon damage -> AlliesInPresence only.
    let mh_settled = settled_weapons
        .iter()
        .find(|w| w.slot == SlotKind::WeaponMain)
        .map_or(0.0, |w| w.settled_weapon_phys);
    let ally_in_presence_bonus_damage: f64 = rally_ratios.iter().map(|r| mh_settled * r).sum();

    ActorInputs {
        settled_weapons,
        player_mods: mods,
        global_added_spell,
        conversion,
        ally_in_presence_bonus_damage,
        ally_out_of_presence_bonus_damage: 0.0,
        unexecuted,
    }
}

/// Unified 5-element hit evaluation shared by attacks and spells (strictly isolating attack vs spell modifiers).
fn resolve_5elem_hit(
    build: &BuildSpec,
    actors: &ActorInputs,
    survival: &Survival,
    hand_slot: Option<SlotKind>,
    base: [f64; 5],
    skill_base_mult: f64,
    base_crit_pct: f64,
) -> hit::ResolvedHit {
    let is_spell = hand_slot.is_none();
    let hand_id = hand_slot.and_then(|hs| {
        build
            .equipped_bases
            .iter()
            .find(|(s, _)| *s == hs)
            .map(|(_, id)| id.as_str())
    });
    let has_bow = hand_id.is_some_and(|id| id.contains("/Bows/"));
    let has_crossbow = hand_id.is_some_and(|id| id.contains("/Crossbows/"));
    let has_ranged = has_bow || has_crossbow;
    let has_sword = hand_id.is_some_and(|id| id.contains("Sword"));
    let has_dagger = hand_id.is_some_and(|id| id.contains("Dagger"));
    let has_quarterstaff =
        hand_id.is_some_and(|id| id.contains("Quarterstaff") || id.contains("Warstaff"));
    let is_area = build.active_skill_types.iter().any(|t| t == "Area");
    let has_two_hand_melee = hand_id.is_some_and(|id| {
        id.contains("/TwoHandWeapons/")
            && !id.contains("/Bows/")
            && !id.contains("/Crossbows/")
            && !id.contains("/Staves/")
    });
    let has_one_hand = hand_id.is_some_and(|id| id.contains("/OneHandWeapons/"));
    let has_shield = build.equipped_bases.iter().any(|(s, id)| {
        matches!(s, SlotKind::Shield | SlotKind::WeaponOff) && id.contains("/Shields/")
    });
    let is_projectile_skill = if !build.active_skill_types.is_empty() {
        build.active_skill_types.iter().any(|t| t == "Projectile")
    } else {
        has_ranged
    };
    let is_melee = if !build.active_skill_types.is_empty() {
        build.active_skill_types.iter().any(|t| t == "Melee")
    } else {
        !is_spell && !has_ranged
    };
    let spell_per_100_mana = if is_spell {
        let rate = actors
            .player_mods
            .eval(TargetSel::Player, StatKey::SpellDmgPer100MaxMana, 0.0);
        rate * (survival.max_mana / 100.0).floor().max(0.0)
    } else {
        0.0
    };
    let rage_more = if is_spell {
        1.0
    } else {
        let rage = build
            .scenario
            .vars
            .get(&ScenarioVar::Rage)
            .copied()
            .unwrap_or(0.0)
            .clamp(0.0, 100.0);
        1.0 + rage / 100.0
    };

    let proj_speed_dmg_inc = if (is_projectile_skill
        && actors
            .player_mods
            .has_flag(TargetSel::Player, StatKey::ProjSpeedAppliesToDamage))
        || (!is_spell
            && has_bow
            && actors
                .player_mods
                .has_flag(TargetSel::Player, StatKey::ArrowSpeedAppliesToBowDamage))
    {
        actors
            .player_mods
            .inc_sum(TargetSel::Player, StatKey::ProjectileSpeed)
    } else {
        0.0
    };

    let mut base_inc = spell_per_100_mana + proj_speed_dmg_inc;
    let mut base_more = rage_more;
    for (active, scope) in [
        (true, Scope::All),
        (is_spell, Scope::Spell),
        (!is_spell, Scope::Attack),
        (is_projectile_skill, Scope::Projectile),
        (!is_spell && has_bow, Scope::Bow),
        (is_melee, Scope::Melee),
        (is_melee && has_sword, Scope::Sword),
        (is_melee && has_dagger, Scope::Dagger),
        (is_melee && has_two_hand_melee, Scope::TwoHandMelee),
        (!is_spell && has_one_hand, Scope::OneHand),
        (!is_spell && has_shield, Scope::WhileShield),
        (!is_spell && is_area, Scope::AttackArea),
    ] {
        if active {
            base_inc += actors
                .player_mods
                .inc_sum(TargetSel::Player, StatKey::Damage(scope));
            base_more *= actors
                .player_mods
                .more_mult(TargetSel::Player, StatKey::Damage(scope));
        }
    }
    let generic_elem_inc = actors
        .player_mods
        .inc_sum(TargetSel::Player, StatKey::ElemDamage);
    let generic_elem_more = actors
        .player_mods
        .more_mult(TargetSel::Player, StatKey::ElemDamage);
    let elem_attack_inc = if is_spell {
        0.0
    } else {
        actors
            .player_mods
            .inc_sum(TargetSel::Player, StatKey::ElemAttackDamage)
    };
    let elem_attack_more = if is_spell {
        1.0
    } else {
        actors
            .player_mods
            .more_mult(TargetSel::Player, StatKey::ElemAttackDamage)
    };

    let mut conv = actors.conversion.clone();
    conv.gain_as_cold_instead = actors
        .player_mods
        .has_flag(TargetSel::Player, StatKey::GainAllAsColdInstead);
    let is_channelled_spell = build.active_skill_types.iter().any(|t| t == "Channel");
    if is_spell && !is_channelled_spell {
        let archmage_rate = actors.player_mods.eval(
            TargetSel::Player,
            StatKey::ArchmageGainLightningPer100Mana,
            0.0,
        );
        if archmage_rate > 0.0 && survival.max_mana >= 100.0 {
            conv.gain_all_as[DamageType::Lightning.idx()] +=
                archmage_rate * (survival.max_mana / 100.0).floor();
        }
    }
    let post = hit::apply_conversion_and_gain(base, &conv);
    let all_elem_pen = actors
        .player_mods
        .eval(TargetSel::Player, StatKey::AllElemPenetration, 0.0);
    let enemy_armour = build.scenario.enemy_armour.max(0.0);
    let enemy_dt_inc = actors
        .player_mods
        .inc_sum(TargetSel::Enemy, StatKey::EnemyDamageTaken(Scope::All));
    let enemy_dt_more = actors
        .player_mods
        .more_mult(TargetSel::Enemy, StatKey::EnemyDamageTaken(Scope::All));
    let mut damaging_hit = [0.0_f64; 5];
    let mut total_hit = 0.0_f64;

    for dt in DamageType::ALL {
        let i = dt.idx();
        let raw = post[i];
        if raw <= 0.0 {
            continue;
        }
        let is_elem = matches!(
            dt,
            DamageType::Fire | DamageType::Cold | DamageType::Lightning
        );
        let dt_inc = actors
            .player_mods
            .inc_sum(TargetSel::Player, StatKey::ElementDamage(dt))
            + if !is_spell {
                actors
                    .player_mods
                    .inc_sum(TargetSel::Player, StatKey::ElemAttackDamageByType(dt))
            } else {
                0.0
            }
            + if is_elem {
                generic_elem_inc + elem_attack_inc
            } else {
                0.0
            };
        let dt_more = actors
            .player_mods
            .more_mult(TargetSel::Player, StatKey::ElementDamage(dt))
            * if is_elem {
                generic_elem_more * elem_attack_more
            } else {
                1.0
            };
        let scaled =
            raw * (1.0 + (base_inc + dt_inc) / 100.0) * base_more * dt_more * skill_base_mult;
        damaging_hit[i] = scaled.max(0.0);

        let mitigated = if dt == DamageType::Physical {
            let pdr = if enemy_armour > 0.0 && scaled > 0.0 {
                (enemy_armour / (enemy_armour + 10.0 * scaled)).min(0.90)
            } else {
                0.0
            };
            let res_eff = build.scenario.enemy_resists[i].clamp(-200.0, 90.0);
            scaled * (1.0 - pdr) * (1.0 - res_eff / 100.0)
        } else {
            let pen = actors
                .player_mods
                .eval(TargetSel::Player, StatKey::Penetration(dt), 0.0)
                + if is_elem { all_elem_pen } else { 0.0 };
            let res_eff = hit::apply_penetration(build.scenario.enemy_resists[i], pen);
            scaled * (1.0 - res_eff / 100.0)
        };
        let dt_taken_mult = (1.0 + enemy_dt_inc / 100.0).max(0.0) * enemy_dt_more;
        total_hit += (mitigated * dt_taken_mult).max(0.0);
    }

    let crit_scope = if is_spell {
        Scope::Spell
    } else {
        Scope::Attack
    };
    let crit_inc = actors
        .player_mods
        .inc_sum(TargetSel::Player, StatKey::CritChance(Scope::All))
        + actors
            .player_mods
            .inc_sum(TargetSel::Player, StatKey::CritChance(crit_scope));
    let base_crit_bonus =
        actors
            .player_mods
            .eval(TargetSel::Player, StatKey::BaseCritChance(Scope::All), 0.0);
    let crit_weakness_pct = build
        .scenario
        .vars
        .get(&ScenarioVar::CriticalWeaknessStacks)
        .copied()
        .unwrap_or(0.0)
        .clamp(0.0, 10.0);
    let mut scoped_crit_mult = 0.0;
    for (active, scope) in [
        (!is_spell && has_bow, Scope::Bow),
        (!is_spell && has_dagger, Scope::Dagger),
        (!is_spell && has_quarterstaff, Scope::Quarterstaff),
        (!is_spell && is_melee && has_one_hand, Scope::OneHand),
    ] {
        if active {
            scoped_crit_mult +=
                actors
                    .player_mods
                    .eval(TargetSel::Player, StatKey::CritMult(scope), 0.0);
        }
    }
    let crit_bonus_pct = 100.0
        + actors
            .player_mods
            .eval(TargetSel::Player, StatKey::CritMult(Scope::All), 0.0)
        + actors
            .player_mods
            .eval(TargetSel::Player, StatKey::CritMult(crit_scope), 0.0)
        + scoped_crit_mult;
    let crit_mult = (1.0 + crit_bonus_pct / 100.0).max(1.0);
    let crit_chance = (((base_crit_pct + base_crit_bonus) * (1.0 + crit_inc / 100.0)
        + crit_weakness_pct)
        / 100.0)
        .clamp(0.0, 1.0);
    let crit_factor = if build.scenario.apply_crit_average && crit_chance > 0.0 {
        1.0 + crit_chance * (crit_mult - 1.0)
    } else {
        1.0
    };
    for v in &mut damaging_hit {
        *v *= crit_factor;
    }
    hit::ResolvedHit {
        avg_hit: total_hit * crit_factor,
        damaging_hit,
        crit_chance,
        crit_mult,
    }
}

fn stage3_hand_hits(
    build: &BuildSpec,
    resolved: &ResolvedBuild,
    actors: &ActorInputs,
    survival: &Survival,
) -> HandHits {
    let skill_base_mult = build.skill_base_multiplier.unwrap_or(1.0).max(0.0);
    let skill_aps_mult = build.skill_attack_speed_multiplier.unwrap_or(1.0).max(0.0);
    let added_attack_time_s = build.skill_added_attack_time_ms.unwrap_or(0.0).max(0.0) / 1000.0;

    let hands: Vec<HandHit> = if let Some(sp) = &build.spell_base {
        let base = [
            sp.base_phys + actors.global_added_spell[0],
            sp.base_fire + actors.global_added_spell[1],
            sp.base_cold + actors.global_added_spell[2],
            sp.base_lightning + actors.global_added_spell[3],
            sp.base_chaos + actors.global_added_spell[4],
        ];
        let resolved_hit =
            resolve_5elem_hit(build, actors, survival, None, base, 1.0, sp.base_crit_pct);
        vec![HandHit {
            slot: SlotKind::WeaponMain,
            avg_hit: resolved_hit.avg_hit,
            damaging_hit: resolved_hit.damaging_hit,
            crit_chance: resolved_hit.crit_chance,
            crit_mult: resolved_hit.crit_mult,
            local_aps: sp.base_cast_rate,
            ignore_poison_cap: false,
            base_poison_dps: 0.0,
        }]
    } else {
        actors
            .settled_weapons
            .iter()
            .map(|w| {
                let resolved_hit = resolve_5elem_hit(
                    build,
                    actors,
                    survival,
                    Some(w.slot),
                    w.base_by_elem,
                    skill_base_mult,
                    w.base_crit_pct,
                );
                HandHit {
                    slot: w.slot,
                    avg_hit: resolved_hit.avg_hit,
                    damaging_hit: resolved_hit.damaging_hit,
                    crit_chance: resolved_hit.crit_chance,
                    crit_mult: resolved_hit.crit_mult,
                    local_aps: {
                        let base_aps = w.local_aps * skill_aps_mult;
                        if base_aps > 0.0 && added_attack_time_s > 0.0 {
                            1.0 / (1.0 / base_aps + added_attack_time_s)
                        } else {
                            base_aps
                        }
                    },
                    ignore_poison_cap: w.ignore_poison_cap,
                    base_poison_dps: w.base_poison_dps,
                }
            })
            .collect()
    };

    let mut projectile_count = 1u32;
    let post_hit_in = PostHitInput {
        can_hit: !hands.is_empty(),
        is_panel_mode: build.scenario.is_panel_mode,
        existing_chaos_dot_types: &build.scenario.existing_chaos_dot_types,
        explicit_enemy_poisoned: build.scenario.explicit_enemy_poisoned,
        skill_can_poison: build.skill_can_poison,
    };
    for &(stage, plugin_id) in &resolved.plugins {
        if stage == StageId::PostHit {
            let delta = run_post_hit_plugin(plugin_id, &post_hit_in);
            if let Some(count) = delta.projectile_count_override {
                projectile_count = count;
            }
        }
    }

    HandHits {
        hands,
        projectile_count,
    }
}

fn stage4_rates(build: &BuildSpec, actors: &ActorInputs, hits: &HandHits) -> Rates {
    let speed_key = if build.spell_base.is_some() {
        StatKey::CastSpeed
    } else {
        StatKey::AttackSpeed
    };
    let mut global_aps_inc = actors.player_mods.inc_sum(TargetSel::Player, speed_key)
        + actors
            .player_mods
            .inc_sum(TargetSel::Player, StatKey::SkillSpeed(Scope::All));
    let mh_quarterstaff = build.equipped_bases.iter().any(|(s, id)| {
        matches!(s, SlotKind::WeaponMain)
            && (id.contains("Quarterstaff") || id.contains("Warstaff"))
    });
    if build.spell_base.is_none() && mh_quarterstaff {
        global_aps_inc += actors
            .player_mods
            .inc_sum(TargetSel::Player, StatKey::SkillSpeed(Scope::Quarterstaff));
    }
    if build.spell_base.is_some()
        && build
            .scenario
            .conditions
            .contains(&ConditionKey::ArcaneSurge)
    {
        let as_eff = (1.0
            + actors
                .player_mods
                .inc_sum(TargetSel::Player, StatKey::ArcaneSurgeEffect)
                / 100.0)
            .max(0.0);
        global_aps_inc += 15.0 * as_eff;
    }
    let global_aps_more = actors.player_mods.more_mult(TargetSel::Player, speed_key)
        * actors
            .player_mods
            .more_mult(TargetSel::Player, StatKey::SkillSpeed(Scope::All));
    let scale = (1.0 + global_aps_inc / 100.0) * global_aps_more;

    let raw_hand_aps: Vec<f64> = hits.hands.iter().map(|h| h.local_aps * scale).collect();
    let (combined_aps, per_hand_aps) = match raw_hand_aps.as_slice() {
        [] => (0.0, Vec::new()),
        [a] => (*a, vec![*a]),
        [mh, oh] => match build.dual_wield_mode {
            DualWieldMode::Alternating => {
                // Alternating attacks: cycle time = 1/mh + 1/oh -> each hand fires at 1/(1/mh + 1/oh).
                let per_hand = if *mh > 0.0 && *oh > 0.0 {
                    1.0 / (1.0 / *mh + 1.0 / *oh)
                } else {
                    0.0
                };
                (per_hand * 2.0, vec![per_hand, per_hand])
            }
            DualWieldMode::Simultaneous => {
                // Simultaneous attack uses mean rate of both weapons.
                let sim = (*mh + *oh) * 0.5;
                (sim, vec![sim, sim])
            }
        },
        many => {
            let first = many[0];
            (first, many.to_vec())
        }
    };

    // 33ms server-tick cooldown quantization + shared trigger opportunity competition.
    let mut trigger_rates = BTreeMap::new();
    let mut total_trigger_rate = 0.0_f64;
    if !build.triggers.is_empty() {
        let shared_source = build.triggers[0].source_trigger_rate.max(0.0);
        let mut raw_caps = Vec::with_capacity(build.triggers.len());
        let mut sum_caps = 0.0_f64;
        for t in &build.triggers {
            let quantized_cd = if t.cooldown_s <= 0.0 {
                SERVER_TICK_S
            } else {
                (t.cooldown_s / SERVER_TICK_S).ceil() * SERVER_TICK_S
            };
            let cap = 1.0 / quantized_cd;
            sum_caps += cap;
            raw_caps.push((t.skill_id.clone(), cap));
        }
        let budget_scale = if sum_caps > shared_source && sum_caps > 0.0 {
            shared_source / sum_caps
        } else {
            1.0
        };
        for (id, cap) in raw_caps {
            let rate = cap * budget_scale;
            total_trigger_rate += rate;
            trigger_rates.insert(id, rate);
        }
    }

    Rates {
        combined_aps,
        per_hand_aps,
        trigger_rates,
        total_trigger_rate,
    }
}

fn stage5_ailments_dot(build: &BuildSpec, actors: &ActorInputs, hits: &HandHits) -> AilmentsDot {
    ailments::compute_ailments_dot(build, actors, hits)
}
