//! Private immutable staged calculation kernel backed by orthogonal `ModStore`.
//!
//! Pipeline order (strictly forward; downstream stages never mutate upstream):
//! `Resolve -> ActorInputs -> Survival(+StatSnapshot) -> HandHits([min,max]) -> Rates -> Ailments -> Minion`

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

const WITHER_LIMIT: f64 = 10.;
pub(crate) const CRITICAL_WEAKNESS_LIMIT: f64 = 10.;

mod spirit;
pub use spirit::{
    ReservationBreakdown, ReservationIssue, ReservationLink, ReservationProblem,
    ReservationResource, ReservationWaiver, SpiritBudget, SpiritCost, SpiritStatus,
};
mod action;
use action::{ActionMode, ActionPass, PlayerAction};
pub use action::{AttackSample, BarrageComparison};
mod actors;
mod ailments;
pub(crate) mod buffs;
mod charges;
mod flasks;
mod hit;
pub use flasks::{CharmEvent, FlaskReport};
pub(crate) use hit::apply_conversion_and_gain;
pub use hit::{HitStageBound, HitStageTrace};
mod minions;
mod mod_store;
mod projectiles;
mod relevant;
mod skill;
pub(crate) use skill::SkillCosts;
mod survival;

pub(crate) use actors::{
    ActorInputs, LocalWeaponMods, SettledWeapon, has_puppet_consumer, weapon_context,
};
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

#[inline]
pub(super) fn is_pos_finite(v: f64) -> bool {
    v.is_finite() && v > 0.
}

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

fn is_zero_u16(v: &u16) -> bool {
    *v == 0
}

/// Standalone banner copy that coexists with an `EnduringLegacy` copy of the same banner.
/// When `BannerPlanted` is active, Core switches the banner to this copy before `gem_bonuses`
/// so level, quality, corruption, and effective supports stay isolated from the meta host.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StandaloneBanner {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<u16>,
    #[serde(skip_serializing_if = "is_zero_u16")]
    pub quality: u16,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub corrupted: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub supports: Vec<String>,
    /// Enabled active skill IDs in the standalone socket group when it has > 1 active skill.
    /// Normalized and cleared by Core (`GroupRpn`) before evaluation or export.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub group_actives: Vec<String>,
}

impl StandaloneBanner {
    pub fn new(level: u16, quality: u16, corrupted: bool, supports: Vec<String>) -> Self {
        Self {
            level: Some(level),
            quality,
            corrupted,
            supports,
            group_actives: Vec::new(),
        }
    }

    pub fn is_legacy(&self) -> bool {
        self == &Self::default()
    }
}

fn serialize_standalone_banners<S>(
    map: &BTreeMap<String, StandaloneBanner>,
    serializer: S,
) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    if map.is_empty() || map.values().all(|s| s.level.is_some_and(|lv| lv > 0)) {
        return map.serialize(serializer);
    }
    if map.values().all(StandaloneBanner::is_legacy) {
        return serializer.collect_seq(map.keys());
    }
    Err(serde::ser::Error::custom(
        "incomplete standalone banner data",
    ))
}

