//! Private immutable staged calculation kernel backed by orthogonal `ModStore`.
//!
//! Pipeline order (strictly forward; downstream stages never mutate upstream):
//! `Resolve -> ActorInputs -> Survival(+StatSnapshot) -> HandHits([min,max]) -> Rates -> Ailments -> Minion`

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

const WITHER_LIMIT: f64 = 10.;
pub(crate) const CRITICAL_WEAKNESS_LIMIT: f64 = 10.;

mod ailments;
pub(crate) mod buffs;
mod charges;
mod flasks;
mod hit;
pub use flasks::{CharmEvent, FlaskReport};
pub(crate) use hit::apply_conversion_and_gain;
mod minions;
mod mod_store;
mod projectiles;
mod skill;
pub(crate) use skill::SkillCosts;
mod survival;

pub use minions::MinionSpec;
pub(crate) use mod_store::{ModStore, ModView, StatSnapshot, eval_tags};
pub use projectiles::{Arrow, ProjectilePath};

use crate::plugins::companions::{PACKLEADER, PackOrder, RevivalSource};
use crate::plugins::{Action, PostHitInput, Shade, SkillUse, run_post_hit_plugin};
use crate::resolve::UnsupLog;
use crate::rules::{
    AggMode, BindingRegistry, BoundEffect, ConditionKey, CoverageGate, EffectOp, FlagId, ModKey,
    ModTag, PluginId, ScenarioVar, StageId, TagMask, TargetSel,
};
use crate::types::{DamageType, SlotKind, SourceDomain, SourcePacket, StatOrigin};

pub(crate) const ACTION_MOVEMENT: &str = "movement_speed_+%_final_while_performing_action";
pub(crate) const EXPOSURE: f64 = 30.;
pub const SERVER_TICK_S: f64 = 0.033;

/// The client's rarity modifiers reduce curses, exposures and slows independently.
pub(crate) fn enemy_debuff_mult(conditions: &BTreeSet<ConditionKey>) -> f64 {
    use ConditionKey::{EnemyMagic, EnemyRare, EnemyUnique};
    [(EnemyUnique, 0.5), (EnemyRare, 0.7), (EnemyMagic, 0.85)]
        .into_iter()
        .find_map(|(rarity, mult)| conditions.contains(&rarity).then_some(mult))
        .unwrap_or(1.)
}

/// A cast's flat damage and timing. Native secondary damage shares the ranges
/// but keeps its own skill tags. Manual input defaults to a spell.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SpellSpec {
    pub base_phys: f64,
    pub base_fire: f64,
    pub base_cold: f64,
    pub base_lightning: f64,
    pub base_chaos: f64,
    pub base_min: Option<[f64; 5]>,
    pub base_max: Option<[f64; 5]>,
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct WeaponSpec {
    pub slot: SlotKind,
    pub base_phys_min: f64,
    pub base_phys_max: f64,
    pub base_aps: f64,
    #[serde(skip_serializing_if = "crate::pack_domains::is_zero")]
    pub base_range_dm: u16,
    pub base_crit_pct: f64,
    pub ignore_poison_cap: bool,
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

/// Only the selected copy of a spell belongs to this trigger group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TriggerGroup {
    pub owner: (String, u16),
    #[serde(default)]
    pub quality: u16,
    #[serde(default)]
    pub others: Vec<(String, u16)>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub charm_event: Option<CharmEvent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_mark: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projectile: Option<ProjectilePath>,
    /// Retained for saved builds. Random monster grants are excluded from calculations.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stolen_mods: Option<Vec<(String, f64)>>,
    pub vars: BTreeMap<ScenarioVar, f64>,
    pub is_panel_mode: bool,
    pub existing_chaos_dot_types: Vec<String>,
    pub explicit_enemy_poisoned: Option<bool>,
    pub incoming_chaos_hit: f64,
    pub chaos_no_double_es_loss: bool,
    pub enemy_armour: Option<f64>,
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

impl ScenarioInput {
    /// Remaining armour after a configured break. Zero starting armour alone is not a debuff.
    pub(crate) fn remaining_armour(&self) -> Result<f64, &'static str> {
        let sundered = self.conditions.contains(&ConditionKey::EnemyArmourSundered);
        if !sundered && !self.conditions.contains(&ConditionKey::EnemyArmourBroken) {
            return Ok(self.enemy_armour.unwrap_or_default().max(0.));
        }
        match self.vars.get(&ScenarioVar::EnemyArmourRemoved).copied() {
            None | Some(0.) => Ok(0.),
            Some(n) if n > 0. => {
                let base = self
                    .enemy_armour
                    .ok_or("missing_scenario_input:enemy_armour")?
                    .max(0.);
                // Retain potential overbreak until the source's modifiers are available.
                Ok((base - n).clamp(-base, if sundered { 0. } else { base }))
            }
            _ => Err("invalid_config_input"),
        }
    }

    pub(crate) fn enemy_hit(&self) -> Option<[f64; 5]> {
        self.enemy_hit_damage
            .filter(|d| d.iter().all(|v| v.is_finite() && *v >= 0.0) && d.iter().sum::<f64>() > 0.0)
    }
}

/// Support gem candidate or linked support in a build.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SupportSpec {
    pub id: String,
    pub packet: SourcePacket,
}

/// Equipped base and displayed armour, evasion, energy shield, block, then optional ward and quality.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArmourOverride(
    pub SlotKind,
    pub String,
    pub [f64; 4],
    #[serde(default)] pub f64,
    #[serde(default)] pub f64,
);

/// Minimal complete build specification consumed by `Session`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BuildSpec {
    pub level: u8,
    pub class_name: String,
    pub base_life: f64,
    pub base_mana: f64,
    /// Level at which the two base pools were measured. Omit for fixed custom values.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_pool_level: Option<u8>,
    /// Precomputed percentages for evaluation without a game pack.
    #[serde(skip)]
    pub life_reservations: Vec<f64>,
    pub base_es: f64,
    pub base_armour: f64,
    pub base_evasion: f64,
    pub base_block_chance: f64,
    pub item_armour_overrides: Vec<ArmourOverride>,
    #[serde(skip)]
    pub armour_movement_bp: i32,
    #[serde(skip)]
    pub ally_armour: f64,
    #[serde(skip)]
    pub base_ward: f64,
    #[serde(skip)]
    pub resolved_slots: usize,
    pub skip_base_implicits: bool,
    pub passive_attribute_choices: Vec<(u32, String)>,
    pub socketed_jewels: Vec<(u32, Vec<SourcePacket>)>,
    pub socketed_jewel_anoints: Vec<(u32, Vec<u32>)>,
    /// Rune-only sockets on the character, retained even while the passive is refunded.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rune_slots: Vec<(String, String)>,
    pub import_unsupported: Vec<crate::rules::UnsupportedEntry>,
    pub flask_quality: BTreeMap<String, u16>,
    /// Header rarity survives removal of the last explicit modifier.
    pub flask_unique: BTreeMap<String, bool>,
    pub weapon_quality: [f64; 2],
    pub dual_wield_mode: DualWieldMode,
    pub weapons: Vec<WeaponSpec>,
    /// A shield or unarmed attack has its own base, independent of equipped weapons.
    #[serde(skip)]
    pub attack_base: Option<Vec<WeaponSpec>>,
    pub packets: Vec<SourcePacket>,
    pub supports: Vec<SupportSpec>,
    pub skill_set: Option<SkillSetInput>,
    pub triggers: Vec<TriggerSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger_group: Option<TriggerGroup>,
    pub skill_can_poison: bool,
    pub base_ignite_dps: f64,
    pub allocated_passives: Vec<u32>,
    pub equipped_bases: Vec<(SlotKind, String)>,
    pub skill_level: Option<(String, u16)>,
    /// Equipped active gems in this weapon set, excluding skills granted by items and passives.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub socketed_skills: Vec<String>,
    /// All socketed supports in the active set, with one entry per physical gem.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub socketed_supports: Vec<String>,
    /// Tree-owned effects retain their source across refunds and variant changes.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub skill_nodes: BTreeMap<String, u32>,
    /// Socketed gem whose level a support-granted skill copies.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skill_parent: Option<String>,
    pub skill_quality: u16,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub skill_corrupted: bool,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub corrupted_buffs: BTreeSet<String>,
    pub skill_set_index: u8,
    pub linked_supports: Vec<String>,
    pub linked_support_levels: Vec<(String, u16)>,
    /// Socketed child effect -> owning meta gem and its level.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub meta_links: BTreeMap<String, (String, u16)>,
    pub active_buffs: Vec<(String, u16)>,
    pub active_buff_qualities: Vec<(String, u16)>,
    /// Secondary supports linked to active persistent buffs / auras / curses `(buff_effect_id, support_effect_id)`.
    pub active_buff_supports: Vec<(String, String)>,
    /// Equipped Squire weapons (`Squire Weapon 1` / `Squire Weapon 2`) fed into the Squire minion actor.
    pub squire_weapons: Vec<WeaponSpec>,
    /// True when `SquireCompanionPlayer` or Squire equipment is present on the build.
    pub has_squire: bool,
    pub skill_base_multiplier: Option<f64>,
    pub skill_attack_speed_multiplier: Option<f64>,
    pub skill_added_attack_time_ms: Option<f64>,
    #[serde(skip)]
    pub skill_cooldown_ms: Option<f64>,
    #[serde(skip)]
    pub skill_stored_uses: u16,
    #[serde(skip)]
    pub skill_costs: Option<skill::SkillCosts>,
    #[serde(skip)]
    pub skill_debuff: Option<buffs::debuff::Debuff>,
    #[serde(skip)]
    pub skill_cost_multiplier: f64,
    #[serde(skip)]
    pub skill_reload_time_ms: Option<f64>,
    #[serde(skip)]
    pub skill_base_cast_rate: Option<f64>,
    pub spell_base: Option<SpellSpec>,
    pub minion: Option<MinionSpec>,
    pub active_minion: Option<(String, u16, u8)>,
    pub passive_variant_overrides: Vec<(u32, u32)>,
    #[serde(skip)]
    pub active_skill_types: Vec<String>,
    #[serde(skip)]
    pub skill_tags: TagMask,
    #[serde(skip)]
    pub skill_hit_tags: Option<TagMask>,
    #[serde(skip)]
    pub active_minion_skill_types: Vec<String>,
    #[serde(skip)]
    pub deals_no_damage: bool,
    #[serde(skip)]
    pub deals_no_hit_damage: bool,
    #[serde(skip)]
    pub chill_basis: f64,
    #[serde(skip)]
    pub fixed_trigger_rate: Option<f64>,
    #[serde(skip)]
    pub trigger_energy: Option<(f64, f64)>,
    #[serde(skip)]
    pub hit_rate_override: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub life_reserved_groups: Vec<(String, u16, Vec<String>)>,
    /// Radius jewel grants `(socket_graph_id, radius, notable_only, stat_id, value)`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub radius_jewel_grants: Vec<(u32, u16, bool, String, f64)>,
    /// Tree jewel sockets whose radius grants come from a Unique Time-Lost jewel.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub unique_radius_jewel_sockets: BTreeSet<u32>,
    #[serde(skip)]
    pub is_sand_disk: bool,
    #[serde(skip)]
    pub is_parry_skill: bool,
    #[serde(default)]
    pub use_max_charges: [bool; 3],
    #[serde(skip)]
    pub boots_gloves_helmet_req_str: f64,
    #[serde(skip)]
    pub base_chaos_dot_dps: f64,
    #[serde(skip)]
    pub skill_dot_tags: TagMask,
    #[doc(hidden)]
    #[serde(skip)]
    pub packet_targets: BTreeMap<String, u8>,
    pub scenario: ScenarioInput,
}

impl BuildSpec {
    pub(crate) fn grow_pools(life: f64, mana: f64, levels: f64) -> (f64, f64) {
        (life + 12. * levels, mana + 4. * levels)
    }

    pub(crate) fn attack_with(&mut self, weapon: Option<WeaponSpec>) {
        self.attack_base = Some(weapon.into_iter().collect());
        self.skill_reload_time_ms = None;
    }

    pub(crate) fn has_shield(&self) -> bool {
        self.equipped_bases.iter().any(|(slot, id)| {
            matches!(slot, SlotKind::Shield | SlotKind::WeaponOff) && id.contains("/Shields/")
        })
    }

    pub(crate) fn can_hit(&self) -> bool {
        !self.deals_no_hit_damage && !self.deals_no_damage
    }

    fn hit_context(&self, skill: TagMask) -> TagMask {
        use TagMask as T;
        let Some(mut hit) = self.skill_hit_tags else {
            return skill;
        };
        // A default attack advertises both delivery modes. The striking hand selects one.
        if hit.matches(T::MELEE | T::PROJECTILE, T::AREA) {
            hit = if skill & (T::BOW | T::CROSSBOW) != T::NONE {
                T::PROJECTILE
            } else {
                T::MELEE
            };
        }
        let delivery = T::MELEE | T::PROJECTILE | T::AREA;
        skill.without(delivery) | (hit & delivery)
    }
}

impl Default for BuildSpec {
    fn default() -> Self {
        Self {
            level: 90,
            class_name: String::new(),
            base_life: 1000.0,
            base_mana: 300.0,
            base_pool_level: None,
            life_reservations: Vec::new(),
            base_es: 0.0,
            base_armour: 0.0,
            base_evasion: 0.0,
            base_block_chance: 0.0,
            item_armour_overrides: Vec::new(),
            armour_movement_bp: 0,
            ally_armour: 0.,
            base_ward: 0.,
            resolved_slots: 0,
            skip_base_implicits: false,
            passive_attribute_choices: Vec::new(),
            socketed_jewels: Vec::new(),
            socketed_jewel_anoints: Vec::new(),
            rune_slots: Vec::new(),
            import_unsupported: Vec::new(),
            flask_quality: BTreeMap::new(),
            flask_unique: BTreeMap::new(),
            weapon_quality: [0.0, 0.0],
            dual_wield_mode: DualWieldMode::Alternating,
            attack_base: None,
            weapons: vec![WeaponSpec {
                slot: SlotKind::WeaponMain,
                base_phys_min: 100.0,
                base_phys_max: 200.0,
                base_aps: 1.5,
                base_crit_pct: 5.0,
                ..Default::default()
            }],
            packets: Vec::new(),
            supports: Vec::new(),
            skill_set: None,
            triggers: Vec::new(),
            trigger_group: None,
            skill_can_poison: false,
            base_ignite_dps: 0.0,
            allocated_passives: Vec::new(),
            equipped_bases: Vec::new(),
            skill_level: None,
            socketed_skills: Vec::new(),
            socketed_supports: Vec::new(),
            skill_nodes: BTreeMap::new(),
            skill_parent: None,
            skill_quality: 0,
            skill_corrupted: false,
            corrupted_buffs: BTreeSet::new(),
            skill_set_index: 0,
            linked_supports: Vec::new(),
            linked_support_levels: Vec::new(),
            meta_links: BTreeMap::new(),
            active_buffs: Vec::new(),
            active_buff_qualities: Vec::new(),
            active_buff_supports: Vec::new(),
            squire_weapons: Vec::new(),
            has_squire: false,
            skill_base_multiplier: None,
            skill_attack_speed_multiplier: None,
            skill_added_attack_time_ms: None,
            skill_cooldown_ms: None,
            skill_stored_uses: 0,
            skill_costs: None,
            skill_debuff: None,
            skill_cost_multiplier: 1.,
            skill_reload_time_ms: None,
            skill_base_cast_rate: None,
            spell_base: None,
            minion: None,
            active_minion: None,
            passive_variant_overrides: Vec::new(),
            active_skill_types: Vec::new(),
            skill_tags: TagMask::NONE,
            skill_hit_tags: None,
            active_minion_skill_types: Vec::new(),
            deals_no_damage: false,
            deals_no_hit_damage: false,
            chill_basis: 0.,
            fixed_trigger_rate: None,
            trigger_energy: None,
            hit_rate_override: None,
            life_reserved_groups: Vec::new(),
            radius_jewel_grants: Vec::new(),
            unique_radius_jewel_sockets: BTreeSet::new(),
            is_sand_disk: false,
            is_parry_skill: false,
            use_max_charges: [false; 3],
            boots_gloves_helmet_req_str: 0.0,
            base_chaos_dot_dps: 0.0,
            skill_dot_tags: TagMask::NONE,
            packet_targets: BTreeMap::new(),
            scenario: ScenarioInput::default(),
        }
    }
}

