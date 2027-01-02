//! Pack-backed domain resolution: resolves `BuildSpec` references (`allocated_passives`,
//! `equipped_bases`, `skill_level`, `scenario.enemy_level`) against an immutable `GamePack`.
//! Any unknown ID, duplicate weapon slot, or missing primary scaling row is recorded explicitly
//! as an `UnsupportedEntry` (fail-closed).

pub(crate) mod affinity;
pub(crate) mod equipment;
pub(crate) mod gems;
pub(crate) mod jewels;
pub(crate) mod reservation;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use crate::calc::buffs::{BuffInput, LocalBonuses, SupportBindings};
use crate::calc::{BuildSpec, PKT_MINION, PKT_PLAYER, PKT_SKILL_SRC, WeaponSpec};
use crate::pack::{BaseItemRecord, GamePack, MonsterLevelRecord, PassiveNodeRecord};
use crate::plugins::{Cadigan, Shade};
use crate::rules::{TagMask, UnsupportedEntry};
use crate::rules_patterns::unbound_reason;
use crate::types::{Provenance, SlotKind, SourceDomain, SourceInstanceId, SourcePacket, StatSlot};

/// Returns true for main-tree class-start markers (`MARAUDER`, `WITCH`, etc.).
pub fn is_class_start_passive(node: &PassiveNodeRecord) -> bool {
    node.ascendancy.is_none()
        && node.stats.is_empty()
        && !node.is_notable
        && !node.is_keystone
        && !node.is_jewel_socket
        && matches!(
            node.name.as_str(),
            "MARAUDER" | "WITCH" | "RANGER" | "DUELIST" | "SIX" | "TEMPLAR"
        )
}

/// Returns true for decorative statless main-tree mastery markers (PoE2 cluster center icons)
/// that cannot be allocated, cannot bridge tree paths, and cannot count toward radius-jewel
/// small-passive totals.
pub fn is_decorative_mastery_passive(node: &PassiveNodeRecord) -> bool {
    node.ascendancy.is_none()
        && !node.is_notable
        && !node.is_keystone
        && !node.is_jewel_socket
        && node.stats.is_empty()
        && !node.id.starts_with("QuestFlagRewardPassive")
        && !is_class_start_passive(node)
}

pub fn base_fits_slot(slot: SlotKind, base: &BaseItemRecord) -> bool {
    let id = base.id.as_str();
    let has = |ks: &str| ks.split('|').any(|k| equipment::matches_base_path(id, k));
    let is_charm = (id.contains("/Flasks/") && id.contains("Charm")) || id.contains("/Charms/");
    match slot {
        SlotKind::WeaponMain => base.weapon.is_some() || has("/Sceptres/|/Wands/|/Staves/"),
        SlotKind::WeaponOff => {
            base.weapon.is_some() || has("/Shields/|/Quivers/|/Foci/|/Focii/|/Sceptres/|/Wands/")
        }
        SlotKind::Shield => base.armour.is_some() && id.contains("/Shields/"),
        SlotKind::Armour => base.armour.is_some() && !id.contains("/Shields/"),
        SlotKind::Jewellery => {
            base.weapon.is_none()
                && base.armour.is_none()
                && has("/Rings/|/Amulets/|/Belts/|/Incursion/Arm|/Incursion/Leg")
        }
        SlotKind::Quiver => id.contains("/Quivers/"),
        SlotKind::Flask => id.contains("/Flasks/") && !is_charm,
        SlotKind::Charm => is_charm,
        SlotKind::Jewel => id.contains("/Jewels/"),
        SlotKind::Unknown => false,
    }
}

// The wrapper says who receives the grant. Reuse the stat's ordinary operation and units.
fn buff_grant(reg: &crate::BindingRegistry, body: &str, banner: bool) -> Option<String> {
    let name = match body {
        "movement_speed_+%" if banner => "base_movement_velocity_+%",
        "banner_accuracy_+%" if banner => "accuracy_rating_+%",
        "all_elements_resistance_%" => "base_resist_all_elements_%",
        "cooldown_recovery_speed_+%" => "base_cooldown_speed_+%",
        "flask_charge_per_min" => "generate_x_charges_for_any_flask_per_minute",
        "recoup_speed_%" => "recoup_speed_+%",
        _ if banner => body.trim_prefix("banner_"),
        _ => body,
    };
    [name.to_owned(), format!("base_{name}")]
        .into_iter()
        .find(|id| {
            reg.single_ops(id).is_some_and(|ops| {
                !ops.is_empty() && ops.iter().all(|op| op.modifies(crate::TargetSel::Player))
            })
        })
}

pub(crate) const CONFLUX_DAMAGE: &str = "skill_elemental_conflux_active_element_damage_+%_final";
pub(crate) const COMBO_COST: &str = "active_skill_required_number_of_combo_stacks";
const SPELL_DOT: &str = "spell_damage_modifiers_apply_to_skill_dot";
const PROJECTILE_DOT: &str = "projectile_damage_modifiers_apply_to_skill_dot";
const IGNITE_BASIS: &str = "display_fake_attack_hit_ignite";

impl crate::ScenarioInput {
    fn buff_slot(&self, id: &str, mut value: f64) -> Option<StatSlot> {
        let stat = match id {
            CONFLUX_DAMAGE => {
                match self.vars.get(&crate::ScenarioVar::ConfluxElement)? {
                    1. => {
                        // Only average the modifier for an explicitly requested uniform cycle.
                        value /= 3.;
                        "elemental_damage_+%_final"
                    }
                    2. => "lightning_damage_+%_final",
                    3. => "cold_damage_+%_final",
                    4. => "fire_damage_+%_final",
                    _ => return None,
                }
            }
            _ if id.starts_with("gem_barrier_")
                || crate::rules_damage::flat_taken(id).is_some()
                || DIRECT_BUFF_STATS.split('|').any(|k| k == id) =>
            {
                id
            }
            _ => return None,
        };
        Some(global_slot(stat, value))
    }
}

pub(crate) use pobr_data_model::skills::{DEMON_DAMAGE, has_ci};
const DIRECT_BUFF_STATS: &str = concat!(
    "skill_alchemists_boon_generate_x_charges_for_any_flask_per_minute|",
    "recovery_from_flasks_applies_to_allies_in_presence_%|",
    "archmage_all_damage_%_to_gain_as_lightning_to_grant_to_non_channelling_spells_per_100_max_mana|",
    "pyromantic_pact_all_damage_%_to_gain_as_fire_to_grant_to_non_channelling_spells_per_100_current_mana|",
    "charge_mastery_skill_speed_+%_with_frenzy_charges|",
    "charge_mastery_crit_chance_+%_with_power_charges|",
    "charge_mastery_armour_evasion_energy_shield_+%_final_with_endurance_charges|",
    "wind_dancer_evasion_rating_+%_final_per_stage|circle_of_power_spell_damage_+%_final_per_stage|",
    "sacred_ground_armour_evasion_energy_shield_+%_final_per_stage|sacred_ground_life_regeneration_for_allies_per_minute_per_stage|",
    "scavenged_plating_armour_+%_final_per_stack|",
    "trinity_damage_+%_final_to_grant_per_50_resonance|",
    "trinity_skill_speed_+%_while_all_resonance_is_at_least_250_to_grant|",
    "remnant_effect_+%|remnant_pickup_range_+%|",
    "scavenged_plating_thorns_minimum_physical_damage|scavenged_plating_thorns_maximum_physical_damage|",
    "skill_overwhelming_pressure_aura_enemy_ailment_threshold_+%_final|",
    "skill_overwhelming_pressure_aura_enemy_stun_threshold_+%_final|",
    "enemies_in_presence_freeze_threshold_+%_final|",
    "skill_base_rage_effect_+%_to_apply|ceaseless_rage_base_rage_regeneration_per_minute|",
    "skill_base_life_loss_%_per_minute_per_rage_while_not_losing_rage_to_apply|",
    "skill_base_ghost_dance_grants_%_evasion_as_es_regeneration_per_minute_if_have_lost_ghost_dance_shroud_recently|",
    "skill_leylines_ward_degeneration_per_minute|skill_leylines_damage_+%_final|skill_igneous_shield_grants_block_chance_+%|",
    "herald_of_blood_bleeding_effect_granted_+%|skill_grants_apply_X_decay_on_hit_with_non_herald_attacks|",
    "skill_grants_%_of_physical_hit_damage_you_deal_causes_additional_blood_loss|",
    "skill_grants_leech_%_blood_loss_of_target_on_kill|skill_grants_leech_life_equal_to_%_blood_loss_consumed|",
    "archmage_max_mana_permyriad_to_add_to_non_channelled_spell_mana_cost|",
    "pyromantic_pact_max_mana_permyriad_to_add_to_non_channelled_spell_mana_cost|",
    "skill_mana_degeneration_per_minute|",
    "empower_barrage_base_number_of_barrage_repeats|",
    "empower_barrage_damage_-%_final_with_repeated_projectiles|",
    "demon_form_spell_damage_+%_final_per_stack|",
    "demon_form_grants_cast_speed_+%|",
    "skill_buff_grants_jagged_edge_melee_attack_minimum_added_physical_damage|",
    "skill_buff_grants_jagged_edge_melee_attack_maximum_added_physical_damage|",
    "skill_buff_grants_base_darkness_regeneration_per_minute_if_have_crit_recently|",
    "skill_buff_grants_skills_count_as_consuming_darkness_amount_+%|",
    "harvester_minion_resummon_speed_+%_final"
);
const IGNORED_BUFF_STATS: &str = concat!(
    "active_skill_base_area_of_effect_radius|",
    "base_deal_no_damage_over_time|",
    "skill_leylines_density_per_myriad|skill_leylines_minimum_distance_between_leyline_ground_units|",
    "skill_leylines_respawn_time_ms|skill_leylines_reveal_radius|",
    "skill_tracks_mana_in_chunks_of_100|skill_tracks_high_mana|",
    "spell_cast_time_cannot_be_modified|skill_cannot_be_stunned|",
    "wild_beast_energy_per_hit|wild_beast_maximum_energy|",
    "trinity_resonance_decay_delay_ms|trinity_resonance_loss_per_second|trinity_resonance_to_grant|trinity_loss_per_hit|",
    "base_cultural_banner_initial_spawned_object_count|",
    "active_skill_ignite_proliferation_delay_ms|",
    "active_skill_ignore_setting_aim_stance|",
    "base_osm_duration|",
    "movement_speed_+%_final_while_performing_action|movement_speed_acceleration_+%_per_second_while_performing_action|",
    "movement_speed_while_performing_action_locked_duration_%"
);
pub(crate) fn rate_from_ms(ms: impl Into<f64>) -> f64 {
    let m = ms.into();
    if m > 0.0 { 1000.0 / m } else { 1.0 }
}

pub(crate) fn global_slot(stat_id: impl Into<String>, value: f64) -> StatSlot {
    StatSlot {
        stat_id: stat_id.into(),
        value,
        is_local: false,
    }
}

pub(crate) trait PktLog {
    fn push_src(&mut self, id: String, domain: SourceDomain, slots: Vec<StatSlot>);
}

impl PktLog for Vec<SourcePacket> {
    fn push_src(&mut self, id: String, domain: SourceDomain, slots: Vec<StatSlot>) {
        if !slots.is_empty() {
            self.push(SourcePacket {
                instance_id: SourceInstanceId(id),
                domain,
                slots,
                provenance: Provenance::default(),
            });
        }
    }
}

pub(crate) trait UnsupLog {
    fn log(&mut self, i: impl Into<String>, s: impl Into<String>, v: f64, r: impl Into<String>);
    fn unbound(&mut self, source: impl Into<String>, id: &str, value: f64, fallback: &'static str) {
        self.log(source, id, value, unbound_reason(id, fallback));
    }
    fn log0(&mut self, i: impl Into<String>, s: impl Into<String>, r: impl Into<String>) {
        self.log(i, s, 0.0, r);
    }
}

impl UnsupLog for Vec<UnsupportedEntry> {
    fn log(&mut self, i: impl Into<String>, s: impl Into<String>, v: f64, r: impl Into<String>) {
        self.push(UnsupportedEntry::new(i, s, v, r));
    }
}

fn has_tree_refs(build: &BuildSpec) -> bool {
    !build.allocated_passives.is_empty()
        || !build.passive_attribute_choices.is_empty()
        || !build.passive_variant_overrides.is_empty()
        || !build.socketed_jewels.is_empty()
        || !build.socketed_jewel_anoints.is_empty()
        || !build.radius_jewel_grants.is_empty()
        || build
            .packets
            .iter()
            .any(|p| equipment::required_grant(p).is_some())
}

pub(crate) fn has_unresolved_pack_refs(build: &BuildSpec) -> bool {
    has_tree_refs(build)
        || !build.equipped_bases.is_empty()
        || !build.rune_slots.is_empty()
        || build
            .packets
            .iter()
            .any(|p| p.provenance.augments.is_some())
        || !build.flask_quality.is_empty()
        || !build.flask_unique.is_empty()
        || build.skill_level.is_some()
        || !build.socketed_skills.is_empty()
        || !build.socketed_supports.is_empty()
        || !build.skill_nodes.is_empty()
        || build.skill_parent.is_some()
        || build.trigger_group.is_some()
        || build.skill_quality > 0
        || build.skill_set_index > 0
        || !build.linked_supports.is_empty()
        || !build.linked_support_levels.is_empty()
        || !build.linked_group_actives.is_empty()
        || !build.linked_group_active_gems.is_empty()
        || !build.linked_group_supports.is_empty()
        || build.meta_totem_host.is_some()
        || !build.meta_links.is_empty()
        || !build.standalone_banners.is_empty()
        || !build.active_buffs.is_empty()
        || !build.active_buff_qualities.is_empty()
        || !build.active_buff_supports.is_empty()
        || !build.buff_group_actives.is_empty()
        || !build.duplicate_buff_groups.is_empty()
        || !build.life_reserved_groups.is_empty()
        || build
            .reservation_groups
            .as_ref()
            .is_some_and(|g| !g.is_empty())
        || build.active_minion.is_some()
        || build.scenario.enemy_level.is_some()
}

/// Persistent Aura buffs that also carry a `Hit` tag (e.g. `HeartOfIcePlayer`) still
/// project through `active_buffs` so main-skill selection never duplicates or bypasses the aura.
pub(crate) fn projects_buff(s: &crate::pack::SkillStatSetRecord) -> bool {
    let has = |tag| has_ci(&s.skill_types, tag);
    s.projects_buff()
        || has("Buff") && has("Persistent") && has("Aura") && !has("CreatesMinion") && !has("Meta")
}

pub(crate) fn is_no_dmg_set(s: Option<&crate::pack::SkillStatSetRecord>) -> bool {
    s.is_some_and(|s| {
        s.projects_buff()
            || s.implicit_stats
                .iter()
                .any(|k| k == "base_deal_no_damage" || k == "display_statset_no_hit_damage")
    })
}

pub(crate) fn is_strictly_non_damaging_set(set: &crate::pack::SkillStatSetRecord) -> bool {
    is_no_dmg_set(Some(set))
        && set.pack_member.is_none()
        && !has_ci(&set.skill_types, "Hit")
        && !has_ci(&set.skill_types, "DamageOverTime")
        && !has_ci(&set.minion_skill_types, "Hit")
        && !has_ci(&set.minion_skill_types, "DamageOverTime")
}

fn is_metadata_implicit(s: &str) -> bool {
    const PFX: &str = concat!(
        "display_|quality_display_|action_|active_skill_show_|base_skill_show_|projectile_uses_|",
        "projectile_ballistic_|projectiles_should_|projectiles_fire_|projectiles_not_|",
        "skill_can_fire_|maintain_projectile_|check_for_targets_|precise_cursor_|",
        "distribute_projectiles_|disable_visual_|should_use_additive_|cannot_cancel_skill_|",
        "replace_off_hand_unarmed_|replace_main_hand_unarmed_"
    );
    const EXACT: &str = concat!(
        "is_area_damage|base_is_projectile|can_perform_skill_while_moving|",
        "use_scaled_contact_offset|disable_all_skill_indicators|has_modular_projectiles_enabled|",
        "base_deal_no_damage|skill_does_not_pathfind|",
        "summoned_monsters_are_minions|curse_apply_as_aura|inflict_decay_as_dot_child_buff|",
        "base_skill_can_be_blocked|base_skill_can_be_avoided_by_dodge_roll|",
        "cooldown_recovery_modifiers_also_apply_to_repeat_interval|",
        "active_skill_can_generate_glory_even_if_an_instance_of_this_skill_is_active|",
        "poison_duration_is_skill_duration|shield_wall_segment_display_stat"
    );
    matches!(s, SPELL_DOT | PROJECTILE_DOT)
        || s.strip_circumfix("quality_stat_", "_is_gem").is_some()
        || PFX.split('|').any(|p| s.starts_with(p))
        || EXACT.split('|').any(|e| s == e)
}

fn stat_of(
    r: &crate::pack::SkillLevelRecord,
    s: Option<&crate::pack::SkillStatSetRecord>,
    id: &str,
) -> f64 {
    r.stat(id).unwrap_or_default() + s.map_or(0., |s| s.constant(id))
}

const SECONDARY_DAMAGE: &str = "display_skill_deals_secondary_damage";

#[derive(Clone, Copy, Default)]
pub(crate) struct BaseRange {
    pub source: TagMask,
    pub min: [f64; 5],
    pub max: [f64; 5],
}

impl BaseRange {
    pub(crate) fn channel(id: &str) -> Option<(TagMask, usize, bool)> {
        let (source, damage) = id.split_once('_')?;
        let source = match source {
            "spell" => TagMask::SPELL,
            "secondary" => TagMask::SECONDARY,
            _ => return None,
        };
        let (edge, kind) = damage.strip_suffix("_damage")?.split_once("_base_")?;
        let upper = match edge {
            "minimum" => false,
            "maximum" => true,
            _ => return None,
        };
        Some((source, crate::DamageType::from_name(kind)?.idx(), upper))
    }

    fn read(stats: &BTreeMap<&str, f64>) -> Option<Self> {
        let mut source = TagMask::NONE;
        let mut values = [[0.; 5]; 2];
        let mut edges = [0; 2];
        for (&id, &value) in stats {
            if let Some((kind, i, upper)) = Self::channel(id) {
                source |= kind;
                let edge = usize::from(upper);
                edges[edge] |= 1 << i;
                values[edge][i] = value;
            }
        }
        // A single hit has one damage source and matching endpoints.
        if !matches!(source, TagMask::SPELL | TagMask::SECONDARY) || edges[0] != edges[1] {
            return None;
        }
        let [min, max] = values;
        let max = std::array::from_fn(|i| f64::max(max[i], min[i]));
        max.iter()
            .any(|&v| v > 0.)
            .then_some(Self { source, min, max })
    }
}

fn dot_channel(id: &str) -> Option<crate::DamageType> {
    crate::DamageType::from_name(id.strip_circumfix("base_", "_damage_to_deal_per_minute")?)
}

fn part_flag(
    set: &crate::SkillStatSetRecord,
    owner: Option<&crate::SkillStatSetRecord>,
    id: &str,
) -> bool {
    has_ci(&set.implicit_stats, id)
        || !set.is_primary
            && !has_ci(&set.ignored_stats, id)
            && owner.is_some_and(|s| has_ci(&s.implicit_stats, id))
}

fn is_blood_ground_set(
    set: &crate::SkillStatSetRecord,
    owner: Option<&crate::SkillStatSetRecord>,
) -> bool {
    const ART: &str = "ground_blood_art_variation";
    set.constant(ART) == 1020.0
        || (!set.is_primary
            && !has_ci(&set.ignored_stats, ART)
            && owner.is_some_and(|s| s.constant(ART) == 1020.0))
        || part_flag(set, owner, "is_blood_ground_effect_dot")
        || part_flag(set, owner, "is_triggered_sand_disk_blood_ground")
}

fn dot_tags(set: &crate::SkillStatSetRecord, owner: Option<&crate::SkillStatSetRecord>) -> TagMask {
    let mut tags = [
        (SPELL_DOT, TagMask::SPELL),
        (PROJECTILE_DOT, TagMask::PROJECTILE),
        (AREA_HIT, TagMask::AREA),
    ]
    .into_iter()
    .filter(|(id, _)| part_flag(set, owner, id))
    .fold(TagMask::NONE, |mask, (_, tag)| mask | tag);
    if is_blood_ground_set(set, owner) {
        tags |= TagMask::BLOOD_GROUND;
    }
    tags
}

const AREA_HIT: &str = "is_area_damage";
const PROJECTILE_HIT: &str = "base_is_projectile";
const MELEE_HIT: &str = "attack_is_melee_override";
const NOT_MELEE: &str = "attack_is_not_melee_override";
const WARCRY_DAMAGE: &str = "modifiers_to_warcry_damage_also_apply_to_this";

fn has_dot(stats: &BTreeMap<&str, f64>) -> bool {
    stats
        .iter()
        .any(|(id, v)| *v > 0. && dot_channel(id).is_some())
}

pub(crate) fn base_values<'a>(
    set: Option<&'a crate::SkillStatSetRecord>,
    level: Option<&'a crate::SkillLevelRecord>,
) -> impl Iterator<Item = (&'a str, f64)> {
    set.into_iter()
        .flat_map(|s| &s.constant_stats)
        .map(|(id, v)| (id.as_str(), *v))
        .chain(
            level
                .into_iter()
                .flat_map(|r| &r.level_stats)
                .map(|(id, v)| (id.as_str(), f64::from(*v))),
        )
}

// Instance counts, per-target marks, stages and hit counts can coexist.
// Only one unambiguous positive count on a skill declaring Limit is eligible.
fn counts_instances(id: &str) -> bool {
    if let Some((prefix, kind)) = id
        .strip_suffix("_allowed")
        .and_then(|s| s.rsplit_once("number_of_"))
    {
        return !kind.is_empty()
            && (matches!(prefix, "" | "base_" | "base_maximum_") || prefix.ends_with("_base_"));
    }
    id.ends_with("_max_number_of_storms")
        || matches!(
            id.rsplit_once("_base_maximum_number_of_"),
            Some((_, "storms" | "orbs" | "fissures"))
        )
        || matches!(
            id.rsplit_once("_maximum_active_"),
            Some((_, "bells" | "mimics"))
        )
        || matches!(
            id,
            "spike_slam_max_spikes"
                | "cultural_standard_limit"
                | "base_maximum_number_of_frost_bombs"
        )
}

pub(crate) fn instance_limit<'a>(
    types: &[String],
    stats: impl Iterator<Item = (&'a str, f64)>,
) -> Option<&'a str> {
    if !has_ci(types, "Limit") {
        return None;
    }
    let mut limits = stats.filter(|(id, _)| counts_instances(id));
    let (id, value) = limits.next()?;
    (limits.next().is_none() && value >= 1. && value.fract() == 0.).then_some(id)
}

// Aggregate all contributions from the same native stat before binding an effect.
pub(crate) fn skill_stats<'a>(
    ss: &'a crate::SkillStatSetRecord,
    level: Option<&'a crate::SkillLevelRecord>,
    q: i64,
) -> BTreeMap<&'a str, f64> {
    let mut stats = BTreeMap::new();
    for (k, v) in base_values(Some(ss), level).chain(ss.quality(q)) {
        *stats.entry(k).or_default() += v;
    }
    stats
}

pub(crate) struct DamageRow<'a> {
    pub level: &'a crate::SkillLevelRecord,
    pub set: Option<&'a crate::SkillStatSetRecord>,
    pub stats: BTreeMap<&'a str, f64>,
    pub range: Option<BaseRange>,
    pub attack_multiplier: Option<f64>,
    primary: Option<&'a crate::SkillLevelRecord>,
}

impl<'a> DamageRow<'a> {
    pub(crate) fn detonates(&self, base: &crate::SkillStatSetRecord, pack: &GamePack) -> bool {
        let has_det_timer = |s: &crate::SkillStatSetRecord| {
            s.constant("base_skill_detonation_time") > 0.
                || has_ci(&s.implicit_stats, "base_skill_detonation_time")
        };

        let second = pack.skill_set(&base.effect_id, 1);
        has_ci(&base.skill_types, "DetonatesAfterTime")
            && !is_no_dmg_set(self.set)
            && (self.level.set_index > 0
                || ((second.is_none() || has_det_timer(base))
                    && second.is_none_or(|s1| is_no_dmg_set(Some(s1)) || has_det_timer(s1))))
    }