fn deserialize_standalone_banners<'de, D>(
    deserializer: D,
) -> Result<BTreeMap<String, StandaloneBanner>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    struct Visitor;
    impl<'de> serde::de::Visitor<'de> for Visitor {
        type Value = BTreeMap<String, StandaloneBanner>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a map of standalone banner specs or a legacy array of banner IDs")
        }

        fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
        where
            A: serde::de::SeqAccess<'de>,
        {
            let mut out = BTreeMap::new();
            while let Some(id) = seq.next_element::<String>()? {
                out.insert(id, StandaloneBanner::default());
            }
            Ok(out)
        }

        fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
        where
            A: serde::de::MapAccess<'de>,
        {
            let mut out = BTreeMap::new();
            while let Some((id, spec)) = map.next_entry::<String, StandaloneBanner>()? {
                if spec.level.unwrap_or_default() == 0 || out.insert(id, spec).is_some() {
                    return Err(serde::de::Error::custom(
                        "expected a unique banner with a level",
                    ));
                }
            }
            Ok(out)
        }
    }
    deserializer.deserialize_any(Visitor)
}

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
    /// True when the selected main skill shares an ID with `meta_links` but lives in a separate
    /// socket group without that meta host (e.g. a standalone self-cast curse alongside Blasphemy).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skill_detached_from_meta: bool,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub corrupted_buffs: BTreeSet<String>,
    pub skill_set_index: u8,
    pub linked_supports: Vec<String>,
    pub linked_support_levels: Vec<(String, u16)>,
    /// Resolved from the selected socket group, never from other copies of the skill.
    #[serde(skip)]
    pub skill_executor: Option<crate::SkillExecutor>,
    /// GroupRpn consumes these IDs except where an embedded action needs
    /// its ordered socket context for subsequent session evaluations.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub linked_group_actives: Vec<String>,
    /// Enabled active gems `(skill_id, level, corrupted)` in the main socket group in group order.
    /// Used by Core to resolve authoritative multi-active support-grant hosts and cleared on normalization.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub linked_group_active_gems: Vec<(String, u8, bool)>,
    /// All enabled supports and levels in a multi-active main socket group before `GroupRpn`
    /// filtering. Consumed by `Session` for incremental link updates and cleared on normalization.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub linked_group_supports: Vec<(String, u16)>,
    /// Resolved meta-totem container hosting the active main skill in the same socket group
    /// (e.g. `MetaMortarCannonPlayer` for `ExplosiveGrenadePlayer`), captured before
    /// `normalize_linked_group_links` clears transient `linked_group_actives`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta_totem_host: Option<String>,
    /// Socketed child effect -> owning meta gem and its level.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub meta_links: BTreeMap<String, (String, u16)>,
    /// Standalone banner copies that also appear in `meta_links`; when `BannerPlanted` is active,
    /// each standalone copy supersedes Enduring Legacy's hosted copy with its own stats and links.
    /// Deserializes legacy `["BannerId"]` arrays as bare legacy entries for backward compatibility.
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        serialize_with = "serialize_standalone_banners",
        deserialize_with = "deserialize_standalone_banners"
    )]
    pub standalone_banners: BTreeMap<String, StandaloneBanner>,
    pub active_buffs: Vec<(String, u16)>,
    pub active_buff_qualities: Vec<(String, u16)>,
    /// Secondary supports linked to active persistent buffs / auras / curses `(buff_effect_id, support_effect_id)`.
    pub active_buff_supports: Vec<(String, String)>,
    /// Enabled active skill IDs per buff socket group when it has > 1 active skill.
    /// Normalized and cleared by Core (`GroupRpn`) before evaluation or export.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub buff_group_actives: BTreeMap<String, Vec<String>>,
    /// Indexed duplicate groups that need native support eligibility before comparing sources.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub duplicate_buff_groups: BTreeMap<String, Vec<(u32, crate::build_document::SkillGroup)>>,
    /// Equipped Squire weapons (`Squire Weapon 1` / `Squire Weapon 2`) fed into the Squire minion actor.
    pub squire_weapons: Vec<WeaponSpec>,
    /// True when `SquireCompanionPlayer` or Squire equipment is present on the build.
    pub has_squire: bool,
    pub skill_base_multiplier: Option<f64>,
    pub skill_attack_speed_multiplier: Option<f64>,
    pub skill_added_attack_time_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_minimum_use_time_ms: Option<f64>,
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
    /// Diagnostic context for the projected groups. Switching sets requires
    /// reprojection of equipment, passives and skills together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reservation_sets: Option<crate::WeaponSetSelection>,
    /// Active groups and socketed owners that reserve across weapon sets.
    /// Older flat builds have no such projection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reservation_groups: Option<Vec<crate::build_document::SkillGroup>>,
    /// An unindexed session patch matched several copies of a reserving owner.
    #[serde(skip)]
    pub ambiguous_reservations: BTreeSet<String>,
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
    /// Power, Frenzy, Endurance. A selected limit supersedes any legacy count.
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
            matches!(slot, SlotKind::Shield | SlotKind::WeaponOff)
                && crate::resolve::equipment::item_category(id)
                    == Some(crate::resolve::equipment::ItemCategory::Shield)
        })
    }

    pub(crate) fn proxy_skill(&self) -> bool {
        matches!(
            self.skill_executor,
            Some(crate::SkillExecutor::Clone | crate::SkillExecutor::Companion)
        )
    }

    pub(crate) fn can_hit(&self) -> bool {
        !self.deals_no_hit_damage && !self.deals_no_damage
    }

    /// True when the selected main skill is directly hosted by its `meta_links` owner.
    pub(crate) fn is_main_meta_child(&self) -> bool {
        self.skill_parent.is_none()
            && !self.skill_detached_from_meta
            && self
                .skill_level
                .as_ref()
                .is_some_and(|(id, _)| self.meta_links.contains_key(id))
    }

    /// True when the selected main skill is explicitly detached from an active `meta_links` owner.
    pub(crate) fn is_detached_from_meta(&self) -> bool {
        self.skill_detached_from_meta
            && self.skill_parent.is_none()
            && self
                .skill_level
                .as_ref()
                .is_some_and(|(id, _)| self.meta_links.contains_key(id))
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
            skill_detached_from_meta: false,
            corrupted_buffs: BTreeSet::new(),
            skill_set_index: 0,
            linked_supports: Vec::new(),
            linked_support_levels: Vec::new(),
            skill_executor: None,
            linked_group_actives: Vec::new(),
            linked_group_active_gems: Vec::new(),
            linked_group_supports: Vec::new(),
            meta_totem_host: None,
            meta_links: BTreeMap::new(),
            standalone_banners: BTreeMap::new(),
            active_buffs: Vec::new(),
            active_buff_qualities: Vec::new(),
            active_buff_supports: Vec::new(),
            buff_group_actives: BTreeMap::new(),
            duplicate_buff_groups: BTreeMap::new(),
            squire_weapons: Vec::new(),
            has_squire: false,
            skill_base_multiplier: None,
            skill_attack_speed_multiplier: None,
            skill_added_attack_time_ms: None,
            skill_minimum_use_time_ms: None,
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
            reservation_groups: None,
            reservation_sets: None,
            ambiguous_reservations: BTreeSet::new(),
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
pub(super) const PKT_REJECTED: u8 = 16;
// Linked, local or coupled rolls cannot be dismissed for lacking a single target.
const PKT_GLOBAL_ROLL: u8 = 32;

#[derive(Debug, Clone)]
pub(crate) struct ResolvedBuild {
    pub(super) effects: Vec<(SlotKind, u8, usize, BoundEffect)>,
    pub post_hit: Vec<PluginId>,
    pub action: Option<Action>,
    pub ambrosia: Option<(f64, f64)>,
    pub limit: Option<f64>,
    pub pack_order: Option<PackOrder>,
    pub shade: Option<Shade>,
    pub(super) revival: Option<RevivalSource>,
    minion_death_delay: Option<f64>,
    pub(super) charm_slots: f64,
    pub(super) charge_types: TagMask,
    pub(super) regulation: bool,
    pub(super) required_vars: BTreeSet<ScenarioVar>,
    pub(super) buff_conds: BTreeSet<ConditionKey>,
    pub(super) buff_vars: BTreeSet<ScenarioVar>,
    pub active_skill_stats: BTreeMap<String, (f64, StatOrigin)>,
    pub coverage_gate: CoverageGate,
}

impl ResolvedBuild {
    /// Only a hit that can receive the gain needs an observed amount. The cost uses max mana.
    fn check_mana_gains(
        &mut self,
        ctx: TagMask,
        buffs: &[buffs::BuffInput],
        snap: &mut StatSnapshot,
    ) {
        for (_, flags, _, bound) in &self.effects {
            let EffectOp::ConvertOrGain {
                req,
                exc,
                tags,
                expr,
                ..
            } = &bound.op
            else {
                continue;
            };
            if flags & PKT_REJECTED != 0
                || !tags.iter().any(|tag| {
                    matches!(
                        tag,
                        ModTag::PerStat {
                            stat: crate::StatRef::CurrentMana,
                            ..
                        }
                    )
                })
            {
                continue;
            }
            let selected = ctx.matches(*req, *exc);
            if !selected && !buffs.iter().any(|b| b.hit_matches(*req, *exc)) {
                continue;
            }
            if snap.max_mana > 0. && !snap.vars.contains_key(&ScenarioVar::CurrentMana) {
                self.coverage_gate
                    .reject(bound, &ScenarioVar::MissingManaPct.missing());
                continue;
            }
            if selected
                && let Some(base) = expr.eval(&bound.slot_values, |v| snap.var(v))
                && let Some(gain) = eval_tags(base, tags, snap)
            {
                *snap
                    .skill_use
                    .entry("pact_fire_gain_pct".into())
                    .or_default() += gain;
            }
        }
    }

    pub(super) fn has_main_frenzy_var_effect(&self) -> bool {
        self.effects.iter().any(|(_, flags, _, bound)| {
            flags & PKT_SKILL_SRC != 0
                && matches!(&bound.op, EffectOp::Mod { tags, .. } if mod_store::uses_frenzy_on_use(tags))
        })
    }
}

#[derive(Debug, Clone)]
pub(crate) struct AddedRangeEntry {
    pub actor: TargetSel,
    pub skill_only: bool,
    pub req: TagMask,
    pub exc: TagMask,
    pub element: DamageType,
    pub min: f64,
    pub max: f64,
    pub tags: Vec<ModTag>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct HandHits {
    pub skill_ctx: TagMask,
    pub hands: Vec<HandHit>,
    pub breakdown: Vec<HitBreakdown>,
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
    pub local_ignite_spread_dm: f64,
    pub always_ignite: bool,
    pub ignore_poison_cap: bool,
    pub base_poison_dps: f64,
}

/// One player hit in damage type order, before applying action frequency.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HitBreakdown {
    pub slot: SlotKind,
    /// Primary hit only. Omitted on older reports or if any stage is non-finite.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_hit_stages: Option<HitStageTrace>,
    /// Both arrays include the selected critical averaging policy and exclude misses.
    pub before_mitigation: [f64; 5],
    pub after_mitigation: [f64; 5],
    pub hit_chance: f64,
    /// Expected damage including misses, for the first hit and the whole sequence.
    pub average_hit: f64,
    pub sequence_damage: f64,
}

impl HitBreakdown {
    fn new(hand: &HandHit, stages: HitStageTrace) -> Self {
        Self {
            slot: hand.slot,
            first_hit_stages: stages.is_finite().then_some(stages),
            before_mitigation: hand.hit.damaging_hit,
            after_mitigation: hand.hit.dealt.by_type(),
            hit_chance: hand.hit.hit_chance,
            average_hit: hand.hit.avg_hit,
            sequence_damage: hand.sequence_damage,
        }
    }
}

/// Origin or limiting condition of the selected skill's activation rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriggerStatus {
    Observed,
    Scheduled,
    Energy,
    Missing,
    Inhibited,
    InsufficientCapacity,
    InvalidGroup,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Rates {
    pub trigger_status: Option<TriggerStatus>,
    empowered_attack_ms: Option<f64>,
    pub combined_aps: f64,
    pub hand_aps: f64,
    hand_hit_rate: f64,
    channel_release: bool,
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
    ignite_application: (DamageType, f64, f64),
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
    pub reservation_owner: Option<crate::resolve::reservation::ReservationOwner>,
    pub barrage_comparison: Option<BarrageComparison>,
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

impl Rates {
    fn damage_per_second(&self, hits: impl Iterator<Item = f64>) -> f64 {
        hits.sum::<f64>() * self.hand_hit_rate
    }
}

pub(crate) fn area_radius(base_dm: f64, area: f64) -> f64 {
    (base_dm * (area.sqrt() * 100.).floor() / 100.).floor() / 10.
}

fn init_snapshot(
    build: &BuildSpec,
    pack: Option<&crate::GamePack>,
    skills: &crate::resolve::SkillInputs,
    ctx: TagMask,
    gate: &mut CoverageGate,
) -> StatSnapshot {
    let mut initial = StatSnapshot::from_build(build, pack);
    if skills.is_detonation_hit
        || (pack.is_none()
            && crate::resolve::has_ci(&build.active_skill_types, "DetonatesAfterTime")
            && build.hit_context(ctx).matches(TagMask::AREA, TagMask::SLAM))
    {
        initial.conditions.insert(ConditionKey::DetonationHit);
    }
    if skills.buffs.iter().filter(|b| b.offering.is_some()).count() >= 2 {
        initial
            .conditions
            .insert(ConditionKey::TwoDifferentActiveOfferings);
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
        &mut gate.unsupported,
    );
    buffs::remnants::validate(&skills.buffs, &mut initial, &mut gate.unsupported);
    if initial.vars.contains_key(&ScenarioVar::ConfluxElement)
        && !skills.buffs.iter().any(|b| b.local.conflux.is_some())
    {
        gate.unsupported.log0(
            "scenario",
            crate::resolve::CONFLUX_DAMAGE,
            "missing_buff_source",
        );
    }
    initial
}

#[derive(Clone, Copy)]
struct PipelineCtx<'a> {
    build: &'a BuildSpec,
    pack: Option<&'a crate::GamePack>,
    ctx: TagMask,
}

fn settle_post_survival_bonuses(
    pctx: PipelineCtx<'_>,
    resolved: &mut ResolvedBuild,
    actors: &ActorInputs,
    snap: &mut StatSnapshot,
    flasks: &[FlaskReport],
    skill_use: &mut BTreeMap<String, f64>,
) {
    let p = actors.mods.view(TargetSel::Player, snap);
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
    if !snap.inhibited {
        flasks::apply_ambrosia(
            resolved.ambrosia,
            flasks,
            pctx.pack,
            snap,
            skill_use,
            &mut resolved.coverage_gate,
        );
    }
    if let Some(delay) = resolved.minion_death_delay {
        skill_use.insert("minion_death_delay_seconds".into(), delay);
    }
    if matches!(resolved.revival, Some(RevivalSource::Active))
        && let Some(seconds) = actors.mods.view(TargetSel::Minion, snap).first_revive()
    {
        skill_use.insert(
            "minion_first_revive".into(),
            seconds + resolved.minion_death_delay.unwrap_or_default(),
        );
    }
    actors
        .mods
        .view(TargetSel::AlliesInPresence, snap)
        .presence_grants(pctx.build.ally_armour, skill_use);
    snap.exposures = actors.mods.view(TargetSel::Player, snap).exposures(
        pctx.ctx,
        pctx.build.scenario.enemy_exposures,
        None,
        |name, v| {
            skill_use.insert(name.into(), v);
        },
    );
}

fn settle_combo_spent(
    actors: &ActorInputs,
    snap: &mut StatSnapshot,
    ctx: TagMask,
    skill_use: &mut BTreeMap<String, f64>,
) {
    if !ctx.matches(TagMask::COMBO, TagMask::NONE) {
        return;
    }
    let p = actors.mods.view(TargetSel::Player, snap);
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

fn barrageable(build: &BuildSpec, ctx: TagMask) -> bool {
    let has = |name| crate::resolve::has_ci(&build.active_skill_types, name);
    has("Barrageable")
        && ctx.matches(TagMask::ATTACK, TagMask::INDIRECT)
        && (ctx.matches(TagMask::BOW, TagMask::NONE) || (has("Spear") && has("Projectile")))
}

fn settle_barrage_and_ash(
    build: &BuildSpec,
    actors: &ActorInputs,
    snap: &mut StatSnapshot,
    ctx: TagMask,
    apply_barrage: bool,
) {
    snap.barrage_repeats = if apply_barrage && barrageable(build, ctx) {
        let p = actors.mods.view(TargetSel::Player, snap);
        (p.base(ModKey::BarrageRepeats, ctx) + snap.barrage_repeats).max(0.)
    } else {
        0.
    };
    let all_exerted = ctx.matches(TagMask::ATTACK, TagMask::NONE)
        && actors
            .mods
            .view(TargetSel::Player, snap)
            .flag(FlagId::AllAttacksExerted, TagMask::NONE);
    if snap.barrage_repeats > 0. || all_exerted {
        snap.conditions.insert(ConditionKey::EmpoweredAttack);
    }
    if build.can_hit() && !snap.inhibited {
        let ash = actors
            .mods
            .view(TargetSel::Player, snap)
            .base(ModKey::CoverInAshDuration, ctx);
        if ash > 0. && snap.after_hit(ash * snap.debuff_duration) {
            snap.conditions.insert(ConditionKey::EnemyCoveredInAsh);
        }
    }
}

fn settle_impact(
    build: &BuildSpec,
    actors: &ActorInputs,
    snap: &StatSnapshot,
    ctx: TagMask,
    skill_use: &mut BTreeMap<String, f64>,
    gate: &mut CoverageGate,
) -> projectiles::Impact {
    let player = actors.mods.view(TargetSel::Player, snap);
    let hands = actors.attack_hands();
    let has_local_chain = build.spell_base.is_none()
        && build.attack_base.is_none()
        && ctx.matches(TagMask::ATTACK | TagMask::PROJECTILE, TagMask::NONE)
        && hands.iter().any(|w| w.lw.attack_chain_chance != 0.);
    if !has_local_chain {
        return player.impact(ctx, &build.scenario, skill_use, gate);
    }
    let mut primary = None;
    let mut impossible = false;
    for w in hands {
        let hand_ctx = build_skill_ctx(build, Some(w.slot));
        let mut row = BTreeMap::new();
        let mut hand_gate = CoverageGate::default();
        let impact = player
            .with_local_chain_chance(w.lw.attack_chain_chance)
            .impact(hand_ctx, &build.scenario, &mut row, &mut hand_gate);
        impossible |= !hand_gate.unsupported.is_empty();
        if w.slot == SlotKind::WeaponOff && hands.len() > 1 {
            if let Some(chain) = row.get("chain_chance_pct").copied() {
                skill_use.insert("off_hand_chain_chance_pct".into(), chain);
            }
        } else {
            skill_use.extend(row);
            primary = Some(impact);
        }
    }
    if impossible {
        gate.unsupported
            .log0("scenario", "projectile", "impossible_projectile_path");
    }
    primary.unwrap_or_default()
}

fn settle_pre_hit_state(
    pctx: PipelineCtx<'_>,
    resolved: &mut ResolvedBuild,
    actors: &ActorInputs,
    snap: &mut StatSnapshot,
    flasks: &mut [FlaskReport],
    skill_use: &mut BTreeMap<String, f64>,
    apply_barrage: bool,
) -> Option<f64> {
    let (build, ctx) = (pctx.build, pctx.ctx);
    if let Some(Action::Flame(_)) = resolved.action {
        let n = snap.var(ScenarioVar::SacrificialFlames);
        snap.vars.insert(ScenarioVar::SacrificialFlames, n + 1.);
    }
    settle_combo_spent(actors, snap, ctx, skill_use);
    snap.consume_charges(
        &actors.mods,
        ctx,
        &build.active_skill_types,
        resolved,
        skill_use,
    );
    let uses_weapon = build.spell_base.is_none() && actors.attack_base.is_none();
    snap.ancestral_boost(
        actors,
        uses_weapon,
        ctx,
        &build.active_skill_types,
        skill_use,
    );
    snap.vampiric_boost(
        actors,
        uses_weapon,
        ctx,
        &build.active_skill_types,
        skill_use,
    );
    settle_barrage_and_ash(build, actors, snap, ctx, apply_barrage);

    let player = actors.mods.view(TargetSel::Player, snap);
    player.event_rewards(ctx, build, skill_use);
    if let Some((id, _)) = &build.skill_level {
        player.kill_charges(id, flasks, skill_use);
    }
    snap.impact = settle_impact(
        build,
        actors,
        snap,
        ctx,
        skill_use,
        &mut resolved.coverage_gate,
    );

    let stage_limit = match resolved.action {
        Some(Action::StagedProjectile([base, per, _])) => {
            // Only deterministic projectile modifiers change a known stage ceiling.
            let p = actors.mods.view(TargetSel::Player, snap);
            Some(
                (p.eval(ModKey::ExtraProjectiles, ctx, base / per) * per)
                    .floor()
                    .max(0.),
            )
        }
        Some(Action::Flameblast([max_stages, _])) => Some(max_stages),
        _ => None,
    };
    if let Some(limit) = stage_limit {
        skill_use.insert("channel_stage_limit".into(), limit);
        if let Some(count) = snap.count(ScenarioVar::ChannelStages) {
            let stages = count.min(limit);
            snap.vars.insert(ScenarioVar::ChannelStages, stages);
            skill_use.insert("channel_stages".into(), stages);
        }
    }
    let rage_left = snap.check_requirements(&actors.mods);
    let player = actors.mods.view(TargetSel::Player, snap);
    if let Some(limit) = resolved.limit
        && ctx.matches(TagMask::SLAM | TagMask::FISSURE, TagMask::NONE)
        && let Some(&raw) = snap.vars.get(&ScenarioVar::EarthenPillars)
    {
        let skill_tags = ctx | skill_elem_mask(&build.active_skill_types);
        let max_pillars = player.skill_limit(skill_tags, limit);
        snap.vars.insert(
            ScenarioVar::EarthenPillars,
            raw.floor().clamp(0., max_pillars),
        );
    }
    let player = actors.mods.view(TargetSel::Player, snap);
    let det_base = player.base(ModKey::DetonationTime, ctx);
    if det_base > 0. {
        snap.detonation_time = det_base * player.mult(ModKey::DetonationTime, ctx);
        if snap.detonation_time > 0. {
            skill_use.insert("detonation_time_seconds".into(), snap.detonation_time);
        }
    }
    rage_left
}

fn compute_melee_range(
    build: &BuildSpec,
    actors: &ActorInputs,
    player: ModView<'_>,
    ctx: TagMask,
    skill_use: &mut BTreeMap<String, f64>,
) -> f64 {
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
    melee_range
}

fn report_melee_splash(
    pctx: PipelineCtx<'_>,
    actors: &ActorInputs,
    snap: &StatSnapshot,
    hits: &HandHits,
    rates: &Rates,
    (hit_dps, scale): (f64, f64),
    skill_use: &mut BTreeMap<String, f64>,
) {
    let (build, ctx) = (pctx.build, pctx.ctx);
    let player = actors.mods.view(TargetSel::Player, snap);
    if !player.flag(FlagId::MeleeSplash, ctx)
        || build.spell_base.is_some()
        || ctx.intersects(TagMask::BOW | TagMask::CROSSBOW)
        || !build.can_hit()
    {
        return;
    }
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
            let damage = build.hit_context(build_skill_ctx(build, Some(w.slot))) | TagMask::AREA;
            resolve_5elem_hit(build, actors, snap, w, (damage, scale), None, None).avg_hit
        }))
    };
    skill_use.insert("splash_secondary_dps".into(), dps * targets);
}