pub(crate) const PKT_PLAYER: u8 = 1;
pub(crate) const PKT_MINION: u8 = 2;
pub(crate) const PKT_SKILL_SRC: u8 = 4;
pub(crate) const PKT_ACTIVE: u8 = 8;
const PKT_REJECTED: u8 = 16;

#[derive(Debug, Clone)]
pub(crate) struct ResolvedBuild {
    pub(super) effects: Vec<(SlotKind, u8, usize, BoundEffect)>,
    pub post_hit: Vec<PluginId>,
    pub action: Option<Action>,
    pub ambrosia: Option<(f64, f64)>,
    pub limit: Option<f64>,
    pub pack_order: Option<PackOrder>,
    pub shade: Option<Shade>,
    revival: Option<RevivalSource>,
    minion_death_delay: Option<f64>,
    charge_types: TagMask,
    regulation: bool,
    required_vars: BTreeSet<ScenarioVar>,
    buff_conds: BTreeSet<ConditionKey>,
    buff_vars: BTreeSet<ScenarioVar>,
    pub active_skill_stats: BTreeMap<String, (f64, StatOrigin)>,
    pub coverage_gate: CoverageGate,
}

impl ResolvedBuild {
    pub(super) fn has_main_frenzy_var_effect(&self) -> bool {
        self.effects.iter().any(|(_, flags, _, bound)| {
            flags & PKT_SKILL_SRC != 0
                && matches!(&bound.op, EffectOp::Mod { tags, .. } if tags.iter().any(|t| matches!(
                    t,
                    ModTag::PerVar {
                        var: ScenarioVar::FrenzyChargesOnUse,
                        ..
                    } | ModTag::VarThresh {
                        var: ScenarioVar::FrenzyChargesOnUse,
                        ..
                    }
                )))
        })
    }
}

#[derive(Debug, Clone)]
pub(crate) struct AddedRangeEntry {
    pub skill_only: bool,
    pub req: TagMask,
    pub exc: TagMask,
    pub element: DamageType,
    pub min: f64,
    pub max: f64,
    pub tags: Vec<ModTag>,
}

#[derive(Debug, Clone)]
pub(crate) struct ActorInputs {
    pub settled_weapons: Vec<SettledWeapon>,
    pub attack_base: Option<Vec<SettledWeapon>>,
    pub settled_squire_weapons: Vec<SettledWeapon>,
    pub mods: ModStore,
}