    pub(crate) fn intrinsic_crit(&self) -> f64 {
        self.primary
            .filter(|_| self.level.intrinsic_crit() == 0.)
            .unwrap_or(self.level)
            .intrinsic_crit()
    }

    /// Delivery belongs to a damage part. The skill keeps its original support,
    /// timing, radius and projectile-count tags across every part.
    pub(crate) fn hit_tags(&self, owner: &crate::SkillStatSetRecord, pack: &GamePack) -> TagMask {
        use TagMask as T;
        let mut tags = crate::calc::skill_types_to_mask(&owner.skill_types);
        let Some(set) = self.set else { return tags };
        let native = |id| part_flag(set, Some(owner), id);
        let other_part = |id| gems::parts(pack, owner).any(|s| has_ci(&s.implicit_stats, id));
        let projectile = native(PROJECTILE_HIT);
        if projectile {
            tags |= T::PROJECTILE;
        } else if has_ci(&set.ignored_stats, PROJECTILE_HIT) || other_part(PROJECTILE_HIT) {
            tags = tags.without(T::PROJECTILE);
        }
        if native(MELEE_HIT) {
            tags |= T::MELEE;
        } else if native(NOT_MELEE) || projectile && !set.is_primary {
            tags = tags.without(T::MELEE);
        }
        // A radius for strikes, splits or chained bolts selects individual targets.
        // A separate explosion can still deal area damage even without an implicit.
        let targeted = || {
            tags.matches(T::STRIKE, T::NONE)
                || native("is_source_of_chaining_lightning_damage")
                || projectile
                    && (set.is_primary && has_ci(&owner.skill_types, "Chains")
                        || gems::parts(pack, owner).any(|s| {
                            s.constant("arc_chain_distance") > 0.
                                || s.constant("number_of_chains") > 0.
                                || has_ci(&s.implicit_stats, "projectiles_cannot_split")
                        }))
        };
        if native(AREA_HIT) && self.stats.get(AREA_HIT).is_none_or(|v| *v >= 0.) {
            if !tags.matches(T::MELEE | T::PROJECTILE, T::AREA) {
                tags |= T::AREA;
            }
        } else if has_ci(&set.ignored_stats, AREA_HIT)
            || self.stats.contains_key(AREA_HIT)
            || targeted()
            || other_part(AREA_HIT)
        {
            tags = tags.without(T::AREA);
        }
        if native(WARCRY_DAMAGE) || native("is_warcry") {
            tags |= T::WARCRY;
        }
        tags
    }

    /// An aura or ground effect can carry a range for ailment magnitude.
    /// Keep a real explosion separate even when it also creates ground.
    pub(crate) fn effect_only(&self, owner: &crate::SkillStatSetRecord) -> bool {
        let Some(set) = self.set else { return false };
        let role = set.set_id.trim_suffix("Player");
        if role.ends_with("FakeIgnite") && has_ci(&set.implicit_stats, IGNITE_BASIS) {
            return true;
        }
        if self.level.base_multiplier.unwrap_or(0) != 0 {
            return false;
        }
        let field = !set.is_primary
            && (role.ends_with("Aura")
                || role.ends_with("IgnitedGround")
                || has_ci(&set.implicit_stats, "display_fake_attack_hit_chill"));
        let burn = (has_ci(&owner.skill_types, "Channel")
            || has_ci(&owner.skill_types, "CausesBurning"))
            && owner.has_stat(self.primary.or(Some(self.level)), |id| {
                dot_channel(id) == Some(crate::DamageType::Fire)
            });
        field
            || burn
            || match &self.range {
                Some(r) => {
                    r.source == TagMask::SECONDARY
                        && has_ci(&owner.skill_types, "Persistent")
                        && has_ci(&owner.skill_types, "DamageOverTime")
                }
                None => {
                    has_dot(&self.stats)
                        || self
                            .stats
                            .get("base_decay_to_inflict_per_minute")
                            .is_some_and(|&v| v > 0.)
                }
            }
    }

    fn read(pack: &'a GamePack, level: &'a crate::SkillLevelRecord, quality: i64) -> Self {
        let (eid, index) = (&level.effect_id, level.set_index);
        let set = pack.skill_set(eid, index);
        let primary = (index != 0)
            .then(|| pack.find_skill_level(eid, 0, level.level))
            .flatten();
        let mut stats = set.map_or_default(|s| skill_stats(s, Some(level), quality));
        let mut attack_multiplier = level.attack_multiplier();
        if let Some(row) = primary
            && let (Some(part), Some(base)) = (set, pack.primary_skill_set(eid))
        {
            // The child adds to unignored parent values. Quality is already projected
            // per set in the pack. Inheriting it again would double the same roll.
            let inherits = |id: &str| !part.ignored_stats.iter().any(|k| k == id);
            for (id, v) in base_values(Some(base), Some(row)) {
                if inherits(id) {
                    *stats.entry(id).or_default() += v;
                }
            }
            for id in &base.implicit_stats {
                if inherits(id) && !is_metadata_implicit(id) && !part.implicit_stats.contains(id) {
                    stats.entry(id).or_insert(1.);
                }
            }
            // Only a wholly empty attack progression inherits. An individual zero
            // between other levels is the selected part's own 100% attack.
            if !part.use_set_attack_multi
                && has_ci(&base.skill_types, "Attack")
                && level.base_multiplier == Some(0)
                && pack
                    .skill_level_slice(eid, index)
                    .iter()
                    .all(|r| r.base_multiplier == Some(0))
            {
                attack_multiplier = row.attack_multiplier();
            }
        }
        Self {
            level,
            set,
            primary,
            range: BaseRange::read(&stats),
            stats,
            attack_multiplier,
        }
    }
}

/// A reservation or meta container may carry the actual hit in its second stat set.
pub(crate) fn damage_row<'a>(
    pack: &'a GamePack,
    rec: &'a crate::SkillLevelRecord,
    quality: i64,
) -> DamageRow<'a> {
    let first = DamageRow::read(pack, rec, quality);
    if rec.set_index == 0
        && first.range.is_none()
        && rec.base_multiplier.unwrap_or(0) == 0
        && !first.set.is_some_and(|s| {
            rec.base_multiplier.is_some()
                && has_ci(&s.skill_types, "Attack")
                && !has_ci(&s.implicit_stats, "base_deal_no_damage")
        })
        && !has_dot(&first.stats)
        && let Some(level) = pack.find_skill_level(&rec.effect_id, 1, rec.level)
    {
        let alt = DamageRow::read(pack, level, quality);
        // A disk has its own pulse rate and attack. Creating it does not hit at that rate.
        if alt
            .set
            .is_some_and(|s| has_ci(&s.implicit_stats, "is_sand_disk_stat_set"))
        {
            return first;
        }
        let alt_atk = !is_no_dmg_set(alt.set)
            && (level.base_multiplier.is_some_and(|b| b != 0)
                || (is_no_dmg_set(first.set) && level.base_multiplier.is_some()));
        if alt.range.is_some() || alt_atk {
            return alt;
        }
    }
    first
}

fn collect_skill_slots(
    set: &crate::pack::SkillStatSetRecord,
    level: Option<&crate::SkillLevelRecord>,
) -> Vec<StatSlot> {
    skill_slots(set, level, skill_stats(set, level, 0))
}

fn skill_slots(
    set: &crate::SkillStatSetRecord,
    level: Option<&crate::SkillLevelRecord>,
    stats: BTreeMap<&str, f64>,
) -> Vec<StatSlot> {
    stats
        .into_iter()
        // Drop only the exact display copy of the native linked cooldown.
        .filter(|&(s, value)| {
            !set.is_support
                || s != "support_hourglass_display_cooldown_time_ms"
                || level
                    .and_then(|r| r.granted_cooldown(set))
                    .is_none_or(|(ms, _)| ms != value)
        })
        .map(|(s, v)| global_slot(s, v))
        .chain(
            set.implicit_stats
                .iter()
                .filter(|i| !is_metadata_implicit(i))
                .map(|i| global_slot(i.clone(), 1.0)),
        )
        .collect()
}

pub(crate) fn minion_level(
    pack: &GamePack,
    gem: u16,
    bonus: i32,
) -> Result<(u16, &MonsterLevelRecord), (u16, &'static str)> {
    let levels = &pack.minion_level_scaling;
    let err = (gem, "unknown_minion_level_scaling");
    let lookup = |n| levels.binary_search_by_key(&n, |r| r.0).map_err(|_| err);
    lookup(gem)?;
    let lo = levels.first().ok_or(err)?.0;
    let hi = levels.last().ok_or(err)?.0;
    let effective = i32::from(gem)
        .saturating_add(bonus)
        .clamp(i32::from(lo), i32::from(hi)) as u16;
    let level = levels[lookup(effective)?].1.clamp(1, 100);
    pack.monster_level(level)
        .map(|ml| (effective, ml))
        .ok_or((level, "unknown_minion_level"))
}

pub(crate) fn find_minion_variety<'a>(
    pack: &'a GamePack,
    minion_id: &str,
) -> Result<&'a crate::pack::MonsterVarietyRecord, &'static str> {
    if minion_id.trim().is_empty() {
        return Err("unknown_minion_variety");
    }
    if let Some(v) = pack.monster_varieties.iter().find(|v| v.id == minion_id) {
        return Ok(v);
    }
    for exact in [true, false] {
        let mut hits = pack.monster_varieties.iter().filter(|v| {
            let t = v.id.rsplit('/').next().unwrap_or(&v.id);
            if exact {
                t.eq_ignore_ascii_case(minion_id)
            } else {
                t.starts_with(minion_id)
            }
        });
        if let Some(first) = hits.next() {
            return if hits.next().is_some() {
                Err("ambiguous_minion_variety")
            } else {
                Ok(first)
            };
        }
    }
    Err("unknown_minion_variety")
}

/// Evidence of where an input was handled, not a claim about its numerical effect.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SourceRoute {
    EquipmentDefence,
    DisplayedDefence,
    EquipmentEffect,
    EquipmentSlot,
    RequiresGrant {
        stat: String,
    },
    ReflectedRing,
    SceptreSpirit,
    MissingSpirit,
    GemBonus,
    BuffEffect,
    BannerMaximum,
    UnplantedBanner,
    GrantedOnly,
    BuffLink {
        target: String,
    },
    BuffGem {
        target: String,
        level: u16,
        quality: u16,
    },
    GrantedBuff {
        target: String,
    },
    OutsideProjection {
        target: String,
    },
    NeedsInput {
        var: crate::ScenarioVar,
    },
    JewelSockets,
    JewelAffinity,
    JewelRadius,
    JewelAnoint,
}

#[derive(Default)]
pub(crate) struct SourceTrace(pub Option<BTreeMap<String, Vec<SourceRoute>>>);

impl SourceTrace {
    fn record(&mut self, id: &str, route: impl FnOnce() -> SourceRoute) {
        let Some(routes) = &mut self.0 else { return };
        let entries = routes.entry(id.to_owned()).or_default();
        let route = route();
        if !entries.contains(&route) {
            entries.push(route);
        }
    }
}

struct ResolveCtx<'a> {
    trace: &'a mut SourceTrace,
    out: &'a mut BuildSpec,
    registry: &'a crate::BindingRegistry,
    pack: &'a GamePack,
    mod_affinity_index: &'a OnceLock<affinity::ModAffinityIndex>,
    unsup: &'a mut Vec<UnsupportedEntry>,
    seen_ids: BTreeSet<SourceInstanceId>,
    forge: Option<Cadigan<'a>>,
    companion_share: (f64, f64),
    /// True when the selected main skill is a meta-hosted banner superseded by a planted standalone copy.
    superseded_main_banner: bool,
    valid_trigger_host: Option<&'a str>,
    accepted_player_supports: Vec<&'a str>,
}

#[derive(Default)]
pub(crate) struct SkillInputs {
    pub buffs: Vec<BuffInput>,
    pub aura_eff: f64,
    pub tactician_buff: Option<String>,
    pub reservations: Vec<reservation::ReservationGroup>,
    pub reservation_owner: Option<reservation::ReservationOwner>,
    pub unknown_equipment_spirit: bool,
    pub other_companions: usize,
    pub active_companion: Option<(f64, f64)>,
    pub is_detonation_hit: bool,
}

pub(crate) fn resolve_build_with_pack(
    out: &mut BuildSpec,
    pack: &GamePack,
    mod_affinity_index: &OnceLock<affinity::ModAffinityIndex>,
    registry: &crate::BindingRegistry,
    unsup: &mut Vec<UnsupportedEntry>,
    trace: &mut SourceTrace,
) -> SkillInputs {
    out.normalize_group_links(pack);
    let mut ctx = ResolveCtx {
        trace,
        out,
        registry,
        pack,
        mod_affinity_index,
        unsup,
        seen_ids: BTreeSet::new(),
        forge: None,
        companion_share: (0., 0.),
        superseded_main_banner: false,
        valid_trigger_host: None,
        accepted_player_supports: Vec::new(),
    };
    let mut keep = |id: &SourceInstanceId| {
        ctx.seen_ids.insert(id.clone()) || {
            ctx.unsup.log0(id.0.clone(), "", "duplicate_instance_id");
            false
        }
    };
    ctx.out.packets.retain(|p| keep(&p.instance_id));
    ctx.out.supports.retain(|s| keep(&s.packet.instance_id));
    equipment::restore_rolls(ctx.out, ctx.unsup);
    ctx.support_colours();
    for id in ctx.out.flask_unique.keys() {
        if !ctx
            .out
            .equipped_bases
            .iter()
            .any(|(slot, base)| *slot == SlotKind::Flask && base == id)
        {
            ctx.unsup.log0("flask_unique", id, "orphan_flask_rarity");
        }
    }
    for id in ctx.out.flask_quality.keys() {
        if !ctx
            .out
            .equipped_bases
            .iter()
            .any(|(slot, base)| matches!(slot, SlotKind::Flask | SlotKind::Charm) && base == id)
        {
            ctx.unsup.log0("flask_quality", id, "orphan_flask_quality");
        }
    }
    // Enforce unique/Historic jewel limits on gear-socketed jewels first, then pass the shared
    // bucket counts into `resolve_passives` so gear + tree jewels share one limit pool.
    let mut jewel_counts = BTreeMap::<&str, usize>::new();
    let mut colours = jewels::Colours::default();
    let mut gear_jewel_owners = BTreeMap::<String, Vec<usize>>::new();
    for (idx, p) in ctx.out.packets.iter().enumerate() {
        if is_player_jewel(p) {
            let owner = crate::augments::packet_item_owner(&p.instance_id.0)
                .unwrap_or(&p.instance_id.0)
                .to_owned();
            gear_jewel_owners.entry(owner).or_default().push(idx);
        }
    }
    let has_jewels = !gear_jewel_owners.is_empty() || !ctx.out.socketed_jewels.is_empty();
    if !gear_jewel_owners.is_empty() {
        let mut drop_indices = BTreeSet::new();
        for (owner, indices) in gear_jewel_owners {
            let owner_pkts: Vec<&SourcePacket> =
                indices.iter().map(|&idx| &ctx.out.packets[idx]).collect();
            let buckets = jewel_limit_buckets(pack, owner_pkts.iter().copied());
            let mut exceeded = false;
            for (bucket, limit) in &buckets {
                let count = jewel_counts.get(bucket).copied().unwrap_or(0);
                if count >= usize::from(*limit) {
                    ctx.unsup
                        .log(&owner, *bucket, f64::from(*limit), "jewel_limit_exceeded");
                    exceeded = true;
                }
            }
            if exceeded {
                drop_indices.extend(indices);
            } else {
                for bucket in buckets.keys() {
                    *jewel_counts.entry(bucket).or_default() += 1;
                }
            }
        }
        if !drop_indices.is_empty() {
            let mut idx = 0;
            ctx.out.packets.retain(|_| {
                let keep = !drop_indices.contains(&idx);
                idx += 1;
                keep
            });
        }
        ctx.out.packets.retain(|p| {
            colours.include(p);
            !is_player_jewel(p) || !p.slots.is_empty()
        });
    }
    // Gear jewels are already active. Tree jewels count only after socket validation.
    let mut spectra = ctx
        .out
        .packets
        .iter()
        .filter(|p| is_grand_spectrum(p, pack))
        .map(|p| crate::augments::packet_item_owner(&p.instance_id.0).unwrap_or(&p.instance_id.0))
        .collect::<BTreeSet<_>>()
        .len();
    if has_tree_refs(ctx.out) {
        spectra += ctx.resolve_passives(&mut jewel_counts, &mut colours);
    }
    if has_jewels {
        colours.apply(ctx.out);
    }
    if spectra > 0 {
        ctx.out
            .scenario
            .vars
            .entry(crate::ScenarioVar::GrandSpectrumCount)
            .or_insert(spectra as f64);
    }
    equipment::count_corruption(ctx.out);
    for (id, node) in std::mem::take(&mut ctx.out.skill_nodes) {
        let b = &mut ctx.out;
        let allocated = b.allocated_passives.contains(&node);
        if allocated
            && b.tree_skill(pack, node)
                .is_some_and(|(skill, _)| *skill == id)
        {
            continue;
        }
        let main = b.skill_level.as_ref().is_some_and(|(s, _)| s == &id);
        if main || allocated && b.active_buffs.iter().any(|(s, _)| s == &id) {
            ctx.unsup
                .log0(format!("passive:{node}"), &id, "invalid_skill_grant");
        }
        if main {
            b.skill_level = None;
            b.deals_no_damage = true;
        }
        b.remove_buff(&id);
    }
    ctx.resolve_equipped_bases();
    ctx.activate_planted_standalone_banners();
    let mut shot = None;
    if let Some((eid, _)) = ctx.out.skill_level.clone()
        && let Some(set) = pack.primary_skill_set(&eid)
        && !set.is_support
    {
        // The socketed ammunition owns gem bonuses and reload stats. The granted
        // attack owns delivery, support eligibility, damage and the cost per shot.
        if ctx.out.skill_parent.is_none() {
            shot = crossbow_ammo_attack(pack, set);
        }
        ctx.out.active_skill_types = shot.unwrap_or(set).skill_types.clone();
        ctx.out.active_minion_skill_types = set.minion_skill_types.clone();
        if ctx.out.skill_executor.is_some()
            && let Some(host) = ctx.out.linked_group_actives.first()
            && let Some(target) =
                pack.primary_skill_set(ctx.out.skill_parent.as_ref().unwrap_or(&eid))
            && let Some(link) = gems::embedded_rule(pack, host, target)
        {
            if link.accepts(target) {
                ctx.out
                    .active_skill_types
                    .extend_from_slice(&link.rule.added_skill_types);
            } else {
                // A rejected socket does not turn its child into a player action.
                let reason = if ctx.out.proxy_skill() {
                    "invalid_proxy_skill"
                } else {
                    "invalid_trigger_group"
                };
                ctx.unsup.log0(host, &target.effect_id, reason);
                ctx.out.deals_no_damage = true;
            }
        }
        if set
            .implicit_stats
            .iter()
            .any(|s| s == "curse_apply_as_aura")
        {
            ctx.out.skill_tags |= TagMask::AURA;
        }
        if !ctx.superseded_main_banner {
            if ctx.out.is_main_meta_child() {
                merge_meta_child_supports(ctx.out, &eid);
            } else if projects_buff(set) && !ctx.out.is_detached_from_meta() {
                sync_projected_buff_links(ctx.out, set, &eid, ctx.unsup);
            }
        }
    }
    if ctx.out.minion.is_none()
        && let Some((ref mid, _, sidx)) = ctx.out.active_minion
        && let Some(gid) = sidx.checked_sub(1).and_then(|i| {
            find_minion_variety(pack, mid)
                .ok()?
                .granted_effects
                .get(usize::from(i))
        })
        && let Some(ss) = pack.primary_skill_set(gid)
    {
        let dst = &mut ctx.out.active_minion_skill_types;
        for t in &ss.skill_types {
            if !dst.contains(t) {
                dst.push(t.clone());
            }
        }
    }
    if let Some(m) = &ctx.out.minion
        && ctx.out.active_minion_skill_types.is_empty()
    {
        ctx.out.active_minion_skill_types = m.skill_types.clone();
    }
    let mut global_supports = BTreeMap::new();
    // A flat list is only an input for legacy builds. Buff link validation
    // and quality checks must see the same owners as the reservation pass.
    if let Some(groups) = &ctx.out.reservation_groups {
        ctx.out.life_reserved_groups = groups
            .iter()
            .filter(|g| g.active_in_projection(ctx.out.reservation_sets))
            .filter_map(|g| g.life_reservation(pack))
            .collect();
    }
    let gems = ctx.resolve_linked_supports(&mut global_supports);
    ctx.out.life_reservations.clear();
    let reservations = ctx.reservations(&gems);
    let mut is_detonation_hit = false;
    if let Some((eid, lv)) = ctx.out.skill_level.clone() {
        is_detonation_hit = ctx.resolve_skill_level(&eid, lv, gems.active, shot);
        // Preserve resolved utility such as exposure. The proxy has its own
        // damage and action timing, and its payer may depend on the host.
        if ctx.out.proxy_skill() {
            ctx.out.deals_no_damage = true;
            ctx.out.skill_costs = None;
        }
    } else {
        for (v, k, r) in [
            (
                f64::from(ctx.out.skill_corrupted),
                "skill_corrupted",
                "orphan_skill_corruption",
            ),
            (
                ctx.out.skill_set_index as f64,
                "skill_set_index",
                "orphan_skill_set_index",
            ),
            (
                ctx.out.skill_quality as f64,
                "skill_quality",
                "orphan_skill_quality",
            ),
        ] {
            if v > 0.0 {
                ctx.unsup.log(format!("build:{k}"), k, v, r);
            }
        }
    }
    if let Some((ref mid, lv, _)) = ctx.out.active_minion.clone() {
        if ctx.out.minion.is_some() {
            let i = format!("active_minion:{mid}");
            ctx.unsup
                .log(i, mid, f64::from(lv), "conflicting_minion_spec");
        } else {
            ctx.resolve_minion(gems.minion);
        }
    } else if ctx.out.minion.is_none() && (ctx.out.has_squire || !ctx.out.squire_weapons.is_empty())
    {
        ctx.resolve_squire();
    }
    if let Some(enemy_level) = ctx.out.scenario.enemy_level {
        ctx.resolve_monster_level(enemy_level);
    }
    let mut other_companions = BTreeSet::new();
    for id in ctx
        .out
        .active_buffs
        .iter()
        .map(|(id, _)| id.as_str())
        .chain(ctx.out.skill_level.as_ref().map(|(id, _)| id.as_str()))
        .chain(ctx.out.has_squire.then_some("SquireCompanionPlayer"))
    {
        if pack.primary_skill_set(id).is_some_and(|s| {
            s.pack_member.is_none()
                && has_ci(&s.skill_types, "Companion")
                && !has_ci(&s.skill_types, "MinionsAreUndamagable")
        }) {
            other_companions.insert(id);
        }
    }
    let active_companion = ctx
        .out
        .skill_level
        .as_ref()
        .filter(|_| ctx.out.active_minion.is_some())
        .and_then(|(id, _)| pack.primary_skill_set(id))
        .filter(|s| is_single_companion(s))
        .map(|_| ctx.companion_share);
    let other_companions = other_companions.len();
    let tactician_buff = ctx.resolve_tactician_totem_buff().map(str::to_owned);
    let (buffs, aura_eff) =
        ctx.resolve_active_buffs(gems, &mut global_supports, tactician_buff.as_deref());
    SkillInputs {
        buffs,
        aura_eff,
        tactician_buff,
        reservations,
        reservation_owner: ctx.selected_reserver(),
        unknown_equipment_spirit: ctx.unsup.iter().any(|e| {
            matches!(
                e.reason.as_str(),
                "missing_sceptre_spirit" | "invalid_sceptre_spirit"
            )
        }),
        other_companions,
        active_companion,
        is_detonation_hit,
    }
}

const LIFE_TO_TOUGHNESS: &str =
    "combined_life_+%_instead_applies_%_to_monster_difficulty_tankiness_+%";

// Only a single damageable summon with an ordinary life pool can spend that
// life directly. Squire diverts life scaling into monster tankiness instead.
fn is_single_companion(s: &crate::SkillStatSetRecord) -> bool {
    s.pack_member.is_none()
        && has_ci(&s.skill_types, "Companion")
        && has_ci(&s.skill_types, "CreatesCompanion")
        && !has_ci(&s.skill_types, "MinionsAreUndamagable")
        && s.constant(LIFE_TO_TOUGHNESS) == 0.
        && (s.constant("skill_desired_amount_override") == 1.
            || s.constant("skill_desired_initial_amount") == 1.)
}

