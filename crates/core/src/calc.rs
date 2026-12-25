//! Private immutable staged calculation kernel backed by orthogonal `ModStore`.
//!
//! Pipeline order (strictly forward; downstream stages never mutate upstream):
//! `Resolve -> ActorInputs -> Survival(+StatSnapshot) -> HandHits([min,max]) -> Rates -> Ailments -> Minion`

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

mod ailments;
mod hit;
mod minions;
mod mod_store;
mod survival;

pub use minions::MinionSpec;
pub(crate) use mod_store::{ModStore, StatSnapshot, eval_tags};

use crate::plugins::{PostHitInput, run_post_hit_plugin};
use crate::rules::{
    AggMode, BindingRegistry, BoundEffect, ConditionKey, CoverageGate, EffectOp, FlagId, ModKey,
    ModTag, PluginId, ScenarioVar, StageId, TagMask, TargetSel,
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
#[serde(default)]
pub struct ScenarioInput {
    pub conditions: BTreeSet<ConditionKey>,
    pub vars: BTreeMap<ScenarioVar, f64>,
    pub is_panel_mode: bool,
    pub existing_chaos_dot_types: Vec<String>,
    pub explicit_enemy_poisoned: Option<bool>,
    pub incoming_chaos_hit: f64,
    pub chaos_no_double_es_loss: bool,
    pub enemy_armour: f64,
    pub enemy_level: Option<u16>,
    pub base_resistance_penalty: f64,
    pub enemy_phys_overwhelm: f64,
    pub apply_crit_average: bool,
    pub armour_applies_to_elem: bool,
    pub enemy_resists: [f64; 5],
    pub enemy_exposures: [f64; 5],
    pub enemy_distance: Option<f64>,
    pub enemy_accuracy: Option<f64>,
    pub enemy_evasion: Option<f64>,
    pub enemy_hit_damage: Option<[f64; 5]>,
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
    #[serde(default)]
    pub item_armour_overrides: Vec<(SlotKind, String, [f64; 4])>,
    #[serde(skip)]
    pub resolved_slot_defences: Vec<(SlotKind, String, [f64; 3])>,
    #[serde(default)]
    pub skip_base_implicits: bool,
    #[serde(default)]
    pub passive_attribute_choices: Vec<(u32, String)>,
    #[serde(default)]
    pub socketed_jewels: Vec<(u32, Vec<SourcePacket>)>,
    #[serde(default)]
    pub socketed_jewel_anoints: Vec<(u32, Vec<u32>)>,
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
    pub skill_quality: u16,
    #[serde(default)]
    pub skill_set_index: u8,
    #[serde(default)]
    pub linked_supports: Vec<String>,
    #[serde(default)]
    pub active_buffs: Vec<(String, u16)>,
    #[serde(default)]
    pub skill_base_multiplier: Option<f64>,
    #[serde(default)]
    pub skill_attack_speed_multiplier: Option<f64>,
    #[serde(default)]
    pub skill_added_attack_time_ms: Option<f64>,
    #[serde(skip)]
    pub skill_cooldown_ms: Option<f64>,
    #[serde(skip)]
    pub skill_reload_time_ms: Option<f64>,
    #[serde(default)]
    pub spell_base: Option<SpellSpec>,
    #[serde(default)]
    pub minion: Option<MinionSpec>,
    #[serde(default)]
    pub active_minion: Option<(String, u16, u8)>,
    #[serde(default)]
    pub passive_variant_overrides: Vec<(u32, u32)>,
    #[serde(skip)]
    pub active_skill_types: Vec<String>,
    #[serde(skip)]
    pub deals_no_damage: bool,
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
            skill_quality: 0,
            skill_set_index: 0,
            linked_supports: Vec::new(),
            active_buffs: Vec::new(),
            skill_base_multiplier: None,
            skill_attack_speed_multiplier: None,
            skill_added_attack_time_ms: None,
            skill_cooldown_ms: None,
            skill_reload_time_ms: None,
            spell_base: None,
            minion: None,
            active_minion: None,
            passive_variant_overrides: Vec::new(),
            active_skill_types: Vec::new(),
            deals_no_damage: false,
            scenario: ScenarioInput::default(),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ResolvedBuild {
    pub effects: Vec<(SlotKind, BoundEffect)>,
    pub plugins: Vec<(StageId, PluginId)>,
    pub active_skill_stats: BTreeMap<String, (f64, StatOrigin)>,
    pub coverage_gate: CoverageGate,
}

#[derive(Debug, Clone)]
pub(crate) struct AddedRangeEntry {
    pub req: TagMask,
    pub exc: TagMask,
    pub element: DamageType,
    pub min: f64,
    pub max: f64,
    pub tags: Vec<ModTag>,
}

#[derive(Debug, Clone)]
pub(crate) struct ConvEntry {
    pub is_skill_phase: bool,
    pub req: TagMask,
    pub exc: TagMask,
    pub from: Option<DamageType>,
    pub to: DamageType,
    pub pct: f64,
    pub is_gain: bool,
    pub tags: Vec<ModTag>,
}

#[derive(Debug, Clone)]
pub(crate) struct ActorInputs {
    pub settled_weapons: Vec<SettledWeapon>,
    pub mods: ModStore,
    pub global_added_ranges: Vec<AddedRangeEntry>,
    pub conversions: Vec<ConvEntry>,
    pub ally_in_presence_bonus_damage: f64,
    pub ally_out_of_presence_bonus_damage: f64,
    pub unexecuted: Vec<crate::rules::UnsupportedEntry>,
}

#[derive(Debug, Clone)]
pub(crate) struct SettledWeapon {
    pub slot: SlotKind,
    pub settled_weapon_phys: f64,
    pub base_min: [f64; 5],
    pub base_max: [f64; 5],
    pub local_aps: f64,
    pub base_crit_pct: f64,
    pub local_accuracy: f64,
    pub local_always_hit: bool,
    pub ignore_poison_cap: bool,
    pub base_poison_dps: f64,
}

#[derive(Debug, Clone)]
pub(crate) struct HandHits {
    pub hands: Vec<HandHit>,
    pub projectile_count: u32,
}

#[derive(Debug, Clone)]
pub(crate) struct HandHit {
    pub slot: SlotKind,
    pub avg_hit: f64,
    pub damaging_hit: [f64; 5],
    pub crit_chance: f64,
    pub crit_mult: f64,
    pub local_aps: f64,
    pub ignore_poison_cap: bool,
    pub base_poison_dps: f64,
}

#[derive(Debug, Clone)]
pub(crate) struct Rates {
    pub combined_aps: f64,
    pub per_hand_aps: Vec<f64>,
    pub trigger_rates: BTreeMap<String, f64>,
    pub total_trigger_rate: f64,
}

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

pub(crate) fn evaluate_pipeline(build: &BuildSpec, registry: &BindingRegistry) -> StageOutputs {
    let mut resolved = stage1_resolve(build, registry);
    let actors = stage2_actor_inputs(build, &resolved);
    if !actors.unexecuted.is_empty() {
        resolved
            .coverage_gate
            .unsupported
            .extend(actors.unexecuted.clone());
    }
    let (survival, snap) = survival::evaluate_survival(build, &actors);
    let hits = stage3_hand_hits(build, &resolved, &actors, &snap);
    let rates = stage4_rates(build, &actors, &snap, &hits);
    let ailments = ailments::compute_ailments_dot(build, &actors, &snap, &hits, &rates);
    let minion = minions::evaluate_minion(build, &actors, &snap);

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

    let mut raw_dps = hit_dps * f64::from(hits.projectile_count)
        + ailments.ignite_dps
        + ailments.bleed_dps
        + ailments.poison_dps;
    let skill_ctx = build_skill_ctx(build, hits.hands.first().map(|h| h.slot));
    if raw_dps > 0.0
        && actors
            .mods
            .has_flag(TargetSel::Player, FlagId::CullingStrike, skill_ctx, &snap)
    {
        let cull_thresh = if snap.has_cond(ConditionKey::EnemyRareOrUnique) {
            0.05
        } else {
            0.35
        };
        raw_dps /= 1.0 - cull_thresh;
    }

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
    let mut seen_instances = BTreeSet::new();

    for pkt in build
        .packets
        .iter()
        .chain(build.supports.iter().map(|s| &s.packet))
    {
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

fn is_valid_positive_integer(val: f64) -> bool {
    val.is_finite() && val >= 1.0 && (val - val.round()).abs() < 1e-9
}

#[derive(Default)]
struct LocalWeaponMods {
    phys_pct: f64,
    aps_pct: f64,
    crit_pct: f64,
    crit_flat: f64,
    accuracy: f64,
    no_phys: bool,
    always_hit: bool,
    add_min: [f64; 5],
    add_max: [f64; 5],
}

fn stage2_actor_inputs(build: &BuildSpec, resolved: &ResolvedBuild) -> ActorInputs {
    let init_snap = StatSnapshot::from_build(build);
    let mut mods = ModStore::default();
    let mut local_w: BTreeMap<SlotKind, LocalWeaponMods> = BTreeMap::new();
    let mut global_added_ranges = Vec::new();
    let mut conversions = Vec::new();
    let mut rally_ratios = Vec::new();

    for (slot, bound) in &resolved.effects {
        match &bound.op {
            EffectOp::Mod {
                target,
                key,
                mode,
                unit,
                req,
                exc,
                expr,
                tags,
            } => {
                if let crate::rules::ValueExpr::BasePlusPerVar { var, .. } = expr {
                    let count = init_snap.var(*var);
                    if !init_snap.has_cond(ConditionKey::EffectiveMode)
                        || !is_valid_positive_integer(count)
                    {
                        continue;
                    }
                }
                let val = unit.normalize(expr.eval(&bound.slot_values, |v| init_snap.var(v)));
                if *target == TargetSel::SelfItem && slot.is_weapon() {
                    if let Some(eff_val) = eval_tags(val, tags, &init_snap) {
                        let lw = local_w.entry(*slot).or_default();
                        match key {
                            ModKey::LocalWeaponPhysPct => lw.phys_pct += eff_val,
                            ModKey::Flag(FlagId::LocalWeaponNoPhys) if eff_val != 0.0 => {
                                lw.no_phys = true;
                            }
                            ModKey::Flag(FlagId::AlwaysHit) if eff_val != 0.0 => {
                                lw.always_hit = true;
                            }
                            ModKey::LocalWeaponAttackSpeedPct => lw.aps_pct += eff_val,
                            ModKey::LocalWeaponCritPct => lw.crit_pct += eff_val,
                            ModKey::LocalWeaponCritFlat => lw.crit_flat += eff_val,
                            ModKey::LocalWeaponAccuracy => lw.accuracy += eff_val,
                            ModKey::LocalWeaponCritMult => mods.add(
                                TargetSel::Player,
                                ModKey::CritMult,
                                AggMode::Base,
                                eff_val,
                                TagMask::ATTACK,
                                TagMask::NONE,
                                Vec::new(),
                            ),
                            _ => mods.add(*target, *key, *mode, val, *req, *exc, tags.clone()),
                        }
                    }
                } else {
                    let eff_target = if *target == TargetSel::SupportedSkill {
                        TargetSel::Player
                    } else {
                        *target
                    };
                    mods.add(eff_target, *key, *mode, val, *req, *exc, tags.clone());
                }
            }
            EffectOp::AddDamageRange {
                target,
                req,
                exc,
                element,
                min_slot,
                max_slot,
                tags,
            } => {
                let min_v = bound.slot_values.get(*min_slot).map_or(0.0, |s| s.value);
                let max_v = bound.slot_values.get(*max_slot).map_or(min_v, |s| s.value);
                if *target == TargetSel::SelfItem && slot.is_weapon() {
                    if let (Some(lo), Some(hi)) = (
                        eval_tags(min_v, tags, &init_snap),
                        eval_tags(max_v, tags, &init_snap),
                    ) {
                        let lw = local_w.entry(*slot).or_default();
                        lw.add_min[element.idx()] += lo;
                        lw.add_max[element.idx()] += hi;
                    }
                } else if matches!(target, TargetSel::Player | TargetSel::SupportedSkill) {
                    global_added_ranges.push(AddedRangeEntry {
                        req: *req,
                        exc: *exc,
                        element: *element,
                        min: min_v,
                        max: max_v,
                        tags: tags.clone(),
                    });
                }
            }
            EffectOp::CrossActorSnapshot {
                from_target: TargetSel::SelfItem,
                to_target: TargetSel::AlliesInPresence,
                ratio_slot,
                tags,
            } => {
                let pct = bound.slot_values.get(*ratio_slot).map_or(0.0, |s| s.value);
                if let Some(eff) = eval_tags(pct, tags, &init_snap) {
                    rally_ratios.push(eff / 100.0);
                }
            }
            EffectOp::ConvertOrGain {
                target,
                req,
                exc,
                from,
                to,
                pct_slot,
                is_gain,
                tags,
            } => {
                let pct = bound.slot_values.get(*pct_slot).map_or(0.0, |s| s.value);
                conversions.push(ConvEntry {
                    is_skill_phase: *target == TargetSel::SupportedSkill,
                    req: *req,
                    exc: *exc,
                    from: *from,
                    to: *to,
                    pct,
                    is_gain: *is_gain,
                    tags: tags.clone(),
                });
            }
            EffectOp::CrossActorSnapshot { .. }
            | EffectOp::Plugin { .. }
            | EffectOp::NoCombatEffect => {}
        }
    }

    // Settle each weapon's local stats BEFORE cross-actor snapshots (Rally).
    let settled_weapons: Vec<SettledWeapon> = build
        .weapons
        .iter()
        .map(|w| {
            let lw = local_w.get(&w.slot);
            let qual_pct = match w.slot {
                SlotKind::WeaponMain => build.weapon_quality[0],
                SlotKind::WeaponOff => build.weapon_quality[1],
                _ => 0.0,
            };
            let (settled_weapon_phys, base_min, base_max) = hit::settle_weapon_base(
                w.base_phys_min,
                w.base_phys_max,
                lw.map_or([0.0; 5], |l| l.add_min),
                lw.map_or([0.0; 5], |l| l.add_max),
                lw.map_or(0.0, |l| l.phys_pct),
                qual_pct,
                lw.is_some_and(|l| l.no_phys),
            );
            SettledWeapon {
                slot: w.slot,
                settled_weapon_phys,
                base_min,
                base_max,
                local_aps: w.base_aps * (1.0 + lw.map_or(0.0, |l| l.aps_pct) / 100.0),
                base_crit_pct: ((w.base_crit_pct + lw.map_or(0.0, |l| l.crit_flat))
                    * (1.0 + lw.map_or(0.0, |l| l.crit_pct) / 100.0).max(0.0))
                .max(0.0),
                local_accuracy: lw.map_or(0.0, |l| l.accuracy),
                local_always_hit: lw.is_some_and(|l| l.always_hit),
                ignore_poison_cap: w.ignore_poison_cap,
                base_poison_dps: w.base_poison_dps,
            }
        })
        .collect();

    let mh_settled = settled_weapons
        .iter()
        .find(|w| w.slot == SlotKind::WeaponMain)
        .map_or(0.0, |w| w.settled_weapon_phys);
    let ally_in_presence_bonus_damage: f64 = rally_ratios.iter().map(|r| mh_settled * r).sum();

    ActorInputs {
        settled_weapons,
        mods,
        global_added_ranges,
        conversions,
        ally_in_presence_bonus_damage,
        ally_out_of_presence_bonus_damage: 0.0,
        unexecuted: Vec::new(),
    }
}

/// Builds the orthogonal 64-bit `TagMask` describing the active skill and weapon hand.
fn build_skill_ctx(build: &BuildSpec, hand_slot: Option<SlotKind>) -> TagMask {
    let is_spell = build.spell_base.is_some() || hand_slot.is_none();
    let mut ctx = if is_spell {
        TagMask::SPELL
    } else {
        TagMask::ATTACK
    };

    const SKILL_TYPE_TAGS: &[(&str, TagMask)] = &[
        ("Attack", TagMask::ATTACK),
        ("Spell", TagMask::SPELL),
        ("Melee", TagMask::MELEE),
        ("Projectile", TagMask::PROJECTILE),
        ("Area", TagMask::AREA),
        ("Channel", TagMask::CHANNEL),
        ("Triggered", TagMask::TRIGGERED),
        ("Slam", TagMask::SLAM),
        ("Warcry", TagMask::WARCRY),
        ("Minion", TagMask::MINION),
        ("Totem", TagMask::TOTEM),
        ("SummonsTotem", TagMask::TOTEM),
        ("UsedByTotem", TagMask::TOTEM),
        ("Trap", TagMask::TRAP),
        ("Grenade", TagMask::GRENADE),
        ("Curse", TagMask::CURSE),
        ("Mark", TagMask::MARK),
        ("Aura", TagMask::AURA),
        ("Banner", TagMask::BANNER),
        ("Shapeshift", TagMask::SHAPESHIFT),
    ];
    for st in &build.active_skill_types {
        if let Some(&(_, tag)) = SKILL_TYPE_TAGS.iter().find(|&&(k, _)| k == st) {
            ctx |= tag;
        }
    }

    let hand_id = hand_slot.and_then(|hs| {
        build
            .equipped_bases
            .iter()
            .find(|(s, _)| *s == hs)
            .map(|(_, id)| id.as_str())
    });
    let mut has_ranged = false;
    if let Some(id) = hand_id {
        for &(pat, tag) in &[
            ("/Bows/", TagMask::BOW.union(TagMask::TWO_HAND)),
            ("/Crossbows/", TagMask::CROSSBOW.union(TagMask::TWO_HAND)),
            ("Sword", TagMask::SWORD),
            ("Mace", TagMask::MACE),
            ("Dagger", TagMask::DAGGER),
            (
                "Quarterstaff",
                TagMask::QUARTERSTAFF.union(TagMask::TWO_HAND),
            ),
            ("Warstaff", TagMask::QUARTERSTAFF.union(TagMask::TWO_HAND)),
            ("/Staves/", TagMask::STAFF.union(TagMask::TWO_HAND)),
            ("/OneHandWeapons/", TagMask::ONE_HAND),
            ("/TwoHandWeapons/", TagMask::TWO_HAND),
        ] {
            if id.contains(pat) {
                ctx |= tag;
            }
        }
        has_ranged = id.contains("/Bows/") || id.contains("/Crossbows/");
    }
    if build.equipped_bases.iter().any(|(s, id)| {
        matches!(s, SlotKind::Shield | SlotKind::WeaponOff) && id.contains("/Shields/")
    }) {
        ctx |= TagMask::SHIELD;
    }
    if build.active_skill_types.is_empty() && !is_spell {
        if has_ranged {
            ctx |= TagMask::PROJECTILE;
        } else {
            ctx |= TagMask::MELEE;
        }
    }
    ctx
}

#[allow(clippy::too_many_arguments)]
fn resolve_5elem_hit(
    build: &BuildSpec,
    actors: &ActorInputs,
    snap: &StatSnapshot,
    hand_slot: Option<SlotKind>,
    mut base_min: [f64; 5],
    mut base_max: [f64; 5],
    skill_base_mult: f64,
    base_crit_pct: f64,
    local_accuracy: f64,
    local_always_hit: bool,
) -> hit::ResolvedHit {
    let p = actors.mods.view(TargetSel::Player, snap);
    let e = actors.mods.view(TargetSel::Enemy, snap);
    let is_spell = hand_slot.is_none();
    let skill_ctx = build_skill_ctx(build, hand_slot);

    // Add global flat damage ranges matching this skill context.
    for entry in &actors.global_added_ranges {
        if !skill_ctx.matches(entry.req, entry.exc) {
            continue;
        }
        if let (Some(lo), Some(hi)) = (
            eval_tags(entry.min, &entry.tags, snap),
            eval_tags(entry.max, &entry.tags, snap),
        ) {
            let idx = entry.element.idx();
            base_min[idx] += lo;
            base_max[idx] += hi;
        }
    }

    // Assemble conversion & gain-as-extra table dynamically against `skill_ctx` + `snap`.
    let mut conv = hit::ConversionTable {
        gain_as_cold_instead: p.flag(FlagId::GainAllAsColdInstead, skill_ctx),
        ..Default::default()
    };
    for c in &actors.conversions {
        if !skill_ctx.matches(c.req, c.exc) {
            continue;
        }
        let Some(eff_pct) = eval_tags(c.pct, &c.tags, snap) else {
            continue;
        };
        let eff_pct = eff_pct.max(0.0);
        if c.is_gain {
            match c.from {
                Some(src) => conv.gains[src.idx()][c.to.idx()] += eff_pct,
                None => conv.gain_all_as[c.to.idx()] += eff_pct,
            }
        } else if let Some(src) = c.from {
            if c.is_skill_phase {
                conv.skill[src.idx()][c.to.idx()] += eff_pct;
            } else {
                conv.global[src.idx()][c.to.idx()] += eff_pct;
            }
        }
    }

    let post_min = hit::apply_conversion_and_gain(base_min, &conv);
    let post_max = hit::apply_conversion_and_gain(base_max, &conv);

    let rage_more = if is_spell {
        1.0
    } else {
        1.0 + snap.var(ScenarioVar::Rage).clamp(0.0, 100.0) / 100.0
    };
    let proj_speed_dmg_inc = if (skill_ctx.matches(TagMask::PROJECTILE, TagMask::NONE)
        && p.flag(FlagId::ProjSpeedToDamage, skill_ctx))
        || (skill_ctx.matches(TagMask::ATTACK | TagMask::BOW, TagMask::NONE)
            && p.flag(FlagId::ArrowSpeedToBowDamage, skill_ctx))
    {
        p.inc(ModKey::ProjectileSpeed, skill_ctx)
    } else {
        0.0
    };

    let lucky = p.flag(FlagId::LuckyDamage, skill_ctx);
    let enemy_armour = build.scenario.enemy_armour.max(0.0);
    let dt_taken_mult = (1.0 + e.inc(ModKey::EnemyDamageTaken, skill_ctx) / 100.0).max(0.0)
        * e.more(ModKey::EnemyDamageTaken, skill_ctx);

    let mut damaging_hit = [0.0_f64; 5];
    let mut total_hit = 0.0_f64;

    for dt in DamageType::ALL {
        let i = dt.idx();
        if post_min[i] <= 0.0 && post_max[i] <= 0.0 {
            continue;
        }
        let dt_ctx = skill_ctx | TagMask::damage_ctx(dt);
        let inc = p.inc(ModKey::Damage, dt_ctx) + proj_speed_dmg_inc;
        let more = p.more(ModKey::Damage, dt_ctx) * rage_more;
        let max_more = p.more(ModKey::DamageMax, dt_ctx);
        let common = (1.0 + inc / 100.0).max(0.0) * more * skill_base_mult;
        let scaled_min = (post_min[i] * common).max(0.0);
        let scaled_max = (post_max[i] * common * max_more).max(scaled_min);
        let scaled = hit::expected_roll(scaled_min, scaled_max, lucky);
        damaging_hit[i] = scaled;

        let mitigated = if dt == DamageType::Physical {
            let pdr = if enemy_armour > 0.0 && scaled > 0.0 {
                (enemy_armour / (enemy_armour + 10.0 * scaled)).min(0.90)
            } else {
                0.0
            };
            let res_eff = build.scenario.enemy_resists[i].clamp(-200.0, 90.0);
            scaled * (1.0 - pdr) * (1.0 - res_eff / 100.0)
        } else {
            let exp_mult = (1.0 + p.inc(ModKey::ExposureEffect, dt_ctx) / 100.0).max(0.0);
            let exp_delta = build.scenario.enemy_exposures[i] * exp_mult;
            let raw_res = build.scenario.enemy_resists[i] + exp_delta;
            let res_eff = if p.flag(FlagId::InvertEnemyRes, dt_ctx) {
                (-raw_res).clamp(-200.0, 90.0)
            } else if p.flag(FlagId::IgnoreEnemyRes, dt_ctx) {
                0.0
            } else {
                let pen = p.eval(ModKey::Penetration, dt_ctx, 0.0);
                hit::apply_penetration(raw_res, pen)
            };
            scaled * (1.0 - res_eff / 100.0)
        };
        total_hit += (mitigated * dt_taken_mult).max(0.0);
    }

    let hit_chance = if is_spell {
        1.0
    } else {
        let always_hit = local_always_hit || p.flag(FlagId::AlwaysHit, skill_ctx);
        let base_acc = if build.class_name.is_empty() && local_accuracy == 0.0 {
            (-6.0 + 6.0 * snap.level).max(0.0)
        } else {
            (-6.0 + 6.0 * snap.level + 6.0 * snap.dexterity.max(0.0) + local_accuracy).max(0.0)
        };
        let total_acc = p.eval(ModKey::Accuracy, skill_ctx, base_acc);
        hit::poe2_hit_chance(total_acc, build.scenario.enemy_evasion, always_hit)
    };

    let crit_inc = p.inc(ModKey::CritChance, skill_ctx);
    let crit_more = p.more(ModKey::CritChance, skill_ctx);
    let base_crit_bonus = p.eval(ModKey::BaseCritChance, skill_ctx, 0.0);
    let crit_weakness_pct = snap
        .var(ScenarioVar::CriticalWeaknessStacks)
        .clamp(0.0, 10.0);
    let crit_mult = (1.0 + (100.0 + p.eval(ModKey::CritMult, skill_ctx, 0.0)) / 100.0).max(1.0);
    let pre_crit = ((((base_crit_pct + base_crit_bonus) * (1.0 + crit_inc / 100.0) * crit_more)
        + crit_weakness_pct)
        / 100.0)
        .clamp(0.0, 1.0);
    let eff_crit = pre_crit * hit_chance;
    let crit_factor = if build.scenario.apply_crit_average && pre_crit > 0.0 {
        1.0 + pre_crit * (crit_mult - 1.0)
    } else {
        1.0
    };
    for v in &mut damaging_hit {
        *v *= crit_factor;
    }

    hit::ResolvedHit {
        avg_hit: total_hit * crit_factor * hit_chance,
        damaging_hit,
        crit_chance: eff_crit,
        crit_mult,
    }
}

fn stage3_hand_hits(
    build: &BuildSpec,
    resolved: &ResolvedBuild,
    actors: &ActorInputs,
    snap: &StatSnapshot,
) -> HandHits {
    if build.deals_no_damage {
        return HandHits {
            hands: Vec::new(),
            projectile_count: 1,
        };
    }

    let skill_base_mult = build.skill_base_multiplier.unwrap_or(1.0).max(0.0);
    let skill_aps_mult = build.skill_attack_speed_multiplier.unwrap_or(1.0).max(0.0);
    let added_attack_time_s = build.skill_added_attack_time_ms.unwrap_or(0.0).max(0.0) / 1000.0;

    let hands: Vec<HandHit> = if let Some(sp) = &build.spell_base {
        let base = [
            sp.base_phys,
            sp.base_fire,
            sp.base_cold,
            sp.base_lightning,
            sp.base_chaos,
        ];
        let resolved_hit = resolve_5elem_hit(
            build,
            actors,
            snap,
            None,
            base,
            base,
            1.0,
            sp.base_crit_pct,
            0.0,
            true,
        );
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
                    snap,
                    Some(w.slot),
                    w.base_min,
                    w.base_max,
                    skill_base_mult,
                    w.base_crit_pct,
                    w.local_accuracy,
                    w.local_always_hit,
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

fn stage4_rates(
    build: &BuildSpec,
    actors: &ActorInputs,
    snap: &StatSnapshot,
    hits: &HandHits,
) -> Rates {
    let p = actors.mods.view(TargetSel::Player, snap);
    let skill_ctx = build_skill_ctx(build, hits.hands.first().map(|h| h.slot));
    let mut global_aps_inc = p.inc(ModKey::Speed, skill_ctx);
    if build.spell_base.is_some() && snap.has_cond(ConditionKey::ArcaneSurge) {
        let as_eff = (1.0 + p.inc(ModKey::BuffEffect, TagMask::ARCANE_SURGE) / 100.0).max(0.0);
        global_aps_inc += 15.0 * as_eff;
    }
    let scale = (1.0 + global_aps_inc / 100.0).max(0.0) * p.more(ModKey::Speed, skill_ctx);

    let raw_hand_aps: Vec<f64> = hits.hands.iter().map(|h| h.local_aps * scale).collect();
    let (mut combined_aps, mut per_hand_aps) = match raw_hand_aps.as_slice() {
        [] => (0.0, Vec::new()),
        [a] => (*a, vec![*a]),
        [mh, oh] => match build.dual_wield_mode {
            DualWieldMode::Alternating => {
                let per_hand = if *mh > 0.0 && *oh > 0.0 {
                    1.0 / (1.0 / *mh + 1.0 / *oh)
                } else {
                    0.0
                };
                (per_hand * 2.0, vec![per_hand, per_hand])
            }
            DualWieldMode::Simultaneous => {
                let sim = (*mh + *oh) * 0.5;
                (sim, vec![sim, sim])
            }
        },
        many => (many[0], many.to_vec()),
    };

    // Active skill cooldown cap (quantized to PoE2 33ms server tick) and crossbow reload cycle.
    if combined_aps > 0.0 {
        let mut eff_aps = combined_aps;
        if let Some(reload_ms) = build.skill_reload_time_ms
            && reload_ms > 0.0
        {
            let bolts = (1.0 + p.base(ModKey::UtilityStat, TagMask::CROSSBOW)).max(1.0);
            let reload_s = (reload_ms / 1000.0)
                / (1.0 + p.inc(ModKey::Speed, TagMask::CROSSBOW) / 100.0).max(0.01);
            eff_aps = bolts / (bolts / eff_aps + reload_s);
        }
        if let Some(cd_ms) = build.skill_cooldown_ms
            && cd_ms > 0.0
        {
            let cdr = (1.0 + p.inc(ModKey::CooldownRecovery, skill_ctx) / 100.0).max(0.01);
            let eff_cd = ((cd_ms / 1000.0) / cdr / SERVER_TICK_S).ceil() * SERVER_TICK_S;
            eff_aps = eff_aps.min(1.0 / eff_cd);
        }
        if eff_aps < combined_aps {
            let ratio = eff_aps / combined_aps;
            combined_aps = eff_aps;
            for a in &mut per_hand_aps {
                *a *= ratio;
            }
        }
    }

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