fn finalize_combined_dps(
    build: &BuildSpec,
    hits: &HandHits,
    player: ModView<'_>,
    hit_dps: f64,
    ailments: &AilmentsDot,
    skill_use: &mut BTreeMap<String, f64>,
    gate: &mut CoverageGate,
) -> f64 {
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
        let threshold = (player.snap.base_cull_threshold()
            * player.mult(ModKey::CullThreshold, skill_ctx))
        .clamp(0., 100.);
        skill_use.insert("cull_threshold_pct".into(), threshold);
        if cull * threshold < 100. {
            raw_dps /= 1. - cull * threshold / 100.;
        } else {
            gate.unsupported
                .log0("calc", "cull_threshold", "invalid_cull_threshold");
        }
    }
    if raw_dps.is_finite() {
        raw_dps
    } else {
        gate.unsupported
            .log0("calc", "combined_dps", "non_finite_metric");
        0.0
    }
}

pub(crate) fn evaluate_pipeline(
    build: &BuildSpec,
    registry: &BindingRegistry,
    pack: Option<&crate::GamePack>,
    mut skills: crate::resolve::SkillInputs,
    trace_hits: bool,
) -> StageOutputs {
    let (mut flasks, conflicts) = flasks::equipped(build, pack);
    let mut resolved = stage1_resolve(build, registry, pack, &mut flasks, &mut skills.buffs);
    resolved.coverage_gate.unsupported.extend(conflicts);

    let ctx = build_skill_ctx(build, None);
    let pctx = PipelineCtx { build, pack, ctx };
    let mut initial = init_snapshot(build, pack, &skills, ctx, &mut resolved.coverage_gate);
    // Reuse validated equipment so flasks and ambiguous charm slots cannot grant life.
    initial.equipped_charms = flasks
        .iter()
        .filter(|f| f.slot == SlotKind::Charm)
        .count()
        .min(6) as f64;
    // A charm still occupies its slot when its rolls cannot be attributed.
    let occupied = build
        .equipped_bases
        .iter()
        .filter(|(slot, id)| {
            *slot == SlotKind::Charm
                && pack.is_none_or(|p| {
                    p.base_item(id)
                        .is_some_and(|b| crate::resolve::base_fits_slot(*slot, b))
                })
        })
        .count();
    initial.empty_charm_slots = (resolved.charm_slots.clamp(0., 6.) - occupied as f64).max(0.);
    let actors = actors::stage2_actor_inputs(
        build,
        &mut resolved,
        registry,
        pack,
        &flasks,
        ctx,
        &initial,
        &skills.buffs,
        skills.aura_eff,
        skills.tactician_buff.as_deref(),
    );
    initial.select_max_charges(&actors.mods, build.use_max_charges);
    if let Some(hand) = actors
        .settled_weapons
        .iter()
        .find(|w| w.slot == SlotKind::WeaponMain)
    {
        initial.main_hand_damage = [hand.base_min, hand.base_max];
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

    if let Some((_, recoup)) = skills.active_companion
        && let Some(redirect) = &survival.companion_redirect
        && build
            .skill_level
            .as_ref()
            .is_some_and(|(id, _)| id == &redirect.skill_id)
    {
        resolved
            .buff_vars
            .insert(ScenarioVar::MissingCompanionLifePct);
        redirect.report(recoup, &mut resolved.coverage_gate, |k, v| {
            snap.skill_use.insert(k.into(), v);
        });
    }
    let buffs = skills.buffs;
    resolved.check_mana_gains(ctx, &buffs, &mut snap);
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
    settle_post_survival_bonuses(
        pctx,
        &mut resolved,
        &actors,
        &mut snap,
        &flasks,
        &mut skill_use,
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

    let skill_tags = ctx | skill_elem_mask(&build.active_skill_types);
    let pass = ActionPass {
        pctx,
        actors: &actors,
        survival: &survival,
        skill_tags,
    };
    // Compare the same socketed setup before Barrage empowers this use. The
    // other sources of EmpoweredAttack and the selected scenario stay intact.
    let ordinary = (trace_hits
        && barrageable(build, ctx)
        && buffs.iter().filter(|b| b.is_barrage()).count() == 1
        && build.can_hit()
        && build.hit_rate_override.is_none()
        && !snap.inhibited)
        .then(|| {
            let mut plain = snap.clone();
            let mut alternate = resolved.clone();
            let action = pass.run(
                &mut alternate,
                &mut plain,
                &mut flasks.clone(),
                &mut skill_use.clone(),
                ActionMode::WithoutBarrage,
            );
            action.sample(&plain, &alternate)
        })
        .flatten();
    let action = pass.run(
        &mut resolved,
        &mut snap,
        &mut flasks,
        &mut skill_use,
        if trace_hits {
            ActionMode::Trace
        } else {
            ActionMode::Selected
        },
    );
    let player = actors.mods.view(TargetSel::Player, &snap);
    let hands_per_use = action.hands_per_use;
    let mut barrage_comparison = None;
    for buff in &buffs {
        let row = buff_stats.get_mut(&buff.id).expect("settled buff");
        let cooldown = buff.timing(player, action.rates.empowered_attack_ms, row);
        if let Some(without) = ordinary
            && buff.is_barrage()
            && player.inhibited_life_cost(row).is_none()
        {
            barrage_comparison = action.barrage(&snap, &resolved, without, &buff.id, cooldown);
        }
    }
    let PlayerAction {
        hits,
        rates,
        usage,
        rage_left,
        ..
    } = action;
    let average =
        std::array::from_fn(|i| hands_per_use * hits.mean(|h| h.dealt.expected(|hit| hit[i]), 0.));
    let thorns_damage = actors.thorns(build, &snap, ctx, &mut skill_use);
    // Chilling fields supply a magnitude without a hit or Freeze buildup.
    player.chill(ctx, build.chill_basis, "", &mut skill_use);
    let main = player.controls(
        ctx,
        average,
        hands_per_use * hits.mean(|h| player.pin_damage(ctx, &h.dealt), 0.),
        build.can_hit() || build.chill_basis > 0.,
        &mut skill_use,
    );
    let mut freeze_buildup = player.buildup(ctx, TagMask::FREEZE);
    let cold = average[DamageType::Cold.idx()];
    if cold > 0. {
        freeze_buildup *= player.contribution(ctx, TagMask::FREEZE, average) / cold;
    }
    ailments::validate_control_sources(
        &resolved.effects,
        main,
        controls,
        &mut resolved.coverage_gate,
    );

    let ailments =
        ailments::compute_ailments_dot(build, &actors, &snap, &hits, &rates, &mut skill_use);
    let break_power = player.base(
        ModKey::Charge(crate::rules::Charge::EndurancePerPowerOnFullArmourBreak),
        TagMask::NONE,
    ) / 100.;
    let has_armour_break = [
        "armour_break_on_hit",
        "main_hand_armour_break_on_hit",
        "off_hand_armour_break_on_hit",
        "armour_break_on_heavy_stun_pct",
        "sand_disk_armour_break",
        "poison_armour_break_per_second",
    ]
    .iter()
    .any(|k| skill_use.get(*k).is_some_and(|&v| v > 0.));
    if break_power > 0.
        && build.can_hit()
        && !player.flag(FlagId::CannotBreakArmour, ctx)
        && has_armour_break
    {
        player.grant_charges(
            TagMask::ENDURANCE,
            break_power,
            "per_power_on_full_armour_break",
            |k, v| *skill_use.entry(k.into()).or_default() += v,
        );
    }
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
    let ready_mult = actors.readied_stance_penalty_mult();
    if let Some(&(base, _)) = resolved.active_skill_stats.get(ACTION_MOVEMENT) {
        let local_mult = if skill_tags.contains(TagMask::READIED_STANCE) {
            ready_mult.unwrap_or(1.)
        } else {
            1.
        };
        skill_use.insert(
            "opening_movement_speed_pct".into(),
            player.opening_speed(skill_tags, survival.movement_speed, base * local_mult),
        );
    }
    if let Some(mult) = ready_mult
        && !skill_tags.contains(TagMask::READIED_STANCE)
        && let Some(stance) = pack.and_then(|p| p.primary_skill_set("ReadiedStancePlayer"))
    {
        skill_use.insert(
            "readied_stance_movement_speed_pct".into(),
            player.opening_speed(
                TagMask::CHANNEL | TagMask::READIED_STANCE,
                survival.movement_speed,
                stance.constant(ACTION_MOVEMENT) * mult,
            ),
        );
    }
    let melee_range = compute_melee_range(build, &actors, player, ctx, &mut skill_use);
    report_melee_splash(
        pctx,
        &actors,
        &snap,
        &hits,
        &rates,
        (hit_dps, scale),
        &mut skill_use,
    );
    let combined_dps = finalize_combined_dps(
        build,
        &hits,
        player,
        hit_dps,
        &ailments,
        &mut skill_use,
        &mut resolved.coverage_gate,
    );
    resolved.coverage_gate.partition_excluded();

    StageOutputs {
        reservation_owner: skills.reservation_owner,
        barrage_comparison,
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

#[derive(Default)]
struct ResolveAcc {
    action: Option<Action>,
    ambrosia: Option<(f64, f64)>,
    limit: Option<f64>,
    pack_order: Option<PackOrder>,
    shade: Option<Shade>,
    revival: Option<RevivalSource>,
    minion_death_delay: Option<f64>,
    charm_slots: f64,
}

#[derive(Clone, Copy)]
struct LocalBind<'a> {
    build: &'a BuildSpec,
    pack: Option<&'a crate::GamePack>,
    pkt: &'a SourcePacket,
    slot: SlotKind,
    pkt_flags: u8,
    count: Option<&'a str>,
    item: Option<usize>,
    targets_corpses: bool,
}

impl ResolveAcc {
    fn bind_local_stat(
        &mut self,
        ctx: LocalBind<'_>,
        flasks: &mut [flasks::Equipped],
        buffs: &mut [buffs::BuffInput],
        stat: &crate::types::StatSlot,
    ) -> bool {
        if ctx.count == Some(stat.stat_id.as_str()) {
            self.limit = Some(stat.value);
            return true;
        }
        if stat.stat_id == Shade::LIFE
            && ctx.pkt_flags & PKT_ACTIVE != 0
            && let Some(life) = ctx.pkt.unique_value(Shade::LIFE)
            && let Some(source) = Shade::new(&ctx.build.active_skill_types, life)
        {
            self.shade = Some(source);
            return true;
        }
        if stat.stat_id == "support_last_gasp_duration_ms"
            && ctx.pkt_flags & PKT_SKILL_SRC != 0
            && stat.value > 0.
            && ctx.build.minion.as_ref().is_some_and(|m| !m.is_secondary)
        {
            let delay = stat.value / 1000.;
            self.minion_death_delay = Some(self.minion_death_delay.unwrap_or(0.0_f64).max(delay));
            if let Some(b) = buffs.iter_mut().find(|b| b.is_active_pack(ctx.build)) {
                b.local.death_delay = b.local.death_delay.max(delay);
            }
            return true;
        }
        if stat.stat_id == "is_resummoning_minion"
            && stat.value == 1.
            && ctx.pkt_flags & PKT_ACTIVE != 0
            && ["CreatesMinion", "Persistent"]
                .iter()
                .all(|t| crate::resolve::has_ci(&ctx.build.active_skill_types, t))
        {
            self.revival = Some(RevivalSource::Active);
            return true;
        }
        if stat.stat_id == PACKLEADER
            && stat.value == 1.
            && ctx.slot == SlotKind::Armour
            && ctx.pkt_flags == PKT_PLAYER
            && self.pack_order.is_none()
            && (buffs.iter().any(|b| b.pack.is_some())
                || ctx
                    .build
                    .minion
                    .as_ref()
                    .is_some_and(|m| m.is_companion(ctx.build)))
            && let Some(order) = ctx
                .pack
                .and_then(|p| PackOrder::from_item(p, &ctx.build.scenario))
        {
            self.pack_order = Some(order);
            return true;
        }
        let charm_slot_ok = match stat.stat_id.as_str() {
            "num_charm_slots" => ctx.pkt_flags & (PKT_PLAYER | PKT_SKILL_SRC) == PKT_PLAYER,
            "local_charm_slots" | "local_additional_charm_slots" => {
                ctx.pkt_flags & (PKT_PLAYER | PKT_SKILL_SRC) == PKT_PLAYER
                    && mod_store::is_belt_packet(ctx.pkt, ctx.slot, ctx.pack.is_some())
            }
            _ => false,
        };
        if charm_slot_ok {
            self.charm_slots += stat.value;
            return true;
        }
        ctx.pkt_flags & PKT_PLAYER != 0
            && (ctx.item.is_some_and(|i| flasks[i].bind(stat))
                || flasks::bind_use(flasks, stat, ctx.targets_corpses)
                || buffs.iter_mut().any(|b| b.bind_global(stat)))
    }

    fn bind_plugin_effect(
        &mut self,
        build: &BuildSpec,
        pkt_flags: u8,
        id: PluginId,
        stage: StageId,
        eff: &BoundEffect,
        post_hit: &mut Vec<PluginId>,
    ) -> bool {
        if stage == StageId::PostHit && id == PluginId::DarkEffigyTargetCount {
            post_hit.push(id);
            return true;
        }
        if stage == StageId::PostPools
            && id == PluginId::Ambrosia
            && self.ambrosia.is_none()
            && let Some(amb) = bind_ambrosia(build, pkt_flags, &eff.slot_values)
        {
            self.ambrosia = Some(amb);
            return true;
        }
        if stage == StageId::PostPools
            && pkt_flags & PKT_ACTIVE != 0
            && self.action.is_none()
            && let Some(bound) = Action::bind(id, &eff.slot_values)
        {
            if matches!(bound, Action::StagedProjectile(_))
                && !build_skill_ctx(build, None)
                    .contains(TagMask::CHANNEL | TagMask::PROJECTILE_NUMBER)
            {
                return false;
            }
            if matches!(bound, Action::Flameblast(_))
                && (!build_skill_ctx(build, None).contains(TagMask::CHANNEL)
                    || !crate::resolve::has_ci(&build.active_skill_types, "GainsStages"))
            {
                return false;
            }
            if matches!(bound, Action::EmberFusillade(_))
                && !build_skill_ctx(build, None).contains(TagMask::SPELL | TagMask::PROJECTILE)
            {
                return false;
            }
            self.action = Some(bound);
            return true;
        }
        false
    }
}

fn initial_revival_source(
    build: &BuildSpec,
    pack: Option<&crate::GamePack>,
    buffs: &[buffs::BuffInput],
) -> Option<RevivalSource> {
    if (build.has_squire || build.minion.as_ref().is_some_and(|m| m.is_squire))
        && pack
            .and_then(|p| p.primary_skill_set("SquireCompanionPlayer"))
            .is_some_and(|set| crate::resolve::has_ci(&set.implicit_stats, "is_resummoning_minion"))
    {
        return Some(RevivalSource::Active);
    }
    if buffs.iter().any(|b| b.pack.is_some()) {
        return Some(RevivalSource::Pack);
    }
    // A non-selected, enabled summon still uses the shared revival timer (even when the selected
    // active skill summons a separate non-reviving minion like Unearth or Ravenous Swarm).
    let pack = pack?;
    let revives = |set: &crate::SkillStatSetRecord| {
        !set.is_support
            && set.pack_member.is_none()
            && crate::resolve::has_ci(&set.implicit_stats, "is_resummoning_minion")
            && crate::resolve::has_ci(&set.skill_types, "Persistent")
            && (crate::resolve::has_ci(&set.skill_types, "CreatesMinion")
                || crate::resolve::has_ci(&set.skill_types, "CreatesCompanion"))
    };
    build
        .socketed_skills
        .iter()
        .filter_map(|id| pack.primary_skill_set(id))
        .any(revives)
        .then_some(RevivalSource::Active)
}

/// Truncates a scaled stat toward zero while preserving exact integer boundaries perturbed
/// downward by binary floating-point rounding (e.g. `25.0 * 1.16 = 28.999999999999996`).
pub(crate) fn trunc_scaled(val: f64) -> f64 {
    (val + val.signum() * 1e-9 * val.abs().max(1.0)).trunc()
}

pub(crate) fn non_support_packet_flags(is_squire_minion: bool, pkt: &SourcePacket) -> u8 {
    let flag = |on, f| if on { f } else { 0 };
    if pkt.instance_id.is_squire() {
        flag(is_squire_minion, PKT_MINION)
    } else {
        PKT_PLAYER
            | flag(
                matches!(pkt.domain, SourceDomain::Skill { .. }),
                PKT_SKILL_SRC,
            )
    }
}

pub(crate) fn default_packet_flags(build: &BuildSpec, is_sup: bool, pkt: &SourcePacket) -> u8 {
    let flag = |on, f| if on { f } else { 0 };
    if is_sup {
        PKT_SKILL_SRC
            | flag(!build.deals_no_damage, PKT_PLAYER)
            | flag(
                build.minion.as_ref().is_some_and(|m| !m.is_secondary),
                PKT_MINION,
            )
    } else {
        non_support_packet_flags(build.minion.as_ref().is_some_and(|m| m.is_squire), pkt)
    }
}

fn expand_wildwood(
    slot: SlotKind,
    pkt_flags: u8,
    empowered: bool,
    pkt: &SourcePacket,
    pack: Option<&crate::GamePack>,
    flasks: &[flasks::Equipped],
) -> Option<SourcePacket> {
    if slot != SlotKind::Armour || pkt_flags != PKT_PLAYER || empowered {
        return None;
    }
    let charms = flasks
        .iter()
        .filter(|f| f.slot == SlotKind::Charm)
        .map(|f| (f.id, f.charm.and_then(|c| c.unique)));
    pack.and_then(|p| crate::plugins::wildwood::expand(pkt, p, charms))
}

fn bind_ambrosia(
    build: &BuildSpec,
    pkt_flags: u8,
    slots: &[crate::types::StatSlot],
) -> Option<(f64, f64)> {
    let eligible = pkt_flags & PKT_SKILL_SRC != 0
        && pkt_flags & PKT_PLAYER != 0
        && !build.deals_no_damage
        && crate::resolve::has_ci(&build.active_skill_types, "Hit")
        && build.trigger_group.is_none()
        && !["UsedByProxy", "Triggered", "Persistent"]
            .iter()
            .any(|t| crate::resolve::has_ci(&build.active_skill_types, t));
    if !eligible {
        return None;
    }
    let [consume, gain] = slots else {
        return None;
    };
    (consume.value > 0. && consume.value <= 100. && gain.value > 0.)
        .then_some((consume.value, gain.value))
}

fn collect_active_skill_stats(build: &BuildSpec) -> BTreeMap<String, (f64, StatOrigin)> {
    let mut stats = BTreeMap::new();
    let Some(ss) = &build.skill_set else {
        return stats;
    };
    let ign: BTreeSet<&str> = ss.ignored_stats.iter().map(String::as_str).collect();
    for (k, v) in ss
        .inherited_stats
        .iter()
        .filter(|(k, _)| !ign.contains(k.as_str()))
    {
        stats.insert(k.clone(), (*v, StatOrigin::Inherited));
    }
    for (k, v) in &ss.authored_stats {
        stats.insert(k.clone(), (*v, StatOrigin::Authored));
    }
    stats
}

fn stage1_resolve(
    build: &BuildSpec,
    registry: &BindingRegistry,
    pack: Option<&crate::GamePack>,
    flasks: &mut [flasks::Equipped],
    buffs: &mut [buffs::BuffInput],
) -> ResolvedBuild {
    let targets_corpses =
        crate::resolve::has_ci(&build.active_skill_types, "TargetsDestructibleCorpses");
    let mut acc = ResolveAcc {
        revival: initial_revival_source(build, pack, buffs),
        ..Default::default()
    };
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
    let purple_pickup = build
        .scenario
        .vars
        .get(&ScenarioVar::SecondsSincePurpleFlamePickup)
        .is_some_and(|age| age.is_finite() && *age >= 0.)
        && buffs.iter().any(buffs::BuffInput::has_purple_flame);
    let known = |key: &ScenarioVar| {
        let conditions = &build.scenario.conditions;
        if *key == ScenarioVar::RandomGainElement {
            return matches!(build.scenario.vars.get(key).copied(), Some(1. | 2. | 3.));
        }
        if *key == ScenarioVar::JoltStacks {
            return build
                .scenario
                .vars
                .get(key)
                .is_some_and(|v| (0.0..=6.).contains(v) && v.fract() == 0.);
        }
        if matches!(
            key,
            ScenarioVar::RevivingUndeadMinionTypes | ScenarioVar::ChannelStages
        ) {
            return build
                .scenario
                .vars
                .get(key)
                .is_some_and(|v| *v >= 0. && v.fract() == 0.);
        }
        build.scenario.vars.contains_key(key)
            || match key {
                ScenarioVar::Rage => conditions.contains(&ConditionKey::AtMaxRage),
                ScenarioVar::SecondsSinceRemnantPickup => purple_pickup,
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
        let pkt_flags = build
            .packet_targets
            .get(&pkt.instance_id.0)
            .copied()
            .unwrap_or_else(|| default_packet_flags(build, is_sup, pkt));
        let expanded = expand_wildwood(slot, pkt_flags, empowered, pkt, pack, flasks);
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
        let local_ctx = LocalBind {
            build,
            pack,
            pkt,
            slot,
            pkt_flags,
            count,
            item,
            targets_corpses,
        };
        let (bound, pkt_gate) = registry.bind_with_local(pkt, known, |stat| {
            acc.bind_local_stat(local_ctx, flasks, buffs, stat)
        });
        gate.merge(pkt_gate);
        let resolved_player = pkt_flags == PKT_PLAYER
            && build.skill_hit_tags.is_some()
            && !matches!(pkt.domain, SourceDomain::Skill { .. });
        for (group, independent, eff) in bound {
            let EffectOp::Plugin { id, stage } = eff.op else {
                let flags = if resolved_player && independent {
                    pkt_flags | PKT_GLOBAL_ROLL
                } else {
                    pkt_flags
                };
                effects.push((slot, flags, group, eff));
                continue;
            };
            if !acc.bind_plugin_effect(build, pkt_flags, id, stage, &eff, &mut post_hit) {
                gate.reject(&eff, "invalid_skill_parameters");
            }
        }
    }

    let active_skill_stats = collect_active_skill_stats(build);
    let (mut buff_conds, mut buff_vars) = (BTreeSet::new(), BTreeSet::new());
    for buff in buffs.iter() {
        buff.relevant_inputs(&mut buff_conds, &mut buff_vars);
    }
    let own_charges = skill_charges(build, acc.action);
    ResolvedBuild {
        effects,
        post_hit,
        action: acc.action,
        ambrosia: acc.ambrosia,
        limit: acc.limit,
        pack_order: acc.pack_order,
        shade: acc.shade,
        revival: acc.revival,
        minion_death_delay: acc.minion_death_delay,
        charm_slots: acc.charm_slots,
        charge_types: buffs.iter().fold(own_charges, |k, b| k | b.charge_kind),
        regulation: buffs.iter().any(|b| b.charge_interval.is_some()),
        required_vars,
        buff_conds,
        buff_vars,
        active_skill_stats,
        coverage_gate: gate,
    }
}

pub(super) fn skill_charges(build: &BuildSpec, action: Option<Action>) -> TagMask {
    let mut kinds = action.map_or(TagMask::NONE, Action::charges);
    if crate::resolve::has_ci(&build.active_skill_types, "SkillConsumesFrenzyChargesOnUse") {
        kinds |= TagMask::FRENZY;
    }
    kinds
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
            "CrossbowSkill" | "CrossbowAmmoSkill" => TM::CROSSBOW,
            "Area" => TM::AREA,
            "Channel" => TM::CHANNEL,
            "Cascadable" => TM::CASCADABLE,
            "Unleashable" => TM::REPEATABLE,
            "Triggered" => TM::TRIGGERED,
            "UsedByProxy" => TM::PROXY,
            "Slam" => TM::SLAM,
            "CreatesFissure" => TM::FISSURE,
            "ReadiedStance" => TM::READIED_STANCE,
            "ComboStacking" => TM::COMBO,
            "Orb" => TM::ORB,
            "Storm" => TM::STORM,
            "Plant" => TM::PLANT,
            "Bone" => TM::BONE,
            "Nova" => TM::NOVA,
            "Strike" => TM::STRIKE,
            "Instant" => TM::INSTANT,
            "ActiveBlock" => TM::ACTIVE_BLOCK,
            "CommandsMinions" => TM::COMMAND,
            "ShieldSkill" => TM::SHIELD_SKILL,
            "Warcry" => TM::WARCRY,
            "Minion" => TM::MINION,
            "Offering" => TM::OFFERING,
            "Totem" | "SummonsTotem" | "UsedByTotem" => TM::TOTEM,
            "TotemsAreBallistae" | "SupportedByBallistaTotem" | "SupportedByMortarTotem" => {
                TM::BALLISTA
            }
            "Merging" => TM::MERGING,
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

/// Builds the orthogonal `TagMask` describing the active skill and weapon hand.
pub(super) fn build_skill_ctx(build: &BuildSpec, hand_slot: Option<SlotKind>) -> TagMask {
    use TagMask as TM;
    let mut ctx = skill_types_to_mask(&build.active_skill_types) | build.skill_tags;
    if crate::resolve::has_ci(&build.active_skill_types, "CreatesGroundEffect")
        && !crate::resolve::has_ci(&build.active_skill_types, "Hit")
    {
        ctx |= TM::GROUND;
    }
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

fn resolve_5elem_hit(
    build: &BuildSpec,
    actors: &ActorInputs,
    snap: &StatSnapshot,
    hand: &SettledWeapon,
    (skill_ctx, skill_base_mult): (TagMask, f64),
    local: Option<&ModStore>,
    mut trace: Option<&mut HitStageTrace>,
) -> hit::ResolvedHit {
    let attack = skill_ctx.matches(TagMask::ATTACK, TagMask::SPELL | TagMask::SECONDARY);
    let player = actors.mods.view(TargetSel::Player, snap);
    let p = local.map_or(player, |own| player.for_skill(own));
    let (mut base_min, mut base_max) = (hand.base_min, hand.base_max);

    // Add global flat damage ranges + Base Damage/DamageMax mods (`% of max life/mana as added`).
    for (dt, lo, hi) in p.added_ranges(skill_ctx) {
        base_min[dt.idx()] += lo;
        base_max[dt.idx()] += hi;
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
    // Amazon Penetrate adds flat Physical damage from the attacking weapon's own Accuracy Rating.
    if attack && hand.lw.accuracy > 0.0 && skill_ctx.contains(TagMask::WEAPON) {
        let added = hand.lw.accuracy
            * p.base(ModKey::WeaponItemAccuracyToPhysPct, skill_ctx)
                .max(0.0)
            / 100.0;
        base_min[0] += added;
        base_max[0] += added;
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

    if local.is_none() && snap.flame_breath_gain_pct > 0. {
        conv.skill_gains
            .push((None, DamageType::Lightning, snap.flame_breath_gain_pct));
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
    let (lo, hi) = match trace.as_deref_mut() {
        Some(t) => {
            t.min.entry = hand.base_min;
            t.max.entry = hand.base_max;
            (Some(&mut t.min), Some(&mut t.max))
        }
        None => (None, None),
    };
    let post_min = hit::apply_conversion_and_gain(base_min, &conv, lo);
    let post_max = hit::apply_conversion_and_gain(base_max, &conv, hi);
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
    let (hit_chance, excess_crit_pct, crit_mult) =
        p.accuracy_and_crit(build, &hand.lw, skill_ctx, guaranteed);
    let reroll = !p.flag(FlagId::CannotRerollCrit, skill_ctx);
    let pre_crit = if p.flag(FlagId::CannotCrit, skill_ctx) {
        0.0
    } else if p.flag(FlagId::AlwaysCrit, skill_ctx) {
        1.0
    } else {
        let (bc_add, _, _, bc_ov, ..) = p.agg(ModKey::BaseCritChance, skill_ctx);
        let base_c = bc_ov.unwrap_or(hand.base_crit_pct) + bc_add + excess_crit_pct;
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
        let own_attack = attack
            && !skill_ctx
                .intersects(TagMask::TOTEM | TagMask::TRAP | TagMask::MINION | TagMask::TRIGGERED);
        let luck_frac =
            if (own_attack && hand.lw.lucky_damage) || p.flag(FlagId::LuckyDamage, dt_ctx) {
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
        if let Some(t) = trace.as_deref_mut() {
            t.min.after_scaling[i] = min;
            t.max.after_scaling[i] = max;
        }
        damaging_hit[i] = dealt.draw(dt, min, max, luck_frac, endpoints);

        if local.is_none() && build.deals_no_hit_damage {
            continue;
        }
        dealt.mitigate(p, build, skill_ctx, dt, hand.lw.pen[i], fixed);
    }

    if let Some(t) = &mut trace {
        t.pre_crit_roll = damaging_hit;
    }
    damaging_hit.iter_mut().for_each(|v| *v *= crit_factor);
    if blocked & TagMask::PHYS == TagMask::NONE {
        damaging_hit[0] += hand.unscalable_phys;
        if let Some(t) = trace {
            t.unscalable_phys = hand.unscalable_phys;
        }
    }
    let local_stun_inc = if attack { hand.lw.stun_buildup_inc } else { 0. };
    let normal_stun = p.buildup_with_inc(skill_ctx, TagMask::STUN, local_stun_inc);
    let crit_stun =
        p.buildup_with_inc(skill_ctx | TagMask::CRITICAL, TagMask::STUN, local_stun_inc);
    let stun_buildup = (1. - crit_chance) * normal_stun + crit_chance * crit_stun;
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

fn spell_base_weapon(sp: &SpellSpec) -> SettledWeapon {
    let m = [
        sp.base_phys,
        sp.base_fire,
        sp.base_cold,
        sp.base_lightning,
        sp.base_chaos,
    ];
    SettledWeapon {
        slot: SlotKind::WeaponMain,
        base_min: sp.base_min.unwrap_or(m),
        base_max: sp.base_max.unwrap_or(m),
        base_crit_pct: sp.base_crit_pct,
        lw: LocalWeaponMods::always_hit(),
        ..Default::default()
    }
}

fn attack_hand_aps(
    w: &SettledWeapon,
    skill_aps_mult: f64,
    added_attack_time_s: f64,
    speed: f64,
) -> f64 {
    let b = w.local_aps * skill_aps_mult;
    let aps = if b > 0.0 && added_attack_time_s > 0.0 {
        1.0 / (1.0 / b + added_attack_time_s)
    } else {
        b
    };
    aps * speed
}

pub(super) fn main_skill_can_ignite(
    build: &BuildSpec,
    actors: &ActorInputs,
    snap: &StatSnapshot,
) -> bool {
    let p = actors.mods.view(TargetSel::Player, snap);
    let ctx = build_skill_ctx(build, None);
    let ign_ctx = ctx | TagMask::IGNITE.ailment_ctx();
    if p.flag(FlagId::CannotBuild, ign_ctx) || p.mult(ModKey::AilmentChance, ign_ctx) <= 0. {
        return false;
    }
    if build.base_ignite_dps > 0. {
        return true;
    }
    if !build.can_hit() {
        return false;
    }
    let check = |hand: &SettledWeapon, hand_ctx: TagMask| {
        let damage = build.hit_context(hand_ctx);
        let hit = resolve_5elem_hit(build, actors, snap, hand, (damage, 1.0), None, None);
        let h_ign = damage | TagMask::IGNITE.ailment_ctx();
        !p.flag(FlagId::CannotBuild, h_ign)
            && p.mult(ModKey::AilmentChance, h_ign) > 0.
            && buffs::hits::can_inflict_ailment(p, damage, TagMask::IGNITE, &hit)
    };
    if let Some(sp) = &build.spell_base {
        let sw = spell_base_weapon(sp);
        check(&sw, ctx)
    } else {
        actors
            .attack_hands()
            .iter()
            .any(|w| check(w, build_skill_ctx(build, Some(w.slot))))
    }
}

fn stage3_hand_hits(
    pctx: PipelineCtx<'_>,
    resolved: &ResolvedBuild,
    actors: &ActorInputs,
    snap: &StatSnapshot,
    usage: &SkillUse,
    trace_hits: bool,
    row: &mut BTreeMap<String, f64>,
) -> HandHits {
    let (build, default_ctx) = (pctx.build, pctx.ctx);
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
    let (raw_repeats, repeat_damage) = p.extra_hits(default_ctx, row);
    // Periodic hit intervals measure one active instance's pulse rate, not per-use repeats.
    let repeat_count = if build.hit_rate_override.is_some() {
        0.
    } else {
        raw_repeats
    };
    let mut breakdown = Vec::new();
    let mut eval_hand = |w: &SettledWeapon, mult: f64, aps: f64| {
        let ctx = build_skill_ctx(build, build.spell_base.is_none().then_some(w.slot));
        let damage = build.hit_context(ctx);
        let resolve = |scale, trace| {
            resolve_5elem_hit(build, actors, snap, w, (damage, mult * scale), None, trace)
        };
        let mut stages = trace_hits.then(HitStageTrace::default);
        let hit = resolve(1., stages.as_mut());
        // Armour mitigates each smaller hit separately.
        let repeat = if repeat_count > 0. && repeat_damage != 1. {
            resolve(repeat_damage, None).avg_hit
        } else {
            hit.avg_hit
        };
        if build.can_hit() {
            p.on_damage(damage, w, &hit, row);
        }
        let hand = HandHit {
            slot: w.slot,
            sequence_damage: hit.avg_hit + repeat_count * repeat,
            hit,
            ctx,
            local_aps: aps,
            local_bleed_chance: w.lw.bleed_chance,
            local_ignite_spread_dm: w.lw.ignite_spread_dm,
            always_ignite: w.lw.always_ignite,
            ignore_poison_cap: w.ignore_poison_cap,
            base_poison_dps: w.base_poison_dps,
        };
        if let Some(stages) = stages {
            breakdown.push(HitBreakdown::new(&hand, stages));
        }
        hand
    };
    // Non-hitting fields can still launch a known number of projectiles.
    let hands = if build.deals_no_damage {
        Vec::new()
    } else if let Some(sp) = &build.spell_base {
        let sw = spell_base_weapon(sp);
        vec![eval_hand(&sw, 1.0, sp.base_cast_rate)]
    } else {
        actors
            .attack_hands()
            .iter()
            .map(|w| {
                let aps = attack_hand_aps(w, skill_aps_mult, added_attack_time_s, usage.speed);
                eval_hand(w, skill_base_mult, aps)
            })
            .collect()
    };
    let heavy_stun_break = p
        .base(ModKey::ArmourBreakOnHeavyStunPct, default_ctx)
        .max(0.);
    let can_heavy_stun = hands.iter().any(|h| h.hit.stun_buildup > 0.);
    if heavy_stun_break > 0. && build.can_hit() && can_heavy_stun {
        // Official PoE2 Armour Break scales 3x vs Normal and 2x vs Magic monsters.
        let rarity_mult = if snap.has_cond(ConditionKey::EnemyRareOrUnique) {
            1.
        } else if snap.has_cond(ConditionKey::EnemyMagic) {
            2.
        } else {
            3.
        };
        let pct =
            (heavy_stun_break * p.armour_break_mult(default_ctx) * rarity_mult).clamp(0., 100.);
        if pct > 0. {
            row.insert("armour_break_on_heavy_stun_pct".into(), pct);
            if let Some(armour) = build.scenario.enemy_armour.filter(|&a| a > 0.) {
                row.insert("armour_break_on_heavy_stun".into(), armour * pct / 100.);
            }
        }
    }
    if p.flag(FlagId::ChillingGroundOnFreeze, TagMask::NONE)
        && build.can_hit()
        && hands.iter().any(|h| {
            p.contribution(h.ctx, TagMask::FREEZE, h.hit.dealt.by_type()) > 0.
                && p.buildup(h.ctx, TagMask::FREEZE) > 0.
        })
    {
        row.insert("creates_chilling_ground_on_freeze".into(), 1.);
    }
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
    let projectile_count = match resolved.action {
        Some(Action::StagedProjectile([_, _, count])) => count,
        Some(Action::EmberFusillade(_)) => 1.,
        _ => p.projectile_count(default_ctx, base_proj),
    };
    HandHits {
        skill_ctx: default_ctx,
        hands,
        breakdown,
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

fn apply_xbow_reload_cap(
    build: &BuildSpec,
    p: ModView<'_>,
    skill_ctx: TagMask,
    combined_aps: f64,
    row: &mut BTreeMap<String, f64>,
) -> f64 {
    let uses_xbow_reload = build.spell_base.is_none()
        && !p.flag(FlagId::CrossbowNoAmmo, skill_ctx)
        && (build.active_skill_types.is_empty()
            || build
                .active_skill_types
                .iter()
                .any(|t| t == "CrossbowSkill" || t == "CrossbowAmmoSkill"));
    if !uses_xbow_reload {
        return combined_aps;
    }
    let Some(reload_ms) = build.skill_reload_time_ms.filter(|&r| r > 0.0) else {
        return combined_aps;
    };
    let reload_ctx = skill_ctx | TagMask::CROSSBOW;
    let (b_add, _, _, b_ov, ..) = p.agg(ModKey::CrossbowBolts, reload_ctx);
    let bolts = (b_ov.unwrap_or(1.0) + b_add).max(1.0);
    let reload_s = (reload_ms / 1000.0) / p.mult(ModKey::ReloadSpeed, skill_ctx).max(0.01);
    let instant_pct = p
        .base(ModKey::InstantReloadChance, reload_ctx)
        .clamp(0.0, 100.0);
    let conserve_pct = p
        .base(ModKey::CrossbowAmmoConserveChance, reload_ctx)
        .clamp(0.0, 100.0);
    if instant_pct > 0.0 {
        row.insert("instant_reload_chance_pct".into(), instant_pct);
    }
    if conserve_pct > 0.0 {
        row.insert("ammo_conservation_chance_pct".into(), conserve_pct);
    }
    // A shot only contributes reload time if it uses ammo and the reload takes time.
    let reload_per_shot = reload_s * (1. - instant_pct / 100.) * (1. - conserve_pct / 100.) / bolts;
    (combined_aps.recip() + reload_per_shot)
        .recip()
        .min(combined_aps)
}

fn stage4_rates(
    build: &BuildSpec,
    actors: &ActorInputs,
    snap: &StatSnapshot,
    hits: &HandHits,
    dual_wield_mode: DualWieldMode,
    row: &mut BTreeMap<String, f64>,
    resolved: &mut ResolvedBuild,
) -> Rates {
    let p = actors.mods.view(TargetSel::Player, snap);
    let skill_ctx = hits.skill_ctx;
    let elements = skill_elem_mask(&build.active_skill_types);
    let speed =
        |ctx: TagMask| p.action_speed(ctx | elements, ctx.matches(TagMask::SPELL, TagMask::NONE));

    let mut trigger_rates = trigger_budget(&build.triggers);
    if build.proxy_skill() {
        return Rates {
            total_trigger_rate: trigger_rates.values().sum(),
            trigger_rates,
            ..Default::default()
        };
    }
    let skill_id = build.skill_level.as_ref().map(|(id, _)| id);
    let scheduled = skill_id
        .and_then(|id| trigger_rates.get(id))
        .copied()
        .or(build.fixed_trigger_rate);
    // A hit can inherit a weapon or spell's damage without inheriting its use rate.
    let event_hit = skill_id.is_some()
        && !hits.hands.is_empty()
        && (skill_ctx.matches(TagMask::TRIGGERED, TagMask::NONE)
            || (skill_ctx.matches(TagMask::SECONDARY, TagMask::NONE)
                && crate::resolve::has_ci(&build.active_skill_types, "Persistent")));
    let needs_trigger = build.trigger_group.is_some()
        || event_hit
        || (build.skill_executor == Some(crate::SkillExecutor::Trigger) && !hits.hands.is_empty());
    let triggered = if snap.inhibited {
        (needs_trigger || scheduled.is_some()).then_some((0., TriggerStatus::Inhibited))
    } else if needs_trigger {
        Some(p.trigger_rate(
            build,
            skill_ctx,
            scheduled,
            row,
            &mut resolved.coverage_gate,
        ))
    } else {
        scheduled.map(|rate| (rate, TriggerStatus::Scheduled))
    };
    let trigger_status = triggered.map(|(_, status)| status);
    let fixed = snap
        .inhibited
        .then_some(0.)
        .or(triggered.map(|(rate, _)| rate));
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

    let spell_repeats = p.spell_repeats(skill_ctx, |k, v| {
        row.insert(k.into(), v);
    });
    // Each Repeat extends the use by 5% before the cooldown caps the use rate.
    if fixed.is_none() {
        combined_aps /= 1. + 0.05 * spell_repeats;
    }
    if let Some(min_ms) = build.skill_minimum_use_time_ms.filter(|&ms| ms > 0.0) {
        row.insert("minimum_use_time_seconds".into(), min_ms / 1000.0);
        if fixed.is_none() && combined_aps > 0.0 {
            combined_aps = combined_aps.min(1000.0 / min_ms);
        }
    }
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
    let uncapped_aps = combined_aps;
    // Active skill cooldown cap (quantized to PoE2 33ms server tick) and crossbow reload cycle.
    if combined_aps > 0.0 && build.fixed_trigger_rate.is_none() {
        if fixed.is_none() {
            combined_aps = apply_xbow_reload_cap(build, p, skill_ctx, combined_aps, row);
        }
        combined_aps = cooldown.limit(combined_aps);
    }

    let unknown = matches!(
        trigger_status,
        Some(TriggerStatus::Missing | TriggerStatus::InvalidGroup)
    );
    if triggered.is_some()
        && !unknown
        && let Some(id) = skill_id
    {
        trigger_rates.insert(id.clone(), combined_aps);
    }
    let echoes = p.echoes(skill_ctx, |k, v| {
        row.insert(k.into(), v);
    });
    let extra_casts = echoes + spell_repeats;
    let channel = fixed.is_none() && build.can_hit() && skill_ctx.contains(TagMask::CHANNEL);
    let sustained = channel && crate::resolve::has_ci(&build.active_skill_types, "Sustained");
    let mut channel_release = false;
    let hit_rate = if snap.inhibited || triggered.is_some() && combined_aps == 0. {
        Some(0.)
    } else if build.hit_rate_override.is_some() {
        build.hit_rate_override
    } else if sustained && uncapped_aps > combined_aps {
        // Cooldown limits activations. Hits during a running channel use the attack or cast cadence.
        Some(uncapped_aps)
    } else if channel
        && !sustained
        && (!crate::resolve::has_ci(&build.active_skill_types, "GainsStages")
            || matches!(resolved.action, Some(Action::Flameblast(_))))
        && let Some(&(ms, _)) = resolved
            .active_skill_stats
            .get("base_minimum_channel_time_ms")
        && ms > 0.
    {
        // Count one release per channel. Longer observed channels or stage buildup extend the cycle.
        channel_release = true;
        let stage_s = if matches!(resolved.action, Some(Action::Flameblast(_))) && combined_aps > 0.
        {
            snap.count(ScenarioVar::ChannelStages).unwrap_or(0.) / combined_aps
        } else {
            0.
        };
        let seconds = (ms / 1000.)
            .max(snap.var(ScenarioVar::ChannellingSeconds))
            .max(stage_s);
        Some(combined_aps.min(1. / seconds))
    } else {
        (extra_casts > 0. && build.can_hit()).then_some(combined_aps * (1. + extra_casts))
    };
    if !unknown && let Some(rate) = hit_rate {
        row.insert("hit_rate".into(), rate);
    } else if unknown && let Some(rate) = build.hit_rate_override {
        // Pulse timing describes a running effect, not its activation or uptime.
        row.insert("active_hit_rate".into(), rate);
    }
    // Both hands participate once in a cycle, even at a fixed or capped rate.
    let per_hand = if alternating { 0.5 } else { 1. };
    Rates {
        trigger_status,
        empowered_attack_ms,
        cooldown,
        combined_aps,
        hand_aps: combined_aps * per_hand,
        channel_release,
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
        let empty = evaluate_pipeline(&build, &reg, None, Default::default(), false);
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
        let active = evaluate_pipeline(&build, &reg, None, Default::default(), false);
        assert!(active.resolved.coverage_gate.unsupported.is_empty());
        assert!((active.skill_use["minion_armour"] - 150.).abs() < 1e-9);
        assert!((active.skill_use["minion_evasion"] - 140.).abs() < 1e-9);
    }
}