pub(crate) fn minion_rpn_types(owner: &[String], minion: &[String]) -> Vec<String> {
    if minion.is_empty() {
        return Vec::new();
    }
    let mut out = minion.to_vec();
    for tag in owner {
        if matches!(
            tag.as_str(),
            "CreatesMinion" | "CreatesCompanion" | "CreatesPackCompanion" | "MinionsAreUndamagable"
        ) && !out.contains(tag)
        {
            out.push(tag.clone());
        }
    }
    out
}

pub(crate) fn eval_actor_rpn(
    base_vec: &[String],
    sets: &[&crate::pack::SkillStatSetRecord],
    is_minion: bool,
) -> (Vec<bool>, Vec<bool>) {
    let n = sets.len();
    if n == 0 || base_vec.is_empty() {
        return (vec![!is_minion; n], vec![false; n]);
    }
    let base: BTreeSet<&str> = base_vec.iter().map(String::as_str).collect();
    let ok = |t: &BTreeSet<&str>, exc_t: &BTreeSet<&str>, s: &crate::pack::SkillStatSetRecord| {
        !(is_minion && s.ignore_minion_types)
            && eval_skill_type_rpn(t, &s.allowed_skill_types, true)
            && !eval_skill_type_rpn(exc_t, &s.excluded_skill_types, false)
    };
    let others = |act: &[bool], i: usize| -> BTreeSet<&str> {
        let mut t = base.clone();
        for (_, &s) in sets.iter().enumerate().filter(|&(j, _)| j != i && act[j]) {
            let add = if is_minion {
                &s.added_minion_skill_types
            } else {
                &s.added_skill_types
            };
            t.extend(add.iter().map(String::as_str));
        }
        t
    };
    let mut active = vec![false; n];
    loop {
        let next: Vec<bool> = (0..n)
            .map(|i| active[i] || ok(&others(&active, i), &base, sets[i]))
            .collect();
        if next == active {
            break;
        }
        active = next;
    }
    let matched: Vec<bool> = (0..n)
        .map(|i| {
            let t = others(&active, i);
            active[i] && ok(&t, &t, sets[i])
        })
        .collect();
    let conflict = (0..n).map(|i| active[i] && !matched[i]).collect();
    (matched, conflict)
}

fn eval_skill_type_rpn(types: &BTreeSet<&str>, tokens: &[String], empty_val: bool) -> bool {
    if tokens.is_empty() {
        return empty_val;
    }
    let mut stack: Vec<bool> = Vec::with_capacity(tokens.len());
    for tok in tokens {
        match tok.as_str() {
            "NOT" if let Some(a) = stack.pop() => stack.push(!a),
            "AND" | "OR" if let (Some(b), Some(a)) = (stack.pop(), stack.pop()) => {
                stack.push(if tok == "AND" { a && b } else { a || b });
            }
            "NOT" | "AND" | "OR" => {}
            other => stack.push(types.contains(other)),
        }
    }
    stack.into_iter().any(|b| b)
}

fn other_supports_required(id: &str) -> Option<usize> {
    match id.strip_prefix("supported_active_skill_gem_level_+_if_")? {
        "no_other_supports" => Some(0),
        "one_other_support" => Some(1),
        "two_other_supports" => Some(2),
        _ => None,
    }
}

pub(crate) fn curse_limit(extra: f64, hex_master: bool) -> usize {
    (1. + extra + f64::from(hex_master)) as usize
}

fn packet_sum(packets: &[SourcePacket], id: &str) -> f64 {
    packets
        .iter()
        .filter(|p| !p.instance_id.is_squire())
        .flat_map(|p| &p.slots)
        .filter(|s| s.stat_id == id)
        .map(|s| s.value)
        .sum()
}

pub(crate) fn single_grant<'a>(
    pack: &'a GamePack,
    set: &crate::SkillStatSetRecord,
) -> Option<&'a crate::SkillStatSetRecord> {
    let [id] = set.additional_granted_effects.as_slice() else {
        return None;
    };
    pack.primary_skill_set(id).filter(|s| !s.is_support)
}

/// Socketed crossbow ammo owns gem scaling and reload stats while its single
/// granted `CrossbowSkill` attack owns stat sets, delivery, timing, and cost.
pub(crate) fn crossbow_ammo_attack<'a>(
    pack: &'a GamePack,
    set: &crate::SkillStatSetRecord,
) -> Option<&'a crate::SkillStatSetRecord> {
    if set.is_support
        || !has_ci(&set.skill_types, "CrossbowAmmoSkill")
        || !has_ci(&set.implicit_stats, "base_deal_no_damage")
    {
        return None;
    }
    single_grant(pack, set).filter(|child| {
        has_ci(&child.skill_types, "CrossbowSkill")
            && has_ci(&child.skill_types, "Attack")
            && !is_no_dmg_set(Some(child))
    })
}

// A non-damaging spawn and its explosion are separate grants. Only project a
// unique hit when every sibling is known to have no damaging parts of its own.
fn projected_grant<'a>(
    pack: &'a GamePack,
    set: &crate::SkillStatSetRecord,
) -> Option<&'a crate::SkillStatSetRecord> {
    if set.additional_granted_effects.len() <= 1 {
        return single_grant(pack, set);
    }
    let mut hit = None;
    for id in &set.additional_granted_effects {
        let child = pack.primary_skill_set(id)?;
        if child.is_support || !child.additional_granted_effects.is_empty() {
            return None;
        }
        if has_ci(&child.skill_types, "Hit") && hit.is_none() {
            hit = Some(child);
        } else if !is_strictly_non_damaging_set(child) || has_damaging_part(pack, child) {
            return None;
        }
    }
    hit
}

fn grant_rpn_links(
    set: &crate::SkillStatSetRecord,
    sets: &[&crate::SkillStatSetRecord],
    delivery: gems::Delivery<'_>,
) -> Vec<bool> {
    let n = sets.len();
    let types = delivery.types(set);
    let (pm, pc) = if types.is_empty() {
        (vec![false; n], vec![false; n])
    } else {
        eval_actor_rpn(&types, sets, false)
    };
    if set.minion_skill_types.is_empty() {
        return pm;
    }
    let minion_types = minion_rpn_types(&types, &set.minion_skill_types);
    let (mm, mc) = eval_actor_rpn(&minion_types, sets, true);
    (0..n)
        .map(|i| (pm[i] || mm[i]) && !pc[i] && !mc[i])
        .collect()
}

fn has_damaging_part(pack: &GamePack, set: &crate::SkillStatSetRecord) -> bool {
    gems::parts(pack, set).any(|s| !is_strictly_non_damaging_set(s))
}

fn enqueue_grants<'a>(
    pack: &'a GamePack,
    ids: &'a [String],
    selected_grant: Option<&str>,
    seen: &mut BTreeSet<&'a str>,
    queue: &mut Vec<&'a crate::SkillStatSetRecord>,
) {
    for id in ids {
        if selected_grant != Some(id.as_str())
            && seen.insert(id.as_str())
            && let Some(set) = pack.primary_skill_set(id).filter(|s| !s.is_support)
        {
            queue.push(set);
        }
    }
}

// Fixed-point BFS over every non-support child reachable from `buff` and claimed supports
// (including summoned minion tags and multi-hop chains) so Pass 2 never swallows companion
// damage stats unless that granted child is already the selected main skill.
fn damaging_grant_links<'a>(
    pack: &'a GamePack,
    buff: &'a crate::SkillStatSetRecord,
    sets: &[&'a crate::SkillStatSetRecord],
    initial_claimed: &[bool],
    selected_grant: Option<&str>,
    delivery: gems::Delivery<'_>,
) -> Vec<Vec<bool>> {
    if sets.is_empty() {
        return Vec::new();
    }
    let mut seen = BTreeSet::from([buff.effect_id.as_str()]);
    let mut claimed = initial_claimed.to_vec();
    let mut expanded = vec![false; sets.len()];
    let mut queue = Vec::new();
    enqueue_grants(
        pack,
        &buff.additional_granted_effects,
        selected_grant,
        &mut seen,
        &mut queue,
    );
    let mut out = Vec::new();
    let mut head = 0;
    loop {
        for (s, (is_claimed, done)) in sets.iter().zip(claimed.iter().zip(&mut expanded)) {
            if *is_claimed && !*done {
                *done = true;
                enqueue_grants(
                    pack,
                    &s.additional_granted_effects,
                    selected_grant,
                    &mut seen,
                    &mut queue,
                );
            }
        }
        let Some(&grant) = queue.get(head) else {
            break;
        };
        head += 1;
        let links = grant_rpn_links(grant, sets, delivery);
        for (dst, &ok) in claimed.iter_mut().zip(&links) {
            *dst |= ok;
        }
        enqueue_grants(
            pack,
            &grant.additional_granted_effects,
            selected_grant,
            &mut seen,
            &mut queue,
        );
        if !is_strictly_non_damaging_set(grant) || has_damaging_part(pack, grant) {
            out.push(links);
        }
    }
    out
}

fn unmatched_support_reason(
    i: usize,
    child_claimed: &[bool],
    child_conflict: &[bool],
) -> Option<&'static str> {
    if child_claimed.get(i).copied().unwrap_or(false) {
        None
    } else if child_conflict.get(i).copied().unwrap_or(false) {
        Some("conflicting_support_types")
    } else {
        Some("inapplicable_support")
    }
}

pub(crate) use gems::is_meta_aura_link;
type BuffLinks<'a> = BTreeMap<&'a str, &'a crate::SkillStatSetRecord>;

#[derive(Default)]
struct BuffBonus<'a> {
    player: Vec<(String, &'a crate::SkillStatSetRecord, Vec<StatSlot>)>,
    local: LocalBonuses,
    granted: Option<(&'a crate::SkillStatSetRecord, LocalBonuses)>,
    gem: gems::Bonus,
    aura: f64,
    curse: f64,
    offering: f64,
    herald_mult: f64,
}

pub(crate) fn jewel_effect(stat: &str) -> Option<bool> {
    match stat {
        "local_jewel_notable_passive_in_radius_effect_+%" => Some(true),
        "local_jewel_small_passive_in_radius_effect_+%" => Some(false),
        _ => None,
    }
}

const VOICES: &str = "unique_jewel_grants_x_voices_jewel_sockets";
const ZAROKH: &str = "dummy_stat_zarokhs_gift_jewel_slot";

pub(crate) fn is_player_jewel(p: &SourcePacket) -> bool {
    p.domain.slot() == SlotKind::Jewel && !p.instance_id.is_squire()
}

fn is_grand_spectrum(p: &SourcePacket, pack: &GamePack) -> bool {
    is_player_jewel(p)
        && p.provenance.unique != Some(false)
        && p.slots.iter().any(|s| {
            s.stat_id.ends_with("_per_stackable_unique_jewel")
                && pack
                    .stats
                    .binary_search_by(|row| row.id.cmp(&s.stat_id))
                    .is_ok()
        })
}

fn shares_gem_family(
    a: &crate::pack::SkillStatSetRecord,
    b: &crate::pack::SkillStatSetRecord,
) -> bool {
    a.gem_families
        .iter()
        .any(|f| b.gem_families.iter().any(|g| g == f))
}

fn jewel_limit_buckets<'a, 'p>(
    pack: &'a GamePack,
    pkts: impl IntoIterator<Item = &'p SourcePacket>,
) -> BTreeMap<&'a str, u8> {
    let mut buckets = BTreeMap::<&'a str, u8>::new();
    if pack.jewel_limits.is_empty() {
        return buckets;
    }
    let mut record = |key: &str| {
        if let Some((rule_key, rule)) = pack.jewel_limits.get_key_value(key) {
            let bucket = rule.group.as_deref().unwrap_or(rule_key.as_str());
            buckets
                .entry(bucket)
                .and_modify(|lim| *lim = (*lim).min(rule.limit))
                .or_insert(rule.limit);
        }
    };
    for p in pkts {
        if !p.provenance.entity_id.is_empty() {
            record(&p.provenance.entity_id);
        }
        if let Some(name) = p.provenance.unique_name.as_deref() {
            record(name);
        }
        if let Some(raw) = p.provenance.raw_text.as_deref() {
            for line in raw
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with("Rarity:"))
                .take(2)
            {
                record(line);
            }
        }
        for s in &p.slots {
            record(&s.stat_id);
        }
        if p.provenance.unique != Some(false) {
            if is_grand_spectrum(p, pack) {
                record("Grand Spectrum");
            }
            if p.slots.iter().any(|s| s.stat_id == gems::SPECIFIC_SKILL) {
                record("Prism of Belief");
            }
            if p.slots.iter().any(|s| s.stat_id == VOICES) {
                record("Voices");
            }
        }
    }
    buckets
}

fn is_voices_socket(node: &crate::pack::PassiveNodeRecord) -> bool {
    node.is_jewel_socket && node.id.starts_with("voices_jewel_slot")
}

fn is_sinister_socket(node: &crate::pack::PassiveNodeRecord) -> bool {
    is_voices_socket(node) || node.stats.iter().any(|(s, _)| s == ZAROKH)
}

fn valid_sockets<T>(
    pack: &GamePack,
    entries: &[(u32, T)],
    prefix: &str,
    unsup: &mut Vec<UnsupportedEntry>,
) -> BTreeSet<u32> {
    let mut counts = BTreeMap::<u32, usize>::new();
    for (gid, _) in entries {
        *counts.entry(*gid).or_default() += 1;
    }
    let mut valid = BTreeSet::new();
    for (gid, count) in counts {
        let reason = match pack.passive(gid) {
            _ if count > 1 => "duplicate_jewel_socket",
            None => "unknown_passive_graph_id",
            Some(n) if !n.is_jewel_socket => "non_jewel_socket_node",
            Some(_) => {
                valid.insert(gid);
                continue;
            }
        };
        let key = format!("{prefix}:{gid}");
        unsup.log(key.clone(), key, f64::from(gid), reason);
    }
    valid
}

pub(crate) fn strip_stat_sums<const N: usize>(
    packets: &mut Vec<SourcePacket>,
    keys: [&str; N],
) -> ([f64; N], usize) {
    strip_stat_sums_where(packets, keys, |_| true, |_| {})
}

fn strip_stat_sums_where<const N: usize>(
    packets: &mut Vec<SourcePacket>,
    keys: [&str; N],
    include: impl Fn(&SourcePacket) -> bool,
    mut consumed: impl FnMut(&str),
) -> ([f64; N], usize) {
    let mut sums = [0.0_f64; N];
    let mut stripped = 0usize;
    packets.retain_mut(|pkt| {
        if pkt.instance_id.is_squire() || !include(pkt) {
            return true;
        }
        let had = !pkt.slots.is_empty();
        pkt.slots.retain(|s| {
            let Some(i) = keys.iter().position(|&k| k == s.stat_id) else {
                return true;
            };
            consumed(&pkt.instance_id.0);
            sums[i] += s.value;
            stripped += 1;
            false
        });
        !had || !pkt.slots.is_empty()
    });
    (sums, stripped)
}

pub(crate) fn strip_stat_sum(packets: &mut Vec<SourcePacket>, key: &str) -> (f64, usize) {
    let ([sum], stripped) = strip_stat_sums(packets, [key]);
    (sum, stripped)
}

fn dedup_node_overrides<T: PartialEq>(
    items: impl IntoIterator<Item = (u32, T)>,
    (pfx, stat_pfx, dup_r, conf_r): (&str, &str, &str, &str),
    unsup: &mut Vec<UnsupportedEntry>,
) -> BTreeMap<u32, Option<T>> {
    let mut acc: BTreeMap<u32, (T, bool, bool)> = BTreeMap::new();
    for (gid, val) in items {
        if let Some((first, dup, conf)) = acc.get_mut(&gid) {
            *if *first == val { dup } else { conf } = true;
        } else {
            acc.insert(gid, (val, false, false));
        }
    }
    acc.into_iter()
        .map(|(gid, (val, dup, conf))| {
            let ok = !(conf || dup);
            if !ok {
                let r = if conf { conf_r } else { dup_r };
                unsup.log(
                    format!("{pfx}:{gid}"),
                    format!("{stat_pfx}:{gid}"),
                    f64::from(gid),
                    r,
                );
            }
            (gid, ok.then_some(val))
        })
        .collect()
}

impl<'a> ResolveCtx<'a> {
    fn emit(
        &mut self,
        id: String,
        dom: SourceDomain,
        slots: Vec<StatSlot>,
        tgt: Option<u8>,
    ) -> bool {
        if slots.is_empty() {
            return false;
        }
        if !self.seen_ids.insert(SourceInstanceId(id.clone())) {
            self.unsup.log0(id, "", "duplicate_instance_id");
            return false;
        }
        if let Some(t) = tgt {
            self.out.packet_targets.insert(id.clone(), t);
        }
        self.out.packets.push_src(id, dom, slots);
        true
    }

    fn emit_skill(
        &mut self,
        id: String,
        set: &crate::pack::SkillStatSetRecord,
        mut slots: Vec<StatSlot>,
        tgt: Option<u8>,
    ) -> bool {
        // Spatial and movement parameters belong to the selected skill, not the character.
        // Keep separate names for a minion and its owner's simultaneous active skill.
        let minion = id.starts_with("minion_skill:");
        let consumes_infusion = has_ci(&self.out.active_skill_types, "ConsumesInfusion");
        if minion || id.starts_with("active_skill:") {
            slots.retain(|s| {
                let detail = !minion
                    && crate::plugins::detail(&s.stat_id, s.value, consumes_infusion).is_some();
                if !detail
                    && !(minion && s.stat_id == "base_skill_effect_duration")
                    && !matches!(
                        s.stat_id.as_str(),
                        "active_skill_base_area_of_effect_radius"
                            | "active_skill_base_secondary_area_of_effect_radius"
                            | "active_skill_base_tertiary_area_of_effect_radius"
                            | "melee_conditional_step_distance"
                            | "moving_melee_conditional_step_distance"
                            | "spell_maximum_action_distance_+%"
                            | "attack_maximum_action_distance_+"
                            | crate::calc::ACTION_MOVEMENT
                            | "movement_speed_acceleration_+%_per_second_while_performing_action"
                            | "movement_speed_while_performing_action_locked_duration_%"
                    )
                {
                    return true;
                }
                self.out.resolved_slots += usize::from(detail);
                let params = self
                    .out
                    .skill_set
                    .get_or_insert_with(|| crate::SkillSetInput {
                        effect_id: set.effect_id.clone(),
                        set_id: set.set_id.clone(),
                        authored_stats: vec![],
                        inherited_stats: vec![],
                        ignored_stats: vec![],
                    });
                let key = if minion {
                    format!("minion:{}", s.stat_id)
                } else {
                    s.stat_id.clone()
                };
                params.authored_stats.push((key, s.value));
                false
            });
        }
        let dom = SourceDomain::Skill {
            effect_id: set.effect_id.clone(),
            set_id: set.set_id.clone(),
        };
        self.emit(id, dom, slots, tgt)
    }

    fn unambiguous_jewel(&self, gid: u32, p: &SourcePacket) -> bool {
        let allocated = &self.out.allocated_passives;
        if !is_player_jewel(p) || allocated.iter().filter(|&&id| id == gid).count() > 1 {
            return false;
        }
        // Imports keep the first binding after reporting a conflicting socket or item.
        let slots = &self.pack.jewel_slots;
        !self
            .out
            .import_unsupported
            .iter()
            .any(|u| match u.reason.as_str() {
                "duplicate_jewel_socket" => {
                    u.stat_id == format!("node_id:{gid}")
                        || slots
                            .iter()
                            .any(|&(i, id)| id == gid && u.stat_id == format!("PassiveJewel_{i}"))
                }
                "duplicate_item_ref" if let Some(id) = u.stat_id.strip_prefix("item_id:") => {
                    p.instance_id.0.starts_with(&format!("import_item_{id}_"))
                }
                _ => false,
            })
    }

    fn voices_sockets(
        &mut self,
        active: &BTreeSet<u32>,
        dup_jewel_ids: &BTreeSet<SourceInstanceId>,
    ) -> BTreeSet<u32> {
        let pack = self.pack;
        let parents = || {
            self.out
                .socketed_jewels
                .iter()
                .filter(|(gid, _)| active.contains(gid))
                .flat_map(|(gid, packets)| packets.iter().map(move |p| (*gid, p)))
        };
        let mut grants = Vec::new();
        for (gid, p) in parents() {
            for s in &p.slots {
                if s.stat_id == VOICES {
                    grants.push((gid, p, s));
                }
            }
        }
        let valid_source = |gid, p: &SourcePacket| {
            let id = &p.instance_id;
            self.unambiguous_jewel(gid, p)
                && p.provenance.unique != Some(false)
                && !dup_jewel_ids.contains(id)
                && pack
                    .passive(gid)
                    .is_some_and(|n| n.id.starts_with("jewel_slot"))
        };
        // Voices is limited to one. Its three rolls are narrower than the CSD
        // display range and the number of positions reserved on the tree.
        if let &[(gid, p, s)] = grants.as_slice()
            && matches!(s.value, 2. | 3. | 4.)
            && !s.is_local
            && valid_source(gid, p)
        {
            let count = s.value as usize;
            let sockets: BTreeSet<_> = pack
                .jewel_slots
                .iter()
                .filter_map(|&(_, id)| is_voices_socket(pack.passive(id)?).then_some(id))
                .take(count)
                .collect();
            if sockets.len() == count {
                self.out.resolved_slots += 1;
                self.trace
                    .record(&p.instance_id.0, || SourceRoute::JewelSockets);
                return sockets;
            }
        }
        for (_, p, s) in grants {
            self.unsup.log(
                &p.instance_id.0,
                VOICES,
                s.value,
                "invalid_voices_jewel_sockets",
            );
        }
        BTreeSet::new()
    }