impl ActorInputs {
    fn attack_hands(&self) -> &[SettledWeapon] {
        self.attack_base.as_deref().unwrap_or(&self.settled_weapons)
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct SettledWeapon {
    pub slot: SlotKind,
    pub unscalable_phys: f64,
    pub base_min: [f64; 5],
    pub base_max: [f64; 5],
    pub local_aps: f64,
    pub strike_range: f64,
    pub base_crit_pct: f64,
    pub lw: LocalWeaponMods,
    pub ignore_poison_cap: bool,
    pub base_poison_dps: f64,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct HandHits {
    pub skill_ctx: TagMask,
    pub hands: Vec<HandHit>,
    pub projectile_count: f64,
    // Full-strength hits per use. Repeats can have a different damage multiplier.
    pub primary_hits: f64,
    pub repeat_count: f64,
    pub repeat_damage: f64,
}

impl HandHits {
    // Alternating and simultaneous attacks both use each hand once per cycle.
    pub(crate) fn mean(&self, value: impl Fn(&hit::ResolvedHit) -> f64, fallback: f64) -> f64 {
        match self.hands.as_slice() {
            [] => fallback,
            hands => hands.iter().map(|h| value(&h.hit)).sum::<f64>() / hands.len() as f64,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct HandHit {
    pub slot: SlotKind,
    pub hit: hit::ResolvedHit,
    pub sequence_damage: f64,
    pub ctx: TagMask,
    pub local_aps: f64,
    pub local_bleed_chance: f64,
    pub always_ignite: bool,
    pub ignore_poison_cap: bool,
    pub base_poison_dps: f64,
}

#[derive(Debug, Clone)]
pub(crate) struct Rates {
    empowered_attack_ms: Option<f64>,
    pub combined_aps: f64,
    pub hand_aps: f64,
    hand_hit_rate: f64,
    pub cooldown: skill::Cooldown,
    pub trigger_rates: BTreeMap<String, f64>,
    pub total_trigger_rate: f64,
}

#[derive(Debug, Clone)]
pub(crate) struct AilmentsDot {
    pub self_immunities: TagMask,
    pub ignite_dps: f64,
    pub ignite_mult: f64,
    pub ignite_chance: f64,
    pub bleed_dps: f64,
    pub bleed_chance: f64,
    pub poison_dps: f64,
    pub poison_chance: f64,
    pub poison_per_application: f64,
    pub poison_duration: f64,
    pub shock_effect: f64,
    pub shock_chance: f64,
    pub skill_dot_dps: f64,
    pub bleed_duration: f64,
    pub shock_duration: f64,
    pub freeze_duration: f64,
    pub charm_ignite_dps: f64,
}

pub(crate) use minions::MinionSummary;
pub(crate) use survival::Survival;

#[derive(Debug, Clone)]
pub(crate) struct StageOutputs {
    pub skill_use: BTreeMap<String, f64>,
    pub resolved: ResolvedBuild,
    pub flasks: Vec<FlaskReport>,
    pub buff_stats: BTreeMap<String, BTreeMap<String, f64>>,
    pub actors: ActorInputs,
    pub snapshot: StatSnapshot,
    pub hits: HandHits,
    pub can_hit: bool,
    pub freeze_buildup: f64,
    pub rates: Rates,
    pub ailments: AilmentsDot,
    pub survival: Survival,
    pub minion: MinionSummary,
    pub hit_dps: f64,
    pub thorns_damage: f64,
    pub melee_range: f64,
    pub combined_dps: f64,
}

impl StageOutputs {
    /// Collects user-toggleable scenario conditions and numeric variables referenced by the
    /// build's resolved effects, active banners, and missing-input diagnostics.
    pub(crate) fn relevant_inputs(
        &self,
        build: &BuildSpec,
        pack: Option<&crate::GamePack>,
    ) -> (Vec<ConditionKey>, Vec<ScenarioVar>) {
        use {ConditionKey as C, ScenarioVar as V};
        let (mut conds, mut vars) = (BTreeSet::new(), BTreeSet::new());

        const ELEM_AILMENTS: [C; 5] = [
            C::EnemyIgnited,
            C::EnemyShocked,
            C::EnemyFrozen,
            C::EnemyElectrocuted,
            C::EnemyElectrocutedByYou,
        ];

        fn record_var(var: V, conds: &mut BTreeSet<C>, vars: &mut BTreeSet<V>) {
            const DERIVED: &[V] = &[
                V::ConfluxElement,
                V::FreezeConsumed,
                V::PlayerLevel,
                V::PlayerInt,
                V::PlayerMaxLife,
                V::PlayerMaxMana,
                V::CommandSkillsUsedRecently,
                V::BannerValour,
                V::CorruptedItems,
                V::GrandSpectrumCount,
                V::RedSupportsSocketed,
                V::GreenSupportsSocketed,
                V::BlueSupportsSocketed,
                V::TailwindStacks,
                V::JaggedEdges,
                V::SelfCurses,
            ];
            match var {
                V::FrenzyChargesOnUse => {
                    vars.insert(V::FrenzyCharges);
                }
                V::EnemyElementalAilments => conds.extend(ELEM_AILMENTS),
                v if DERIVED.contains(&v) => {}
                other => {
                    vars.insert(other);
                }
            }
        }

        fn record_cond(c: C, conds: &mut BTreeSet<C>, vars: &mut BTreeSet<V>) {
            const DERIVED: &[C] = &[
                C::EnemyCursedByYou,
                C::UsedMarkRecently,
                C::WeaponSetOne,
                C::WeaponSetTwo,
                C::DualWielding,
                C::AffectedByHerald,
                C::AffectedByHeraldAsh,
                C::AffectedByHeraldIce,
                C::AffectedByHeraldThunder,
                C::EnemyInPresence,
                C::EnemyCloseRange,
                C::RaisingShield,
                C::InStealth,
                C::HelmetArmourGtEvasion,
                C::HelmetEvasionGtArmour,
                C::HasRubyEmerald,
                C::HasEmeraldSapphire,
                C::HasRubySapphire,
                C::AffectedByDamagingAilment,
                C::EnemyChilled,
                C::EnemyHighAlert,
                C::TotemActive,
                C::ConsumedEnduranceChargeRecently,
                C::DetonationHit,
            ];
            let mapped: &[V] = match c {
                C::SprintedRecently => {
                    conds.extend([C::SprintedRecently, C::Sprinting]);
                    &[V::SecondsSinceLongSprint]
                }
                C::EnemyOnIgnitedGround => {
                    conds.insert(C::EnemyOnIgnitedGround);
                    &[V::SecondsSinceIgnitedGroundDropped]
                }
                C::EnemyBurning => {
                    conds.extend([C::EnemyIgnited, C::EnemyOnIgnitedGround]);
                    &[V::SecondsSinceIgnitedGroundDropped]
                }
                C::EnemyUndeadOrDemon => {
                    conds.extend([C::EnemyUndead, C::EnemyDemon]);
                    &[]
                }
                C::MeleeHitEnemyRecently => &[V::SecondsSinceMeleeHit],
                C::NoNearbyEnemies => &[V::NearbyEnemies],
                C::PaidLifeCost => &[V::SkillLifeCost, V::MissingLifePct],
                C::EnemyPoisoned => &[V::PoisonStacksOnEnemy],
                C::EnemyWasting => &[V::SecondsSinceHitOnTarget],
                C::HasCharge => &[V::PowerCharges, V::FrenzyCharges, V::EnduranceCharges],
                C::HighMana | C::Above90PctMana => &[V::MissingManaPct],
                C::OnLowEs => {
                    conds.insert(C::OnLowEs);
                    &[V::MissingEnergyShieldPct]
                }
                C::WhileMissingWard => &[V::MissingWardPct],
                C::AtMaxRage | C::EnragedSkill => &[V::Rage],
                C::UsedLifeFlaskRecently => &[V::SecondsSinceLifeFlaskUse],
                C::UsedManaFlaskRecently => &[V::SecondsSinceManaFlaskUse],
                C::ConsumedPowerChargeRecently => &[V::SecondsSincePowerChargeConsumed],
                C::ConsumedFrenzyChargeRecently => &[V::SecondsSinceFrenzyChargeConsumed],
                C::AncestrallyBoosted => &[V::SecondsSinceAncestralBoost],
                C::UsedFlaskWithin(_) => {
                    &[V::SecondsSinceLifeFlaskUse, V::SecondsSinceManaFlaskUse]
                }
                C::HasStoneSkin => &[V::MountainTeachings, V::SecondsSinceMountainTeaching],
                C::ArchonActive => &[
                    V::SecondsSinceSpendingMaxMana,
                    V::SecondsSinceEsRechargeStart,
                    V::SecondsSinceArchonLost,
                ],
                C::InfusionCollected(DamageType::Fire) => &[V::SecondsSinceFireInfusion],
                C::InfusionCollected(DamageType::Cold) => &[V::SecondsSinceColdInfusion],
                C::InfusionCollected(DamageType::Lightning) => &[V::SecondsSinceLightningInfusion],
                C::InfusionCollected(_) => &[],
                C::EnemyAffectedByAilment => {
                    conds.extend(ELEM_AILMENTS);
                    conds.extend([C::EnemyBleeding, C::BleedAggravated]);
                    &[V::PoisonStacksOnEnemy, V::EnemyBleedAge]
                }
                C::Within(var, seconds) => {
                    record_var(var, conds, vars);
                    if seconds >= 4 {
                        for &(event, recent) in mod_store::RECENT {
                            if event == var {
                                record_cond(recent, conds, vars);
                            }
                        }
                    }
                    &[]
                }
                C::MostSupports(V::RedSupportsSocketed) => {
                    conds.insert(C::MajorityRedSupports);
                    &[]
                }
                C::MostSupports(V::GreenSupportsSocketed) => {
                    conds.insert(C::MajorityGreenSupports);
                    &[]
                }
                C::MostSupports(V::BlueSupportsSocketed) => {
                    conds.insert(C::MajorityBlueSupports);
                    &[]
                }
                C::MostSupports(_) => &[],
                other if DERIVED.contains(&other) => &[],
                other => {
                    conds.insert(other);
                    &[]
                }
            };
            vars.extend(mapped);
        }

        let record_tags = |tags: &[ModTag], conds: &mut BTreeSet<C>, vars: &mut BTreeSet<V>| {
            use crate::rules::StatRef;
            for tag in tags {
                match *tag {
                    ModTag::Cond(c, _) | ModTag::ScaleWhen(c, _) => record_cond(c, conds, vars),
                    ModTag::VarThresh { var, .. }
                    | ModTag::PerVar { var, .. }
                    | ModTag::During(var) => record_var(var, conds, vars),
                    ModTag::StatThresh { stat, .. }
                    | ModTag::PerStat { stat, .. }
                    | ModTag::InvPerStat { stat }
                    | ModTag::PercentStat { stat, .. }
                    | ModTag::BuffGrant(stat) => match stat {
                        StatRef::CurrentMana => {
                            vars.insert(V::MissingManaPct);
                        }
                        StatRef::CurrentEs | StatRef::CurrentEsPct => {
                            vars.insert(V::MissingEnergyShieldPct);
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
        };
        let record_expr =
            |expr: &crate::rules::ValueExpr, conds: &mut BTreeSet<C>, vars: &mut BTreeSet<V>| {
                use crate::rules::ValueExpr as E;
                if let E::Periodic { var, .. }
                | E::CappedPerVar { var, .. }
                | E::PerVarCappedStacks { var, .. }
                | E::BasePlusPerVar { var, .. } = *expr
                {
                    record_var(var, conds, vars);
                }
            };
        let record_window = |win: Option<&crate::rules::BuffWindow>,
                             conds: &mut BTreeSet<C>,
                             vars: &mut BTreeSet<V>| {
            if let Some(w) = win {
                for &v in &w.events {
                    record_var(v, conds, vars);
                }
                for c in w.more.map(|(c, _)| c).into_iter().chain(w.fallback) {
                    record_cond(c, conds, vars);
                }
            }
        };

        for (_, _, _, bound) in &self.resolved.effects {
            match &bound.op {
                EffectOp::Mod {
                    key,
                    req,
                    expr,
                    tags,
                    ..
                } => {
                    match *key {
                        ModKey::BannerExposure => {
                            conds.extend([C::BannerPlanted, C::EnemyInBanner]);
                        }
                        ModKey::GuardPool => {
                            conds.insert(C::GuardActive);
                        }
                        ModKey::StackLimit(V::MountainTeachings) => {
                            vars.extend([V::MountainTeachings, V::SecondsSinceMountainTeaching]);
                        }
                        ModKey::StackLimit(V::JadeStacks) => {
                            vars.insert(V::JadeStacks);
                        }
                        ModKey::StackGain(V::PuppetMasterStacks)
                            if self.skill_use.contains_key("puppet_master_stacks") =>
                        {
                            vars.insert(V::PuppetMasterStacks);
                        }
                        ModKey::StackGain(var)
                            if var != V::PuppetMasterStacks
                                && self.actors.mods.contains(ModKey::StackGain(var)) =>
                        {
                            vars.insert(var);
                        }
                        ModKey::GloryConsumedAttackPct => {
                            vars.insert(V::GloryConsumedRecently);
                        }
                        ModKey::NamedBuffDuration(
                            crate::rules::NamedBuff::BloodthirstyGladiator,
                        ) => {
                            conds.insert(C::BloodthirstyGladiator);
                        }
                        ModKey::NamedBuffDuration(crate::rules::NamedBuff::SkilledGladiator) => {
                            conds.insert(C::SkilledGladiator);
                        }
                        ModKey::NamedBuffDuration(crate::rules::NamedBuff::GladiatorsProwess) => {
                            conds.insert(C::GladiatorsProwess);
                        }
                        ModKey::NamedBuffDuration(crate::rules::NamedBuff::RedbladeFerocity)
                        | ModKey::RedbladePowerThreshold => {
                            conds.insert(C::RedbladeFerocity);
                            vars.insert(V::WarcryPower);
                        }
                        ModKey::Flag(FlagId::GrantExecutioner) => {
                            conds.insert(C::EnemyLowLife);
                        }
                        ModKey::MaimAfterUnpinSeconds => {
                            conds.extend([C::EnemyMaimed, C::EnemyPinned]);
                            vars.insert(V::SecondsSinceEnemyUnpinned);
                        }
                        ModKey::LocalWeaponPurifyPct => {
                            conds.extend([C::EnemyUndead, C::EnemyDemon]);
                        }
                        ModKey::Flag(FlagId::GrantElementalArchon) => {
                            vars.insert(V::SecondsSinceArchonLost);
                            if *req == TagMask::MANA || *req == TagMask::NONE {
                                vars.insert(V::SecondsSinceSpendingMaxMana);
                            }
                            if *req == TagMask::ES || *req == TagMask::NONE {
                                vars.insert(V::SecondsSinceEsRechargeStart);
                            }
                        }
                        ModKey::Flag(FlagId::RunicInflux) => {
                            vars.insert(V::SecondsSinceRunicInflux);
                        }
                        ModKey::Flag(FlagId::Nightguard) => {
                            vars.insert(V::ReservedNightguard);
                        }
                        ModKey::HitDamageRedirect if *req == TagMask::COMPANION => {
                            vars.insert(V::MissingCompanionLifePct);
                        }
                        ModKey::CoverInAshDuration => {
                            conds.insert(C::EnemyCoveredInAsh);
                            vars.insert(V::SecondsSinceHitOnTarget);
                        }
                        ModKey::ElementalGroundGainPct => {
                            conds.extend([
                                C::EnemyOnIgnitedGround,
                                C::EnemyOnChilledGround,
                                C::EnemyOnShockedGround,
                            ]);
                        }
                        ModKey::VampiricBoostInterval => {
                            vars.insert(V::SecondsSinceVampiricBoost);
                        }
                        ModKey::DefaultStanceAttackTime => {
                            conds.insert(C::Shapeshifted);
                        }
                        ModKey::ExtraChargesConsumed => {
                            vars.insert(V::PowerCharges);
                        }
                        _ => {}
                    }
                    if *key != ModKey::SandDiskDamage
                        || build.is_sand_disk
                        || crate::resolve::has_ci(&build.active_skill_types, "CreatesSandDisk")
                    {
                        record_tags(tags, &mut conds, &mut vars);
                    }
                    record_expr(expr, &mut conds, &mut vars);
                }
                EffectOp::AddDamageRange {
                    window_ms, tags, ..
                } => {
                    record_tags(tags, &mut conds, &mut vars);
                    record_window(window_ms.as_ref(), &mut conds, &mut vars);
                }
                EffectOp::ConvertOrGain {
                    expr,
                    window_ms,
                    tags,
                    ..
                } => {
                    record_tags(tags, &mut conds, &mut vars);
                    record_expr(expr, &mut conds, &mut vars);
                    record_window(window_ms.as_ref(), &mut conds, &mut vars);
                }
                EffectOp::Plugin { .. } | EffectOp::GemBonus(_) | EffectOp::NoCombatEffect => {}
            }
        }

        if let Some(action) = self.resolved.action {
            action.relevant_inputs(&mut conds, &mut vars);
        }

        for &var in &self.resolved.required_vars {
            record_var(var, &mut conds, &mut vars);
        }

        for entry in &self.resolved.coverage_gate.unsupported {
            if let Some(field) = entry.reason.strip_prefix("missing_scenario_input:")
                && let Ok(var) = serde_json::from_str::<V>(&format!("\"{field}\""))
            {
                record_var(var, &mut conds, &mut vars);
            }
        }

        if self.resolved.pack_order.is_some() {
            conds.insert(C::PackCommanded);
            vars.extend([V::MeleeAttacksUsedRecently, V::PriorMeleeAttacks]);
        }

        for &cond in &self.resolved.buff_conds {
            record_cond(cond, &mut conds, &mut vars);
        }
        for &var in &self.resolved.buff_vars {
            record_var(var, &mut conds, &mut vars);
        }

        if let Some(pack) = pack
            && build.active_buffs.iter().any(|(eff, _)| {
                pack.buff_set(eff)
                    .is_some_and(|(_, ss)| crate::resolve::has_ci(&ss.skill_types, "Banner"))
            })
        {
            conds.insert(C::BannerPlanted);
        }

        if self.snapshot.has_cond(C::EnemyShocked) {
            vars.insert(V::EnemyShockEffect);
        }
        for flask in &self.flasks {
            if !flask.on_use.contains_key("guard_4s") {
                continue;
            }
            conds.insert(C::GuardActive);
            let is_mana = pack
                .and_then(|p| p.base_item(&flask.base_id))
                .and_then(|b| b.flask)
                .is_some_and(|p| p.mana > 0);
            vars.insert(if is_mana {
                V::SecondsSinceManaFlaskUse
            } else {
                V::SecondsSinceLifeFlaskUse
            });
        }

        (conds.into_iter().collect(), vars.into_iter().collect())
    }
}

impl Rates {
    fn damage_per_second(&self, hits: impl Iterator<Item = f64>) -> f64 {
        hits.sum::<f64>() * self.hand_hit_rate
    }
}

pub(crate) fn area_radius(base_dm: f64, area: f64) -> f64 {
    (base_dm * (area.sqrt() * 100.).floor() / 100.).floor() / 10.
}

pub(crate) fn evaluate_pipeline(
    build: &BuildSpec,
    registry: &BindingRegistry,
    pack: Option<&crate::GamePack>,
    mut skills: crate::resolve::SkillInputs,
) -> StageOutputs {
    let (mut flasks, conflicts) = flasks::equipped(build, pack);
    let mut resolved = stage1_resolve(build, registry, pack, &mut flasks, &mut skills.buffs);
    resolved.coverage_gate.unsupported.extend(conflicts);
    let ctx = build_skill_ctx(build, None);
    let mut initial = StatSnapshot::from_build(build, pack);
    if skills.is_detonation_hit
        || (pack.is_none()
            && crate::resolve::has_ci(&build.active_skill_types, "DetonatesAfterTime")
            && build.hit_context(ctx).matches(TagMask::AREA, TagMask::SLAM))
    {
        initial.conditions.insert(ConditionKey::DetonationHit);
    }
    if ctx.matches(TagMask::CHANNEL, TagMask::NONE)
        || initial.var(ScenarioVar::ChannellingSeconds) > 0.
    {
        initial.conditions.insert(ConditionKey::Channelling);
    }
    buffs::marks::validate(
        &skills.buffs,
        &build.scenario,
        &mut initial,
        &mut resolved.coverage_gate.unsupported,
    );
    let actors = stage2_actor_inputs(build, &mut resolved, pack, ctx, &initial, &skills.buffs);
    if let Some(hand) = actors
        .settled_weapons
        .iter()
        .find(|w| w.slot == SlotKind::WeaponMain)
    {
        initial.main_hand_damage =
            std::array::from_fn(|i| (hand.base_min[i] + hand.base_max[i]) * 0.5);
    }
    let (mut survival, mut snap, mut flasks) = survival::evaluate_survival(
        build,
        &actors,
        initial,
        flasks,
        &skills,
        resolved.shade,
        &mut resolved.coverage_gate,
    );
    snap.max_ward = survival.max_ward;
    let buffs = skills.buffs;
    let mut buff_stats = BTreeMap::new();
    for buff in &buffs {
        let row = buff.settle(
            &actors,
            &mut snap,
            &mut survival,
            &mut resolved.coverage_gate,
            resolved.pack_order,
            build,
        );
        buff_stats.insert(buff.id.clone(), row);
    }
    buffs::debuff::apply(
        build,
        &buffs,
        &actors.mods,
        &mut snap,
        ctx,
        &mut resolved.coverage_gate,
    );
    buffs::spell::apply(
        &buffs,
        &mut buff_stats,
        &actors.mods,
        &mut snap,
        ctx,
        &mut resolved.coverage_gate,
    );
    let mut skill_use = std::mem::take(&mut snap.skill_use);
    {
        let p = actors.mods.view(TargetSel::Player, &snap);
        if !p.flag(FlagId::CannotUseCharms, TagMask::NONE) {
            let mana = p.base(ModKey::CharmRecovery, TagMask::MANA);
            if mana > 0. {
                skill_use.insert("mana_on_charm_use".into(), mana);
            }
        }
        let revive_life = p.base(ModKey::MinionReviveRecovery, TagMask::LIFE);
        if revive_life > 0. {
            skill_use.insert("life_on_minion_revive".into(), revive_life);
        }
    }
    if !snap.inhibited {
        flasks::apply_ambrosia(
            resolved.ambrosia,
            &flasks,
            pack,
            &mut snap,
            &mut skill_use,
            &mut resolved.coverage_gate,
        );
    }
    if let Some(delay) = resolved.minion_death_delay {
        skill_use.insert("minion_death_delay_seconds".into(), delay);
    }
    if matches!(resolved.revival, Some(RevivalSource::Active))
        && let Some(seconds) = actors.mods.view(TargetSel::Minion, &snap).first_revive()
    {
        skill_use.insert(
            "minion_first_revive".into(),
            seconds + resolved.minion_death_delay.unwrap_or_default(),
        );
    }
    actors
        .mods
        .view(TargetSel::AlliesInPresence, &snap)
        .presence_grants(build.ally_armour, &mut skill_use);
    snap.exposures = actors.mods.view(TargetSel::Player, &snap).exposures(
        ctx,
        build.scenario.enemy_exposures,
        None,
        |name, v| {
            skill_use.insert(name.into(), v);
        },
    );
    let mut controls = TagMask::NONE;
    // All debuffs are settled. Evaluate secondary hits before the main projectile path.
    for buff in &buffs {
        if let Some(row) = buff_stats.get_mut(&buff.id) {
            controls |= buff.settle_hits(
                build,
                &actors,
                &snap,
                &mut flasks,
                row,
                &mut resolved.coverage_gate,
            );
        }
    }
    buffs::warcry::empower(
        &buffs,
        &mut buff_stats,
        &actors.mods,
        &mut snap,
        ctx,
        &mut resolved.coverage_gate,
    );
    if let Some(Action::Flame(_)) = resolved.action {
        let n = snap.var(ScenarioVar::SacrificialFlames);
        snap.vars.insert(ScenarioVar::SacrificialFlames, n + 1.);
    }
    if ctx.matches(TagMask::COMBO, TagMask::NONE) {
        let p = actors.mods.view(TargetSel::Player, &snap);
        let cost = p.base(ModKey::UseThreshold, TagMask::COMBO);
        let cap = p.base(ModKey::ComboLimit, TagMask::COMBO);
        // A successful finisher always pays its requirement. Variable spenders
        // reset only the Combo actually available, up to their own maximum.
        let spent = if cost > 0. {
            cost
        } else {
            snap.var(ScenarioVar::Combo).floor().clamp(0., cap)
        };
        snap.vars.insert(ScenarioVar::Combo, spent);
        if cost > 0. || cap > 0. {
            skill_use.insert("combo_consumed".into(), spent);
        }
    }
    snap.consume_charges(
        &actors.mods,
        ctx,
        &build.active_skill_types,
        &resolved,
        &mut skill_use,
    );
    snap.ancestral_boost(&actors.mods, ctx, &build.active_skill_types, &mut skill_use);
    snap.vampiric_boost(&actors.mods, ctx, &build.active_skill_types, &mut skill_use);
    let has = |name| crate::resolve::has_ci(&build.active_skill_types, name);
    snap.barrage_repeats = if has("Barrageable")
        && ctx.matches(TagMask::ATTACK, TagMask::INDIRECT)
        && (ctx.matches(TagMask::BOW, TagMask::NONE) || has("Spear") && has("Projectile"))
    {
        let p = actors.mods.view(TargetSel::Player, &snap);
        (p.base(ModKey::BarrageRepeats, ctx) + snap.barrage_repeats).max(0.)
    } else {
        0.
    };
    if snap.barrage_repeats > 0.
        || (ctx.matches(TagMask::ATTACK, TagMask::NONE)
            && actors
                .mods
                .view(TargetSel::Player, &snap)
                .flag(FlagId::AllAttacksExerted, TagMask::NONE))
    {
        snap.conditions.insert(ConditionKey::EmpoweredAttack);
    }
    if build.can_hit() && !snap.inhibited {
        let ash = actors
            .mods
            .view(TargetSel::Player, &snap)
            .base(ModKey::CoverInAshDuration, ctx);
        if ash > 0. && snap.after_hit(ash * snap.debuff_duration) {
            snap.conditions.insert(ConditionKey::EnemyCoveredInAsh);
        }
    }
    let player = actors.mods.view(TargetSel::Player, &snap);
    player.event_rewards(ctx, build, &mut skill_use);
    if let Some((id, _)) = &build.skill_level {
        player.kill_charges(id, &mut flasks, &mut skill_use);
    }
    snap.impact = player.impact(
        ctx,
        &build.scenario,
        &mut skill_use,
        &mut resolved.coverage_gate,
    );
    let rage_left = snap.check_requirements(&actors.mods);
    let player = actors.mods.view(TargetSel::Player, &snap);
    let det_base = player.base(ModKey::DetonationTime, ctx);
    if det_base > 0. {
        snap.detonation_time = det_base * player.mult(ModKey::DetonationTime, ctx);
        if snap.detonation_time > 0. {
            skill_use.insert("detonation_time_seconds".into(), snap.detonation_time);
        }
    }
    let skill_tags = ctx | skill_elem_mask(&build.active_skill_types);
    let usage = SkillUse::new(
        build,
        &resolved,
        actors.mods.view(TargetSel::Player, &snap),
        &snap,
        skill_tags,
        skill_use.get("ward_cost").copied(),
        &survival,
    );
    let hits = stage3_hand_hits(
        build,
        &resolved,
        &actors,
        &snap,
        &usage,
        ctx,
        &mut skill_use,
    );
    let player = actors.mods.view(TargetSel::Player, &snap);
    let dual_wield_mode = if build.dual_wield_mode == DualWieldMode::Simultaneous
        || snap.dual_wielding
            && snap.has_cond(ConditionKey::Ambushing)
            && player.flag(FlagId::SimultaneousWhenAmbushing, hits.skill_ctx)
    {
        DualWieldMode::Simultaneous
    } else {
        DualWieldMode::Alternating
    };
    let rates = stage4_rates(
        build,
        &actors,
        &snap,
        &hits,
        dual_wield_mode,
        &mut skill_use,
        &mut resolved.coverage_gate,
    );
    // A single use has a known hit even when its trigger frequency is unknown.
    let hands_per_use = match dual_wield_mode {
        DualWieldMode::Alternating => 1.,
        DualWieldMode::Simultaneous => hits.hands.len() as f64,
    };
    let average =
        std::array::from_fn(|i| hands_per_use * hits.mean(|h| h.dealt.expected(|hit| hit[i]), 0.));
    for buff in &buffs {
        let row = buff_stats.get_mut(&buff.id).expect("settled buff");
        buff.timing(player, rates.empowered_attack_ms, row);
    }
    let thorns_damage = actors.thorns(build, &snap, ctx, &mut skill_use);
    // Chilling fields supply a magnitude without a hit or Freeze buildup.
    player.chill(ctx, build.chill_basis, "", &mut skill_use);
    let main = player.controls(
        ctx,
        average,
        build.can_hit() || build.chill_basis > 0.,
        &mut skill_use,
    );
    let mut freeze_buildup = player.buildup(ctx, TagMask::FREEZE);
    let cold = average[DamageType::Cold.idx()];
    if cold > 0. {
        freeze_buildup *= player.contribution(ctx, TagMask::FREEZE, average) / cold;
    }
    // A buildup bonus cannot enable a damage type by itself. A link needs its own hit.
    let mut rejected = None;
    for (_, flags, group, effect) in &resolved.effects {
        if let EffectOp::Mod {
            key: ModKey::Buildup | ModKey::AilmentDuration,
            target: TargetSel::Player | TargetSel::SupportedSkill,
            req: kind @ (TagMask::PIN | TagMask::ELECTROCUTE),
            ..
        } = effect.op
            && flags & (PKT_PLAYER | PKT_MINION | PKT_REJECTED) == PKT_PLAYER
        {
            let sources = if flags & PKT_SKILL_SRC != 0 {
                main
            } else {
                main | controls
            };
            if sources & kind == TagMask::NONE {
                let source = (&effect.instance_id, group);
                if rejected != Some(source) {
                    resolved
                        .coverage_gate
                        .reject(effect, "missing_control_source");
                    rejected = Some(source);
                }
            }
        }
    }
    let ailments =
        ailments::compute_ailments_dot(build, &actors, &snap, &hits, &rates, &mut skill_use);
    let minion =
        minions::evaluate_minion(build, &actors, &snap, resolved.pack_order, &mut skill_use);
    let hit_dps = rates.damage_per_second(hits.hands.iter().map(|h| h.sequence_damage));
    let scale = build.skill_base_multiplier.unwrap_or(1.).max(0.) * usage.damage;
    skill_use.extend(usage.report(rates.combined_aps, rage_left));
    let mut put = |name: &str, value| {
        skill_use.insert(name.into(), value);
    };
    rates.cooldown.report("interval_seconds", &mut put);
    player.glory(ctx, put);
    if let Some(&(base, _)) = resolved.active_skill_stats.get(ACTION_MOVEMENT) {
        skill_use.insert(
            "opening_movement_speed_pct".into(),
            player.opening_speed(skill_tags, survival.movement_speed, base),
        );
    }
    let mut melee_range = player.base(ModKey::MeleeRange, ctx).max(0.);
    for hand in actors.attack_hands().iter().filter(|w| w.strike_range > 0.) {
        let tags = build_skill_ctx(build, Some(hand.slot)) | TagMask::MELEE;
        let range = (hand.strike_range + player.base(ModKey::MeleeRange, tags)).max(0.);
        melee_range = melee_range.max(range);
        let id = if hand.slot == SlotKind::WeaponMain {
            "main_strike_range_m"
        } else {
            "off_strike_range_m"
        };
        skill_use.insert(id.into(), range / 10.);
    }
    if player.flag(FlagId::MeleeSplash, ctx)
        && build.spell_base.is_none()
        && !ctx.intersects(TagMask::BOW | TagMask::CROSSBOW)
        && build.can_hit()
    {
        let targets = snap
            .var(ScenarioVar::NearbySecondaryEnemies)
            .floor()
            .max(0.);
        let area = player.mult(ModKey::AreaOfEffect, ctx | TagMask::AREA);
        skill_use.insert("splash_radius_m".into(), area_radius(15., area));
        skill_use.insert("splash_targets".into(), targets);
        let dps = if targets == 0. || hits.hands.is_empty() {
            0.
        } else if build.hit_context(ctx).matches(TagMask::AREA, TagMask::NONE) {
            hit_dps
        } else {
            rates.damage_per_second(actors.attack_hands().iter().map(|w| {
                resolve_5elem_hit(
                    build,
                    &actors,
                    &snap,
                    w,
                    build.hit_context(build_skill_ctx(build, Some(w.slot))) | TagMask::AREA,
                    scale,
                    None,
                )
                .avg_hit
            }))
        };
        skill_use.insert("splash_secondary_dps".into(), dps * targets);
    }
    let mut raw_dps = hit_dps
        + ailments.ignite_dps
        + ailments.bleed_dps
        + ailments.poison_dps
        + ailments.skill_dot_dps;
    let skill_ctx = hits.skill_ctx;
    let cull = if player.flag(FlagId::CullingStrike, skill_ctx) {
        1.
    } else if player.flag(FlagId::CritCullingStrike, skill_ctx) {
        hits.mean(|h| h.crit_chance, 0.)
    } else {
        0.
    };
    if cull > 0. && build.can_hit() && hit_dps > 0. {
        let threshold = snap.base_cull_threshold() * player.mult(ModKey::CullThreshold, skill_ctx);
        skill_use.insert("cull_threshold_pct".into(), threshold);
        if threshold < 100. {
            raw_dps /= 1. - cull * threshold / 100.;
        } else {
            resolved.coverage_gate.unsupported.log0(
                "calc",
                "cull_threshold",
                "invalid_cull_threshold",
            );
        }
    }
    let combined_dps = if raw_dps.is_finite() {
        raw_dps
    } else {
        resolved
            .coverage_gate
            .unsupported
            .log0("calc", "combined_dps", "non_finite_metric");
        0.0
    };

    StageOutputs {
        skill_use,
        freeze_buildup,
        melee_range,
        buff_stats,
        flasks,
        resolved,
        actors,
        snapshot: snap,
        hits,
        can_hit: build.can_hit(),
        rates,
        ailments,
        survival,
        minion,
        hit_dps,
        thorns_damage,
        combined_dps,
    }
}

fn stage1_resolve(
    build: &BuildSpec,
    registry: &BindingRegistry,
    pack: Option<&crate::GamePack>,
    flasks: &mut [flasks::Equipped],
    buffs: &mut [buffs::BuffInput],
) -> ResolvedBuild {
    let mut action = None;
    let mut ambrosia = None;
    let mut limit = None;
    let targets_corpses =
        crate::resolve::has_ci(&build.active_skill_types, "TargetsDestructibleCorpses");
    let mut pack_order = None;
    let mut shade = None;
    let mut minion_death_delay = None;
    let mut revival = buffs
        .iter()
        .any(|b| b.pack.is_some())
        .then_some(RevivalSource::Pack);
    if build.minion.as_ref().is_some_and(|m| m.is_squire)
        && pack
            .and_then(|p| p.primary_skill_set("SquireCompanionPlayer"))
            .is_some_and(|set| crate::resolve::has_ci(&set.implicit_stats, "is_resummoning_minion"))
    {
        revival = Some(RevivalSource::Active);
    }
    let mut empowered = false;
    let (mut effects, mut post_hit, mut gate, mut seen, mut required_vars) = (
        Vec::new(),
        Vec::new(),
        CoverageGate::default(),
        BTreeSet::new(),
        BTreeSet::new(),
    );
    gate.modeled_slots = build.resolved_slots;
    // Required event windows span at least four seconds. A positive recent flag
    // proves the event, but an absent flag does not rule out an earlier use.
    let known = |key: &ScenarioVar| {
        let conditions = &build.scenario.conditions;
        build.scenario.vars.contains_key(key)
            || match key {
                ScenarioVar::Rage => conditions.contains(&ConditionKey::AtMaxRage),
                ScenarioVar::MissingLifePct => conditions.contains(&ConditionKey::OnFullLife),
                _ => mod_store::RECENT
                    .iter()
                    .any(|(v, c)| v == key && conditions.contains(c)),
            }
    };
    let pkts = build
        .packets
        .iter()
        .map(|p| (false, p))
        .chain(build.supports.iter().map(|s| (true, &s.packet)));
    for (is_sup, pkt) in pkts {
        if !seen.insert(pkt.instance_id.0.as_str()) {
            gate.unsupported
                .log0(pkt.instance_id.0.clone(), "", "duplicate_instance_id");
            continue;
        }
        for slot in &pkt.slots {
            if let Some(var) = registry.required_var(&slot.stat_id) {
                required_vars.insert(var);
            }
        }
        let slot = pkt.domain.slot();
        let b = |on, f| if on { f } else { 0 };
        let pkt_flags = *build
            .packet_targets
            .get(&pkt.instance_id.0)
            .unwrap_or(&if is_sup {
                PKT_SKILL_SRC
                    | b(!build.deals_no_damage, PKT_PLAYER)
                    | b(
                        build.minion.as_ref().is_some_and(|m| !m.is_secondary),
                        PKT_MINION,
                    )
            } else if pkt.instance_id.is_squire() {
                b(
                    build.minion.as_ref().is_some_and(|m| m.is_squire),
                    PKT_MINION,
                )
            } else {
                PKT_PLAYER
                    | b(
                        matches!(pkt.domain, SourceDomain::Skill { .. }),
                        PKT_SKILL_SRC,
                    )
            });
        let expanded = if slot == SlotKind::Armour && pkt_flags == PKT_PLAYER && !empowered {
            let charms = flasks
                .iter()
                .filter(|f| f.slot == SlotKind::Charm)
                .map(|f| (f.id, f.charm.and_then(|c| c.unique)));
            pack.and_then(|p| crate::plugins::wildwood::expand(pkt, p, charms))
        } else {
            None
        };
        empowered |= expanded.is_some();
        let pkt = expanded.as_ref().unwrap_or(pkt);
        let item = flasks.iter().position(|f| {
            f.slot == slot && f.id == pkt.provenance.entity_id && f.charm == pkt.provenance.charm
        });
        let count = (pkt_flags & PKT_ACTIVE != 0)
            .then(|| {
                crate::resolve::instance_limit(
                    &build.active_skill_types,
                    pkt.slots.iter().map(|s| (s.stat_id.as_str(), s.value)),
                )
            })
            .flatten()
            .filter(|id| !registry.coupled(id));
        let (bound, pkt_gate) = registry.bind_with_local(pkt, known, |stat| {
            if count == Some(&stat.stat_id) {
                limit = Some(stat.value);
                return true;
            }
            if stat.stat_id == Shade::LIFE
                && pkt_flags & PKT_ACTIVE != 0
                && let Some(life) = pkt.unique_value(Shade::LIFE)
                && let Some(source) = Shade::new(&build.active_skill_types, life)
            {
                shade = Some(source);
                return true;
            }
            if stat.stat_id == "support_last_gasp_duration_ms"
                && pkt_flags & PKT_SKILL_SRC != 0
                && stat.value > 0.
                && build.minion.as_ref().is_some_and(|m| !m.is_secondary)
            {
                let delay = stat.value / 1000.;
                minion_death_delay = Some(minion_death_delay.unwrap_or(0.0_f64).max(delay));
                if let Some(b) = buffs.iter_mut().find(|b| b.is_active_pack(build)) {
                    b.local.death_delay = b.local.death_delay.max(delay);
                }
                return true;
            }
            if stat.stat_id == "is_resummoning_minion"
                && stat.value == 1.
                && pkt_flags & PKT_ACTIVE != 0
                && ["CreatesMinion", "Persistent"]
                    .iter()
                    .all(|t| crate::resolve::has_ci(&build.active_skill_types, t))
            {
                revival = Some(RevivalSource::Active);
                return true;
            }
            if stat.stat_id == PACKLEADER
                && stat.value == 1.
                && slot == SlotKind::Armour
                && pkt_flags == PKT_PLAYER
                && pack_order.is_none()
                && buffs.iter().any(|b| b.pack.is_some())
                && let Some(order) = pack.and_then(|p| PackOrder::from_item(p, &build.scenario))
            {
                pack_order = Some(order);
                return true;
            }
            pkt_flags & PKT_PLAYER != 0
                && (item.is_some_and(|i| flasks[i].bind(stat))
                    || flasks::bind_use(flasks, stat, targets_corpses)
                    || ((stat.stat_id.starts_with("can_only_spawn_")
                        || matches!(
                            stat.stat_id.as_str(),
                            "max_demon_form_stacks" | "demon_form_has_no_max_stacks"
                        ))
                        && buffs.iter_mut().any(|b| b.bind_global(stat))))
        });
        gate.merge(pkt_gate);
        for (group, eff) in bound {
            if let EffectOp::Plugin { id, stage } = eff.op {
                if stage == StageId::PostHit && id == PluginId::DarkEffigyTargetCount {
                    post_hit.push(id);
                } else if stage == StageId::PostPools
                    && id == PluginId::Ambrosia
                    && pkt_flags & PKT_SKILL_SRC != 0
                    && pkt_flags & PKT_PLAYER != 0
                    && !build.deals_no_damage
                    && crate::resolve::has_ci(&build.active_skill_types, "Hit")
                    && build.trigger_group.is_none()
                    && !["UsedByProxy", "Triggered", "Persistent"]
                        .iter()
                        .any(|t| crate::resolve::has_ci(&build.active_skill_types, t))
                    && ambrosia.is_none()
                    && let [consume, gain] = eff.slot_values.as_slice()
                    && consume.value > 0.
                    && consume.value <= 100.
                    && gain.value > 0.
                {
                    ambrosia = Some((consume.value, gain.value));
                } else if stage == StageId::PostPools
                    && pkt_flags & PKT_ACTIVE != 0
                    && action.is_none()
                    && let Some(bound) = Action::bind(id, &eff.slot_values)
                {
                    action = Some(bound);
                } else {
                    gate.reject(&eff, "invalid_skill_parameters");
                }
            } else {
                effects.push((slot, pkt_flags, group, eff));
            }
        }
    }
    let mut active_skill_stats = BTreeMap::new();
    if let Some(ss) = &build.skill_set {
        let ign: BTreeSet<&str> = ss.ignored_stats.iter().map(String::as_str).collect();
        for (k, v) in ss
            .inherited_stats
            .iter()
            .filter(|(k, _)| !ign.contains(k.as_str()))
        {
            active_skill_stats.insert(k.clone(), (*v, StatOrigin::Inherited));
        }
        for (k, v) in &ss.authored_stats {
            active_skill_stats.insert(k.clone(), (*v, StatOrigin::Authored));
        }
    }
    let (mut buff_conds, mut buff_vars) = (BTreeSet::new(), BTreeSet::new());
    for buff in buffs.iter() {
        buff.relevant_inputs(&mut buff_conds, &mut buff_vars);
    }
    let own_charges = skill_charges(build, action);
    ResolvedBuild {
        effects,
        post_hit,
        action,
        ambrosia,
        limit,
        pack_order,
        shade,
        revival,
        minion_death_delay,
        charge_types: buffs.iter().fold(own_charges, |k, b| k | b.charge_kind),
        regulation: buffs.iter().any(|b| b.charge_interval.is_some()),
        required_vars,
        buff_conds,
        buff_vars,
        active_skill_stats,
        coverage_gate: gate,
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct LocalWeaponMods {
    phys_pct: f64,
    base_split: [f64; 5],
    aps_pct: f64,
    range: f64,
    range_inc: f64,
    crit_pct: f64,
    crit_flat: f64,
    crit_mult: f64,
    accuracy: f64,
    bleed_chance: f64,
    pub(super) stun_buildup_inc: f64,
    pub(super) impales_on_hit: f64,
    pub(super) corrupted_blood_on_hit_pct: f64,
    ally_rally_pct: f64,
    pub(super) purify_chance: f64,
    physical_leech: [f64; 2],
    armour_break: [f64; 2],
    break_from_damage: f64,
    pen: [f64; 5],
    min_or_max: [bool; 5],
    no_phys: bool,
    always_hit: bool,
    pub(super) always_freeze: bool,
    pub(super) always_ignite: bool,
    no_accuracy_penalty: bool,
    add_min: [f64; 5],
    add_max: [f64; 5],
}

/// Checks skill-type and parameter eligibility for skill-scoped modifiers.
/// Returns `None` for keys whose applicability is decided inline by `stage2_actor_inputs`.
fn skill_mod_applicable(
    build: &BuildSpec,
    ctx: TagMask,
    target: TargetSel,
    key: ModKey,
    is_src: bool,
    roll: f64,
    slot_v: impl Fn(usize) -> f64,
) -> Option<bool> {
    let has_type = |ty| crate::resolve::has_ci(&build.active_skill_types, ty);
    let ok = match key {
        ModKey::DefaultStanceAttackTime => {
            is_src && ctx.matches(TagMask::BEAR, TagMask::NONE) && slot_v(0) >= 0.
        }
        ModKey::SandDiskFinalArea => is_src && build.is_sand_disk,
        ModKey::BuriedBladeLimit if target == TargetSel::SupportedSkill => {
            is_src && has_type("CreatesBuriedBlades")
        }
        ModKey::BuriedBladeFontRadius => {
            is_src && (has_type("CreatesBuriedBlades") || has_type("BuriedBlade")) && roll > 0.
        }
        ModKey::SpellCascadesPerSide | ModKey::CascadeSideArea => {
            is_src && ctx.matches(TagMask::SPELL | TagMask::CASCADABLE, TagMask::NONE)
        }
        ModKey::VampiricBoostInterval | ModKey::Flag(FlagId::VampiricBoost) => {
            is_src && ctx.matches(TagMask::STRIKE, TagMask::NONE)
        }
        ModKey::SharpenedBladesDuration
        | ModKey::StackLimit(ScenarioVar::SharpenedBladesStacks) => {
            is_src && ctx.matches(TagMask::MELEE, TagMask::NONE) && slot_v(1) > 0. && slot_v(2) > 0.
        }
        ModKey::ElementalGroundGainPct => {
            is_src && has_type("InteractsWithElementalGround") && roll > 0.
        }
        ModKey::FrenzyOnParryConsume => is_src && build.can_hit() && slot_v(0) > 0.,
        ModKey::Flag(FlagId::ProjectileNova) => {
            ctx.matches(TagMask::PROJECTILE, TagMask::NONE) && slot_v(0) == 1.
        }
        ModKey::Flag(FlagId::SimultaneousWhenAmbushing) => is_src && roll == 1.,
        ModKey::Flag(
            FlagId::CannotApplyParried
            | FlagId::SkillCannotBeStunned
            | FlagId::CannotGainRageDuringUse,
        ) => is_src && slot_v(0) == 1.,
        ModKey::Flag(FlagId::IgnoresProximityShield) => {
            is_src && build.can_hit() && slot_v(0) == 1.
        }
        ModKey::Flag(FlagId::InfiniteInfusionPickupRange) => {
            is_src && has_type("GeneratesInfusion") && slot_v(0) == 1.
        }
        _ => return None,
    };
    Some(ok)
}

fn stage2_actor_inputs(
    build: &BuildSpec,
    resolved: &mut ResolvedBuild,
    pack: Option<&crate::GamePack>,
    ctx: TagMask,
    init_snap: &StatSnapshot,
    buffs: &[buffs::BuffInput],
) -> ActorInputs {
    let granted_shade = buffs.iter().any(|b| b.shade.is_some());
    let has_minion_dur = minions::has_minion_duration(build, &resolved.effects);
    let main_double_charges = charges::double_effect_kinds(build, resolved, buffs, true);
    let global_double_charges = charges::double_effect_kinds(build, resolved, buffs, false);
    let action_limit = resolved.action.and_then(Action::limit_scope);
    let limited = resolved.limit.is_some()
        || resolved.shade.is_some_and(|s| s.limited)
        || action_limit == Some(TagMask::NONE)
        || crate::resolve::has_ci(&build.active_skill_types, "CreatesBuriedBlades")
            && crate::resolve::has_ci(&build.active_skill_types, "Limit");
    let skill_tags = ctx | skill_elem_mask(&build.active_skill_types);
    let main_has_infernal_legion = (build.minion.is_some()
        || buffs.iter().any(|b| {
            b.pack.is_some()
                && build
                    .skill_level
                    .as_ref()
                    .is_some_and(|(id, _)| id == &b.id)
        }))
        && resolved.effects.iter().any(|(_, _, _, e)| {
            matches!(
                e.op,
                EffectOp::Mod {
                    key: ModKey::InfernalLegionLifePct,
                    ..
                }
            ) && e.slot_values.first().is_some_and(|s| s.value > 0.)
        });
    let any_pack_has_infernal_legion = buffs.iter().any(|b| {
        b.pack.is_some()
            && b.local
                .mods
                .contains_for(TargetSel::Minion, ModKey::InfernalLegionLifePct)
    });
    let has_minion_target =
        |need_damage: bool, is_src: bool| {
            build.minion.as_ref().is_some_and(|m| {
                (!need_damage || !m.deals_no_damage) && (!is_src || !m.is_secondary)
            }) || buffs.iter().any(|b| {
                b.pack.is_some()
                    && (!is_src
                        || build
                            .skill_level
                            .as_ref()
                            .is_some_and(|(id, _)| id == &b.id))
            })
        };
    let mut archon = None;
    let mut mods = ModStore::default();
    if let Some(pack) = pack {
        mods.connected = crate::SkillStatSetRecord::support_counts(
            build
                .linked_supports
                .iter()
                .filter_map(|id| pack.primary_skill_set(id)),
        );
    }
    let mut local_w: BTreeMap<SlotKind, LocalWeaponMods> = BTreeMap::new();
    let mut squire_local_w: BTreeMap<SlotKind, LocalWeaponMods> = BTreeMap::new();
    let mut rejected = None;
    let mut rejected_sources = Vec::new();
    for (slot, pkt_flags, group, bound) in &resolved.effects {
        if rejected == Some((&bound.instance_id, group)) {
            continue;
        }
        let mut reject = |reason| {
            let source = (&bound.instance_id, group);
            if rejected != Some(source) {
                resolved.coverage_gate.reject(bound, reason);
                rejected = Some(source);
                rejected_sources.push((bound.instance_id.clone(), *group));
            }
        };
        let (to_p, to_m, is_src) = (
            (pkt_flags & PKT_PLAYER) != 0,
            (pkt_flags & PKT_MINION) != 0,
            (pkt_flags & PKT_SKILL_SRC) != 0,
        );
        let is_squire_pkt = to_m && !to_p && !is_src;
        // A skill-local effect or another actor's equipment cannot grant a player aura.
        let grant = bound.op.modifies(TargetSel::AlliesInPresence);
        if grant
            && (!to_p
                || is_src
                    && !matches!(&bound.op,
                        EffectOp::Mod { tags, .. } if matches!(tags.as_slice(),
                            [ModTag::PercentStat { stat: crate::StatRef::MainHandDamage(_), .. }])
                    ))
        {
            reject("unexecuted_mod_key");
            continue;
        }
        // A quiver's local attack rolls belong to the bow that fires it.
        let slot = if *slot == SlotKind::Quiver
            && matches!(bound.op, EffectOp::Mod { target: TargetSel::SelfItem, req, .. }
                if req.matches(TagMask::ATTACK, TagMask::NONE))
            && weapon_context(build, SlotKind::WeaponMain).matches(TagMask::BOW, TagMask::NONE)
        {
            &SlotKind::WeaponMain
        } else {
            slot
        };
        let (weapons, local) = if is_squire_pkt {
            (&build.squire_weapons, &mut squire_local_w)
        } else {
            (&build.weapons, &mut local_w)
        };
        let has_weapon = slot.is_weapon() && weapons.iter().any(|w| w.slot == *slot);
        let slot_v = |i: usize| bound.slot_values.get(i).map_or(0.0, |s| s.value);
        let roll = match &bound.op {
            EffectOp::Mod { expr, tags, .. } | EffectOp::ConvertOrGain { expr, tags, .. } => {
                if let Some(reason) = tags
                    .iter()
                    .find_map(|tag| init_snap.nearby_count_error(tag))
                {
                    reject(reason);
                    continue;
                }
                let Some(v) = expr.eval(&bound.slot_values, |v| init_snap.var(v)) else {
                    reject(match expr {
                        crate::rules::ValueExpr::IfEnabled { .. } => "invalid_skill_flag",
                        _ => "invalid_effect_cycle",
                    });
                    continue;
                };
                v
            }
            _ => 0.,
        };
        let has_mod = |wanted, tags, same_source: bool| {
            resolved.effects.iter().any(|(_, _, _, e)| {
                matches!(e.op, EffectOp::Mod { key, req, .. } if key == wanted && req == tags)
                    && (!same_source || e.instance_id == bound.instance_id)
            })
        };
        let hit_p_ok = |t: TargetSel, req: TagMask| {
            to_p && (t == TargetSel::BuffOwner
                || matches!(t, TargetSel::Player | TargetSel::SupportedSkill)
                    && !(build.deals_no_damage && (is_src || t == TargetSel::SupportedSkill)))
                && !req.intersects(TagMask::UNMODELED_TAGS)
        };
        let mut check_hit = |ok: bool| {
            if to_m || !ok {
                reject("unexecuted_mod_key");
            }
            ok
        };
        if let EffectOp::AddDamageRange {
            window_ms: Some(w), ..
        }
        | EffectOp::ConvertOrGain {
            window_ms: Some(w), ..
        } = &bound.op
        {
            let more = w
                .more
                .filter(|(c, _)| init_snap.has_cond(*c))
                .map_or(0., |(_, i)| slot_v(i));
            let seconds = slot_v(w.duration_slot) / 1000. * (1. + more / 100.);
            let active = if w.events.iter().any(|e| init_snap.vars.contains_key(e)) {
                w.events.iter().any(|e| init_snap.within(*e, seconds))
            } else {
                w.fallback.is_some_and(|c| init_snap.has_cond(c))
            };
            if !active {
                continue;
            }
        }
        match &bound.op {
            EffectOp::Mod {
                target: t,
                key: k,
                mode: m,
                unit: u,
                req,
                exc,
                expr,
                tags,
            } => {
                let applicable = match *k {
                    ModKey::MaxEvade | ModKey::MaxPhysDamageReduction => match slot_v(0) {
                        0. => continue,
                        value => value == 1.,
                    },
                    _ if *req == TagMask::COMBO && *t == TargetSel::SupportedSkill => {
                        is_src
                            && to_p
                            && ctx.matches(*req, *exc)
                            && slot_v(0) >= 1.
                            && slot_v(0).fract() == 0.
                    }
                    _ if *t == TargetSel::Shade => {
                        *k == ModKey::HitDamageRedirect
                            || (resolved.shade.is_some() || !is_src && granted_shade)
                                && (*k != ModKey::ExtraLimit || roll.fract() == 0.)
                    }
                    ModKey::Flag(FlagId::GrantElementalArchon)
                        if to_p && !to_m && slot_v(0) == 1. =>
                    {
                        archon = pack.and_then(crate::plugins::archon::grants);
                        archon.is_some()
                    }
                    ModKey::Flag(FlagId::GrantElementalArchon) => false,
                    ModKey::Projectile(_)
                        if !ctx.matches(TagMask::PROJECTILE | *req, *exc)
                            || build.deals_no_damage =>
                    {
                        false
                    }
                    ModKey::Projectile(kind) => {
                        use crate::ProjectileStat as P;
                        let restriction =
                            matches!(kind, P::CannotPierce | P::CannotFork | P::CannotChain);
                        if !restriction && build.scenario.projectile.is_none() {
                            reject("missing_scenario_input:projectile");
                            continue;
                        }
                        let flag = restriction
                            || matches!(kind, P::Fork | P::AlwaysPierce | P::PierceAfterFork);
                        match kind {
                            P::ChainChance if *req == TagMask::ATTACK => {
                                has_weapon
                                    && build.attack_base.is_none()
                                    && build.weapons.len() == 1
                            }
                            _ => !flag || slot_v(0) == 1.,
                        }
                    }
                    ModKey::RerollCritLoss => (1.0..=100.0).contains(&-slot_v(0)),
                    ModKey::ItemChargesOnKill | ModKey::DelayedItemChargesOnKill => {
                        is_src
                            && to_p
                            && !to_m
                            && slot_v(0) > 0.
                            && build.skill_level.is_some()
                            && build.can_hit()
                            && crate::resolve::has_ci(&build.active_skill_types, "Hit")
                    }
                    ModKey::Flag(FlagId::CannotConsumeInfusion) => {
                        is_src
                            && slot_v(0) == 1.
                            && (build
                                .skill_costs
                                .as_ref()
                                .is_some_and(|c| c.infusion.is_some())
                                || has_mod(ModKey::InfusionUse, TagMask::SPELL, false))
                    }
                    ModKey::Flag(FlagId::ChainingLightning) => is_src && slot_v(0) == 1.,
                    ModKey::WildshardsPerCast | ModKey::ExtraVolleyChance(8) => {
                        ctx.matches(
                            *req | TagMask::PROJECTILE_NUMBER,
                            TagMask::FIXED_PROJECTILES,
                        ) && !build.deals_no_damage
                    }
                    ModKey::BaseProjectiles | ModKey::ExtraProjectiles if *req == TagMask::NONE => {
                        ctx.matches(TagMask::PROJECTILE_NUMBER, TagMask::NONE)
                    }
                    ModKey::ProjectileSpeed | ModKey::ProjectileSpeedFromCast
                        if *m != AggMode::Inc =>
                    {
                        ctx.matches(TagMask::PROJECTILE_SPEED, TagMask::NONE)
                    }
                    ModKey::DoubleArmourChance if build.scenario.enemy_hit().is_none() => {
                        reject("missing_scenario_input:enemy_hit_damage");
                        continue;
                    }
                    key if let Some(ok) =
                        skill_support_mod_applicable(key, ctx, build, pack, is_src, slot_v(0)) =>
                    {
                        ok
                    }
                    ModKey::WitherStacksOnHit
                    | ModKey::WitherThresholdChance
                    | ModKey::Flag(FlagId::SurpassingWither)
                        if !build.can_hit() =>
                    {
                        false
                    }
                    ModKey::WitherThresholdChance
                        if !build
                            .scenario
                            .enemy_ailment_threshold
                            .is_some_and(|v| v > 0.) =>
                    {
                        reject("missing_scenario_input:enemy_ailment_threshold");
                        continue;
                    }
                    ModKey::AilmentDuration
                        if *req == TagMask::IGNITE || *req == TagMask::CHILL =>
                    {
                        // The default physical attack alone establishes no enemy ailment window.
                        !build.deals_no_damage
                            && (build
                                .scenario
                                .enemy_ailment_threshold
                                .is_some_and(|v| v > 0.)
                                || build.base_ignite_dps > 0. && *req == TagMask::IGNITE)
                    }
                    ModKey::ChargeRetention => {
                        let kinds = if is_src {
                            skill_charges(build, resolved.action)
                        } else if resolved.regulation {
                            TagMask::POWER | TagMask::FRENZY | TagMask::ENDURANCE
                        } else {
                            resolved.charge_types
                        };
                        kinds != TagMask::NONE && kinds.matches(*req, *exc)
                    }
                    ModKey::ChargeDoubleEffect => {
                        let kinds = if is_src {
                            main_double_charges
                        } else {
                            global_double_charges
                        };
                        kinds != TagMask::NONE && kinds.matches(*req, *exc)
                    }
                    ModKey::Flag(FlagId::IgnoreInsufficientMana) | ModKey::ManaCostRefund
                        if *t == TargetSel::SupportedSkill =>
                    {
                        build.skill_costs.is_some()
                    }
                    ModKey::UseThreshold if *req == TagMask::MANA => slot_v(0) == 100.,
                    ModKey::UseThreshold if *req == TagMask::LIFE => roll > 0.,
                    ModKey::Flag(FlagId::MeleeSplash)
                        if *t == TargetSel::Minion || (to_m && !to_p) =>
                    {
                        has_minion_target(true, is_src) && slot_v(0) == 1.
                    }
                    ModKey::Flag(FlagId::MeleeSplash) => {
                        !build.active_skill_types.is_empty() && slot_v(0) == 1.
                    }
                    ModKey::AilmentEffect | ModKey::AilmentFaster
                        if (*t == TargetSel::Minion || to_m && !to_p)
                            && !(*k == ModKey::AilmentEffect
                                && req.matches(TagMask::CHILL, TagMask::NONE)) =>
                    {
                        main_has_infernal_legion
                            || (!is_src && *t == TargetSel::Minion && any_pack_has_infernal_legion)
                    }
                    ModKey::Flag(FlagId::CannotBuild)
                        if (*t == TargetSel::Minion || to_m && !to_p)
                            && *req == TagMask::IGNITE =>
                    {
                        main_has_infernal_legion
                            || (!is_src && *t == TargetSel::Minion && any_pack_has_infernal_legion)
                    }
                    ModKey::RearmChance if is_src => ctx.matches(*req, *exc) && slot_v(0) > 0.,
                    ModKey::IgniteSpreadRadius if is_src => {
                        (!build.deals_no_damage && build.can_hit() || build.base_ignite_dps > 0.)
                            && slot_v(0) > 0.
                    }
                    ModKey::OnUseResourceLoss if is_src => {
                        !crate::resolve::has_ci(&build.active_skill_types, "Persistent")
                            && !crate::resolve::has_ci(&build.active_skill_types, "HasReservation")
                            && !crate::resolve::has_ci(&build.active_skill_types, "Triggered")
                            && slot_v(0) > 0.
                    }
                    ModKey::Flag(FlagId::MinOrMaxDamage) => !is_squire_pkt && roll == 1.,
                    ModKey::PhysicalLeech
                    | ModKey::ArmourBreakAmount
                    | ModKey::ArmourBreakFromDamage
                    | ModKey::Buildup
                    | ModKey::ImpalesOnHit
                    | ModKey::CorruptedBloodOnHitPct
                    | ModKey::Flag(FlagId::AlwaysFreeze | FlagId::AlwaysIgnite)
                        if *t == TargetSel::SelfItem =>
                    {
                        !is_squire_pkt
                    }
                    ModKey::MeleeRange if *t == TargetSel::SelfItem => {
                        !is_squire_pkt
                            && build
                                .weapons
                                .iter()
                                .any(|w| w.slot == *slot && w.base_range_dm > 0)
                    }
                    ModKey::AccuracyPerCritBonus => slot_v(0) > 0.,
                    ModKey::RevivalSpeed | ModKey::MinionReviveRecovery => {
                        resolved.revival.is_some() && !is_src
                    }
                    ModKey::LocalWeaponRallyPct if *t == TargetSel::SelfItem => {
                        !is_squire_pkt && roll > 0.
                    }
                    ModKey::LocalWeaponPurifyPct if *t == TargetSel::SelfItem => {
                        !is_squire_pkt && roll >= 0.
                    }
                    ModKey::Flag(FlagId::GrantExecutioner | FlagId::DestroyOnKill) => {
                        !is_src && slot_v(0) == 1.
                    }
                    ModKey::NamedBuffDuration(_)
                    | ModKey::StackGain(_)
                    | ModKey::StackLoss(_)
                    | ModKey::GloryConsumedAttackPct
                    | ModKey::RedbladePowerThreshold
                    | ModKey::WarcryCorpseExplodePct
                    | ModKey::OverkillSplashPct
                    | ModKey::MaimAfterUnpinSeconds
                    | ModKey::FreeSelfSpellInterval => roll > 0.,
                    ModKey::ExplodeOnKill(_) if *t == TargetSel::Minion => {
                        build.minion.as_ref().is_some_and(|m| !m.deals_no_damage) && roll > 0.
                    }
                    ModKey::ExplodeOnKill(_) => roll > 0.,
                    ModKey::SkillDuration if *t == TargetSel::Minion => has_minion_dur,
                    ModKey::KnockbackLimit => {
                        is_src
                            && slot_v(0) > 0.
                            && build.can_hit()
                            && has_mod(ModKey::KnockbackDistance, TagMask::NONE, true)
                    }
                    ModKey::LightningArrowTargets => {
                        pkt_flags & PKT_ACTIVE != 0
                            && slot_v(0) > 0.
                            && slot_v(0).fract() == 0.
                            && ctx.matches(*req, *exc)
                    }
                    ModKey::ExtraLimit => {
                        roll.fract() == 0.
                            && if *req == TagMask::MINION {
                                action_limit == Some(*req)
                            } else {
                                limited && skill_tags.matches(*req, *exc)
                                    || !is_src
                                        && *t == TargetSel::Player
                                        && buffs.iter().any(|b| b.accepts_limit(*req, *exc))
                            }
                    }
                    ModKey::ObjectHitLimit => {
                        // Spectral bells have their own durability, but the equipment
                        // modifier explicitly applies to Tempest Bells only.
                        roll.fract() == 0.
                            && (pkt_flags & PKT_ACTIVE != 0 && roll > 0.
                                || !is_src
                                    && *t == TargetSel::Player
                                    && crate::resolve::has_ci(
                                        &build.active_skill_types,
                                        "IsTempestBell",
                                    ))
                    }
                    ModKey::CorpseRetention => {
                        matches!(resolved.action, Some(Action::Cores(_) | Action::Ritual(_)))
                    }
                    ModKey::OnHitChance | ModKey::OnKillChance | ModKey::AilmentChance
                        if *t == TargetSel::Minion || (to_m && !to_p) =>
                    {
                        has_minion_target(true, is_src)
                    }
                    ModKey::DamageTaken
                    | ModKey::MinionSelfFireTakenPct
                    | ModKey::InfernalLegionLifePct
                    | ModKey::InfernalLegionRadius
                    | ModKey::Armour
                    | ModKey::Evasion
                        if *t == TargetSel::Minion || (to_m && !to_p) =>
                    {
                        has_minion_target(false, is_src)
                    }
                    ModKey::Flag(FlagId::LoseRageAtMaximum) => !is_src && slot_v(0) == 1.,
                    ModKey::Charge(crate::rules::Charge::RandomOnMaxRage) => {
                        !is_src && slot_v(0) > 0.
                    }
                    ModKey::RageRetention => has_mod(ModKey::UseThreshold, TagMask::RAGE, is_src),
                    ModKey::AncestralInterval
                    | ModKey::AncestralUses
                    | ModKey::BoostsOnParry
                    | ModKey::ParryBoostCooldown
                    | ModKey::ParryBoostDuration => is_src && ctx.matches(*req, *exc),
                    ModKey::WallLength | ModKey::Flag(FlagId::WallOnFissure) => {
                        matches!(resolved.action, Some(Action::Wall(_))) && ctx.matches(*req, *exc)
                    }
                    ModKey::DecayConsumption | ModKey::DecayBonusDps => {
                        is_src && has_mod(ModKey::Damage, TagMask::DOT | TagMask::CHAOS, true)
                    }
                    ModKey::Damage if *u == crate::UnitKind::PerMinute => {
                        pkt_flags & PKT_ACTIVE != 0 && roll >= 0.
                    }
                    ModKey::Damage | ModKey::ExposureDuration
                        if is_src && *req == TagMask::WARCRY =>
                    {
                        build.can_hit() && ctx.matches(*req, *exc)
                    }
                    ModKey::BaseFissures | ModKey::ExtraFissures if is_src => {
                        ctx.matches(*req, *exc)
                    }
                    _ => skill_mod_applicable(build, ctx, *t, *k, is_src, roll, slot_v)
                        .unwrap_or(true),
                };
                let ok = applicable
                    && match *t {
                        TargetSel::SelfItem => has_weapon && k.is_executed_on(*t, *m, *req),
                        TargetSel::BuffOwner => {
                            to_p && k.is_executed_on(TargetSel::Player, *m, *req)
                        }
                        TargetSel::Player | TargetSel::SupportedSkill => {
                            (to_p || to_m)
                                && (!to_p || k.is_executed_on(TargetSel::Player, *m, *req))
                                && (!to_m || k.is_executed_on(TargetSel::Minion, *m, *req))
                                && !(to_p
                                    && !to_m
                                    && build.deals_no_damage
                                    && is_src
                                    && matches!(k, ModKey::DamageMax))
                        }
                        other => k.is_executed_on(other, *m, *req),
                    };
                if !ok {
                    reject("unexecuted_mod_key");
                    continue;
                }
                if let crate::rules::ValueExpr::BasePlusPerVar { var, .. } = expr {
                    let c = init_snap.var(*var);
                    if !init_snap.has_cond(ConditionKey::EffectiveMode)
                        || !c.is_finite()
                        || c < 1.0
                        || (c - c.round()).abs() >= 1e-9
                    {
                        continue;
                    }
                }
                let val = u.normalize(roll);
                // A local proc belongs to the striking weapon. A dual-wield kill needs a hand.
                let local_proc = *t == TargetSel::SelfItem
                    && matches!(
                        k,
                        ModKey::OnKillChance
                            | ModKey::OnHitChance
                            | ModKey::GainOnHit
                            | ModKey::AilmentDuration
                    );
                if local_proc && !is_squire_pkt && build.attack_base.is_some() {
                    // The equipped weapon did not deliver this attack.
                    continue;
                }
                if local_proc && (is_squire_pkt || build.weapons.len() != 1) {
                    reject("unexecuted_mod_key");
                } else if *t == TargetSel::SelfItem && !local_proc {
                    if let Some(ev) = eval_tags(val, tags, init_snap) {
                        let lw = local.entry(*slot).or_default();
                        match k {
                            ModKey::LocalWeaponPhysPct => lw.phys_pct += ev,
                            ModKey::LocalBaseSplit(dt)
                                if (0.0..=100.0 - lw.base_split.iter().sum::<f64>())
                                    .contains(&ev) =>
                            {
                                lw.base_split[dt.idx()] += ev;
                            }
                            ModKey::MeleeRange if *m == AggMode::Base => lw.range += ev,
                            ModKey::MeleeRange if *m == AggMode::Inc => lw.range_inc += ev,
                            ModKey::Flag(FlagId::LocalWeaponNoPhys) if ev != 0.0 => {
                                lw.no_phys = true
                            }
                            ModKey::Flag(FlagId::AlwaysHit) if ev != 0.0 => lw.always_hit = true,
                            ModKey::Flag(FlagId::AlwaysFreeze) if ev != 0.0 => {
                                lw.always_freeze = true
                            }
                            ModKey::Flag(FlagId::AlwaysIgnite) if ev != 0.0 => {
                                lw.always_ignite = true
                            }
                            ModKey::Flag(FlagId::MinOrMaxDamage) if ev == 1. => {
                                for dt in DamageType::ALL {
                                    lw.min_or_max[dt.idx()] |=
                                        TagMask::damage_ctx(dt).matches(*req, *exc);
                                }
                            }
                            ModKey::Flag(FlagId::NoAccuracyPenalty) if ev != 0. => {
                                lw.no_accuracy_penalty = true
                            }
                            ModKey::LocalWeaponAttackSpeedPct => lw.aps_pct += ev,
                            ModKey::LocalWeaponCritPct => lw.crit_pct += ev,
                            ModKey::LocalWeaponCritFlat => lw.crit_flat += ev,
                            ModKey::LocalWeaponAccuracy => lw.accuracy += ev,
                            ModKey::LocalWeaponCritMult => lw.crit_mult += ev,
                            ModKey::LocalBleedChance => lw.bleed_chance += ev,
                            ModKey::Buildup
                                if *m == AggMode::Inc
                                    && *req == (TagMask::STUN | TagMask::ATTACK) =>
                            {
                                lw.stun_buildup_inc += ev
                            }
                            ModKey::ImpalesOnHit if *m == AggMode::Base => lw.impales_on_hit += ev,
                            ModKey::CorruptedBloodOnHitPct => lw.corrupted_blood_on_hit_pct += ev,
                            ModKey::LocalWeaponRallyPct => lw.ally_rally_pct += ev,
                            ModKey::LocalWeaponPurifyPct => lw.purify_chance += ev,
                            ModKey::ArmourBreakAmount => {
                                lw.armour_break[usize::from(*req == TagMask::CRITICAL)] += ev
                            }
                            ModKey::ArmourBreakFromDamage => lw.break_from_damage += ev,
                            ModKey::PhysicalLeech => {
                                lw.physical_leech
                                    [usize::from((*req & TagMask::MANA) != TagMask::NONE)] += ev
                            }
                            ModKey::Penetration => DamageType::ALL
                                .into_iter()
                                .filter(|&dt| TagMask::damage_ctx(dt).matches(*req, *exc))
                                .for_each(|dt| lw.pen[dt.idx()] += ev),
                            _ => reject("unexecuted_mod_key"),
                        }
                    }
                } else {
                    let e = mod_store::ModEntry {
                        skill_only: !grant
                            && *t != TargetSel::BuffOwner
                            && (is_src || *t == TargetSel::SupportedSkill),
                        mode: *m,
                        val,
                        req: *req,
                        exc: *exc,
                        tags: tags.clone(),
                    };
                    if is_buff_owned_surge(*t, *k, *req, is_src, buffs) {
                        continue;
                    } else if local_proc || *t == TargetSel::BuffOwner {
                        mods.add(TargetSel::Player, *k, e);
                    } else if matches!(t, TargetSel::Player | TargetSel::SupportedSkill) {
                        if to_p && to_m && *k != ModKey::SkillDuration {
                            mods.add(TargetSel::Player, *k, e.clone());
                            mods.add(TargetSel::Minion, *k, e);
                        } else if to_p {
                            mods.add(TargetSel::Player, *k, e);
                        } else if to_m {
                            mods.add(TargetSel::Minion, *k, e);
                        }
                    } else {
                        mods.add(*t, *k, e);
                        if grant
                            && build.minion.is_some()
                            && !k.is_executed_on(TargetSel::Minion, *m, *req)
                        {
                            // The grant is known but the recipient cannot use this stat yet.
                            reject("unexecuted_mod_key");
                        }
                    }
                }
            }
            EffectOp::AddDamageRange {
                target: t,
                req,
                exc,
                element: el,
                min_slot,
                max_slot,
                tags,
                ..
            } => {
                let lo = slot_v(*min_slot);
                let hi = bound.slot_values.get(*max_slot).map_or(lo, |s| s.value);
                if *t == TargetSel::SelfItem && has_weapon {
                    if let (Some(a), Some(b)) = (
                        eval_tags(lo, tags, init_snap),
                        eval_tags(hi, tags, init_snap),
                    ) {
                        let lw = local.entry(*slot).or_default();
                        lw.add_min[el.idx()] += a;
                        lw.add_max[el.idx()] += b;
                    }
                } else if grant
                    || build.minion.is_some()
                        && (*t == TargetSel::Minion || (is_squire_pkt && *t == TargetSel::Player))
                {
                    mods.add(
                        if grant { *t } else { TargetSel::Minion },
                        ModKey::Damage,
                        mod_store::ModEntry {
                            skill_only: is_src,
                            mode: AggMode::Base,
                            val: (lo + hi) * 0.5,
                            req: *req | TagMask::damage_ctx(*el),
                            exc: *exc,
                            tags: tags.clone(),
                        },
                    );
                } else if check_hit(hit_p_ok(*t, *req)) {
                    let skill_only =
                        *t != TargetSel::BuffOwner && (is_src || *t == TargetSel::SupportedSkill);
                    mods.add_range(&bound.op, lo, hi, skill_only);
                }
            }
            EffectOp::ConvertOrGain {
                target, req, tags, ..
            } => {
                let actor = match target {
                    TargetSel::Minion | TargetSel::AlliesInPresence
                        if (*req & TagMask::UNMODELED_TAGS) == TagMask::NONE =>
                    {
                        *target
                    }
                    TargetSel::Enemy if to_p && !to_m && *req == TagMask::NONE => TargetSel::Enemy,
                    TargetSel::Player | TargetSel::SupportedSkill
                        if to_m
                            && is_src
                            && build.packet_targets.contains_key(&bound.instance_id.0)
                            && tags.is_empty()
                            && (*req & TagMask::UNMODELED_TAGS) == TagMask::NONE
                            && build
                                .minion
                                .as_ref()
                                .is_some_and(|m| !m.deals_no_damage && !m.is_secondary) =>
                    {
                        // Only a native target match proves which actors own the hit.
                        mods.add_conversion(TargetSel::Minion, &bound.op, roll, true);
                        if !to_p || build.deals_no_damage {
                            continue;
                        }
                        TargetSel::Player
                    }
                    _ if check_hit(hit_p_ok(*target, *req)) => TargetSel::Player,
                    _ => continue,
                };
                mods.add_conversion(
                    actor,
                    &bound.op,
                    roll,
                    is_src && *target != TargetSel::BuffOwner,
                );
            }
            EffectOp::GemBonus(_) => reject("missing_skill_target"),
            EffectOp::Plugin { .. } | EffectOp::NoCombatEffect => {}
        }
    }
    if !rejected_sources.is_empty() {
        for (_, flags, group, bound) in &mut resolved.effects {
            if rejected_sources
                .iter()
                .any(|(id, g)| id == &bound.instance_id && g == group)
            {
                *flags |= PKT_REJECTED;
            }
        }
    }

    if let Some(grants) = archon {
        for (key, req, val) in grants {
            let time = key == ModKey::BuffDuration;
            mods.add(
                TargetSel::Player,
                key,
                mod_store::ModEntry {
                    skill_only: false,
                    val,
                    req,
                    exc: TagMask::NONE,
                    mode: if time { AggMode::Base } else { AggMode::More },
                    tags: if time {
                        Vec::new()
                    } else {
                        vec![ModTag::BuffGrant(crate::rules::StatRef::ArchonEffect)]
                    },
                },
            );
        }
    }
    buffs::inject_actor_buffs(&mut mods, init_snap, has_puppet_consumer(build, buffs, ctx));

    let settle_list = |ws: &[WeaponSpec],
                       lws: &BTreeMap<SlotKind, LocalWeaponMods>,
                       quals: [f64; 2]|
     -> Vec<SettledWeapon> {
        let empty = LocalWeaponMods::default();
        ws.iter()
            .map(|w| {
                let lw = lws.get(&w.slot).unwrap_or(&empty);
                let qual = w.slot.weapon_index().map_or(0., |i| quals[i]);
                let (base_min, base_max) = hit::settle_weapon_base(w, lw, qual);
                SettledWeapon {
                    slot: w.slot,
                    unscalable_phys: 0.,
                    base_min,
                    base_max,
                    local_aps: w.base_aps * (1.0 + lw.aps_pct / 100.0),
                    strike_range: (f64::from(w.base_range_dm) + lw.range).max(0.)
                        * (1. + lw.range_inc / 100.).max(0.),
                    base_crit_pct: ((w.base_crit_pct + lw.crit_flat)
                        * (1.0 + lw.crit_pct / 100.0).max(0.0))
                    .max(0.0),
                    lw: lw.clone(),
                    ignore_poison_cap: w.ignore_poison_cap,
                    base_poison_dps: w.base_poison_dps,
                }
            })
            .collect()
    };
    let settled_weapons = settle_list(&build.weapons, &local_w, build.weapon_quality);
    // shortcut: dual-wield RallyAura assumes each hand stacks additively, pending in-game confirmation.
    for w in &settled_weapons {
        if w.lw.ally_rally_pct <= 0. {
            continue;
        }
        for dt in DamageType::ALL {
            let avg = (w.base_min[dt.idx()] + w.base_max[dt.idx()]) * 0.5;
            let granted = avg * w.lw.ally_rally_pct / 100.;
            if granted > 0. {
                mods.add(
                    TargetSel::AlliesInPresence,
                    ModKey::Damage,
                    mod_store::ModEntry {
                        skill_only: false,
                        mode: AggMode::Base,
                        val: granted,
                        req: TagMask::ATTACK | TagMask::element_req(dt),
                        exc: TagMask::NONE,
                        tags: Vec::new(),
                    },
                );
            }
        }
    }
    let settled_squire_weapons = settle_list(&build.squire_weapons, &squire_local_w, [0.0, 0.0]);

    let attack_base = build
        .attack_base
        .as_ref()
        .map(|ws| settle_list(ws, &BTreeMap::new(), [0.; 2]));
    ActorInputs {
        settled_weapons,
        attack_base,
        settled_squire_weapons,
        mods,
    }
}

pub(super) fn has_puppet_consumer(
    build: &BuildSpec,
    buffs: &[buffs::BuffInput],
    ctx: TagMask,
) -> bool {
    build.minion.is_some()
        || buffs.iter().any(|b| b.pack.is_some())
        || ctx.matches(TagMask::COMMAND, TagMask::NONE)
}

fn skill_charges(build: &BuildSpec, action: Option<Action>) -> TagMask {
    let mut kinds = action.map_or(TagMask::NONE, Action::charges);
    if crate::resolve::has_ci(&build.active_skill_types, "SkillConsumesFrenzyChargesOnUse") {
        kinds |= TagMask::FRENZY;
    }
    kinds
}

fn is_aura_skill(build: &BuildSpec, pack: Option<&crate::GamePack>) -> bool {
    crate::resolve::has_ci(&build.active_skill_types, "Aura")
        || build.skill_tags.matches(TagMask::AURA, TagMask::NONE)
        || pack
            .zip(build.skill_level.as_ref())
            .and_then(|(p, (id, _))| p.primary_skill_set(id))
            .is_some_and(|s| s.implicit_stats.iter().any(|i| i == "curse_apply_as_aura"))
}

fn is_buff_owned_surge(
    target: TargetSel,
    key: ModKey,
    req: TagMask,
    is_src: bool,
    buffs: &[buffs::BuffInput],
) -> bool {
    !is_src
        && target == TargetSel::BuffOwner
        && key == ModKey::Flag(FlagId::GrantArcaneSurge)
        && req == TagMask::MANA
        && buffs.iter().any(|b| b.local.arcane_surge_ms.is_some())
}

fn skill_support_mod_applicable(
    key: ModKey,
    ctx: TagMask,
    build: &BuildSpec,
    pack: Option<&crate::GamePack>,
    is_src: bool,
    v0: f64,
) -> Option<bool> {
    let creates_ground = crate::resolve::has_ci(&build.active_skill_types, "CreatesGroundEffect");
    match key {
        ModKey::CriticalWeaknessOnHit => Some(build.can_hit() && v0 > 0.),
        ModKey::CursePacifyPct | ModKey::CursePacifyImmunity => Some(
            is_src
                && v0 > 0.
                && ctx.matches(TagMask::CURSE, TagMask::AURA)
                && !is_aura_skill(build, pack),
        ),
        ModKey::HexTransferTargets => {
            Some(is_src && v0 > 0. && ctx.matches(TagMask::CURSE, TagMask::NONE))
        }
        ModKey::StormBaseSpeed => {
            Some(is_src && v0 > 0. && ctx.matches(TagMask::STORM, TagMask::NONE))
        }
        ModKey::StormSpeed => Some(is_src && ctx.matches(TagMask::STORM, TagMask::NONE)),
        ModKey::Flag(FlagId::StormSpawnsAtCaster | FlagId::StormTargetsLocation) => {
            Some(is_src && v0 == 1. && ctx.matches(TagMask::STORM, TagMask::NONE))
        }
        ModKey::CorpseConsumeRadius | ModKey::MaxCorpsesPerUse => Some(
            is_src
                && v0 > 0.
                && !["Aura", "UsedByProxy", "Persistent", "Triggered"]
                    .iter()
                    .any(|t| crate::resolve::has_ci(&build.active_skill_types, t)),
        ),
        ModKey::GroundDuration => Some(is_src && creates_ground),
        ModKey::GroundRadiusGrowthPerSec | ModKey::GroundRadiusGrowthMax => {
            Some(is_src && v0 > 0. && creates_ground)
        }
        ModKey::Flag(FlagId::GroundCannotTrigger) => Some(is_src && v0 == 1. && creates_ground),
        _ => None,
    }
}

pub(super) fn skill_types_to_mask(types: &[String]) -> TagMask {
    use TagMask as TM;
    types.iter().fold(TM::NONE, |ctx, st| {
        ctx | match st.as_str() {
            "Attack" => TM::ATTACK,
            "Spell" => TM::SPELL,
            "Melee" => TM::MELEE,
            "Projectile" => TM::PROJECTILE | TM::PROJECTILE_NUMBER | TM::PROJECTILE_SPEED,
            "ProjectileNumber" => TM::PROJECTILE_NUMBER,
            "ProjectileSpeed" => TM::PROJECTILE_SPEED,
            "ProjectilesNumberModifiersNotApplied" => TM::FIXED_PROJECTILES,
            "CannotChain" => TM::NO_CHAIN,
            "CannotTerrainChain" => TM::NO_TERRAIN_CHAIN,
            "Rain" => TM::RAIN,
            "Fragment" => TM::FRAGMENT,
            "Bow" => TM::BOW,
            "Area" => TM::AREA,
            "Channel" => TM::CHANNEL,
            "Cascadable" => TM::CASCADABLE,
            "Triggered" => TM::TRIGGERED,
            "UsedByProxy" => TM::PROXY,
            "Slam" => TM::SLAM,
            "CreatesFissure" => TM::FISSURE,
            "ComboStacking" => TM::COMBO,
            "Orb" => TM::ORB,
            "Storm" => TM::STORM,
            "Strike" => TM::STRIKE,
            "Instant" => TM::INSTANT,
            "ActiveBlock" => TM::ACTIVE_BLOCK,
            "CommandsMinions" => TM::COMMAND,
            "ShieldSkill" => TM::SHIELD_SKILL,
            "Warcry" => TM::WARCRY,
            "Minion" => TM::MINION,
            "Totem" | "SummonsTotem" | "UsedByTotem" => TM::TOTEM,
            "Trap" | "ThrowsTrap" | "TriggeredByTrap" => TM::TRAP,
            "Hazard" => TM::HAZARD,
            "Grenade" => TM::GRENADE,
            "Curse" | "AppliesCurse" => TM::CURSE,
            "Mark" => TM::MARK,
            "Aura" => TM::AURA,
            "Banner" => TM::BANNER,
            "CanGainGlory" => TM::GLORY,
            "Shapeshift" => TM::SHAPESHIFT,
            "Bear" => TM::BEAR,
            "Herald" => TM::HERALD,
            "Fire" => TM::FIRE_SKILL,
            _ => TM::NONE,
        }
    })
}

/// Builds the orthogonal 128-bit `TagMask` describing the active skill and weapon hand.
pub(super) fn build_skill_ctx(build: &BuildSpec, hand_slot: Option<SlotKind>) -> TagMask {
    use TagMask as TM;
    let mut ctx = skill_types_to_mask(&build.active_skill_types) | build.skill_tags;
    if build.trigger_group.is_some() {
        ctx |= TM::TRIGGERED;
    }
    if ctx.matches(TM::SECONDARY, TM::NONE) {
        return ctx;
    }
    // Shared skill effects follow the main hand regardless of equipment import order.
    let hand_slot = hand_slot.or_else(|| {
        build
            .weapons
            .iter()
            .map(|w| w.slot)
            .min_by_key(|s| *s != SlotKind::WeaponMain)
    });
    let is_spell =
        build.spell_base.is_some() || (hand_slot.is_none() && build.attack_base.is_none());
    // Utility skills keep their native action type even with a weapon equipped.
    if !build.deals_no_damage || build.active_skill_types.is_empty() {
        ctx |= if is_spell { TM::SPELL } else { TM::ATTACK };
    }
    let slot = if build.attack_base.is_some() {
        SlotKind::Unknown
    } else {
        hand_slot.unwrap_or(SlotKind::WeaponMain)
    };
    ctx |= weapon_context(build, slot);
    // A manually supplied bow attack has no native projectile row.
    if build.skill_level.is_none() && ctx.matches(TM::BOW | TM::ATTACK, TM::NONE) {
        ctx |= TM::ARROW;
    }
    if build.active_skill_types.is_empty() && !is_spell {
        ctx |= if ctx.intersects(TM::BOW | TM::CROSSBOW) {
            TM::PROJECTILE | TM::PROJECTILE_NUMBER | TM::PROJECTILE_SPEED
        } else {
            TM::MELEE
        };
    } else if build.active_skill_types.is_empty()
        && let Some(sp) = &build.spell_base
        && (sp.base_fire > 0.
            || sp.base_min.is_some_and(|m| m[DamageType::Fire.idx()] > 0.)
            || sp.base_max.is_some_and(|m| m[DamageType::Fire.idx()] > 0.))
    {
        ctx |= TM::FIRE_SKILL;
    }
    ctx
}

fn weapon_context(build: &BuildSpec, weapon_slot: SlotKind) -> TagMask {
    use TagMask as TM;
    let mut ctx = if build.weapons.iter().any(|w| w.slot == weapon_slot) {
        TM::WEAPON
    } else {
        TM::NONE
    };
    if weapon_slot.is_weapon()
        && let Some((_, id)) = build.equipped_bases.iter().find(|(s, _)| *s == weapon_slot)
        && let Some((_, path)) = id.split_once("/Weapons/")
        && let Some((hand, base)) = path.split_once('/')
        && let Some((class, name)) = base.split_once('/')
    {
        ctx |= match hand {
            "OneHandWeapons" => TM::ONE_HAND,
            "TwoHandWeapons" => TM::TWO_HAND,
            _ => TM::NONE,
        };
        // A thrown spear is still a melee weapon. Its projectile need not be a melee hit.
        let melee = TM::MARTIAL_WEAPON | TM::MELEE_WEAPON;
        ctx |= match class.trim_prefix("OneHand").trim_prefix("TwoHand") {
            "Swords" => melee | TM::SWORD,
            "Maces" => melee | TM::MACE,
            "Daggers" => melee | TM::DAGGER,
            "Spears" => melee | TM::SPEAR,
            "Flails" => melee | TM::FLAIL,
            "Claws" => melee | TM::CLAW,
            "Axes" => melee | TM::AXE,
            "Talismans" => melee,
            "Staves" if name.contains("Quarterstaff") || name.contains("Warstaff") => {
                melee | TM::QUARTERSTAFF
            }
            "Staves" => TM::STAFF,
            "Wands" => TM::WAND,
            "Bows" => TM::MARTIAL_WEAPON | TM::BOW,
            "Crossbows" => TM::MARTIAL_WEAPON | TM::CROSSBOW,
            "Traps" => TM::MARTIAL_WEAPON,
            _ => TM::NONE,
        };
    }
    if build.has_shield() {
        ctx |= TM::SHIELD;
    }
    ctx
}

fn resolve_5elem_hit(
    build: &BuildSpec,
    actors: &ActorInputs,
    snap: &StatSnapshot,
    hand: &SettledWeapon,
    skill_ctx: TagMask,
    skill_base_mult: f64,
    local: Option<&ModStore>,
) -> hit::ResolvedHit {
    let attack = skill_ctx.matches(TagMask::ATTACK, TagMask::SPELL | TagMask::SECONDARY);
    let player = actors.mods.view(TargetSel::Player, snap);
    let p = local.map_or(player, |own| player.for_skill(own));
    let (mut base_min, mut base_max) = (hand.base_min, hand.base_max);

    // Add global flat damage ranges + Base Damage/DamageMax mods (`% of max life/mana as added`).
    for e in actors
        .mods
        .ranges
        .iter()
        .filter(|e| local.is_none() || !e.skill_only)
        .chain(local.into_iter().flat_map(|m| &m.ranges))
        .filter(|e| skill_ctx.matches(e.req, e.exc))
    {
        if let (Some(lo), Some(hi)) = (
            eval_tags(e.min, &e.tags, snap),
            eval_tags(e.max, &e.tags, snap),
        ) {
            let i = e.element.idx();
            base_min[i] += lo;
            base_max[i] += hi;
        }
    }
    for dt in DamageType::ALL {
        let dt_req = skill_ctx | TagMask::element_req(dt);
        let (flat, flat_max) = (
            p.base(ModKey::Damage, dt_req),
            p.base(ModKey::DamageMax, dt_req),
        );
        base_min[dt.idx()] += flat;
        base_max[dt.idx()] += flat + flat_max;
    }

    let mut conv = p
        .conversions(
            p.mana_context(skill_ctx),
            local.is_some() || build.can_hit(),
        )
        .unwrap_or_default();
    conv.gain_as_cold_instead = p.flag(FlagId::GainAllAsColdInstead, skill_ctx);
    for (pct, extra) in conv.gain_all_as.iter_mut().zip(snap.gain_all_as) {
        *pct += extra;
    }

    let life_cost = snap.var(ScenarioVar::SkillLifeCost).max(0.0);
    if local.is_none() && life_cost > 0.0 {
        let add_p = life_cost * p.base(ModKey::LifeCostDamagePct, skill_ctx).max(0.0) / 100.0;
        base_min[0] += add_p;
        base_max[0] += add_p;
        let gain_p =
            (life_cost / 20.0).floor() * p.inc(ModKey::LifeCostDamagePct, skill_ctx).max(0.0);
        if gain_p > 0.0 {
            conv.gain_all_as[0] += gain_p.min(40.0);
        }
    }
    if p.flag(FlagId::AvatarOfFire, skill_ctx) {
        for src in [
            DamageType::Physical,
            DamageType::Cold,
            DamageType::Lightning,
        ] {
            conv.global[src.idx()][DamageType::Fire.idx()] += 75.0;
        }
    }

    let (post_min, post_max) = (
        hit::apply_conversion_and_gain(base_min, &conv),
        hit::apply_conversion_and_gain(base_max, &conv),
    );
    let blocked = p.prohibited_damage(skill_ctx);

    let rage_eff = p.mult(ModKey::BuffEffect, TagMask::RAGE);
    let rage_more = if attack {
        1.0 + snap.var(ScenarioVar::Rage) * rage_eff / 100.0
    } else {
        1.0
    };
    let (projectile_inc, projectile_more) = p.projectile_damage(skill_ctx, local.is_none());
    // A shockwave can inherit Warcry damage without becoming a Warcry.
    let damage_tags = if local.is_none() {
        skill_ctx | (build.skill_hit_tags.unwrap_or_default() & TagMask::WARCRY)
    } else {
        skill_ctx
    };

    // A non-hitting poison cloud borrows attack damage without an accuracy check.
    let guaranteed = !attack || local.is_none() && build.deals_no_hit_damage;
    let (hit_chance, crit_mult) = p.accuracy_and_crit(build, &hand.lw, skill_ctx, guaranteed);
    let reroll = !p.flag(FlagId::CannotRerollCrit, skill_ctx);
    let pre_crit = if p.flag(FlagId::CannotCrit, skill_ctx) {
        0.0
    } else if p.flag(FlagId::AlwaysCrit, skill_ctx) {
        1.0
    } else {
        let (bc_add, _, _, bc_ov, ..) = p.agg(ModKey::BaseCritChance, skill_ctx);
        let base_c = bc_ov.unwrap_or(hand.base_crit_pct) + bc_add;
        let cw = snap.var(ScenarioVar::CriticalWeaknessStacks);
        ((base_c * p.mult(ModKey::CritChance, skill_ctx) + cw) / 100.0).clamp(0., 1.)
    };
    let loss = if reroll {
        p.entries(ModKey::RerollCritLoss, skill_ctx)
            .map(|m| m.val)
            .reduce(f64::min)
            .unwrap_or_default()
    } else {
        0.
    };
    let average = build.scenario.apply_crit_average;
    let (mut dealt, crit_chance, crit_mult) =
        hit::DamageTaken::new(pre_crit, crit_mult, loss, average);
    let crit_factor = hit::crit_factor(average, crit_chance, crit_mult);
    let mut damaging_hit = [0.; 5];
    for dt in DamageType::ALL {
        let i = dt.idx();
        let fixed = if dt == DamageType::Physical {
            hand.unscalable_phys
        } else {
            0.
        };
        if TagMask::damage_ctx(dt) & blocked != TagMask::NONE
            || post_min[i] <= 0. && post_max[i] <= 0. && fixed <= 0.
        {
            continue;
        }
        let dt_ctx = skill_ctx | TagMask::damage_ctx(dt);
        let luck_frac = if p.flag(FlagId::LuckyDamage, dt_ctx) {
            1.0
        } else {
            (p.eval(ModKey::ExtraDamageRollChance, dt_ctx, 0.0) / 100.0).clamp(0.0, 1.0)
        };
        let common = p.hit_damage_mult(damage_tags | TagMask::damage_ctx(dt), projectile_inc)
            * rage_more
            * skill_base_mult
            * projectile_more;
        let min = (post_min[i] * common).max(0.);
        let max = (post_max[i] * common * p.more(ModKey::DamageMax, dt_ctx)).max(min);
        let endpoints = hand.lw.min_or_max[i] || p.flag(FlagId::MinOrMaxDamage, dt_ctx);
        damaging_hit[i] = dealt.draw(dt, min, max, luck_frac, endpoints);

        if local.is_none() && build.deals_no_hit_damage {
            continue;
        }
        dealt.mitigate(p, build, skill_ctx, dt, hand.lw.pen[i], fixed);
    }

    damaging_hit.iter_mut().for_each(|v| *v *= crit_factor);
    if blocked & TagMask::PHYS == TagMask::NONE {
        damaging_hit[0] += hand.unscalable_phys;
    }
    let stun_buildup = p.buildup_with_inc(
        skill_ctx,
        TagMask::STUN,
        if attack { hand.lw.stun_buildup_inc } else { 0. },
    );
    hit::ResolvedHit {
        avg_hit: dealt.expected(|v| v.iter().sum()) * hit_chance,
        dealt,
        damaging_hit,
        hit_chance,
        crit_chance: crit_chance * hit_chance,
        crit_mult,
        stun_buildup,
    }
}

fn stage3_hand_hits(
    build: &BuildSpec,
    resolved: &ResolvedBuild,
    actors: &ActorInputs,
    snap: &StatSnapshot,
    usage: &SkillUse,
    default_ctx: TagMask,
    row: &mut BTreeMap<String, f64>,
) -> HandHits {
    if snap.inhibited {
        return HandHits {
            skill_ctx: default_ctx,
            ..Default::default()
        };
    }
    let p = actors.mods.view(TargetSel::Player, snap);
    let skill_base_mult = build.skill_base_multiplier.unwrap_or(1.0).max(0.0) * usage.damage;
    let skill_aps_mult = build.skill_attack_speed_multiplier.unwrap_or(1.0).max(0.0);
    let stance_time_s = if snap.started_shapeshifted {
        0.0
    } else {
        p.base(ModKey::DefaultStanceAttackTime, default_ctx)
            .max(0.0)
    };
    let added_attack_time_s =
        build.skill_added_attack_time_ms.unwrap_or(0.0).max(0.0) / 1000.0 + stance_time_s;
    let (repeat_count, repeat_damage) = p.extra_hits(default_ctx, row);
    let mut eval_hand = |w: &SettledWeapon, mult: f64, aps: f64| {
        let ctx = build_skill_ctx(build, build.spell_base.is_none().then_some(w.slot));
        let damage = build.hit_context(ctx);
        let resolve = |scale| resolve_5elem_hit(build, actors, snap, w, damage, mult * scale, None);
        let hit = resolve(1.);
        // Armour mitigates each smaller hit separately.
        let repeat = if repeat_count > 0. && repeat_damage != 1. {
            resolve(repeat_damage).avg_hit
        } else {
            hit.avg_hit
        };
        if build.can_hit() {
            p.on_damage(damage, w, &hit.dealt, row);
        }
        HandHit {
            slot: w.slot,
            sequence_damage: hit.avg_hit + repeat_count * repeat,
            hit,
            ctx,
            local_aps: aps,
            local_bleed_chance: w.lw.bleed_chance,
            always_ignite: w.lw.always_ignite,
            ignore_poison_cap: w.ignore_poison_cap,
            base_poison_dps: w.base_poison_dps,
        }
    };
    // Non-hitting fields can still launch a known number of projectiles.
    let hands = if build.deals_no_damage {
        Vec::new()
    } else if let Some(sp) = &build.spell_base {
        let m = [
            sp.base_phys,
            sp.base_fire,
            sp.base_cold,
            sp.base_lightning,
            sp.base_chaos,
        ];
        let sw = SettledWeapon {
            slot: SlotKind::WeaponMain,
            base_min: sp.base_min.unwrap_or(m),
            base_max: sp.base_max.unwrap_or(m),
            base_crit_pct: sp.base_crit_pct,
            lw: LocalWeaponMods {
                always_hit: true,
                ..Default::default()
            },
            ..Default::default()
        };
        vec![eval_hand(&sw, 1.0, sp.base_cast_rate)]
    } else {
        actors
            .attack_hands()
            .iter()
            .map(|w| {
                let b = w.local_aps * skill_aps_mult;
                let aps = if b > 0.0 && added_attack_time_s > 0.0 {
                    1.0 / (1.0 / b + added_attack_time_s)
                } else {
                    b
                };
                eval_hand(w, skill_base_mult, aps * usage.speed)
            })
            .collect()
    };
    let post_hit_in = PostHitInput {
        can_hit: !hands.is_empty(),
        is_panel_mode: build.scenario.is_panel_mode,
        existing_chaos_dot_types: &build.scenario.existing_chaos_dot_types,
        explicit_enemy_poisoned: build.scenario.explicit_enemy_poisoned,
        skill_can_poison: build.skill_can_poison,
    };
    let base_proj = f64::from(
        resolved
            .post_hit
            .iter()
            .filter_map(|&id| run_post_hit_plugin(id, &post_hit_in).projectile_count_override)
            .next_back()
            .unwrap_or(1),
    );
    let projectile_count = p.projectile_count(default_ctx, base_proj);
    HandHits {
        skill_ctx: default_ctx,
        hands,
        projectile_count,
        primary_hits: base_proj,
        repeat_count,
        repeat_damage,
    }
}

fn skill_elem_mask(types: &[String]) -> TagMask {
    use TagMask as TM;
    types.iter().fold(TM::NONE, |m, st| {
        m | match st.as_str() {
            "Physical" => TM::PHYS,
            "Fire" => TM::FIRE | TM::ELEM,
            "Cold" => TM::COLD | TM::ELEM,
            "Lightning" => TM::LIGHTNING | TM::ELEM,
            "RandomElement" => TM::ELEM,
            "Chaos" => TM::CHAOS,
            _ => TM::NONE,
        }
    })
}

fn trigger_budget(triggers: &[TriggerSpec]) -> BTreeMap<String, f64> {
    let Some(first) = triggers.first() else {
        return BTreeMap::new();
    };
    let mut rates: BTreeMap<_, _> = triggers
        .iter()
        .map(|t| (t.skill_id.clone(), skill::Cooldown::tick_rate(t.cooldown_s)))
        .collect();
    let fraction = (first.source_trigger_rate / rates.values().sum::<f64>()).clamp(0., 1.);
    for rate in rates.values_mut() {
        *rate *= fraction;
    }
    rates
}

fn stage4_rates(
    build: &BuildSpec,
    actors: &ActorInputs,
    snap: &StatSnapshot,
    hits: &HandHits,
    dual_wield_mode: DualWieldMode,
    row: &mut BTreeMap<String, f64>,
    gate: &mut CoverageGate,
) -> Rates {
    let p = actors.mods.view(TargetSel::Player, snap);
    let skill_ctx = hits.skill_ctx;
    let elements = skill_elem_mask(&build.active_skill_types);
    let speed =
        |ctx: TagMask| p.action_speed(ctx | elements, ctx.matches(TagMask::SPELL, TagMask::NONE));

    let mut trigger_rates = trigger_budget(&build.triggers);
    let skill_id = build.skill_level.as_ref().map(|(id, _)| id);
    let scheduled = skill_id
        .and_then(|id| trigger_rates.get(id))
        .copied()
        .or(build.fixed_trigger_rate);
    // A hit can inherit a weapon or spell's damage without inheriting its use rate.
    let event_hit = skill_id.is_some()
        && !hits.hands.is_empty()
        && (skill_ctx.matches(TagMask::TRIGGERED, TagMask::NONE)
            || skill_ctx.matches(TagMask::SECONDARY, TagMask::NONE)
                && crate::resolve::has_ci(&build.active_skill_types, "Persistent"));
    let triggered = if build.trigger_group.is_some() || event_hit {
        Some(p.trigger_rate(build, skill_ctx, scheduled, row, gate))
    } else {
        scheduled
    };
    let fixed = snap.inhibited.then_some(0.).or(triggered);
    let alternating = hits.hands.len() == 2 && dual_wield_mode == DualWieldMode::Alternating;
    let rate = |h: &HandHit| h.local_aps * speed(h.ctx);
    let mut combined_aps = fixed.unwrap_or_else(|| match hits.hands.as_slice() {
        [] => build
            .skill_base_cast_rate
            .map_or(0., |r| r * speed(skill_ctx)),
        [mh, oh] => {
            let (main, off) = (rate(mh), rate(oh));
            if !alternating {
                (main + off) * 0.5
            } else if main > 0. && off > 0. {
                2. / (1. / main + 1. / off)
            } else {
                0.
            }
        }
        [first, ..] => rate(first),
    });

    let empowered_attack_ms = (snap.barrage_repeats > 0. && fixed.is_none() && combined_aps > 0.)
        .then_some(combined_aps)
        .map(|aps| 1000. / aps);
    let cooldown = p.cooldown(
        skill_ctx | elements,
        build.skill_cooldown_ms,
        build
            .skill_stored_uses
            .max(u16::from(build.skill_cooldown_ms.is_some())),
    );
    // Active skill cooldown cap (quantized to PoE2 33ms server tick) and crossbow reload cycle.
    if combined_aps > 0.0 && build.fixed_trigger_rate.is_none() {
        let uses_xbow_reload = build.spell_base.is_none()
            && !p.flag(FlagId::CrossbowNoAmmo, skill_ctx)
            && (build.active_skill_types.is_empty()
                || build
                    .active_skill_types
                    .iter()
                    .any(|t| t == "CrossbowSkill" || t == "CrossbowAmmoSkill"));
        if uses_xbow_reload && let Some(reload_ms) = build.skill_reload_time_ms.filter(|&r| r > 0.0)
        {
            let (b_add, _, _, b_ov, ..) =
                p.agg(ModKey::CrossbowBolts, skill_ctx | TagMask::CROSSBOW);
            let bolts = (b_ov.unwrap_or(1.0) + b_add).max(1.0);
            let reload_s = (reload_ms / 1000.0) / p.mult(ModKey::ReloadSpeed, skill_ctx).max(0.01);
            combined_aps = combined_aps.min(bolts / (bolts / combined_aps + reload_s));
        }
        combined_aps = cooldown.limit(combined_aps);
    }

    if triggered.is_some()
        && let Some(id) = skill_id
    {
        trigger_rates.insert(id.clone(), combined_aps);
    }
    let echoes = p.echoes(skill_ctx, |k, v| {
        row.insert(k.into(), v);
    });
    let hit_rate = if snap.inhibited || triggered.is_some() && combined_aps == 0. {
        Some(0.)
    } else {
        build
            .hit_rate_override
            .or_else(|| (echoes > 0. && build.can_hit()).then_some(combined_aps * (1. + echoes)))
    };
    if let Some(rate) = hit_rate {
        row.insert("hit_rate".into(), rate);
    }
    // Both hands participate once in a cycle, even at a fixed or capped rate.
    let per_hand = if alternating { 0.5 } else { 1. };
    Rates {
        empowered_attack_ms,
        cooldown,
        combined_aps,
        hand_aps: combined_aps * per_hand,
        hand_hit_rate: hit_rate.unwrap_or(combined_aps) * per_hand * hits.primary_hits,
        total_trigger_rate: trigger_rates.values().sum(),
        trigger_rates,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::UnitKind;
    use crate::types::{Provenance, SourceDomain, SourceInstanceId, SourcePacket, StatSlot};

    #[test]
    fn global_minion_armour_and_evasion_require_a_minion_or_pack() {
        let mut reg = BindingRegistry::new();
        for (id, key) in [
            ("test_minion_armour_inc", ModKey::Armour),
            ("test_minion_evasion_inc", ModKey::Evasion),
        ] {
            reg.register_single(
                id,
                vec![EffectOp::Mod {
                    target: TargetSel::Minion,
                    key,
                    mode: AggMode::Inc,
                    unit: UnitKind::PercentPoints,
                    req: TagMask::MINION,
                    exc: TagMask::NONE,
                    expr: crate::rules::ValueExpr::Slot(0),
                    tags: Vec::new(),
                }],
            )
            .unwrap();
        }
        let mut build = BuildSpec {
            packets: vec![SourcePacket {
                instance_id: SourceInstanceId("passive:minion_def".into()),
                domain: SourceDomain::Passive,
                slots: vec![
                    StatSlot {
                        stat_id: "test_minion_armour_inc".into(),
                        value: 50.,
                        is_local: false,
                    },
                    StatSlot {
                        stat_id: "test_minion_evasion_inc".into(),
                        value: 40.,
                        is_local: false,
                    },
                ],
                provenance: Provenance::default(),
            }],
            ..Default::default()
        };
        let empty = evaluate_pipeline(&build, &reg, None, crate::resolve::SkillInputs::default());
        assert_eq!(empty.resolved.coverage_gate.unsupported.len(), 2);
        assert!(
            empty
                .resolved
                .coverage_gate
                .unsupported
                .iter()
                .all(|u| u.reason == "unexecuted_mod_key")
        );
        build.minion = Some(MinionSpec {
            base_armour: 100.,
            base_evasion: 100.,
            ..Default::default()
        });
        let active = evaluate_pipeline(&build, &reg, None, crate::resolve::SkillInputs::default());
        assert!(active.resolved.coverage_gate.unsupported.is_empty());
        assert!((active.skill_use["minion_armour"] - 150.).abs() < 1e-9);
        assert!((active.skill_use["minion_evasion"] - 140.).abs() < 1e-9);
    }
}