    fn resolve_passives(
        &mut self,
        jewel_counts: &mut BTreeMap<&'a str, usize>,
        colours: &mut jewels::Colours,
    ) -> usize {
        let pack = self.pack;
        let mut overrides = dedup_node_overrides(
            self.out.passive_variant_overrides.iter().copied(),
            (
                "variant_override",
                "passive_variant_override",
                "duplicate_variant_override",
                "conflicting_variant_override",
            ),
            self.unsup,
        );
        for (&gid, slot) in &mut overrides {
            let Some(ov) = *slot else { continue };
            let err = [gid, ov].into_iter().find_map(|id| match pack.passive(id) {
                None => Some((id, "unknown_passive_graph_id")),
                Some(n) if is_decorative_mastery_passive(n) => Some((id, "unallocatable_passive")),
                Some(_) => None,
            });
            if let Some((id, reason)) = err {
                *slot = None;
                let (i, s) = (format!("passive:{gid}"), format!("passive_graph_id:{id}"));
                self.unsup.log(i, s, f64::from(id), reason);
            }
        }
        let sinister = |gid| pack.passive(gid).is_some_and(is_sinister_socket);
        let mut allocated_set = BTreeSet::new();
        let mut rejected_passives = BTreeSet::new();
        let mut unique = Vec::new();
        for &id in &self.out.allocated_passives {
            if let Some(node) = pack.passive(id) {
                if is_voices_socket(node) {
                    continue;
                }
                if is_decorative_mastery_passive(node) {
                    if rejected_passives.insert(id) {
                        self.unsup.log(
                            format!("passive:{id}"),
                            format!("passive_graph_id:{id}"),
                            f64::from(id),
                            "unallocatable_passive",
                        );
                    }
                    continue;
                }
            }
            if allocated_set.insert(id) {
                unique.push(id);
            }
        }
        let j_ok = valid_sockets(pack, &self.out.socketed_jewels, "socket_jewel", self.unsup);
        let mut active: BTreeSet<_> = j_ok
            .intersection(&allocated_set)
            .copied()
            .filter(|&id| !sinister(id))
            .collect();
        // Enforce unique/Historic jewel limits before Voices grants, anoints, radius grants,
        // and packet emission so exceeded sockets fail closed across every jewel path.
        let mut dup_jewel_ids = BTreeSet::new();
        let mut exceeded_jewels = BTreeSet::new();
        for (gid, pkts) in &mut self.out.socketed_jewels {
            if !active.contains(gid) {
                continue;
            }
            pkts.retain(|p| {
                self.seen_ids.insert(p.instance_id.clone()) || {
                    dup_jewel_ids.insert(p.instance_id.clone());
                    self.unsup
                        .log0(&p.instance_id.0, "", "duplicate_instance_id");
                    false
                }
            });
            let buckets = jewel_limit_buckets(pack, pkts.iter());
            let mut exceeded = false;
            for (bucket, limit) in &buckets {
                let count = jewel_counts.get(bucket).copied().unwrap_or(0);
                if count >= usize::from(*limit) {
                    self.unsup.log(
                        format!("socket_jewel:{gid}"),
                        *bucket,
                        f64::from(*limit),
                        "jewel_limit_exceeded",
                    );
                    exceeded = true;
                }
            }
            if exceeded {
                active.remove(gid);
                exceeded_jewels.insert(*gid);
                continue;
            }
            for bucket in buckets.keys() {
                *jewel_counts.entry(bucket).or_default() += 1;
            }
        }
        // Resolve grants once from ordinary sockets, never from their children.
        let voices = self.voices_sockets(&active, &dup_jewel_ids);
        let enabled = |gid| allocated_set.contains(&gid) || voices.contains(&gid);
        for (gid, packets) in &self.out.socketed_jewels {
            if packets.is_empty() || !j_ok.contains(gid) || !sinister(*gid) || !enabled(*gid) {
                continue;
            }
            if packets.iter().any(|p| {
                !self.unambiguous_jewel(*gid, p)
                    || p.provenance.unique != Some(false)
                    || p.slots.iter().any(|s| s.stat_id == VOICES)
            }) {
                self.unsup.log0(
                    format!("socket_jewel:{gid}"),
                    "jewel",
                    "invalid_sinister_jewel",
                );
            } else {
                active.insert(*gid);
            }
        }
        let mut seen = allocated_set.clone();
        let a_ok = valid_sockets(
            pack,
            &self.out.socketed_jewel_anoints,
            "socket_jewel_anoint",
            self.unsup,
        );
        for (s, gs) in std::mem::take(&mut self.out.socketed_jewel_anoints) {
            for &ag in &gs {
                let reason = match pack.passive(ag) {
                    None => Some("unknown_passive_graph_id"),
                    Some(node) if is_decorative_mastery_passive(node) => {
                        Some("unallocatable_passive")
                    }
                    Some(_) => None,
                };
                if let Some(reason) = reason {
                    let (i, st) = (
                        format!("socket_jewel_anoint:{s}:{ag}"),
                        format!("passive_graph_id:{ag}"),
                    );
                    self.unsup.log(i, st, f64::from(ag), reason);
                }
            }
            if a_ok.contains(&s) && enabled(s) && !exceeded_jewels.contains(&s) {
                if sinister(s) && !active.contains(&s) {
                    // An anoint without item packets cannot prove non-unique rarity.
                    self.unsup.log0(
                        format!("socket_jewel_anoint:{s}"),
                        "jewel",
                        "invalid_sinister_jewel",
                    );
                    continue;
                }
                if self.trace.0.is_some()
                    && gs.iter().any(|&id| {
                        pack.passive(id)
                            .is_some_and(|n| !is_decorative_mastery_passive(n))
                    })
                {
                    self.trace
                        .record(&format!("socket_jewel:{s}"), || SourceRoute::JewelAnoint);
                }
                unique.extend(gs.into_iter().filter(|&id| {
                    pack.passive(id)
                        .is_some_and(|n| !is_decorative_mastery_passive(n))
                        && seen.insert(id)
                }));
            }
        }
        let class = pack.class_overrides.get(&self.out.class_name);
        let definition = |gid| {
            let normal = class.and_then(|m| m.get(&gid)).copied().unwrap_or(gid);
            let id = overrides.get(&gid).copied().unwrap_or(Some(normal))?;
            Some((id, id != normal))
        };
        const SMALL: &str = "small_passives_effect_+%";
        const SOCKET: &str = "phylactery_jewel_socket_effect_+%";
        const NON_UNIQUE_RADIUS: &str = "ascendancy_non_unique_jewel_radius_+%";
        const LIFE_REMNANTS_GRANT: &str = "life_remnants_gain_per_globe";
        let bonus = |gid, stat: &str| {
            definition(gid)
                .and_then(|(id, _)| pack.passive(id))
                .and_then(|n| n.stats.iter().find(|(k, _)| k == stat))
                .map_or(0., |(_, v)| f64::from(*v))
        };
        let bonus_pct: f64 = unique.iter().map(|&id| bonus(id, SMALL)).sum();
        let non_unique_radius_pct: f64 =
            unique.iter().map(|&id| bonus(id, NON_UNIQUE_RADIUS)).sum();
        // Campaign rewards and class starts are not allocatable passive skills.
        let tree_skill = |n: &crate::PassiveNodeRecord| {
            !n.is_keystone
                && !n.is_jewel_socket
                && n.ascendancy.is_none()
                && !n.id.starts_with("QuestFlagRewardPassive")
                && !is_class_start_passive(n)
        };
        // Effect modifiers also scale anointed nodes. Flat grants count allocated nodes only.
        let mut radius_bonus = BTreeMap::<u32, f64>::new();
        let mut rj_slots = Vec::new();
        for &(sock_gid, radius, notable_only, ref sid, val) in &self.out.radius_jewel_grants {
            if !enabled(sock_gid) || exceeded_jewels.contains(&sock_gid) {
                continue;
            }
            if sinister(sock_gid) {
                if !active.contains(&sock_gid) {
                    // A radius grant without item packets cannot prove non-unique rarity.
                    self.unsup.log0(
                        format!("radius_jewel:{sock_gid}"),
                        "jewel",
                        "invalid_sinister_jewel",
                    );
                }
                continue;
            }
            let missing = |u: &mut Vec<UnsupportedEntry>| {
                u.log(
                    format!("radius_jewel:{sock_gid}"),
                    sid,
                    val,
                    "missing_passive_positions",
                );
            };
            let Some((x, y)) = pack.passive(sock_gid).and_then(|n| n.pos) else {
                missing(self.unsup);
                continue;
            };
            let scope = jewel_effect(sid);
            let scales = scope.is_some();
            let notable_only = scope.unwrap_or(notable_only);
            let is_unique = self.out.unique_radius_jewel_sockets.contains(&sock_gid)
                || self.out.socketed_jewels.iter().any(|(g, pkts)| {
                    *g == sock_gid && pkts.iter().any(|p| p.provenance.unique == Some(true))
                });
            let r = if !is_unique && non_unique_radius_pct != 0. {
                (f64::from(radius) * (1. + non_unique_radius_pct / 100.).max(0.)).round() as i64
            } else {
                i64::from(radius)
            };
            let mut count = 0u32;
            let mut incomplete = false;
            for &gid in &unique {
                if gid == sock_gid || (!scales && !allocated_set.contains(&gid)) {
                    continue;
                }
                let Some(node) = pack.passive(gid) else {
                    continue;
                };
                if !tree_skill(node) || node.is_notable != notable_only {
                    continue;
                }
                let Some((nx, ny)) = node.pos else {
                    incomplete = true;
                    continue;
                };
                let (dx, dy) = (i64::from(nx.abs_diff(x)), i64::from(ny.abs_diff(y)));
                if dx > r || dy > r || dx * dx + dy * dy > r * r {
                    continue;
                }
                if scales {
                    *radius_bonus.entry(gid).or_default() += val;
                } else {
                    count += 1;
                }
            }
            if incomplete {
                missing(self.unsup);
            } else if scales {
                self.out.resolved_slots += 1;
            }
            if !incomplete && self.trace.0.is_some() {
                self.trace.record(&format!("socket_jewel:{sock_gid}"), || {
                    SourceRoute::JewelRadius
                });
            }
            if count > 0 {
                rj_slots.push(global_slot(sid, val * f64::from(count)));
            }
        }

        let mut has_tw = false;
        let mut grants = BTreeSet::new();
        for gid in unique {
            let Some((eff_id, is_ov)) = definition(gid) else {
                continue;
            };
            let Some(node) = pack.passive(eff_id) else {
                let (i, s) = (
                    format!("passive:{gid}"),
                    format!("passive_graph_id:{eff_id}"),
                );
                self.unsup
                    .log(i, s, f64::from(eff_id), "unknown_passive_graph_id");
                continue;
            };
            let has_s = |k: &str| node.stats.iter().any(|(s, _)| s == k);
            let forge = Cadigan::grant(pack, node).filter(|_| self.forge.is_none());
            self.forge = self.forge.or(forge);
            has_tw |= has_s("display_travellers_wisdom_extra_attribute_options");
            // The position owns size and radius, even if a class replaces its stats.
            let position = pack.passive(gid).unwrap_or(node);
            let scalable =
                !is_ov && tree_skill(position) && !has_s("display_passive_attribute_text");
            let mult = if scalable {
                let small = if position.is_notable { 0. } else { bonus_pct };
                let radius = radius_bonus.get(&gid).copied().unwrap_or_default();
                (1. + (small + radius) / 100.).max(0.)
            } else {
                1.
            };
            let slots = node
                .stats
                .iter()
                .filter(|(k, value)| {
                    let grant = *value == 1
                        && matches!(k.as_str(), equipment::RING_GRANT | equipment::COIN_GRANT);
                    if grant {
                        grants.insert(k.as_str());
                    }
                    let life_remnants = k == LIFE_REMNANTS_GRANT
                        && *value == 1
                        && pack
                            .passive_skills
                            .get(&eff_id)
                            .is_some_and(|(s, _)| s == "LifeRemnantsPlayer");
                    let resolved = grant
                        || (k == SOCKET || k == ZAROKH) && position.is_jewel_socket
                        || k == NON_UNIQUE_RADIUS
                        || life_remnants
                        || forge.is_some() && Cadigan::STATS.contains(&k.as_str());
                    self.out.resolved_slots += usize::from(resolved);
                    !resolved && k != SMALL
                })
                .map(|(k, v)| {
                    let r = f64::from(*v);
                    global_slot(k, if mult != 1.0 { (r * mult).floor() } else { r })
                })
                .collect();
            self.emit(
                format!("passive:{gid}:{}", node.id),
                SourceDomain::Passive,
                slots,
                None,
            );
        }

        // Keep the imported slots intact so a passive change can reactivate their rolls.
        self.out.packets.retain(|p| {
            let Some(stat) = equipment::required_grant(p).filter(|k| !grants.contains(k)) else {
                return true;
            };
            self.trace
                .record(&p.instance_id.0, || SourceRoute::RequiresGrant {
                    stat: stat.into(),
                });
            false
        });
        let mut attr_slots = Vec::new();
        let unique_choices = dedup_node_overrides(
            self.out
                .passive_attribute_choices
                .iter()
                .map(|(g, c)| (*g, c.as_str())),
            (
                "attr_override",
                "passive_attribute_override",
                "duplicate_attribute_override",
                "conflicting_attribute_override",
            ),
            self.unsup,
        );
        for (gid, choice) in unique_choices
            .into_iter()
            .filter_map(|(g, c)| Some((g, c?)))
        {
            let mut fail = |r| {
                let s = format!("passive_attribute_override:{gid}");
                self.unsup
                    .log(format!("attr_override:{gid}"), s, f64::from(gid), r);
            };
            let Some(node) = definition(gid).and_then(|(id, _)| pack.passive(id)) else {
                fail("unknown_passive_graph_id");
                continue;
            };
            if !node
                .stats
                .iter()
                .any(|(k, _)| k == "display_passive_attribute_text")
            {
                fail("non_attribute_passive_override");
                continue;
            }
            let sid = match choice {
                "str" => "base_strength",
                "dex" => "base_dexterity",
                "int" => "base_intelligence",
                "defences" | "damage" | "cost_efficiency" if !has_tw => continue,
                "defences" => "global_armour_evasion_energy_shield_+%",
                "damage" => "damage_+%",
                "cost_efficiency" => "base_mana_cost_efficiency_+%",
                _ => {
                    fail("invalid_attribute_override");
                    continue;
                }
            };
            if allocated_set.contains(&gid) {
                attr_slots.push(global_slot(sid, 5.));
            }
        }
        self.emit(
            "tree_attribute_overrides".into(),
            SourceDomain::Passive,
            attr_slots,
            None,
        );
        let mut spectra = 0;
        for (gid, mut pkts) in std::mem::take(&mut self.out.socketed_jewels) {
            if !active.contains(&gid) {
                continue;
            }
            if sinister(gid) {
                pkts.retain(|p| {
                    self.seen_ids.insert(p.instance_id.clone()) || {
                        self.unsup
                            .log0(&p.instance_id.0, "", "duplicate_instance_id");
                        false
                    }
                });
            }
            for p in &pkts {
                colours.include(p);
            }
            if !sinister(gid) {
                let (_, n) = strip_stat_sum(&mut pkts, VOICES);
                self.out.resolved_slots += n;
                let pct = bonus(gid, SOCKET);
                for p in &mut pkts {
                    equipment::scale_item(pack, p, pct, false);
                }
            }
            spectra += usize::from(pkts.iter().any(|p| is_grand_spectrum(p, pack)));
            pkts.retain(|p| !p.slots.is_empty());
            self.out.packets.extend(pkts);
        }
        self.emit(
            "radius_jewel_grants".into(),
            SourceDomain::Passive,
            rj_slots,
            None,
        );
        spectra
    }

    fn resolve_equipped_bases(&mut self) {
        let pack = self.pack;
        let mut seen_weapon_slots = BTreeSet::new();
        let mut gear = Vec::new();
        let mut hand_gear = Vec::new();

        let fail_base = |u: &mut Vec<UnsupportedEntry>, i, b: String, r| {
            u.log0(format!("base:{i}:{b}"), b, r);
        };
        for (idx, (slot, base_id)) in self.out.equipped_bases.clone().into_iter().enumerate() {
            let Some(base) = pack.base_item(&base_id) else {
                fail_base(self.unsup, idx, base_id, "unknown_base_item_id");
                continue;
            };
            if !base_fits_slot(slot, base) {
                fail_base(self.unsup, idx, base_id, "slot_mismatch");
                continue;
            }

            if matches!(slot, SlotKind::Flask | SlotKind::Charm) && base.flask.is_none() {
                fail_base(self.unsup, idx, base_id, "missing_flask_properties");
                continue;
            }
            let off_hand = equipment::is_off_hand_slot(slot, &base.id);
            let physical_slot = if off_hand {
                Some(SlotKind::WeaponOff)
            } else if slot == SlotKind::WeaponMain {
                Some(SlotKind::WeaponMain)
            } else {
                None
            };
            if let Some(ps) = physical_slot
                && !seen_weapon_slots.insert(ps)
            {
                fail_base(self.unsup, idx, base_id, "duplicate_weapon_slot");
                continue;
            }
            if base.armour.is_some() || slot.is_weapon() {
                gear.push((slot, base));
            }
            if physical_slot.is_some() {
                hand_gear.push((slot, base));
            }
            if let Some(wp) = base.weapon
                && slot.is_weapon()
            {
                let mut spec = WeaponSpec {
                    slot,
                    base_phys_min: f64::from(wp.damage_min),
                    base_phys_max: f64::from(wp.damage_max),
                    base_aps: rate_from_ms(wp.speed_ms),
                    base_range_dm: if matches!(
                        base_id.rsplit('/').nth(1),
                        Some("Bows" | "Crossbows" | "Traps")
                    ) {
                        0
                    } else {
                        wp.range_max.try_into().unwrap_or_default()
                    },
                    base_crit_pct: f64::from(wp.crit_chance) / 100.0,
                    ..Default::default()
                };
                if slot == SlotKind::WeaponMain && wp.reload_time_ms > 0 {
                    self.out.skill_reload_time_ms = Some(f64::from(wp.reload_time_ms));
                }
                if let Some(ex) = self.out.weapons.iter_mut().find(|w| w.slot == slot) {
                    (spec.ignore_poison_cap, spec.base_poison_dps) =
                        (ex.ignore_poison_cap, ex.base_poison_dps);
                    *ex = spec;
                } else {
                    self.out.weapons.push(spec);
                }
            }
            let imported = self.out.skip_base_implicits;
            if imported && base.weapon.is_none() {
                continue;
            }
            for mod_id in &base.implicit_mods {
                let Some(m) = pack.item_mod(mod_id) else {
                    let i = format!("implicit:{idx}:{base_id}:{mod_id}");
                    self.unsup.log0(i, mod_id, "unknown_implicit_mod_id");
                    continue;
                };
                let slots = m
                    .stats
                    .iter()
                    // Item text contains rolled implicits, never the hidden weapon base.
                    .filter(|s| !imported || s.stat_id.starts_with("local_weapon_implicit_hidden_"))
                    .map(|s| StatSlot {
                        stat_id: s.stat_id.clone(),
                        value: f64::from(s.max),
                        is_local: s.is_local,
                    })
                    .collect();
                let i = format!("implicit:{idx}:{slot:?}:{base_id}:{mod_id}");
                let start = self.out.packets.len();
                self.emit(
                    i,
                    SourceDomain::Item {
                        slot,
                        is_local_section: false,
                    },
                    slots,
                    None,
                );
                if let Some(pkt) = self.out.packets.get_mut(start) {
                    pkt.provenance.entity_id.clone_from(&base_id);
                    if let Some(mask) = m.affinity_tags {
                        pkt.provenance.mod_tags = Some(
                            pack.affinities
                                .tags
                                .iter()
                                .filter(|&(_, &bit)| mask & bit != 0)
                                .map(|(name, _)| name.as_str())
                                .collect::<Vec<_>>()
                                .join(",")
                                .into_boxed_str(),
                        );
                    }
                }
            }
        }
        crate::augments::apply(self.out, pack, self.unsup);
        self.resolve_weapon_offhand_legality(&hand_gear);
        equipment::item_bonuses(pack, self.out, false, self.trace);
        self.resolve_affinities();
        self.resolve_resistance_mod_counts();
        equipment::resolve_preapplied_explicit_magnitudes(self.out, self.trace);
        // Affinity tags belong to the native item roll, before socket multiplication.
        crate::augments::resolve_filled_sockets(self.out, pack);
        self.resolve_hand_wraps(&gear);
        self.resolve_disabled_chest(&gear);
        let shield_block = self.strip_sum("block_chance_from_equipped_shield_is_%");
        if !self.out.equipped_bases.is_empty() {
            self.resolve_sceptres(&gear);
            self.resolve_defences(&gear, shield_block);
        }
    }

    fn resolve_skill_level(
        &mut self,
        eid: &str,
        level: u16,
        bonus: gems::Bonus,
        shot: Option<&crate::SkillStatSetRecord>,
    ) -> bool {
        let (out, pack, u) = (&mut *self.out, self.pack, &mut *self.unsup);
        let err = |u: &mut Vec<UnsupportedEntry>, lv: u16, v: f64, r: &str| {
            let (i, s) = (
                format!("skill:{eid}:{lv}"),
                format!("skill_level:{eid}:{lv}"),
            );
            u.log(i, s, v, r);
        };
        let owner = pack.primary_skill_set(eid);
        if owner.is_some_and(|s| s.is_support) {
            err(u, level, f64::from(level), "support_as_active_skill");
            return false;
        }
        let set_i = out.skill_set_index;
        let base_set = if shot.is_some() { 0 } else { set_i };
        let row = if out.skill_parent.is_some() {
            let cap = owner.map_or(0, |s| s.socket_level_cap);
            let copied = if cap == 0 {
                Some(1)
            } else {
                bonus.socket_level(pack, out).map(|lv| lv.min(cap))
            };
            copied.and_then(|lv| pack.find_skill_level(eid, set_i, lv))
        } else {
            bonus.record(pack, eid, base_set, level)
        };
        let Some(rec) = row else {
            out.deals_no_damage = true;
            let r = if base_set > 0 {
                "unknown_skill_set_index"
            } else {
                "unknown_skill_level"
            };
            err(u, level, f64::from(base_set), r);
            return false;
        };
        let q = bonus.quality(out.skill_quality);
        if out.is_main_meta_child() {
            out.deals_no_damage = true;
            sync_projected_buff(out, eid, rec.level, q);
            return false;
        }
        let ammo = shot.and(owner).map(|set| (set, rec));
        let (eid, owner, rec) = if let Some(attack) = shot {
            let Some(row) = pack.find_skill_level(&attack.effect_id, set_i, rec.level) else {
                out.deals_no_damage = true;
                let (lv, v, r) =
                    if set_i > 0 && pack.skill_level_slice(&attack.effect_id, set_i).is_empty() {
                        (level, f64::from(set_i), "unknown_skill_set_index")
                    } else {
                        (rec.level, f64::from(rec.level), "unknown_skill_level")
                    };
                err(u, lv, v, r);
                return false;
            };
            (attack.effect_id.as_str(), Some(attack), row)
        } else {
            (eid, owner, rec)
        };
        let selected = damage_row(pack, rec, i64::from(q));
        out.skill_hit_tags = owner.map(|s| selected.hit_tags(s, pack));
        let is_detonation_hit = owner.is_some_and(|base| selected.detonates(base, pack));
        let effect_only = owner.is_some_and(|s| selected.effect_only(s));
        let native_dot = has_dot(&selected.stats);
        let intrinsic_crit = selected.intrinsic_crit();
        let DamageRow {
            level: rec,
            set: selected_set,
            primary,
            mut stats,
            range,
            attack_multiplier,
        } = selected;
        const ATTACK_MS: &str = "main_hand_base_weapon_attack_duration_ms";
        let weapon_ms = stats.get(ATTACK_MS).copied().unwrap_or_default();
        const GAS: &str = "display_fake_attack_hit_gas_poison";
        const BURST: &str = "display_fake_attack_hit_poison";
        let emits = |id| selected_set.is_some_and(|s| has_ci(&s.implicit_stats, id));
        let fake_hit_poison = emits(GAS) || emits(BURST);
        // A cloud that removes its owner's poison prohibition to spread an existing
        // poison has no independent damage roll. Its source cannot be inferred.
        let spread = emits(GAS)
            && rec.base_multiplier == Some(0)
            && selected_set.is_some_and(|s| has_ci(&s.ignored_stats, "cannot_poison"))
            && owner.is_some_and(|s| has_ci(&s.implicit_stats, "cannot_poison"));
        // An event-derived explosion may be a child of a weapon attack, without
        // using that attack's base damage. A real attack multiplier takes priority.
        let event_only =
            range.is_none() && emits(SECONDARY_DAMAGE) && rec.base_multiplier.unwrap_or(0) == 0;
        for (id, applies) in [
            (GAS, spread),
            (IGNITE_BASIS, emits(IGNITE_BASIS)),
            (SECONDARY_DAMAGE, event_only),
        ] {
            if applies {
                u.log(
                    format!("active_skill:{eid}:{level}"),
                    id,
                    1.,
                    "complex_mechanic",
                );
            }
        }
        // Zero represents a 100% attack only for attacks. A Hit tag on its own
        // says nothing about the source of the damage.
        let is_ballista = |s: &crate::SkillStatSetRecord| {
            has_ci(&s.implicit_stats, "base_skill_is_ballistified")
                || has_ci(&s.implicit_stats, "base_skill_summons_ballista_totems")
        };
        if selected_set.is_some_and(is_ballista)
            || out
                .skill_parent
                .as_deref()
                .and_then(|id| pack.primary_skill_set(id))
                .is_some_and(|p| has_ci(&p.skill_types, "TotemsAreBallistae") || is_ballista(p))
        {
            out.skill_tags |= crate::TagMask::BALLISTA;
        }
        let no_attack =
            rec.base_multiplier.unwrap_or(0) == 0 && !has_ci(&out.active_skill_types, "Attack");
        if let Some(BaseRange { source, min, max }) = range {
            out.skill_tags |= source;
            if effect_only {
                out.deals_no_damage = true;
                // A fixed Chill basis is known. Repeated Ignites need the field's
                // application history, independently of any damage rate it grants.
                let cold = crate::DamageType::Cold.idx();
                out.chill_basis = (min[cold] + max[cold]) * 0.5;
            }
            stats.retain(|id, v| {
                let Some((_, i, upper)) = BaseRange::channel(id) else {
                    return true;
                };
                if effect_only && upper && i == crate::DamageType::Fire.idx() && *v > 0. {
                    u.log(
                        format!("active_skill:{eid}:{level}"),
                        *id,
                        *v,
                        "complex_mechanic",
                    );
                }
                false
            });
            out.spell_base = Some(crate::calc::SpellSpec {
                base_min: Some(min),
                base_max: Some(max),
                base_cast_rate: rate_from_ms(rec.cast_time_ms),
                base_crit_pct: rec.spell_crit_pct(pack),
                ..Default::default()
            });
        } else if spread
            || event_only
            || stats.keys().any(|k| BaseRange::channel(k).is_some())
            || effect_only
            || ((no_attack || is_no_dmg_set(selected_set)) && !fake_hit_poison)
        {
            if no_attack
                && has_ci(&out.active_skill_types, "Hit")
                && !event_only
                && !effect_only
                && !is_no_dmg_set(selected_set)
            {
                u.log0(
                    format!("active_skill:{eid}:{level}"),
                    eid,
                    "missing_intrinsic_hit_base",
                );
            }
            out.deals_no_damage = true;
        } else {
            out.deals_no_hit_damage = fake_hit_poison;
            match attack_multiplier {
                Some(mult) => out.skill_base_multiplier = Some(mult),
                None => {
                    out.deals_no_damage = true;
                    err(
                        u,
                        level,
                        f64::from(level),
                        "missing_primary_skill_base_multiplier",
                    );
                }
            }
            let hand = stats
                .keys()
                .find_map(|s| crate::rules_damage::intrinsic_attack(s).map(|p| p.0));
            let missing = match hand {
                Some(SlotKind::Shield) if !out.has_shield() => Some(("shield", "missing_shield")),
                None if has_ci(&out.active_skill_types, "NonWeaponAttack")
                    && !owner.is_some_and(projects_buff) =>
                {
                    Some((eid, "missing_intrinsic_attack_base"))
                }
                _ => None,
            };
            if let Some((source, reason)) = missing {
                u.log0(format!("active_skill:{eid}:{level}"), source, reason);
                out.attack_with(None);
            } else if let Some(slot) = hand {
                // Range pairs bind like other flat damage. The skill owns the timing and crit.
                let time = if weapon_ms > 0. {
                    weapon_ms
                } else if rec.attack_time_ms > 0 {
                    f64::from(rec.attack_time_ms)
                } else {
                    f64::from(rec.cast_time_ms)
                };
                out.attack_with(Some(WeaponSpec {
                    slot,
                    base_aps: rate_from_ms(time),
                    base_crit_pct: intrinsic_crit,
                    ..Default::default()
                }));
            }
        }
        if out.deals_no_damage && rec.cast_time_ms > 0 {
            out.skill_base_cast_rate = Some(rate_from_ms(rec.cast_time_ms));
        }
        out.skill_attack_speed_multiplier =
            Some((1.0 + f64::from(rec.attack_speed_multiplier) / 100.0).max(0.0));
        out.skill_added_attack_time_ms =
            (rec.added_attack_time_ms > 0).then(|| f64::from(rec.added_attack_time_ms));
        if rec.cooldown_ms > 0 || out.skill_cooldown_ms.is_none() {
            out.skill_stored_uses = rec.stored_uses;
            out.skill_cooldown_ms = (rec.cooldown_ms > 0).then(|| f64::from(rec.cooldown_ms));
        }

        if let Some(set) = selected_set {
            let native = |id: &str| part_flag(set, owner, id);
            if native("display_skill_hits_with_both_weapons_when_dual_wielding")
                || native("sand_disks_use_both_hands_while_dual_wielding")
            {
                out.dual_wield_mode = crate::calc::DualWieldMode::Simultaneous;
            }
            if native("skill_can_fire_arrows") {
                out.skill_tags |= TagMask::ARROW;
            }
            if native("is_sand_disk_stat_set") {
                out.is_sand_disk = true;
            }
            if native("base_skill_applies_parry")
                || has_ci(&out.active_skill_types, "AppliesParried")
            {
                out.is_parry_skill = true;
            }
            if owner.is_some_and(projects_buff) && !out.is_detached_from_meta() {
                out.deals_no_damage = true;
                if !self.superseded_main_banner {
                    sync_projected_buff(out, eid, rec.level, q);
                }
                return false;
            }
            let q = i64::from(q);
            if out.attack_base.is_some() && weapon_ms > 0. && stats.remove(ATTACK_MS).is_some() {
                out.resolved_slots += 1;
            }
            if stats
                .get("skill_minimum_use_time_ms")
                .is_some_and(|&ms| ms.is_finite() && ms > 0.0)
                && let Some(ms) = stats.remove("skill_minimum_use_time_ms")
            {
                out.skill_minimum_use_time_ms = Some(ms);
                out.resolved_slots += 1;
            }
            // Limits and spending belong to the use. A part can also omit the
            // quality of the action that launched it while sharing its timing.
            let corpses = crate::plugins::CORPSES;
            let corpse_use = has_ci(&out.active_skill_types, "TargetsDestructibleCorpses")
                && primary.is_some_and(|row| stat_of(row, owner, corpses) > 0.);
            if let (Some(row), Some(parent)) = (primary, owner)
                && (corpse_use
                    || has_ci(&parent.skill_types, "Limit")
                    || has_ci(&parent.skill_types, "ComboStacking"))
            {
                for (id, value) in skill_stats(parent, Some(row), q) {
                    if id == COMBO_COST || counts_instances(id) || id == corpses && corpse_use {
                        stats.insert(id, value);
                    }
                }
            }
            // Secondary Ember Fusillade sets inherit the primary level-stat cap (step is already inherited).
            const EMBER_CAP: &str = "blazing_cluster_maximum_number_of_projectiles_allowed";
            if let (Some(row), Some(parent)) = (primary, owner)
                && rec.set_index > 0
                && stats.contains_key("ember_fusillade_damage_+%_final_per_ember_fired")
                && stat_of(row, Some(parent), EMBER_CAP) > 0.
            {
                stats.insert(EMBER_CAP, stat_of(row, Some(parent), EMBER_CAP));
            }
            if let Some(parent) = owner.filter(|_| primary.is_some()) {
                use crate::ModKey::{CooldownRecovery, Speed};
                for (id, value) in parent.quality(q) {
                    if !set.quality_stats.iter().any(|(key, _)| key == id)
                        && !has_ci(&set.ignored_stats, id)
                        && matches!(
                            self.registry.single_ops(id).as_deref(),
                            Some([crate::EffectOp::Mod {
                                key: CooldownRecovery | Speed,
                                ..
                            }])
                        )
                    {
                        *stats.entry(id).or_default() += value;
                    }
                }
            }
            if !corpse_use
                && stat_of(rec, selected_set, corpses) == 0.
                && let Some(value) = stats.remove(corpses)
            {
                u.log(
                    format!("active_skill:{eid}:{level}"),
                    corpses,
                    value,
                    "missing_primary_skill_parameters",
                );
            }
            let mut slots = skill_slots(set, Some(rec), stats);
            if let Some(grant) = self.forge.filter(|grant| grant.skill == eid) {
                slots.retain(|s| s.stat_id != Cadigan::MARKER);
                slots.push(global_slot(
                    "base_ward_cost_efficiency_+%",
                    grant.ward_efficiency,
                ));
            }
            gems::combo_part(pack, out, set, &mut slots);
            // Some spells pair a primary hit with a separate debuff on the same target.
            if native_dot {
                out.skill_dot_tags = dot_tags(set, owner);
                // A skill can create ground on a different part. Keep its hit radius independent.
                if out.skill_dot_tags.contains(TagMask::BLOOD_GROUND)
                    || (effect_only && has_ci(&out.active_skill_types, "CreatesGroundEffect"))
                {
                    out.skill_tags |= TagMask::GROUND;
                }
            }
            if rec.set_index == 0
                && out.spell_base.is_some()
                && !effect_only
                && !native_dot
                && has_ci(&set.skill_types, "DamageOverTime")
                && let Some(dot) = pack.skill_set(eid, 1)
                && has_ci(&dot.implicit_stats, SPELL_DOT)
                && let Some(lv) = pack.find_skill_level(eid, 1, rec.level)
                && let rates = skill_stats(dot, Some(lv), q)
                && has_dot(&rates)
            {
                out.skill_dot_tags = dot_tags(dot, owner);
                slots.extend(skill_slots(dot, Some(lv), rates));
            }
            if let Some(rate) = &mut out.fixed_trigger_rate
                && let Some(i) = slots
                    .iter()
                    .position(|s| s.stat_id == "triggered_by_chaos_frog_explosion_chance_%")
            {
                *rate *= (slots.remove(i).value / 100.).clamp(0., 1.);
                out.resolved_slots += 1;
            }
            // Only intervals of the selected hit set control its pulse rate.
            // A secondary explosion timer on a trap never replaces its primary hit rate.
            const HIT_INTERVAL_MS_STATS: &[&str] = &[
                "twister_hit_interval_ms",
                "ball_lightning_base_hit_frequency_ms",
                "rain_of_arrows_delay_per_arrow",
                "solaris_spear_pulse_delay_ms",
                "overcharged_spear_base_frequency_ms",
                "lightning_storm_hit_frequency_ms",
                "volcano_fires_projectiles_every_x_ms",
                "tornado_base_damage_interval_ms",
                "fire_storm_fireball_delay_ms",
                "base_galvanic_field_beam_delay_ms",
                "solar_orb_base_pulse_frequency_ms",
                "sand_disk_hit_frequency_ms",
                "voltaic_barrier_damage_interval_ms",
                "active_skill_damage_tick_interval_ms",
                "archon_of_chayula_tornado_attack_interval_ms",
                "blade_pillar_beam_frequency_ms",
                "cyclone_blood_coating_wave_frequency_ms",
                "perforate_drill_hit_frequency_ms",
                "world_cutter_sand_hit_frequency_ms",
                "spinning_throw_hit_frequency_ms",
                "batwing_brume_batstorm_hit_interval_ms",
                "orb_of_storms_base_bolt_frequency_ms",
            ];
            let mut hit_interval_ms = None;
            slots.retain(|s| {
                let delivery = match s.stat_id.as_str() {
                    MELEE_HIT | NOT_MELEE | WARCRY_DAMAGE | "is_warcry" => s.value == 1.,
                    AREA_HIT => s.value == -1.,
                    _ => false,
                };
                if delivery && !out.deals_no_damage && native(&s.stat_id) {
                    out.resolved_slots += 1;
                    return false;
                }
                if matches!(
                    s.stat_id.as_str(),
                    "is_sand_disk_stat_set"
                        | "sand_disks_use_both_hands_while_dual_wielding"
                        | "is_triggered_sand_disk_blood_ground"
                        | "is_blood_ground_effect_dot"
                ) && s.value == 1.
                    && native(&s.stat_id)
                {
                    out.resolved_slots += 1;
                    return false;
                }
                if matches!(
                    s.stat_id.as_str(),
                    "number_of_projectiles_cannot_be_modified"
                        | "base_modifiers_to_projectile_count_do_not_apply"
                ) && s.value == 1.
                {
                    out.skill_tags |= TagMask::FIXED_PROJECTILES;
                    out.resolved_slots += 1;
                    return false;
                }
                if hit_interval_ms.is_none()
                    && (s.stat_id != "sand_disk_hit_frequency_ms" || out.is_sand_disk)
                    && s.value.is_finite()
                    && s.value > 0.0
                    && HIT_INTERVAL_MS_STATS.contains(&s.stat_id.as_str())
                {
                    hit_interval_ms = Some(s.value);
                    out.resolved_slots += 1;
                    false
                } else {
                    true
                }
            });
            if let Some(ms) = hit_interval_ms {
                out.hit_rate_override = Some(1000.0 / ms);
            }
            // The Squire's equipment requirements use its own attributes, never the player's.
            if set
                .implicit_stats
                .iter()
                .any(|s| s == "mercenary_companion_equipment_and_skill_restriction")
            {
                slots.retain(|s| s.stat_id != "additional_all_attributes");
            }
            // A burst can accompany the arrow. A gas cloud has its own damage row.
            let poison_set = if fake_hit_poison {
                (!spread).then_some(set)
            } else {
                (set_i == 0)
                    .then(|| pack.skill_set(eid, 1))
                    .flatten()
                    .filter(|s| has_ci(&s.implicit_stats, BURST))
            };
            if let Some(psec) = poison_set {
                out.skill_can_poison = true;
                slots.push(global_slot("base_chance_to_poison_on_hit_%", 100.0));
                let duration = "poison_duration_is_skill_duration";
                if has_ci(&psec.implicit_stats, duration) {
                    slots.push(global_slot(duration, 1.));
                }
            }
            if let Some(effect) = crate::calc::buffs::debuff(set, |id| {
                slots
                    .iter()
                    .filter(|s| s.stat_id == id)
                    .map(|s| s.value)
                    .sum()
            }) {
                let n = slots.len();
                slots.retain(|s| !effect.owns_stat(&s.stat_id));
                out.resolved_slots += n - slots.len();
                out.skill_debuff = Some(effect);
            }
            let mut costs = crate::calc::SkillCosts::from(rec);
            let before = slots.len();
            costs.infusion = owner.and_then(|ss| gems::infusion_part(pack, ss, set, &mut slots));
            out.resolved_slots += before - slots.len();
            slots.retain(|s| !costs.bind(&s.stat_id, s.value));
            out.skill_costs = Some(costs);
            // A standalone curse coexisting with a same-ID Blasphemy aura keeps its own cast
            // costs and active-skill links while enemy curse debuffs stay owned by `active_buffs`.
            if out.is_detached_from_meta()
                && (has_ci(&set.skill_types, "AppliesCurse")
                    || owner.is_some_and(|s| has_ci(&s.skill_types, "AppliesCurse")))
            {
                let before = slots.len();
                slots.retain(|s| !is_curse_buff_stat(&s.stat_id));
                out.resolved_slots += before - slots.len();
            }
            let id = format!("active_skill:{eid}:{level}");
            self.emit_skill(
                id,
                set,
                slots,
                Some(PKT_PLAYER | PKT_SKILL_SRC | crate::calc::PKT_ACTIVE),
            );
        }
        if let Some((set, row)) = ammo {
            let stats = skill_stats(set, Some(row), i64::from(q));
            self.emit_skill(
                format!("active_skill:{}:{level}", set.effect_id),
                set,
                skill_slots(set, Some(row), stats),
                Some(PKT_PLAYER | PKT_SKILL_SRC | crate::calc::PKT_ACTIVE),
            );
        }
        is_detonation_hit
    }

    fn resolve_minion(&mut self, skill_bonus_levels: i32) {
        let pack = self.pack;
        use crate::types::DamageType as D;
        let Some((minion_id, gem_lvl, skill_idx)) = self.out.active_minion.clone() else {
            return;
        };
        let mut fail = |v: f64, r: &str| {
            self.unsup
                .log(format!("active_minion:{minion_id}"), &minion_id, v, r)
        };
        let var = match find_minion_variety(pack, &minion_id) {
            Ok(v) => v,
            Err(reason) => return fail(f64::from(gem_lvl), reason),
        };
        if let Some((id, _)) = &self.out.skill_level
            && let Some(member) = pack
                .primary_skill_set(id)
                .and_then(|s| s.pack_member.as_ref())
            && member != &var.id
        {
            return fail(f64::from(gem_lvl), "mismatched_pack_member");
        }
        let (eff_gem, ml) = match minion_level(pack, gem_lvl, skill_bonus_levels) {
            Ok(pair) => pair,
            Err((level, reason)) => return fail(f64::from(level), reason),
        };
        let mut scaled_by_gem_level = false;
        let Some((ge_lv, ge_set)) = (match skill_idx
            .checked_sub(1)
            .and_then(|i| var.granted_effects.get(usize::from(i)))
        {
            Some(gid) => {
                let set = pack.primary_skill_set(gid);
                let rows = pack.skill_level_slice(gid, 0);
                // Only complete gem tables already encode level scaling in their damage.
                // Short monster-tier tables retain the level-one baseline.
                scaled_by_gem_level = rows.len() > 1
                    && rows
                        .iter()
                        .map(|r| r.level)
                        .eq(pack.minion_level_scaling.iter().map(|r| r.0));
                let level = if scaled_by_gem_level { eff_gem } else { 1 };
                let lv = pack.find_skill_level(gid, 0, level);
                if set.is_none() && lv.is_none() {
                    return fail(f64::from(skill_idx), "unknown_minion_skill_effect");
                }
                if lv.is_none() && !rows.is_empty() {
                    return fail(f64::from(skill_idx), "unknown_minion_skill_level");
                }
                Some((lv, set))
            }
            None if skill_idx == 1 && var.granted_effects.is_empty() => Some((None, None)),
            None => None,
        }) else {
            return fail(f64::from(skill_idx), "unknown_minion_skill_index");
        };
        let mut deals_no_damage = is_no_dmg_set(ge_set);
        let mut commanded = false;
        let mut skill_types = ge_set
            .map(|s| s.skill_types.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| self.out.active_minion_skill_types.clone());
        let mut range = None;
        if let Some(set) = ge_set {
            let id = format!("minion_skill:{minion_id}:{skill_idx}");
            let mut stats = skill_stats(set, ge_lv, 0);
            // Some granted hits carry the area flag only on the stat set.
            if has_ci(&set.implicit_stats, AREA_HIT)
                && !has_ci(&set.ignored_stats, AREA_HIT)
                && stats.get(AREA_HIT).is_none_or(|&v| v >= 0.)
                && !has_ci(&skill_types, "Area")
            {
                skill_types.push("Area".into());
            }
            range = BaseRange::read(&stats);
            if range.is_some() {
                stats.retain(|id, _| BaseRange::channel(id).is_none());
            } else if stats.keys().any(|id| BaseRange::channel(id).is_some())
                || !has_ci(&set.skill_types, "Attack")
            {
                // Zero base_multiplier represents a 100% attack only for Attack grants.
                deals_no_damage = true;
            }
            let mut slots = skill_slots(set, ge_lv, stats);
            // A commandable minion can also have ordinary attacks in its other rows.
            if let Some(i) = slots
                .iter()
                .position(|s| s.stat_id == "is_commandable_skill" && s.value == 1.)
            {
                slots.remove(i);
                self.out.resolved_slots += 1;
                commanded = true;
            }
            self.emit_skill(id, set, slots, Some(PKT_MINION | PKT_SKILL_SRC));
        }
        let ml1 = pack
            .monster_levels
            .first()
            .map_or(3.11, |m| m.minion_damage.max(0.01));
        let mut spec = crate::calc::MinionSpec {
            cooldown_ms: ge_lv.and_then(|l| (l.cooldown_ms > 0).then(|| f64::from(l.cooldown_ms))),
            commanded,
            skill_types,
            deals_no_damage,
            ..crate::MinionSpec::from_variety(var, ml)
        };
        if var
            .granted_effects
            .iter()
            .any(|g| g == "PassiveTriggeredManaWaveWaterDjinn")
            && let Some(wave) = pack.primary_skill_set("PassiveTriggeredManaWaveWaterDjinn")
        {
            let radius = wave.constant("active_skill_base_area_of_effect_radius");
            let dur_ms = wave.constant("base_skill_effect_duration");
            if radius > 0. && dur_ms > 0. {
                spec.mana_wave = Some((radius, dur_ms));
            }
        }
        if let (Some(lv), Some(base)) = (ge_lv, range) {
            let scale = if scaled_by_gem_level {
                1.0
            } else {
                ml.minion_damage / ml1
            };
            let dmgs = std::array::from_fn(|i| (base.min[i] + base.max[i]) * 0.5 * scale);
            spec.base_damage = dmgs.iter().sum();
            spec.base_damages = Some(dmgs);
            spec.native_damage_range = Some([base.min, base.max].map(|row| row.map(|v| v * scale)));
            spec.base_aps = rate_from_ms(lv.cast_time_ms);
            spec.base_crit_pct = lv.spell_crit_chance.map_or(5.0, |bp| f64::from(bp) / 100.0);
            spec.damage_type = D::ALL.into_iter().find(|d| dmgs[d.idx()] > 0.0);
            spec.is_spell = base.source == TagMask::SPELL;
        } else if deals_no_damage {
            if let Some(lv) = ge_lv
                && ge_set.is_some_and(|s| !has_ci(&s.skill_types, "Attack"))
            {
                spec.base_aps = if lv.cast_time_ms > 0 {
                    rate_from_ms(lv.cast_time_ms)
                } else {
                    0.0
                };
            }
            spec.is_spell = ge_set.is_some_and(|s| has_ci(&s.skill_types, "Spell"));
        } else {
            if let Some(lv) = ge_lv {
                spec.base_damage *= lv.attack_multiplier().unwrap_or(1.);
                if lv.attack_time_ms > 0 {
                    spec.base_aps = rate_from_ms(lv.attack_time_ms);
                }
                spec.base_aps *= (1.0 + f64::from(lv.attack_speed_multiplier) / 100.0).max(0.0);
                if lv.added_attack_time_ms > 0 {
                    spec.added_attack_time_ms = f64::from(lv.added_attack_time_ms);
                }
                if let Some(bp) = lv.attack_crit_chance.filter(|&bp| bp > 0) {
                    spec.base_crit_pct = f64::from(bp) / 100.0;
                }
            }
            spec.damage_type = Some(D::Physical);
        }
        self.out.minion = Some(spec);
    }

    fn resolve_squire(&mut self) {
        let pack = self.pack;
        let sq_lvl = u16::from(self.out.level).saturating_sub(1).clamp(1, 100);
        let id = "SquireCompanionPlayer";
        let variety = "Metadata/Monsters/Companions/SquirePlayerSummoned";
        let Some(ml) = pack.monster_level(sq_lvl) else {
            return self
                .unsup
                .log("squire", id, f64::from(sq_lvl), "unknown_monster_level");
        };
        let Ok(var) = find_minion_variety(pack, variety) else {
            return self.unsup.log0("squire", variety, "unknown_minion_variety");
        };
        let Some(skill) = pack.primary_skill_set(id) else {
            return self.unsup.log0("squire", id, "unknown_active_skill");
        };
        let base_life = (f64::from(ml.ally_life) * f64::from(var.life_mult) / 100.).floor();
        let is_main = self
            .out
            .skill_level
            .as_ref()
            .is_some_and(|(eid, _)| eid == "SquireCompanionPlayer");
        self.out.minion = Some(crate::calc::MinionSpec {
            // Unarmed Squire baseline (overridden by `squire_weapons` whenever Squire Weapon 1/2 is equipped).
            base_damage: 4.0,
            base_aps: 1.2,
            base_life,
            base_crit_pct: f64::from(var.attack_crit_bp) / 100.,
            life_to_toughness_pct: skill.constant(LIFE_TO_TOUGHNESS),
            damage_taken_final_pct: skill.constant("active_skill_minion_damage_taken_+%_final"),
            base_elem_resist: 30.0,
            damage_type: Some(crate::types::DamageType::Physical),
            skill_types: vec![
                "Attack".into(),
                "Melee".into(),
                "Minion".into(),
                "Companion".into(),
            ],
            is_secondary: !is_main,
            is_squire: true,
            ..Default::default()
        });
    }

    fn activate_planted_standalone_banners(&mut self) {
        let planted = self
            .out
            .scenario
            .conditions
            .contains(&crate::ConditionKey::BannerPlanted);
        for (id, spec) in &self.out.standalone_banners {
            if spec.is_legacy() {
                continue;
            }
            let valid = self.out.meta_links.get(id).is_some_and(|(host, _)| {
                is_meta_aura_link(self.pack, host, id)
                    && self
                        .pack
                        .buff_set(id)
                        .is_some_and(|(_, set)| has_ci(&set.skill_types, "Banner"))
            });
            let Some(level) = spec.level.filter(|&level| level > 0 && valid) else {
                self.unsup.log0(
                    format!("standalone_banner:{id}"),
                    id,
                    "invalid_standalone_banner",
                );
                continue;
            };
            if !planted {
                continue;
            }
            let Some((_, buff_lv)) = self.out.active_buffs.iter_mut().find(|(b, _)| b == id) else {
                self.unsup.log0(
                    format!("standalone_banner:{id}"),
                    id,
                    "orphan_standalone_banner",
                );
                continue;
            };
            *buff_lv = level;
            let is_main = self.out.skill_parent.is_none()
                && self
                    .out
                    .skill_level
                    .as_ref()
                    .is_some_and(|(main_id, _)| main_id == id);
            let was_main_meta_child = is_main && self.out.is_main_meta_child();
            let was_detached_main = is_main && self.out.is_detached_from_meta();
            self.out.meta_links.remove(id);
            if was_detached_main {
                self.out.skill_detached_from_meta = false;
            } else if was_main_meta_child {
                self.superseded_main_banner = true;
                self.out.linked_supports.clear();
                self.out.linked_support_levels.clear();
                self.out.supports.clear();
            }
            self.out.active_buff_qualities.retain(|(b, _)| b != id);
            if spec.quality > 0 {
                self.out
                    .active_buff_qualities
                    .push((id.clone(), spec.quality));
            }
            if spec.corrupted {
                self.out.corrupted_buffs.insert(id.clone());
            } else {
                self.out.corrupted_buffs.remove(id);
            }
            self.out.active_buff_supports.retain(|(b, _)| b != id);
            self.out
                .active_buff_supports
                .extend(spec.supports.iter().cloned().map(|s| (id.clone(), s)));
        }
    }

    fn main_support_host(&self) -> Option<&'a str> {
        let (id, _) = self.out.skill_level.as_ref()?;
        let host = self
            .out
            .meta_links
            .get(id)
            .filter(|_| self.out.is_main_meta_child())
            .map_or(id.as_str(), |(h, _)| h.as_str());
        self.pack
            .primary_skill_set(host)
            .map(|s| s.effect_id.as_str())
    }

    fn resolve_linked_supports(
        &mut self,
        global_supports: &mut BTreeMap<&'a str, Option<&'a str>>,
    ) -> gems::Bonuses<'a> {
        let pack = self.pack;
        if self.out.linked_supports.is_empty()
            && self.out.skill_parent.is_none()
            && self.out.trigger_group.is_none()
            && !has_ci(&self.out.active_skill_types, "SkillGrantedBySupport")
            && self.out.supports.is_empty()
            && self.out.linked_support_levels.is_empty()
        {
            return self.gem_bonuses();
        }
        let main_host = self.main_support_host();
        let fl = |u: &mut Vec<UnsupportedEntry>, i, s: &str, v, r| {
            u.log(format!("linked_support:{i}:{s}"), s, v, r);
        };
        let fc = |u: &mut Vec<UnsupportedEntry>, i, id: &str, e: &str, r| {
            u.log0(format!("support:{i}:{id}"), e, r);
        };
        let (out, u) = (&mut *self.out, &mut *self.unsup);
        let mut sup_lvs = BTreeMap::new();
        for (id, lv) in &out.linked_support_levels {
            if sup_lvs.insert(id.clone(), *lv).is_some_and(|p| p != *lv) {
                let k = format!("linked_support_lv:{id}");
                u.log(k, id, f64::from(*lv), "conflicting_support_level");
            }
        }
        let valid_level = |id: &str, level: u16| {
            level > 0
                && (pack.find_skill_level(id, 0, level).is_some()
                    || (level == 1 && pack.skill_level_slice(id, 0).is_empty()))
        };
        let (mut resolved_sets, mut seen) = (Vec::new(), BTreeSet::new());
        let mut seen_families = BTreeSet::<&str>::new();
        for (idx, sid) in out.linked_supports.clone().into_iter().enumerate() {
            let Some(set) = pack.primary_skill_set(&sid) else {
                if seen.insert(sid.clone()) {
                    fl(u, idx, &sid, 0.0, "unknown_linked_support");
                }
                continue;
            };
            if !seen.insert(set.effect_id.clone()) {
                continue;
            }
            if !set.is_support {
                fl(u, idx, &sid, 0.0, "non_support_linked_skill");
                continue;
            }
            let level = sup_lvs.remove(&sid);
            if let Some(lv) = level
                && !valid_level(&sid, lv)
            {
                fl(u, idx, &sid, f64::from(lv), "unknown_support_level");
                continue;
            }
            if set
                .gem_families
                .iter()
                .any(|f| seen_families.contains(f.as_str()))
            {
                fl(u, idx, &sid, 0.0, "duplicate_support_family");
                continue;
            }
            seen_families.extend(set.gem_families.iter().map(String::as_str));
            let rec = level.map_or_else(
                || pack.skill_level_slice(&sid, 0).first(),
                |lv| pack.find_skill_level(&sid, 0, lv),
            );
            resolved_sets.push((idx, sid, set, rec));
        }
        for (id, lv) in sup_lvs {
            let r = match pack.primary_skill_set(&id) {
                None => "unknown_linked_support",
                Some(s) if !s.is_support => "non_support_linked_skill",
                Some(_) if valid_level(&id, lv) => "orphan_support_level",
                Some(_) => "unknown_support_level",
            };
            u.log(format!("linked_support_lv:{id}"), &id, f64::from(lv), r);
        }
        let (mut kept, mut pack_sups) = (Vec::with_capacity(out.supports.len()), Vec::new());
        for (idx, sup) in std::mem::take(&mut out.supports).into_iter().enumerate() {
            let by_id = pack.primary_skill_set(&sup.id);
            let by_dom = match &sup.packet.domain {
                SourceDomain::Skill { effect_id, .. } => pack.primary_skill_set(effect_id),
                _ => None,
            };
            if let (Some(a), Some(b)) = (by_id, by_dom)
                && a.effect_id != b.effect_id
            {
                fc(u, idx, &sup.id, &b.effect_id, "conflicting_support_id");
                continue;
            }
            match by_id.or(by_dom) {
                None => kept.push(sup),
                Some(s) if !s.is_support => fl(u, idx, &sup.id, 0.0, "non_support_linked_skill"),
                Some(s) if !seen.insert(s.effect_id.clone()) => {
                    fc(u, idx, &sup.id, &s.effect_id, "duplicate_linked_support");
                }
                Some(s)
                    if s.gem_families
                        .iter()
                        .any(|f| seen_families.contains(f.as_str())) =>
                {
                    fc(u, idx, &sup.id, &s.effect_id, "duplicate_support_family");
                }
                Some(s) => {
                    seen_families.extend(s.gem_families.iter().map(String::as_str));
                    pack_sups.push((idx, sup, s));
                }
            }
        }
        let all_sets: Vec<_> = resolved_sets
            .iter()
            .map(|x| x.2)
            .chain(pack_sups.iter().map(|x| x.2))
            .collect();
        let trigger = out
            .trigger_group
            .as_ref()
            .filter(|_| out.skill_parent.is_none())
            .and_then(|g| g.resolve(pack, out.skill_level.as_ref()?));
        let host = if let Some((owner, link, energy)) = trigger {
            out.skill_executor = Some(crate::SkillExecutor::Trigger);
            out.trigger_energy = Some(energy);
            out.active_skill_types
                .extend_from_slice(&link.added_skill_types);
            if has_ci(&owner.skill_types, "Invocation") {
                out.skill_tags |= crate::TagMask::INVOCATION;
            }
            eval_actor_rpn(&owner.skill_types, &all_sets, false).0
        } else {
            if let Some(g) = &out.trigger_group {
                u.log0("trigger_group", &g.owner.0, "invalid_trigger_group");
                out.deals_no_damage = true;
            }
            gems::route_grant(pack, out, &all_sets[..resolved_sets.len()], u)
        };
        let (pm, pc) = eval_actor_rpn(&out.active_skill_types, &all_sets, false);
        let minion_types =
            minion_rpn_types(&out.active_skill_types, &out.active_minion_skill_types);
        let (mm, mc) = eval_actor_rpn(&minion_types, &all_sets, true);
        let mask_of =
            |i: usize| (if pm[i] { PKT_PLAYER } else { 0 }) | (if mm[i] { PKT_MINION } else { 0 });
        let active_count = (0..all_sets.len())
            .filter(|&i| mask_of(i) != 0 && !pc[i] && !mc[i])
            .count();
        // Final support types drive the hit context as well as sibling eligibility.
        for (i, set) in all_sets.iter().enumerate() {
            if pc[i] || mc[i] || !pm[i] {
                continue;
            }
            for tag in &set.added_skill_types {
                if !out.active_skill_types.contains(tag) {
                    out.active_skill_types.push(tag.clone());
                }
            }
        }
        let (child_claimed, child_conflict) = if trigger.is_none() && out.skill_parent.is_none() {
            gems::granted_child_claims(pack, out, &all_sets, (&pm, &pc), (&mm, &mc))
        } else {
            (Vec::new(), Vec::new())
        };
        let linked_n = resolved_sets.len();
        let mut accepted_sups = Vec::new();
        for (k, (idx, sup, s)) in pack_sups.into_iter().enumerate() {
            let (i, mask) = (linked_n + k, mask_of(linked_n + k));
            if pc[i] || mc[i] {
                fc(u, idx, &sup.id, &s.effect_id, "conflicting_support_types");
                continue;
            }
            if mask == 0 {
                if let Some(reason) = unmatched_support_reason(i, &child_claimed, &child_conflict) {
                    fc(u, idx, &sup.id, &s.effect_id, reason);
                } else {
                    self.trace
                        .record(&sup.packet.instance_id.0, || SourceRoute::GrantedOnly);
                }
                continue;
            }
            if sup
                .packet
                .slots
                .iter()
                .any(|slot| self.registry.grants_player_buff(&slot.stat_id))
            {
                global_supports.insert(s.effect_id.as_str(), main_host);
            }
            let mut sup = sup;
            if out.is_detached_from_meta()
                && mask & PKT_PLAYER != 0
                && has_ci(&out.active_skill_types, "AppliesCurse")
            {
                let before = sup.packet.slots.len();
                sup.packet
                    .slots
                    .retain(|s| !(s.stat_id == "curse_ignores_curse_limit" && s.value == 1.));
                out.resolved_slots += before - sup.packet.slots.len();
            }
            out.packet_targets
                .insert(sup.packet.instance_id.0.clone(), mask | PKT_SKILL_SRC);
            if mask & PKT_PLAYER != 0 {
                accepted_sups.push(s.effect_id.as_str());
            }
            kept.push(sup);
        }
        out.supports = kept;
        self.valid_trigger_host = trigger.map(|(owner, _, _)| owner.effect_id.as_str());
        self.accepted_player_supports.extend(accepted_sups);
        let active_companion = self.out.active_minion.is_some()
            && self
                .out
                .skill_level
                .as_ref()
                .and_then(|(id, _)| pack.primary_skill_set(id))
                .is_some_and(|s| s.pack_member.is_some() || is_single_companion(s));
        let mut scaled = Vec::new();
        for (i, (idx, sid, set, level)) in resolved_sets.into_iter().enumerate() {
            if pc[i] || mc[i] {
                fl(self.unsup, idx, &sid, 0.0, "conflicting_support_types");
                continue;
            }
            let mask = mask_of(i);
            if mask == 0 {
                let on_host = host.get(i).copied().unwrap_or(false);
                if on_host && trigger.is_some() {
                    self.emit_trigger_host_support(idx, &sid, set, level);
                } else if !on_host
                    && let Some(reason) =
                        unmatched_support_reason(i, &child_claimed, &child_conflict)
                {
                    fl(self.unsup, idx, &sid, 0.0, reason);
                } else if !on_host && self.trace.0.is_some() {
                    self.trace
                        .record(&format!("linked_support:{idx}:{sid}"), || {
                            SourceRoute::GrantedOnly
                        });
                }
                continue;
            }
            if set.socket_level_cap > 0 {
                scaled.push((idx, set, mask));
                continue;
            }
            if mask & PKT_PLAYER != 0
                && let Some(lv) = level
            {
                self.apply_link_level(set, lv);
            }
            let mut slots = collect_skill_slots(set, level);
            if slots.is_empty() {
                fl(self.unsup, idx, &sid, 0.0, "empty_support_effect");
                continue;
            }
            if active_companion
                && LocalBonuses::extract_companion_share(
                    &mut self.companion_share.0,
                    &mut self.companion_share.1,
                    set,
                    &mut slots,
                )
                && slots.is_empty()
            {
                continue;
            }
            slots.retain_mut(|slot| {
                let Some(required) = other_supports_required(&slot.stat_id) else {
                    return true;
                };
                slot.stat_id = "supported_active_skill_gem_level_+".into();
                active_count == required + 1
            });
            if slots
                .iter()
                .any(|slot| self.registry.grants_player_buff(&slot.stat_id))
            {
                global_supports.insert(set.effect_id.as_str(), main_host);
            }
            if self.out.is_detached_from_meta()
                && mask & PKT_PLAYER != 0
                && has_ci(&self.out.active_skill_types, "AppliesCurse")
            {
                let before = slots.len();
                slots.retain(|s| !(s.stat_id == "curse_ignores_curse_limit" && s.value == 1.));
                self.out.resolved_slots += before - slots.len();
            }
            let id = format!("linked_support:{idx}:{sid}");
            if self.emit_skill(id, set, slots, Some(mask | PKT_SKILL_SRC)) && mask & PKT_PLAYER != 0
            {
                self.accepted_player_supports.push(set.effect_id.as_str());
            }
        }
        // Level-granting supports and equipment settle before level-copying supports.
        let gems = self.gem_bonuses();
        if let Some((owner, link, _)) = trigger {
            self.bind_trigger(&gems, owner, link);
        }
        for (idx, support, mask) in scaled {
            let id = format!("linked_support:{idx}:{}", support.effect_id);
            let host = gems.active.socket_level(pack, self.out);
            if self.emit_scaled_link(id, support, host, mask | PKT_SKILL_SRC) {
                global_supports.insert(support.effect_id.as_str(), main_host);
                if mask & PKT_PLAYER != 0 {
                    self.accepted_player_supports
                        .push(support.effect_id.as_str());
                }
            }
        }
        gems
    }

    fn emit_trigger_host_support(
        &mut self,
        idx: usize,
        sid: &str,
        set: &crate::SkillStatSetRecord,
        level: Option<&crate::SkillLevelRecord>,
    ) {
        use crate::ModKey::{EnergyRefundChance, InvocationCapacity, MetaEnergyGen};
        let instance = format!("trigger_support:{idx}:{sid}");
        let mut slots = collect_skill_slots(set, level);
        slots.retain(|s| {
            let is_trigger_mod = matches!(
                self.registry.single_ops(&s.stat_id).as_deref(),
                Some([crate::EffectOp::Mod {
                    key: MetaEnergyGen | InvocationCapacity | EnergyRefundChance,
                    ..
                }])
            );
            if !is_trigger_mod {
                self.unsup
                    .unbound(&instance, &s.stat_id, s.value, "unmapped_stat_id");
            }
            is_trigger_mod
        });
        self.emit_skill(instance, set, slots, Some(PKT_PLAYER | PKT_SKILL_SRC));
    }

    fn apply_link_level(&mut self, set: &crate::SkillStatSetRecord, row: &crate::SkillLevelRecord) {
        self.out.skill_cost_multiplier *= row.cost_factor();
        // Keep the longer cooldown when a trigger or support link grants a shorter one.
        if let Some((ms, uses)) = row.granted_cooldown(set)
            && self.out.skill_cooldown_ms.is_none_or(|cur| ms > cur)
        {
            self.out.skill_cooldown_ms = Some(ms);
            self.out.skill_stored_uses = uses;
        }
    }

    fn emit_scaled_link(
        &mut self,
        id: String,
        support: &crate::SkillStatSetRecord,
        owner: Option<u16>,
        mask: u8,
    ) -> bool {
        let sid = &support.effect_id;
        let Some(row) = owner.and_then(|n| {
            self.pack
                .find_skill_level(sid, 0, n.min(support.socket_level_cap))
        }) else {
            self.unsup.log0(id, sid, "missing_socketed_skill_level");
            return false;
        };
        if mask & PKT_PLAYER != 0 && mask & PKT_SKILL_SRC != 0 {
            self.apply_link_level(support, row);
        }
        let slots = collect_skill_slots(support, Some(row));
        let grants_player_buff = slots
            .iter()
            .any(|slot| self.registry.grants_player_buff(&slot.stat_id));
        self.emit_skill(id, support, slots, Some(mask));
        grants_player_buff
    }

    fn buff_links(&mut self) -> BTreeMap<&'a str, BuffLinks<'a>> {
        let pack = self.pack;
        let mut links = BTreeMap::<&str, BuffLinks<'a>>::new();
        for (bf, sup) in &self.out.active_buff_supports {
            let reason = match (pack.primary_skill_set(bf), pack.primary_skill_set(sup)) {
                (_, None) => "unknown_buff_support",
                (_, Some(s)) if !s.is_support => "non_support_linked_skill",
                (None, _) => "unknown_active_buff",
                _ if !self.out.active_buffs.iter().any(|(id, _)| id == bf) => "orphan_buff_support",
                (Some(buff), Some(support)) => {
                    let group = links.entry(&buff.effect_id).or_default();
                    if group.contains_key(support.effect_id.as_str()) {
                        "duplicate_linked_support"
                    } else if group
                        .values()
                        .any(|existing| shares_gem_family(existing, support))
                    {
                        "duplicate_support_family"
                    } else {
                        group.insert(&support.effect_id, support);
                        continue;
                    }
                }
            };
            self.unsup
                .log0(format!("buff_support:{bf}:{sup}"), sup, reason);
        }

        links
    }

    // Check the projected effect and the gem that sustains it independently.
    #[allow(clippy::too_many_arguments)]
    fn buff_bonus(
        &mut self,
        owner: &crate::SkillStatSetRecord,
        buff: &crate::SkillStatSetRecord,
        base_lvl: u16,
        group_gem: Option<gems::Bonus>,
        sups: BuffLinks<'a>,
        aura: Option<&gems::CurseAura<'_>>,
        meta_host: Option<&crate::SkillStatSetRecord>,
    ) -> BuffBonus<'a> {
        let pack = self.pack;
        let bf = owner.effect_id.as_str();
        let has = |ty: &str| has_ci(&buff.skill_types, ty);
        let sets: Vec<_> = sups.into_values().collect();
        let host = aura
            .map(|a| a.host)
            .or(meta_host)
            .map(|h| eval_actor_rpn(&h.skill_types, &sets, false).0);
        let delivery = if sets.is_empty() {
            gems::Delivery::default()
        } else if let Some(delivery) = gems::Delivery::for_buff(pack, self.out, owner) {
            delivery
        } else {
            self.unsup
                .log0("buff_support", bf, "ambiguous_skill_executor");
            return BuffBonus {
                herald_mult: 1.,
                ..Default::default()
            };
        };
        let buff_types = delivery.types(buff);
        let (mut eligible, _) = eval_actor_rpn(&buff_types, &sets, false);
        let minion = buff.pack_member.is_some();
        let granted_mark = owner.effect_id != buff.effect_id && buff.supported_mark();
        if minion || owner.effect_id != buff.effect_id && !granted_mark {
            let types = if minion {
                std::borrow::Cow::Owned(minion_rpn_types(&buff_types, &buff.minion_skill_types))
            } else {
                delivery.types(owner)
            };
            let (other, _) = eval_actor_rpn(&types, &sets, minion);
            for (active, child) in eligible.iter_mut().zip(other) {
                *active |= child;
            }
        }
        let count = eligible.iter().filter(|&&ok| ok).count();
        let child = projected_grant(pack, buff);
        let child_links =
            child.map_or_default(|s| eval_actor_rpn(&delivery.types(s), &sets, false).0);
        let selected_grant = self
            .out
            .skill_level
            .as_ref()
            .filter(|_| self.out.skill_parent.as_deref() == Some(bf))
            .map(|(id, _)| id.as_str());
        let damaging_grants =
            damaging_grant_links(pack, buff, &sets, &eligible, selected_grant, delivery);
        let buff_part_damages = has_damaging_part(pack, buff);
        let child_part_damages = child.is_some_and(|c| has_damaging_part(pack, c));
        let lv_rec = self
            .preview_buff_gem(owner, &sets, &eligible, &child_links, group_gem)
            .record(pack, &buff.effect_id, 0, base_lvl);
        let buff_has_cd = lv_rec.is_some_and(|lv| lv.cooldown_ms > 0);
        let child_has_cd = child
            .zip(lv_rec)
            .and_then(|(c, lv)| pack.find_skill_level(&c.effect_id, 0, lv.level))
            .is_some_and(|lv| lv.cooldown_ms > 0);
        let mut bonus = BuffBonus {
            local: LocalBonuses::linked(&sets, &eligible, buff_has_cd, pack),
            granted: child.map(|s| {
                (
                    s,
                    LocalBonuses::linked(&sets, &child_links, child_has_cd, pack),
                )
            }),
            herald_mult: 1.,
            ..Default::default()
        };
        bonus.local.aura_curse = aura.map(|a| a.effect);
        let charged_ok = bonus
            .local
            .detect_charged_mark(buff, &sets, &eligible, pack)
            .map_or_default(|cm| eval_actor_rpn(&cm.skill_types, &sets, false).0);
        let distance = self.out.scenario.enemy_distance.is_some();
        let has_martial = self.out.weapons.iter().any(|w| {
            crate::calc::weapon_context(self.out, w.slot)
                .matches(TagMask::MARTIAL_WEAPON, TagMask::NONE)
        });
        let can_hit = |s: &crate::SkillStatSetRecord| {
            has_ci(&s.skill_types, "Hit")
                && !is_no_dmg_set(Some(s))
                && (!has_ci(&s.skill_types, "ShieldSkill") || self.out.has_shield())
                && (!has_ci(&s.skill_types, "Attack")
                    || has_ci(&s.skill_types, "NonWeaponAttack")
                    || has_martial)
        };
        let has_any_cost = |s: &crate::SkillStatSetRecord| {
            pack.skill_level_slice(&s.effect_id, 0)
                .iter()
                .any(crate::SkillLevelRecord::has_cost)
        };
        let parent_mark_cost_only = granted_mark
            && has_ci(&buff.skill_types, "Triggered")
            && has_ci(&buff.skill_types, "InbuiltTrigger")
            && !has_any_cost(buff)
            && has_any_cost(owner);
        for (i, (set, eligible)) in sets.into_iter().zip(eligible).enumerate() {
            // Only links applicable to the mark affect this projection of the attack.
            if granted_mark && !eligible {
                if self.trace.0.is_some() {
                    self.trace
                        .record(&format!("buff_support:{bf}:{}", set.effect_id), || {
                            SourceRoute::OutsideProjection {
                                target: buff.effect_id.clone(),
                            }
                        });
                }
                continue;
            }
            let sup = set.effect_id.as_str();
            let instance = format!("buff_support:{bf}:{sup}");
            if delivery != gems::Delivery::default()
                && !eligible
                && !child_links.get(i).copied().unwrap_or(false)
                && !damaging_grants.iter().any(|claims| claims[i])
                && !host.as_ref().is_some_and(|ok| ok[i])
                && !charged_ok.get(i).copied().unwrap_or(false)
            {
                self.unsup.log0(instance, sup, "inapplicable_support");
                continue;
            }
            let level = pack.skill_level_slice(sup, 0).first();
            let mut slots = collect_skill_slots(set, level);
            if slots.is_empty() {
                self.unsup.log0(instance, sup, "empty_support_effect");
                continue;
            }
            if parent_mark_cost_only && LocalBonuses::is_cost_only_slots(self.registry, &slots) {
                self.trace
                    .record(&instance, || SourceRoute::OutsideProjection {
                        target: buff.effect_id.clone(),
                    });
                continue;
            }
            let before_n = slots.len();
            if eligible {
                bonus.local.bind_pairs(buff, set, &mut slots);
            }
            let mut buff_flags = SupportBindings::default();
            if slots.len() < before_n {
                buff_flags.direct = true;
            }
            let after_buff_pairs = slots.len();
            let child_ok = child_links.get(i).copied().unwrap_or(false);
            if !slots.is_empty()
                && let Some((child, local)) = &mut bonus.granted
                && child_ok
            {
                local.bind_pairs(child, set, &mut slots);
            }
            let mut child_flags = SupportBindings::default();
            if slots.len() < after_buff_pairs {
                child_flags.direct = true;
            }
            let on_charged = charged_ok.get(i).copied().unwrap_or(false);
            let shock_buff_ok =
                on_charged && is_shock_window_player_buff(self.registry, set, &slots);
            let hit_buff_support = has_ci(&set.allowed_skill_types, "Hit");
            let child_player_ok = child.is_some_and(|s| {
                child_ok
                    && if hit_buff_support {
                        can_hit(s)
                    } else {
                        sup != "SupportArcaneSurgePlayer" || has_any_cost(s)
                    }
            });
            let player_ok = if sup == "SupportBrittleArmourPlayer" {
                // Both grants affect subsequent hits against the enemy, including other skills.
                eligible && can_hit(buff) || child.is_some_and(|s| child_ok && can_hit(s))
            } else {
                eligible
                    || host.as_ref().is_some_and(|ok| ok[i])
                    || shock_buff_ok
                    || child_player_ok
            };
            let mut player = Vec::new();
            let mut pending = Vec::new();
            for slot in slots {
                let (id, v) = (slot.stat_id.as_str(), slot.value);
                if v == 0.0 {
                    continue;
                }
                if self.registry.grants_player_buff(id) && player_ok {
                    player.push(slot);
                    if eligible || !child_ok {
                        buff_flags.direct = true;
                    } else {
                        child_flags.direct = true;
                    }
                } else if id == "curse_effect_+%" && eligible && has("AppliesCurse") {
                    bonus.curse += v;
                    buff_flags.direct = true;
                } else if id == "curse_ignores_curse_limit"
                    && v == 1.
                    && eligible
                    && has("AppliesCurse")
                {
                    bonus.local.ignores_curse_limit = true;
                    bonus.local.add_modeled(1);
                    buff_flags.direct = true;
                } else if id == "aura_effect_+%" && eligible && (has("Aura") || has("Banner")) {
                    bonus.aura += v;
                    buff_flags.direct = true;
                } else if id == "offering_spells_effect_+%" && eligible && has("Offering") {
                    bonus.offering += v;
                    buff_flags.direct = true;
                } else if id == "support_buffed_heralds_buff_effect_+%_final"
                    && eligible
                    && has("Herald")
                {
                    bonus.herald_mult *= (1.0 + v / 100.0).max(0.0);
                    buff_flags.direct = true;
                } else if id == "skill_reserves_X_life_permyriad_per_spirit_instead_of_spirit"
                    && self.has_life_reserved_link(bf, sup)
                    || (eligible || child_ok)
                        && bonus
                            .gem
                            .add_support_stat(self.registry, id, v, owner, count, !eligible)
                    || !eligible
                        && on_charged
                        && bonus.local.bind_charged_mark_exposure(
                            &slot,
                            buff,
                            self.registry,
                            pack,
                            (&instance, distance),
                        )
                {
                    if eligible || on_charged || !child_ok {
                        buff_flags.direct = true;
                    } else {
                        child_flags.direct = true;
                    }
                } else {
                    let link = (instance.as_str(), distance);
                    let bound = eligible
                        && buff_flags.bind(
                            &mut bonus.local,
                            &slot,
                            buff,
                            self.registry,
                            pack,
                            link,
                        )
                        || child_ok
                            && bonus.granted.as_mut().is_some_and(|(child, local)| {
                                child_flags.bind(local, &slot, child, self.registry, pack, link)
                            });
                    if !bound {
                        pending.push(slot);
                    }
                }
            }
            buff_flags.finish_costs(&mut bonus.local, &instance);
            if let Some((_, local)) = &mut bonus.granted {
                child_flags.finish_costs(local, &instance);
            }
            let player_bound = !player.is_empty();
            let child_damages = damaging_grants.iter().any(|links| links[i]);
            for slot in pending {
                let bound_inert = shock_buff_ok
                    && player_bound
                    && bonus.local.bind_charged_mark_shock_inert(&slot)
                    || eligible
                        && buff_flags.bind_companion(
                            &mut bonus.local,
                            &slot,
                            buff,
                            self.registry,
                            pack,
                            (&instance, buff_part_damages || child_damages),
                        )
                    || child_ok
                        && bonus.granted.as_mut().is_some_and(|(child, local)| {
                            child_flags.bind_companion(
                                local,
                                &slot,
                                child,
                                self.registry,
                                pack,
                                (&instance, child_part_damages || child_damages),
                            )
                        });
                if !bound_inert {
                    self.unsup.unbound(
                        instance.clone(),
                        &slot.stat_id,
                        slot.value,
                        "unmodeled_buff_support",
                    );
                }
            }
            if buff_flags.bound() && !player_bound {
                self.trace.record(&instance, || SourceRoute::BuffLink {
                    target: buff.effect_id.clone(),
                });
            }
            if child_flags.bound()
                && let Some(child) = child
            {
                self.trace.record(&instance, || SourceRoute::BuffLink {
                    target: child.effect_id.clone(),
                });
            }
            if player_bound {
                bonus.player.push((instance, set, player));
            }
        }
        bonus
    }

    fn preview_buff_gem(
        &self,
        owner: &crate::SkillStatSetRecord,
        sets: &[&crate::SkillStatSetRecord],
        eligible: &[bool],
        child_links: &[bool],
        group_gem: Option<gems::Bonus>,
    ) -> gems::Bonus {
        let mut gem = group_gem.unwrap_or_default();
        let count = eligible.iter().filter(|&&ok| ok).count();
        for (i, (set, &ok)) in sets.iter().zip(eligible).enumerate() {
            let child_ok = child_links.get(i).copied().unwrap_or(false);
            if !ok && !child_ok {
                continue;
            }
            let level = self.pack.skill_level_slice(&set.effect_id, 0).first();
            for slot in collect_skill_slots(set, level) {
                if slot.value != 0.0 && !self.registry.grants_player_buff(&slot.stat_id) {
                    gem.add_support_stat(
                        self.registry,
                        &slot.stat_id,
                        slot.value,
                        owner,
                        count,
                        !ok,
                    );
                }
            }
        }
        gem
    }

    fn has_life_reserved_link(&self, bf: &str, sup: &str) -> bool {
        self.out
            .life_reserved_groups
            .iter()
            .any(|(skill, _, others)| {
                (skill == bf || others.iter().any(|id| id == bf))
                    && others.iter().any(|id| id == sup)
            })
    }

    fn resolve_tactician_totem_buff(&self) -> Option<&'a str> {
        let pack = self.pack;
        let main = self.out.skill_level.as_ref().map(|(id, _)| id.as_str());
        if let Some(buff) = [
            main,
            self.out.skill_parent.as_deref(),
            self.valid_trigger_host,
        ]
        .into_iter()
        .flatten()
        .find_map(|id| {
            let set = pack.primary_skill_set(id).filter(|s| !s.is_support)?;
            set.tactician_buff.as_deref().or_else(|| {
                // Totem attack/projectile sub-skills (e.g. SiegeBallistaProjectilePlayer,
                // ShockwaveTotemQuakePlayer) are granted by their owning totem skill set.
                pack.skill_sets
                    .iter()
                    .find(|s| {
                        s.is_primary
                            && !s.is_support
                            && s.tactician_buff.is_some()
                            && s.additional_granted_effects.iter().any(|g| g == id)
                    })
                    .and_then(|s| s.tactician_buff.as_deref())
            })
        }) {
            return Some(buff);
        }
        // Meta-totem container in the same socket group (e.g. Mortar Cannon + Explosive Grenade).
        if self.out.skill_parent.is_none()
            && self.out.trigger_group.is_none()
            && let Some(host_id) = self.out.meta_totem_host.as_deref()
            && let Some(owner) = pack.primary_skill_set(host_id).filter(|s| !s.is_support)
            && let Some(buff) = owner.tactician_buff.as_deref()
            && let Some(link) = gems::meta_support(pack, owner)
            && !self.out.active_skill_types.is_empty()
        {
            let (pm, pc) = eval_actor_rpn(&self.out.active_skill_types, &[link], false);
            if pm[0] && !pc[0] {
                return Some(buff);
            }
        }
        // Accepted canonical player supports from `resolve_linked_supports` (`linked_supports`
        // and `supports`), already validated for level, conflicts, RPN, and player actor mask.
        for &sup_id in &self.accepted_player_supports {
            if let Some(owner) = pack.skill_sets.iter().find(|s| {
                s.is_primary
                    && !s.is_support
                    && s.tactician_buff.is_some()
                    && gems::meta_support(pack, s).is_some_and(|link| link.effect_id == sup_id)
            }) {
                return owner.tactician_buff.as_deref();
            }
        }
        None
    }

    fn strip_sums<const N: usize>(&mut self, keys: [&str; N]) -> [f64; N] {
        // Active-skill, linked-support, and minion/squire packets never supply global
        // player buff/aura/curse modifiers consumed across `active_buffs`.
        let BuildSpec {
            packets,
            packet_targets,
            minion,
            ..
        } = &mut *self.out;
        let is_squire_minion = minion.as_ref().is_some_and(|m| m.is_squire);
        let (sums, n) = strip_stat_sums_where(
            packets,
            keys,
            |pkt| {
                let flags = packet_targets
                    .get(&pkt.instance_id.0)
                    .copied()
                    .unwrap_or_else(|| {
                        crate::calc::non_support_packet_flags(is_squire_minion, pkt)
                    });
                flags & (PKT_PLAYER | PKT_MINION | PKT_SKILL_SRC) == PKT_PLAYER
            },
            |id| self.trace.record(id, || SourceRoute::BuffEffect),
        );
        self.out.resolved_slots += n;
        sums
    }

    fn strip_sum(&mut self, key: &str) -> f64 {
        self.strip_sums([key])[0]
    }

    fn resolve_active_buffs(
        &mut self,
        mut gems: gems::Bonuses<'a>,
        global_supports: &mut BTreeMap<&'a str, Option<&'a str>>,
        tactician_buff: Option<&str>,
    ) -> (Vec<BuffInput>, f64) {
        use crate::rules::{ConditionKey as C, ScenarioVar as V};
        // Consume banner effect modifiers even when no banner buff is active.
        let [
            gen_b,
            def_b,
            war_b,
            dread_b,
            banner_res_all,
            banner_life_regen,
        ] = self.strip_sums([
            "banner_aura_effect_+%",
            "defiance_banner_aura_effect_+%",
            "war_banner_aura_effect_+%",
            "dread_banner_aura_effect_+%",
            "base_banner_resist_all_elements_%_to_apply",
            "base_banner_life_regeneration_rate_per_minute_%_to_apply",
        ]);
        let pack = self.pack;
        let is_squire_minion = self.out.minion.as_ref().is_some_and(|m| m.is_squire);
        let has_tactician_aura = tactician_buff.is_some_and(|id| {
            pack.buff_templates
                .get(id)
                .is_some_and(|t| !t.stats.is_empty())
        }) && self.out.packets.iter().any(|p| {
            let flags = self
                .out
                .packet_targets
                .get(&p.instance_id.0)
                .copied()
                .unwrap_or_else(|| crate::calc::non_support_packet_flags(is_squire_minion, p));
            flags & (PKT_PLAYER | PKT_MINION | PKT_SKILL_SRC) == PKT_PLAYER
                && p.slots.iter().any(|s| {
                    s.stat_id == "tactician_grants_aura_to_deployed_totems" && s.value == 1.
                })
        });
        let mut buffs = Vec::new();
        let detached_main_refractive = self.take_main_banner_refractive(global_supports);
        if self.out.active_buffs.is_empty()
            && self.out.active_buff_qualities.is_empty()
            && self.out.active_buff_supports.is_empty()
            && self.out.meta_links.is_empty()
            && detached_main_refractive.is_empty()
        {
            self.strip_sum("curse_effect_+%");
            let aura_eff = if has_tactician_aura {
                self.strip_sum("aura_effect_+%")
            } else {
                0.0
            };
            return (buffs, aura_eff);
        }
        let banner_planted = self.out.scenario.conditions.contains(&C::BannerPlanted);
        let mut links = self.buff_links();
        self.apply_meta_supports(&mut gems, &links);
        let mut seen = BTreeMap::new();
        let mut curse_count = 0;
        let mut active_curse_count = 0;
        let mut legacy_banner_active = false;
        let mut main_legacy_active = false;
        let conditions = &self.out.scenario.conditions;
        let nearby = self.out.minion.is_some()
            && (conditions.contains(&C::HasAllyInPresence)
                || conditions.contains(&C::CompanionInPresence));
        let mut refractive = RefractivePlating::default();
        let mut qual_map = BTreeMap::new();
        for (id, q) in &self.out.active_buff_qualities {
            if qual_map.insert(id.clone(), *q).is_some_and(|p| p != *q) {
                let k = format!("active_buff_q:{id}");
                self.unsup
                    .log(k, id, f64::from(*q), "conflicting_duplicate_buff");
            }
        }
        let has_any = |out: &BuildSpec, t| {
            out.active_buffs.iter().any(|(e, _)| {
                pack.primary_skill_set(e)
                    .is_some_and(|s| has_ci(&s.skill_types, t))
            })
        };
        let aura_eff = if has_any(self.out, "Aura")
            || has_any(self.out, "Banner")
            || has_tactician_aura
            || self
                .out
                .active_buffs
                .iter()
                .any(|(e, _)| self.out.meta_links.contains_key(e))
        {
            self.strip_sum("aura_effect_+%")
        } else {
            0.0
        };
        let has_offering = self
            .out
            .active_buffs
            .iter()
            .any(|(e, _)| BuffInput::is_offering(e));
        let offering_eff = if has_offering {
            self.strip_sum("offering_spells_effect_+%")
        } else {
            0.0
        };
        let has_pack_buff = self.out.active_buffs.iter().any(|(e, _)| {
            pack.primary_skill_set(e)
                .is_some_and(|s| s.pack_member.is_some())
        });
        let has_orphan_meta = self
            .out
            .meta_links
            .keys()
            .any(|t| !self.out.active_buffs.iter().any(|(e, _)| e == t));
        let has_invalid_buff = self
            .out
            .active_buffs
            .iter()
            .any(|(e, _)| pack.buff_set(e).is_none());
        let has_infinite_curses = packet_sum(&self.out.packets, "curses_never_expire") > 0.;
        let half_expired_curse = packet_sum(
            &self.out.packets,
            "while_curse_is_50%_expired_curse_effect_+%",
        );
        let (curse_effect, curse_limit) = if has_any(self.out, "AppliesCurse") {
            let sum = self.strip_sum("curse_effect_+%");
            let limit = curse_limit(
                packet_sum(&self.out.packets, "number_of_additional_curses_allowed"),
                packet_sum(&self.out.packets, "keystone_hex_master") > 0.,
            );
            (sum, limit)
        } else {
            if !has_orphan_meta && !has_invalid_buff {
                self.strip_sum("curse_effect_+%");
            }
            (0.0, 1)
        };

        let has_ci_buff = packet_sum(&self.out.packets, "keystone_chaos_inoculation") > 0.0;
        for (eff, base_lvl) in self.out.active_buffs.clone() {
            if has_ci_buff
                && pack.primary_skill_set(&eff).is_some_and(|s| {
                    s.has_stat(pack.find_skill_level(&eff, 0, base_lvl), |k| {
                        k == DEMON_DAMAGE
                    })
                })
            {
                continue;
            }
            let inst = format!("active_buff:{eff}:{base_lvl}");
            if let Some(prev) = seen.insert(eff.clone(), base_lvl) {
                if prev != base_lvl {
                    self.unsup.log(
                        inst,
                        &eff,
                        f64::from(base_lvl),
                        "conflicting_duplicate_buff",
                    );
                }
                continue;
            }
            let Some((owner, ss)) = pack.buff_set(&eff) else {
                self.unsup.log(
                    inst,
                    format!("active_buff:{eff}"),
                    f64::from(base_lvl),
                    "unknown_active_buff",
                );
                continue;
            };
            // The selected attack uses its main links. Other attacks need an observed window.
            if let Some(var) = crate::calc::buffs::debuff_input(owner) {
                if self
                    .out
                    .skill_level
                    .as_ref()
                    .is_some_and(|(id, _)| id == &owner.effect_id)
                {
                    continue;
                }
                if !self.out.scenario.vars.contains_key(&var) {
                    self.trace.record(&inst, || SourceRoute::NeedsInput { var });
                    // A limit and the explosion can be measured before the first exposure pulse.
                    if !has_ci(&owner.skill_types, "Limit") {
                        if self.trace.0.is_some()
                            && let Some(group) = links.get(eff.as_str())
                        {
                            for sup in group.keys() {
                                self.trace.record(&format!("buff_support:{eff}:{sup}"), || {
                                    SourceRoute::NeedsInput { var }
                                });
                            }
                        }
                        continue;
                    }
                }
            }
            let is_banner_base =
                has_ci(&ss.skill_types, "Banner") && has_ci(&ss.skill_types, "Buff");
            let (aura, legacy) = if let Some(link) = self.out.meta_links.get(&eff) {
                if is_banner_base {
                    let Some(banner) = gems.banner_aura(pack, link, ss) else {
                        self.unsup.log0(&inst, &link.0, "invalid_meta_link");
                        continue;
                    };
                    (None, Some(banner))
                } else {
                    let Some(aura) = gems.curse_aura(pack, link, ss) else {
                        self.unsup.log0(&inst, &link.0, "invalid_meta_link");
                        continue;
                    };
                    (Some(aura), None)
                }
            } else {
                (None, None)
            };
            let ss = aura.as_ref().map_or(ss, |a| &a.skill);
            let sups = links.remove(eff.as_str()).unwrap_or_default();
            // Projected primary gems already carry their effective level and quality.
            let projected = !self.out.is_detached_from_meta()
                && !self.superseded_main_banner
                && self.out.skill_parent.is_none()
                && (projects_buff(owner) || self.out.meta_links.contains_key(&eff))
                && self
                    .out
                    .skill_level
                    .as_ref()
                    .is_some_and(|(id, _)| id == &eff);
            let group_gem = (!projected).then(|| gems.for_group(&eff));
            let bonus = self.buff_bonus(
                owner,
                ss,
                base_lvl,
                group_gem,
                sups,
                aura.as_ref(),
                legacy.map(|(host, ..)| host),
            );
            let u = &mut *self.unsup;
            let mut gem = bonus.gem;
            if let Some(g) = group_gem {
                gem.merge(g);
            }
            let Some(lv_rec) = gem.record(pack, &ss.effect_id, 0, base_lvl) else {
                u.log(
                    inst.clone(),
                    inst,
                    f64::from(base_lvl),
                    "unknown_skill_level",
                );
                continue;
            };
            let lvl = lv_rec.level;
            if ss.effect_id != eff
                && self
                    .out
                    .active_buffs
                    .iter()
                    .any(|(id, _)| id == &ss.effect_id)
            {
                u.log0(inst, &eff, "duplicate_granted_buff");
                continue;
            }
            let (is_banner, is_curse) = (
                has_ci(&ss.skill_types, "Banner"),
                has_ci(&ss.skill_types, "AppliesCurse"),
            );
            if has_ci(&ss.skill_types, "Shapeshift") {
                self.out.scenario.conditions.insert(C::Shapeshifted);
            }
            if legacy.is_some() {
                legacy_banner_active = true;
                main_legacy_active |= projected;
            }
            let inactive_banner = is_banner && !banner_planted && legacy.is_none();
            let is_aura = has_ci(&ss.skill_types, "Aura")
                && !is_banner
                && !is_curse
                && !ss.implicit_stats.iter().any(|s| s == "curse_apply_as_aura");
            let is_herald = has_ci(&ss.skill_types, "Herald");
            if is_herald {
                self.out.scenario.conditions.insert(C::AffectedByHerald);
                for (ty, ck) in [
                    ("Fire", C::AffectedByHeraldAsh),
                    ("Cold", C::AffectedByHeraldIce),
                    ("Lightning", C::AffectedByHeraldThunder),
                ] {
                    if has_ci(&ss.skill_types, ty) {
                        self.out.scenario.conditions.insert(ck);
                    }
                }
            }
            let quality = gem.quality(qual_map.get(&eff).copied().unwrap_or_default());
            self.trace.record(&inst, || SourceRoute::BuffGem {
                target: ss.effect_id.clone(),
                level: lvl,
                quality,
            });
            let q = i64::from(quality);
            let mut all_stats = skill_stats(ss, Some(lv_rec), q);
            let mut eff_aura = aura_eff + bonus.aura;
            if (is_aura || is_banner || aura.is_some())
                && let Some(local) = all_stats.remove("aura_effect_+%")
            {
                eff_aura += local;
                self.out.resolved_slots += usize::from(local != 0.);
            }
            let planted_standalone = banner_planted
                && self
                    .out
                    .standalone_banners
                    .get(&eff)
                    .is_some_and(crate::StandaloneBanner::is_legacy);
            // A planted banner can be distant. Presence only locates allies relative to the caster.
            let shared = nearby
                && ((legacy.is_some() && !planted_standalone)
                    || (is_aura && has_ci(&ss.skill_types, "AffectsPresence")));
            let buff_pct = if is_banner && !inactive_banner {
                let spec = [
                    ("base_skill_buff_armour_evasion_+%_final_to_apply", def_b),
                    ("base_skill_buff_attack_damage_+%_final_to_apply", war_b),
                    (
                        "base_skill_buff_additional_maximum_all_elemental_resistances_%_to_apply",
                        dread_b,
                    ),
                ]
                .into_iter()
                .find_map(|(k, v)| lv_rec.level_stats.iter().any(|(s, _)| s == k).then_some(v))
                .unwrap_or(0.0);
                // When a standalone copy of the same banner is also planted, its unpenalized
                // aura supersedes Enduring Legacy's reduced-magnitude copy (same banner never stacks).
                let legacy_mult = if planted_standalone {
                    1.
                } else {
                    legacy.map_or(1., |(_, aura_pen, _)| (1. + aura_pen / 100.).max(0.))
                };
                (100. + eff_aura + gen_b + spec).max(0.) * legacy_mult
            } else if is_aura {
                (100. + eff_aura).max(0.)
            } else if is_herald {
                100. * bonus.herald_mult
            } else if BuffInput::is_offering(&ss.effect_id) {
                (100. + offering_eff + bonus.offering).max(0.)
            } else {
                100.
            };
            let scale = |val: f64| {
                if buff_pct == 100. {
                    val
                } else {
                    (val * buff_pct / 100.).trunc()
                }
            };
            let mut slots = Vec::new();
            let mut shared_slots = Vec::new();
            // A single support may appear on every child of the same meta gem.
            let host = aura
                .as_ref()
                .map(|a| a.host)
                .or(legacy.map(|(h, ..)| h))
                .unwrap_or(owner);
            if inactive_banner {
                if self.trace.0.is_some() {
                    for (id, ..) in &bonus.player {
                        self.trace.record(id, || SourceRoute::UnplantedBanner);
                    }
                }
            } else {
                let player =
                    refractive.extract(is_banner, &host.effect_id, bonus.player, self.trace);
                self.emit_buff_player_supports(global_supports, &host.effect_id, lvl, player);
            }
            let grant = bonus.granted.filter(|(set, local)| {
                !local.is_empty()
                    || Shade::source(set, pack)
                    || has_ci(&set.skill_types, "Hit")
                    || has_ci(&set.skill_types, "Travel") && has_ci(&set.skill_types, "Cooldown")
            });
            if let Some((set, local)) = grant {
                self.push_granted_buff(&mut buffs, &inst, lvl, q, &mut all_stats, set, local);
            }
            for id in &ss.implicit_stats {
                if !is_metadata_implicit(id) && !IGNORED_BUFF_STATS.split('|').any(|k| k == id) {
                    all_stats.entry(id).or_insert(1.);
                }
            }
            let mut local = bonus.local;
            if is_aura && all_stats.remove("skill_chill_magnitude_is_aura_magnitude") == Some(1.) {
                local.set_aura_chill_pct(buff_pct);
            }
            if BuffInput::is_offering(&ss.effect_id) {
                local.offering_effect_pct = buff_pct;
            }
            if has_ci(&owner.skill_types, "HasReservation") {
                local.reservation = Some(reservation::tags(&owner.skill_types));
            }
            if self.forge.is_some_and(|grant| grant.skill == eff)
                && all_stats.remove(Cadigan::MARKER).is_some()
            {
                local.waive_base_reservation();
            }
            let glory = has_ci(&ss.skill_types, "CanGainGlory");
            let charges = has_ci(&ss.skill_types, "GeneratesCharges");
            let remnants = has_ci(&ss.skill_types, "GeneratesRemnants");
            all_stats.retain(|id, v| {
                !(glory && id.contains("glory")
                    || charges && id.starts_with("chance_to_gain_1_more_")
                    || remnants && id.starts_with("remnant_"))
                    || !local.bind(&global_slot(*id, *v), ss, self.registry, pack, None)
            });
            if ss.pack_member.is_some() {
                let is_active_pack = self.out.active_minion.is_some()
                    && self
                        .out
                        .skill_level
                        .as_ref()
                        .is_some_and(|(id, _)| id == &eff);
                if is_active_pack && self.companion_share.0 > 0. && local.share == 0. {
                    local.share = self.companion_share.0;
                    local.recoup = self.companion_share.1;
                }
                let key = "active_skill_minion_life_+%_final";
                if let Some(value) = all_stats.remove(key) {
                    let slot = global_slot(key, value);
                    if is_active_pack {
                        self.emit_skill(
                            format!("summon:{eff}"),
                            ss,
                            vec![slot],
                            Some(PKT_MINION | PKT_SKILL_SRC),
                        );
                    } else if !local.bind(&slot, ss, self.registry, pack, None) {
                        all_stats.insert(key, value);
                    }
                }
            }
            if let Some((_, _, area_pen)) = legacy
                && !planted_standalone
            {
                local.bind(
                    &global_slot("enduring_legacy_banner_area_of_effect_+%_final", area_pen),
                    ss,
                    self.registry,
                    pack,
                    None,
                );
            }
            let ground = local.ground.is_some();
            let max_curse_lvl = if is_curse {
                all_stats
                    .remove("skill_curses_cannot_apply_to_targets_above_level")
                    .unwrap_or_default()
            } else {
                0.
            };
            let ignores_curse_limit = local.ignores_curse_limit;
            let curse_applies = is_curse
                && (ignores_curse_limit || curse_count < curse_limit)
                && !(ground
                    && self
                        .out
                        .scenario
                        .conditions
                        .contains(&C::EnemyOutsideCursedGround))
                && !(max_curse_lvl > 0.
                    && self
                        .out
                        .scenario
                        .enemy_level
                        .is_some_and(|l| f64::from(l) > max_curse_lvl));
            if is_curse {
                local.curse_inc = curse_effect
                    + bonus.curse
                    + all_stats.remove("curse_effect_+%").unwrap_or_default();
                if is_expiring_enemy_curse(
                    &self.out.scenario,
                    ss,
                    aura.is_some(),
                    has_infinite_curses,
                    curse_applies,
                ) {
                    local.curse_inc += half_expired_curse;
                }
                if aura.is_some() {
                    local.curse_inc += eff_aura;
                }
                if let Some(aura) = &aura
                    && aura.radius != 0.
                {
                    *all_stats
                        .entry("active_skill_base_area_of_effect_radius")
                        .or_default() += aura.radius;
                }
            }
            let curse_mult = local.curse_mult(&self.out.scenario.conditions);
            if let Some(&value) = all_stats.get(CONFLUX_DAMAGE) {
                local.conflux = Some(scale(value));
            }
            if let Some(mut input) =
                BuffInput::new(ss, lv_rec, q, &mut all_stats, local, pack, self.registry)
            {
                if eff != ss.effect_id {
                    self.trace.record(&inst, || SourceRoute::GrantedBuff {
                        target: ss.effect_id.clone(),
                    });
                }
                input.cap_stages(self.out, pack, self.unsup);
                buffs.push(input);
            }
            if inactive_banner {
                continue;
            }
            // Each distinct banner grants its own whole passive values before they stack.
            if is_banner {
                let grants = if shared {
                    &mut shared_slots
                } else {
                    &mut slots
                };
                for (id, base) in [
                    ("base_resist_all_elements_%", banner_res_all),
                    ("life_regeneration_rate_per_minute_%", banner_life_regen),
                ] {
                    let amount = (base * buff_pct / 100.).floor();
                    if amount > 0. {
                        grants.push(global_slot(id, amount));
                    }
                }
            }
            let target = &mut self.out.scenario;
            if is_curse {
                if !curse_applies {
                    continue;
                }
                if !ignores_curse_limit {
                    curse_count += 1;
                }
                active_curse_count += 1;
                target.conditions.insert(C::EnemyCursedByYou);
                let count = target.vars.entry(V::CursesOnEnemy).or_default();
                *count = count.max(active_curse_count as f64);
            }
            let damage_known = target.enemy_hit().is_some();
            let u = &mut *self.unsup;
            for (sid, val) in all_stats.into_iter().filter(|(_, v)| *v != 0.0) {
                let body = sid
                    .strip_prefix("base_skill_buff_")
                    .or_else(|| sid.strip_prefix("base_skill_aura_buff_"))
                    .and_then(|s| s.strip_suffix("_to_apply"));
                if is_curse {
                    apply_curse_buff_stat(
                        target,
                        &mut slots,
                        u,
                        &inst,
                        sid,
                        val,
                        body,
                        curse_mult,
                        damage_known,
                    );
                } else if let Some(body) = body {
                    let Some(dst) = buff_grant(self.registry, body, is_banner) else {
                        u.unbound(inst.clone(), sid, val, "unmodeled_buff_stat");
                        continue;
                    };
                    let resist = matches!(
                        body,
                        "fire_damage_resistance_%"
                            | "cold_damage_resistance_%"
                            | "lightning_damage_resistance_%"
                            | "additional_maximum_all_elemental_resistances_%"
                    );
                    let defensive = resist || body == "ailment_threshold_+%_final";
                    let amount = if (is_banner || is_aura) && defensive && val > 0. {
                        (val * buff_pct / 100.).round()
                    } else {
                        scale(val)
                    };
                    let grants = if shared && resist {
                        &mut shared_slots
                    } else {
                        &mut slots
                    };
                    grants.push(global_slot(dst, amount));
                } else if let Some(slot) = target.buff_slot(sid, scale(val)) {
                    slots.push(slot);
                } else if BuffInput::is_offering(&ss.effect_id) {
                    match sid {
                        "pain_offering_damage_+%" => {
                            slots.push(global_slot("minion_damage_+%", scale(val)));
                        }
                        "pain_offering_attack_and_cast_speed_+%" => {
                            slots.push(global_slot("minion_attack_and_cast_speed_+%", scale(val)));
                        }
                        "power_offering_buff_spell_damage_+%" => {
                            slots.push(global_slot("spell_damage_+%", scale(val)));
                        }
                        "bone_offering_damage_taken_+%_final" => {
                            if self.out.minion.is_some() || has_pack_buff {
                                slots.push(global_slot(sid, scale(val)));
                            } else {
                                self.out.resolved_slots += 1;
                            }
                        }
                        _ if !IGNORED_BUFF_STATS.split('|').any(|k| k == sid) => {
                            u.unbound(inst.clone(), sid, val, "unmodeled_buff_stat");
                        }
                        _ => {}
                    }
                } else if matches!(
                    self.registry.single_ops(sid).as_deref(),
                    Some([crate::EffectOp::NoCombatEffect])
                ) {
                    slots.push(global_slot(sid, val));
                } else if sid == CONFLUX_DAMAGE {
                    let reason = if target.vars.contains_key(&V::ConfluxElement) {
                        "invalid_event_input".into()
                    } else {
                        V::ConfluxElement.missing()
                    };
                    u.log(inst.clone(), sid, val, reason);
                } else if BaseRange::channel(sid).is_some()
                    && has_ci(&ss.skill_types, "DamageOverTime")
                {
                    u.log(inst.clone(), sid, val, "complex_mechanic");
                } else if !IGNORED_BUFF_STATS.split('|').any(|k| k == sid) {
                    u.unbound(inst.clone(), sid, val, "unmodeled_buff_stat");
                }
            }
            if !shared_slots.is_empty() {
                self.emit_skill(
                    format!("{inst}:nearby"),
                    ss,
                    shared_slots,
                    Some(PKT_PLAYER | PKT_MINION),
                );
            }
            self.emit_skill(inst, ss, slots, Some(PKT_PLAYER));
        }

        for (id, q) in qual_map {
            if !seen.contains_key(&id)
                && !self.out.life_reserved_groups.iter().any(|(s, ..)| s == &id)
            {
                let r = if pack.primary_skill_set(&id).is_none() {
                    "unknown_active_buff"
                } else {
                    "orphan_buff_quality"
                };
                self.unsup
                    .log(format!("active_buff_q:{id}"), &id, f64::from(q), r);
            }
        }
        for (target, (host, level)) in &self.out.meta_links {
            if !seen.contains_key(target) {
                self.unsup.log(
                    format!("meta_link:{target}"),
                    host,
                    f64::from(*level),
                    "orphan_meta_link",
                );
            }
        }
        if legacy_banner_active {
            self.out.scenario.conditions.insert(C::BannerPlanted);
        }
        if banner_planted || main_legacy_active {
            for (host_id, id, sup, slots) in detached_main_refractive {
                refractive.record(host_id, id, sup, &slots, self.trace);
            }
        } else if self.trace.0.is_some() {
            for (_, id, ..) in detached_main_refractive {
                self.trace.record(&id, || SourceRoute::UnplantedBanner);
            }
        }
        refractive.emit(self);
        (buffs, aura_eff)
    }

    fn resolve_monster_level(&mut self, level: u16) {
        let Some(m) = self.pack.monster_level(level) else {
            let (i, s) = (format!("monster:{level}"), format!("monster_level:{level}"));
            return self
                .unsup
                .log(i, s, f64::from(level), "unknown_monster_level");
        };
        let sc = &mut self.out.scenario;
        sc.enemy_armour.get_or_insert(f64::from(m.armour.max(0)));
        sc.enemy_accuracy
            .get_or_insert(f64::from(m.accuracy.max(0)));
        sc.enemy_evasion.get_or_insert(f64::from(m.evasion.max(0)));
        if m.damage > 0.0 {
            sc.enemy_hit_damage
                .get_or_insert([m.damage * 1.5, 0.0, 0.0, 0.0, 0.0]);
        }
        if m.ailment_threshold > 0 {
            sc.enemy_ailment_threshold
                .get_or_insert(f64::from(m.ailment_threshold));
        }
    }

    fn take_main_banner_refractive(
        &mut self,
        global_supports: &mut BTreeMap<&'a str, Option<&'a str>>,
    ) -> Vec<(
        &'a str,
        String,
        &'a crate::SkillStatSetRecord,
        Vec<StatSlot>,
    )> {
        let pack = self.pack;
        let Some(main_set) = self
            .out
            .skill_level
            .as_ref()
            .and_then(|(id, _)| pack.primary_skill_set(id))
            .filter(|s| has_ci(&s.skill_types, "Banner"))
        else {
            return Vec::new();
        };
        let main_host = self.main_support_host();
        let host_id = if self.out.is_detached_from_meta() {
            "__detached_main_banner__"
        } else {
            main_host.unwrap_or(main_set.effect_id.as_str())
        };
        let mut out = Vec::new();
        let targets = &mut self.out.packet_targets;
        let seen = &mut self.seen_ids;
        self.out.packets.retain(|pkt| {
            let is_skill_src = targets
                .get(&pkt.instance_id.0)
                .is_some_and(|&m| m & PKT_SKILL_SRC != 0);
            let SourceDomain::Skill { effect_id, .. } = &pkt.domain else {
                return true;
            };
            let Some(sup) = pack
                .primary_skill_set(effect_id)
                .filter(|s| is_skill_src && is_banner_refractive_plating(s, &pkt.slots))
            else {
                return true;
            };
            targets.remove(&pkt.instance_id.0);
            seen.remove(&pkt.instance_id);
            if global_supports.get(sup.effect_id.as_str()) == Some(&main_host) {
                global_supports.remove(sup.effect_id.as_str());
            }
            out.push((host_id, pkt.instance_id.0.clone(), sup, pkt.slots.clone()));
            false
        });
        self.out.supports.retain(|sup_spec| {
            let by_id = pack.primary_skill_set(&sup_spec.id);
            let by_dom = match &sup_spec.packet.domain {
                SourceDomain::Skill { effect_id, .. } => pack.primary_skill_set(effect_id),
                _ => None,
            };
            let Some(sup) = by_id
                .or(by_dom)
                .filter(|s| is_banner_refractive_plating(s, &sup_spec.packet.slots))
            else {
                return true;
            };
            targets.remove(&sup_spec.packet.instance_id.0);
            seen.remove(&sup_spec.packet.instance_id);
            if global_supports.get(sup.effect_id.as_str()) == Some(&main_host) {
                global_supports.remove(sup.effect_id.as_str());
            }
            out.push((
                host_id,
                sup_spec.packet.instance_id.0.clone(),
                sup,
                sup_spec.packet.slots.clone(),
            ));
            false
        });
        out
    }

    fn emit_buff_player_supports(
        &mut self,
        global_supports: &mut BTreeMap<&'a str, Option<&'a str>>,
        host_id: &'a str,
        lvl: u16,
        player_supports: Vec<(String, &'a crate::SkillStatSetRecord, Vec<StatSlot>)>,
    ) {
        for (id, support, player) in player_supports {
            if let Some(prev) = global_supports.insert(support.effect_id.as_str(), Some(host_id)) {
                if prev != Some(host_id) {
                    self.unsup
                        .log0(id, &support.effect_id, "duplicate_global_support");
                }
            } else if support.socket_level_cap > 0 {
                self.emit_scaled_link(id, support, Some(lvl), PKT_PLAYER);
            } else {
                self.emit_skill(id, support, player, Some(PKT_PLAYER));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_granted_buff<'b>(
        &mut self,
        buffs: &mut Vec<BuffInput>,
        inst: &str,
        lvl: u16,
        q: i64,
        all_stats: &mut BTreeMap<&'b str, f64>,
        set: &'a crate::SkillStatSetRecord,
        mut local: LocalBonuses,
    ) {
        let pack = self.pack;
        let Some(level) = pack.find_skill_level(&set.effect_id, 0, lvl) else {
            self.unsup.log(
                inst.to_owned(),
                &set.effect_id,
                f64::from(lvl),
                "unknown_granted_skill_level",
            );
            return;
        };
        let mut stats = skill_stats(set, Some(level), q);
        // Parent quality can modify the entity created by its only grant.
        if Shade::source(set, pack) {
            all_stats.retain(|id, v| {
                !crate::rules::dsl::SHADE_RULES
                    .iter()
                    .any(|(key, ..)| key == id)
                    || !local.bind(&global_slot(*id, *v), set, self.registry, pack, None)
            });
        }
        if let Some(input) = BuffInput::new(set, level, q, &mut stats, local, pack, self.registry) {
            self.trace.record(inst, || SourceRoute::GrantedBuff {
                target: set.effect_id.clone(),
            });
            buffs.push(input);
        }
    }
}

const REFRACT_ARMOUR_ELEM: &str = "support_tempered_valour_%_armour_to_apply_to_elemental_damage";
const REFRACT_DEFLECT_EVA: &str = "support_tempered_valour_deflection_rating_%_of_evasion_rating";

fn is_banner_refractive_plating(support: &crate::SkillStatSetRecord, slots: &[StatSlot]) -> bool {
    has_ci(&support.allowed_skill_types, "Banner")
        && !slots.is_empty()
        && slots.iter().all(|s| {
            matches!(
                s.stat_id.as_str(),
                REFRACT_ARMOUR_ELEM | REFRACT_DEFLECT_EVA
            )
        })
}

#[derive(Default)]
struct RefractivePlating<'a> {
    seen_hosts: BTreeSet<(&'a str, &'a str)>,
    best: Option<(String, &'a crate::SkillStatSetRecord)>,
    best_tier: (f64, f64),
    max_armour_elem: f64,
    max_deflect_eva: f64,
    total_slots: usize,
}

impl<'a> RefractivePlating<'a> {
    fn extract(
        &mut self,
        is_banner: bool,
        host_id: &'a str,
        player_supports: Vec<(String, &'a crate::SkillStatSetRecord, Vec<StatSlot>)>,
        trace: &mut SourceTrace,
    ) -> Vec<(String, &'a crate::SkillStatSetRecord, Vec<StatSlot>)> {
        if !is_banner {
            return player_supports;
        }
        let mut rest = Vec::with_capacity(player_supports.len());
        for (id, support, slots) in player_supports {
            if is_banner_refractive_plating(support, &slots) {
                self.record(host_id, id, support, &slots, trace);
            } else {
                rest.push((id, support, slots));
            }
        }
        rest
    }

    fn record(
        &mut self,
        host_id: &'a str,
        id: String,
        support: &'a crate::SkillStatSetRecord,
        slots: &[StatSlot],
        trace: &mut SourceTrace,
    ) {
        trace.record(&id, || SourceRoute::BannerMaximum);
        let (mut armour, mut deflect) = (0.0_f64, 0.0_f64);
        for s in slots {
            match s.stat_id.as_str() {
                REFRACT_ARMOUR_ELEM => armour += s.value,
                REFRACT_DEFLECT_EVA => deflect += s.value,
                _ => {}
            }
        }
        self.max_armour_elem = self.max_armour_elem.max(armour);
        self.max_deflect_eva = self.max_deflect_eva.max(deflect);
        if self.best.is_none() || (armour, deflect) > self.best_tier {
            self.best_tier = (armour, deflect);
            self.best = Some((id, support));
        }
        if self
            .seen_hosts
            .insert((host_id, support.effect_id.as_str()))
        {
            self.total_slots += slots.len();
        }
    }

    fn emit(self, ctx: &mut ResolveCtx<'a>) {
        let Some((id, support)) = self.best else {
            return;
        };
        let mut slots = Vec::with_capacity(2);
        if self.max_armour_elem > 0.0 {
            slots.push(global_slot(REFRACT_ARMOUR_ELEM, self.max_armour_elem));
        }
        if self.max_deflect_eva > 0.0 {
            slots.push(global_slot(REFRACT_DEFLECT_EVA, self.max_deflect_eva));
        }
        ctx.out.resolved_slots += self.total_slots.saturating_sub(slots.len());
        ctx.emit_skill(id, support, slots, Some(PKT_PLAYER));
    }
}

fn is_shock_window_player_buff(
    registry: &crate::BindingRegistry,
    support: &crate::SkillStatSetRecord,
    slots: &[StatSlot],
) -> bool {
    let player_slots: Vec<StatSlot> = slots
        .iter()
        .filter(|s| s.value != 0.0 && registry.grants_player_buff(&s.stat_id))
        .cloned()
        .collect();
    if player_slots.is_empty() {
        return false;
    }
    let pkt = SourcePacket {
        instance_id: SourceInstanceId(support.effect_id.clone()),
        domain: SourceDomain::Skill {
            effect_id: support.effect_id.clone(),
            set_id: support.set_id.clone(),
        },
        slots: player_slots,
        provenance: Provenance::default(),
    };
    let (effects, gate) = registry.bind_packet(&pkt);
    !effects.is_empty()
        && gate.is_complete()
        && effects.iter().all(|b| match &b.op {
            crate::EffectOp::ConvertOrGain {
                window_ms: Some(w), ..
            }
            | crate::EffectOp::AddDamageRange {
                window_ms: Some(w), ..
            } => w
                .events
                .contains(&crate::ScenarioVar::SecondsSinceSupportedShock),
            _ => false,
        })
}

fn merge_meta_child_supports(out: &mut BuildSpec, eid: &str) {
    // Sustained by a meta aura: merge any extra linked_supports without clobbering
    // host-routed supports (e.g. Vitality II) or duplicating existing links.
    out.linked_support_levels
        .retain(|(id, level)| *level != 1 || !out.linked_supports.contains(id));
    for sup in out.linked_supports.drain(..) {
        let link = (eid.to_owned(), sup);
        if !out.active_buff_supports.contains(&link) {
            out.active_buff_supports.push(link);
        }
    }
}

pub(crate) fn hydrate_pack_minion_links(
    out: &mut BuildSpec,
    set: &crate::SkillStatSetRecord,
    eid: &str,
) {
    if set.pack_member.is_some() && out.active_minion.is_some() && out.linked_supports.is_empty() {
        out.linked_supports = out
            .active_buff_supports
            .iter()
            .filter(|(id, _)| id == eid)
            .map(|(_, s)| s.clone())
            .collect();
    }
}

fn sync_projected_buff_links(
    out: &mut BuildSpec,
    set: &crate::SkillStatSetRecord,
    eid: &str,
    unsup: &mut Vec<UnsupportedEntry>,
) {
    if set.pack_member.is_some() && out.minion.take().is_some() {
        unsup.log0("minion", eid, "unverified_pack_member");
    }
    if set.pack_member.is_some() && out.active_minion.is_some() {
        // Keep one owner for links while preserving buff supports if the caller only
        // switched `skill_level` + `active_minion` without copying them to `linked_supports`.
        hydrate_pack_minion_links(out, set, eid);
        out.active_buff_supports.retain(|(id, _)| id != eid);
        return;
    }
    // Keep one owner for links, even when the group is also selected for inspection.
    out.active_buff_supports.retain(|(id, _)| id != eid);
    out.linked_support_levels
        .retain(|(id, level)| *level != 1 || !out.linked_supports.contains(id));
    out.active_buff_supports
        .extend(out.linked_supports.drain(..).map(|s| (eid.to_owned(), s)));
}

fn sync_projected_buff(out: &mut BuildSpec, eid: &str, level: u16, quality: u16) {
    if let Some((_, lv)) = out.active_buffs.iter_mut().find(|(id, _)| id == eid) {
        *lv = level;
    } else {
        out.active_buffs.push((eid.to_owned(), level));
    }
    if let Some((_, cur_q)) = out
        .active_buff_qualities
        .iter_mut()
        .find(|(id, _)| id == eid)
    {
        *cur_q = quality;
    } else if quality > 0 {
        out.active_buff_qualities.push((eid.to_owned(), quality));
    }
}

fn is_expiring_enemy_curse(
    scenario: &crate::ScenarioInput,
    ss: &crate::SkillStatSetRecord,
    has_aura_link: bool,
    has_infinite_curses: bool,
    curse_applies: bool,
) -> bool {
    use crate::rules::{ConditionKey as C, ScenarioVar as V};
    let expiring = !has_aura_link
        && !has_ci(&ss.skill_types, "Aura")
        && !ss.implicit_stats.iter().any(|s| s == "curse_apply_as_aura")
        && !has_infinite_curses;
    let enemy_cursed = curse_applies
        || scenario.conditions.contains(&C::EnemyCursed)
        || scenario.conditions.contains(&C::EnemyCursedByYou)
        || scenario
            .vars
            .get(&V::CursesOnEnemy)
            .copied()
            .unwrap_or_default()
            >= 1.;
    expiring && enemy_cursed && scenario.conditions.contains(&C::CurseHalfExpired)
}

fn is_curse_buff_stat(sid: &str) -> bool {
    matches!(
        sid,
        "base_temporal_chains_other_buff_time_passed_+%_to_apply"
            | "base_skill_buff_total_armour_-_to_grant"
            | "curse_delay_duration_ms"
            | "curse_effect_+%"
            | "skill_curses_cannot_apply_to_targets_above_level"
            | "base_skill_debuff_action_speed_+%_final_to_inflict"
            | "curse_repulsion_applies_X_fragility"
            | "repulsion_curse_when_detonated_prevent_curse_for_X_ms"
    ) || sid
        .strip_prefix("base_skill_buff_")
        .or_else(|| sid.strip_prefix("base_skill_aura_buff_"))
        .and_then(|s| s.strip_suffix("_to_apply"))
        .is_some_and(|body| {
            matches!(
                body,
                "all_elements_resistance_%"
                    | "damage_+%_final"
                    | "fire_damage_resistance_%"
                    | "cold_damage_resistance_%"
                    | "lightning_damage_resistance_%"
                    | "chaos_damage_resistance_%"
            )
        })
}

#[allow(clippy::too_many_arguments)]
fn apply_curse_buff_stat(
    target: &mut crate::ScenarioInput,
    slots: &mut Vec<StatSlot>,
    u: &mut Vec<UnsupportedEntry>,
    inst: &str,
    sid: &str,
    val: f64,
    body: Option<&str>,
    curse_mult: f64,
    damage_known: bool,
) {
    let sc = (val * curse_mult).round();
    let res = &mut target.enemy_resists;
    match body {
        Some("all_elements_resistance_%") => res[1..=3].iter_mut().for_each(|r| *r += sc),
        Some("damage_+%_final") if damage_known => {
            slots.push(global_slot("enemy_damage_+%_final_from_curse", sc));
        }
        Some("fire_damage_resistance_%") => res[1] += sc,
        Some("cold_damage_resistance_%") => res[2] += sc,
        Some("lightning_damage_resistance_%") => res[3] += sc,
        Some("chaos_damage_resistance_%") => res[4] += sc,
        _ if sid == "base_temporal_chains_other_buff_time_passed_+%_to_apply" => {
            slots.push(global_slot(sid, sc));
        }
        _ if sid == "base_skill_buff_total_armour_-_to_grant" => {
            target.enemy_armour = target.enemy_armour.map(|a| (a - sc.max(0.)).max(0.));
        }
        _ if matches!(
            sid,
            "curse_delay_duration_ms"
                | "active_skill_base_area_of_effect_radius"
                | "base_skill_debuff_action_speed_+%_final_to_inflict"
                | "curse_repulsion_applies_X_fragility"
                | "repulsion_curse_when_detonated_prevent_curse_for_X_ms"
        ) || sid.starts_with("movement_speed_") => {}
        _ => u.unbound(inst.to_owned(), sid, val, "unmodeled_curse_stat"),
    }
}
