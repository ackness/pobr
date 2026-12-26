//! Pack-backed domain resolution: resolves `BuildSpec` references (`allocated_passives`,
//! `equipped_bases`, `skill_level`, `scenario.enemy_level`) against an immutable `GamePack v3`.
//! Any unknown ID, duplicate weapon slot, or missing primary scaling row is recorded explicitly
//! as an `UnsupportedEntry` (fail-closed).

use std::collections::{BTreeMap, BTreeSet};

use crate::calc::buffs::{BuffInput, LocalBonuses};
use crate::calc::{BuildSpec, PKT_MINION, PKT_PLAYER, PKT_SKILL_SRC, WeaponSpec};
use crate::pack::{BaseItemRecord, GamePack, MonsterLevelRecord};
use crate::rules::UnsupportedEntry;
use crate::types::{Provenance, SlotKind, SourceDomain, SourceInstanceId, SourcePacket, StatSlot};

const BUFF_STAT_MAP: &str = concat!(
    "fire_damage_resistance_%:base_fire_damage_resistance_%|",
    "cold_damage_resistance_%:base_cold_damage_resistance_%|",
    "lightning_damage_resistance_%:base_lightning_damage_resistance_%|",
    "chaos_damage_resistance_%:base_chaos_damage_resistance_%|",
    "all_elements_resistance_%:base_resist_all_elements_%|",
    "attack_damage_+%_final:support_attack_damage_+%_final|",
    "banner_attack_speed_+%:attack_speed_+%|",
    "banner_accuracy_+%:accuracy_rating_+%|",
    "cooldown_recovery_speed_+%:base_cooldown_speed_+%|",
    "skill_speed_+%:skill_speed_+%|",
    "total_maximum_energy_shield_+:base_maximum_energy_shield|",
    "life_regeneration_rate_per_minute:base_life_regeneration_rate_per_minute|",
    "ailment_threshold_+%_final:ailment_threshold_+%|",
    "flask_charge_per_min:generate_x_charges_for_any_flask_per_minute|",
    "additional_maximum_all_elemental_resistances_%:additional_maximum_all_elemental_resistances_%"
);
const DIRECT_BUFF_STATS: &str = concat!(
    "archmage_all_damage_%_to_gain_as_lightning_to_grant_to_non_channelling_spells_per_100_max_mana|",
    "pyromantic_pact_all_damage_%_to_gain_as_fire_to_grant_to_non_channelling_spells_per_100_current_mana|",
    "charge_mastery_skill_speed_+%_with_frenzy_charges|",
    "charge_mastery_crit_chance_+%_with_power_charges|",
    "charge_mastery_armour_evasion_energy_shield_+%_final_with_endurance_charges|",
    "wind_dancer_evasion_rating_+%_final_per_stage|",
    "scavenged_plating_armour_+%_final_per_stack|",
    "trinity_damage_+%_final_to_grant_per_50_resonance|",
    "trinity_skill_speed_+%_while_all_resonance_is_at_least_250_to_grant|",
    "base_reservation_efficiency_+%|aura_effect_+%|remnant_effect_+%|remnant_pickup_range_+%|",
    "scavenged_plating_thorns_minimum_physical_damage|scavenged_plating_thorns_maximum_physical_damage|",
    "skill_overwhelming_pressure_aura_enemy_ailment_threshold_+%_final|",
    "skill_overwhelming_pressure_aura_enemy_stun_threshold_+%_final|",
    "skill_base_rage_effect_+%_to_apply|ceaseless_rage_base_rage_regeneration_per_minute|",
    "skill_base_life_loss_%_per_minute_per_rage_while_not_losing_rage_to_apply|",
    "breach_flame_chaos_addition_%|breach_flame_life_leech_%|breach_flame_mana_leech_%|",
    "skill_time_of_need_gain_x_life|ward_remnants_gain_per_globe|mana_remnants_mana_gain_per_globe|",
    "skill_base_ghost_dance_grants_%_evasion_as_es_regeneration_per_minute_if_have_lost_ghost_dance_shroud_recently|",
    "active_skill_chill_effect_+%_final|active_skill_hit_damage_freeze_multiplier_+%_final|",
    "skill_leylines_damage_+%_final|skill_igneous_shield_grants_block_chance_+%|",
    "herald_of_blood_bleeding_effect_granted_+%|",
    "skill_grants_%_of_physical_hit_damage_you_deal_causes_additional_blood_loss|",
    "skill_grants_leech_%_blood_loss_of_target_on_kill|skill_grants_leech_life_equal_to_%_blood_loss_consumed|",
    "archmage_max_mana_permyriad_to_add_to_non_channelled_spell_mana_cost|",
    "pyromantic_pact_max_mana_permyriad_to_add_to_non_channelled_spell_mana_cost|",
    "gem_barrier_red_grants_maximum_life_+%|gem_barrier_blue_grants_life_regeneration_rate_+%|",
    "gem_barrier_blue_grants_mana_regeneration_rate_+%|gem_barrier_green_grants_energy_shield_delay_-%|",
    "gem_barrier_green_grants_evasion_rating_+%|gem_barrier_green_grants_physical_damage_reduction_rating_+%|",
    "skill_mana_degeneration_per_minute|",
    "empower_barrage_base_number_of_barrage_repeats|",
    "empower_barrage_number_of_barrage_repeats_per_frenzy_charge|",
    "empower_barrage_damage_-%_final_with_repeated_projectiles|",
    "demon_form_spell_damage_+%_final_per_stack|",
    "demon_form_grants_cast_speed_+%|",
    "igneous_shield_gain_endurance_charge_on_block|",
    "skill_buff_grants_jagged_edge_melee_attack_minimum_added_physical_damage|",
    "skill_buff_grants_jagged_edge_melee_attack_maximum_added_physical_damage"
);
const IGNORED_BUFF_STATS: &str = concat!(
    "base_skill_effect_duration|active_skill_base_area_of_effect_radius|",
    "skill_desired_amount_override|skill_specific_stat_description_mode|",
    "active_skill_requires_X_glory|active_skill_generates_mp_%_glory_per_attack_hit|",
    "glory_generated_from_unique_monsters_+%_final|",
    "wind_dancer_maximum_number_of_stages|scavenged_plating_maximum_stacks_display|",
    "base_remnant_duration_ms|base_cooldown_modifiable_repeat_interval_ms|",
    "base_secondary_cooldown_modifiable_repeat_interval_ms|skill_combat_frenzy_x_ms_cooldown|",
    "cooldown_recovery_modifiers_also_apply_to_repeat_interval|ghost_dance_max_stacks|",
    "wind_dancer_stages_gained_every_x_ms|herald_of_ash_overkill_threshold_%|",
    "herald_of_thunder_storm_max_hits|consume_frenzy_power_and_endurance_charge_every_x_ms|",
    "mana_remnants_chance_to_spawn_orb_on_killing_enemy_with_elemental_ailment_%|",
    "mana_remnants_spawn_remnant_on_crit_vs_elemental_ailment_enemy_every_X_ms|",
    "ward_remnants_chance_to_spawn_orb_on_killing_enemy_%|",
    "ward_remnants_chance_to_spawn_remnant_on_immobilise_%|",
    "ward_remnants_spawn_remnant_on_immobilise_cooldown_ms|",
    "breach_flame_spawn_radius|breach_flame_spawn_rate_ms|breach_walk_base_visibility_range|",
    "base_deal_no_damage_over_time|maximum_number_of_arctic_armour_stationary_stacks|",
    "infusion_remnants_chance_to_spawn_orb_on_killing_enemy_with_elemental_ailment_%|",
    "infusion_remnants_spawn_remnant_on_crit_vs_elemental_ailment_enemy_every_X_ms|",
    "infusion_remnants_%_chance_to_spawn_cold_infusion_on_freezing_an_enemy|",
    "infusion_remnants_%_chance_to_spawn_fire_infusion_on_igniting_an_enemy|",
    "infusion_remnants_%_chance_to_spawn_lightning_infusion_on_shocking_an_enemy|",
    "skill_leylines_radius|skill_leylines_max_stages|skill_leylines_stage_gain_interval_ms|",
    "skill_leylines_density_per_myriad|skill_leylines_minimum_distance_between_leyline_ground_units|",
    "skill_leylines_respawn_time_ms|skill_leylines_reveal_radius|",
    "skill_leylines_ward_degeneration_per_minute|",
    "skill_tracks_mana_in_chunks_of_100|skill_tracks_high_mana|",
    "skill_show_decay_indicator_when_enemies_have_X_decay|",
    "ascendancy_cadigans_masterwork_chance_%_for_1_mod|",
    "ascendancy_cadigans_masterwork_chance_%_for_2_mods|",
    "ascendancy_cadigans_masterwork_chance_%_for_3_mods|",
    "critical_chance_against_aura_apply_brittle_every_x_ms|",
    "recovery_from_flasks_applies_to_allies_in_presence_%|",
    "herald_of_agony_poison_spread_on_kill_radius_base_magnitude_to_grant|",
    "hinder_chance_%_on_spreading_poioson|",
    "skill_spreads_each_poison_X_times_across_available_targets_when_spreading_poisons|",
    "skill_buff_grants_jagged_edge_base_buff_duration_ms|skill_buff_grants_maximum_jagged_edges_+|",
    "temporal_rift_maximum_snapshots|temporal_rift_snapshot_interval|spell_cast_time_cannot_be_modified|skill_cannot_be_stunned|",
    "wild_beast_energy_per_hit|wild_beast_maximum_energy|",
    "trinity_resonance_decay_delay_ms|trinity_resonance_loss_per_second|trinity_resonance_to_grant|trinity_loss_per_hit|",
    "base_cultural_banner_initial_spawned_object_count|cultural_standard_limit|",
    "skill_withering_presence_frequency_ms|active_skill_ignite_proliferation_delay_ms|",
    "flamewalker_ignite_proliferation_radius|base_active_skill_buff_stack_gain_frequency_ms|",
    "active_skill_ignore_setting_aim_stance|",
    "demon_form_life_loss_per_minute_per_stack|demon_transformation_cooldown_does_not_tick|",
    "base_osm_duration|empowered_barrage_maximum_cooldown_ms|empower_barrage_cooldown_%_of_attack_time|",
    "movement_speed_+%_final_while_performing_action|movement_speed_acceleration_+%_per_second_while_performing_action|",
    "movement_speed_while_performing_action_locked_duration_%"
);
const BUFF_SUP_PLAYER_MAP: &str = concat!(
    "support_clarity_mana_regeneration_rate_+%:mana_regeneration_rate_+%|",
    "support_vitality_life_regeneration_rate_per_minute_%:life_regeneration_rate_per_minute_%|",
    "support_cannibalism_recover_%_maximum_life_on_kill:recover_%_maximum_life_on_kill|",
    "support_tempered_valour_%_armour_to_apply_to_elemental_damage:armour_%_applies_to_fire_cold_lightning_damage|",
    "support_tempered_valour_deflection_rating_%_of_evasion_rating:base_deflection_rating_%_of_evasion_rating|",
    "support_precision_accuracy_rating_+%:accuracy_rating_+%|",
    "support_herbalism_life_recovery_+%_from_life_flasks:flask_life_to_recover_+%|",
    "support_thorns_spirit_cost_thorns_damage_+%:thorns_damage_+%"
);

const OFF_HAND_SHIELD_STATS: [&str; 6] = [
    "off_hand_weapon_minimum_physical_damage",
    "off_hand_weapon_maximum_physical_damage",
    "off_hand_minimum_added_physical_damage_per_15_shield_armour",
    "off_hand_maximum_added_physical_damage_per_15_shield_armour",
    "off_hand_minimum_added_physical_damage_per_5_shield_armour",
    "off_hand_maximum_added_physical_damage_per_5_shield_armour",
];

const MAIN_HAND_UNARMED_STATS: [&str; 10] = [
    "main_hand_weapon_minimum_physical_damage",
    "main_hand_weapon_maximum_physical_damage",
    "main_hand_weapon_minimum_fire_damage",
    "main_hand_weapon_maximum_fire_damage",
    "main_hand_weapon_minimum_cold_damage",
    "main_hand_weapon_maximum_cold_damage",
    "main_hand_weapon_minimum_lightning_damage",
    "main_hand_weapon_maximum_lightning_damage",
    "main_hand_weapon_minimum_chaos_damage",
    "main_hand_weapon_maximum_chaos_damage",
];

fn rate_from_ms(ms: impl Into<f64>) -> f64 {
    let m = ms.into();
    if m > 0.0 { 1000.0 / m } else { 1.0 }
}

pub(crate) fn has_ci(xs: &[String], k: &str) -> bool {
    xs.iter().any(|x| x.eq_ignore_ascii_case(k))
}

pub(crate) fn global_slot(stat_id: impl Into<String>, value: f64) -> StatSlot {
    StatSlot {
        stat_id: stat_id.into(),
        value,
        is_local: false,
    }
}

pub(crate) fn attach_flask(
    qualities: &mut BTreeMap<String, u16>,
    packets: &mut [SourcePacket],
    base: &str,
    quality: u16,
) {
    if quality > 0 {
        qualities.insert(base.to_owned(), quality);
    }
    for packet in packets {
        packet.provenance.entity_id = base.to_owned();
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
    fn log0(&mut self, i: impl Into<String>, s: impl Into<String>, r: impl Into<String>) {
        self.log(i, s, 0.0, r);
    }
}

impl UnsupLog for Vec<UnsupportedEntry> {
    fn log(&mut self, i: impl Into<String>, s: impl Into<String>, v: f64, r: impl Into<String>) {
        self.push(UnsupportedEntry::new(i, s, v, r));
    }
}

fn shield_local_slots(packets: &[SourcePacket]) -> impl Iterator<Item = &StatSlot> {
    packets
        .iter()
        .filter(|p| {
            matches!(
                p.domain,
                SourceDomain::Item {
                    slot: SlotKind::Shield | SlotKind::WeaponOff,
                    ..
                } | SourceDomain::Clipboard {
                    slot: SlotKind::Shield | SlotKind::WeaponOff,
                    ..
                }
            )
        })
        .flat_map(|p| &p.slots)
}

pub(crate) fn has_unresolved_pack_refs(build: &BuildSpec) -> bool {
    !build.allocated_passives.is_empty()
        || !build.passive_attribute_choices.is_empty()
        || !build.passive_variant_overrides.is_empty()
        || !build.socketed_jewels.is_empty()
        || !build.socketed_jewel_anoints.is_empty()
        || !build.equipped_bases.is_empty()
        || !build.flask_quality.is_empty()
        || build.skill_level.is_some()
        || build.skill_quality > 0
        || build.skill_set_index > 0
        || !build.linked_supports.is_empty()
        || !build.linked_support_levels.is_empty()
        || !build.active_buffs.is_empty()
        || !build.active_buff_qualities.is_empty()
        || !build.active_buff_supports.is_empty()
        || !build.life_reserved_groups.is_empty()
        || !build.radius_jewel_grants.is_empty()
        || build.active_minion.is_some()
        || build.scenario.enemy_level.is_some()
}

fn is_no_dmg_set(s: Option<&crate::pack::SkillStatSetRecord>) -> bool {
    s.is_some_and(|s| {
        s.implicit_stats
            .iter()
            .any(|k| k == "base_deal_no_damage" || k == "display_statset_no_hit_damage")
    })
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
        "base_deal_no_damage|spell_damage_modifiers_apply_to_skill_dot|skill_does_not_pathfind|",
        "summoned_monsters_are_minions|curse_apply_as_aura|inflict_decay_as_dot_child_buff|",
        "base_skill_can_be_blocked|base_skill_can_be_avoided_by_dodge_roll|",
        "active_skill_can_generate_glory_even_if_an_instance_of_this_skill_is_active|",
        "poison_duration_is_skill_duration"
    );
    PFX.split('|').any(|p| s.starts_with(p)) || EXACT.split('|').any(|e| s == e)
}

fn stat_of(
    r: &crate::pack::SkillLevelRecord,
    s: Option<&crate::pack::SkillStatSetRecord>,
    id: &str,
) -> f64 {
    r.level_stats
        .iter()
        .find_map(|(k, v)| (k == id).then(|| f64::from(*v)))
        .or_else(|| {
            s?.constant_stats
                .iter()
                .find_map(|(k, v)| (k == id).then_some(*v))
        })
        .unwrap_or(0.0)
}

fn spell_base_ranges(
    r: &crate::pack::SkillLevelRecord,
    s: Option<&crate::pack::SkillStatSetRecord>,
) -> ([f64; 5], [f64; 5]) {
    let (mut mins, mut maxs) = ([0.0; 5], [0.0; 5]);
    for (i, e) in ["physical", "fire", "cold", "lightning", "chaos"]
        .into_iter()
        .enumerate()
    {
        mins[i] = stat_of(r, s, &format!("spell_minimum_base_{e}_damage"));
        maxs[i] = stat_of(r, s, &format!("spell_maximum_base_{e}_damage")).max(mins[i]);
    }
    (mins, maxs)
}

fn collect_skill_slots(
    set: &crate::pack::SkillStatSetRecord,
    lv_stats: &[(String, i32)],
    skip_base: bool,
) -> Vec<StatSlot> {
    set.constant_stats
        .iter()
        .map(|(k, v)| (k.as_str(), *v))
        .chain(lv_stats.iter().map(|(k, v)| (k.as_str(), f64::from(*v))))
        .filter(|&(s, _)| {
            !skip_base
                || (!s.starts_with("spell_minimum_base_")
                    && !s.starts_with("spell_maximum_base_")
                    && s != "base_chaos_damage_to_deal_per_minute"
                    && !OFF_HAND_SHIELD_STATS.contains(&s)
                    && !MAIN_HAND_UNARMED_STATS.contains(&s))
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

fn find_minion_variety<'a>(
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

struct ResolveCtx<'a> {
    out: &'a mut BuildSpec,
    registry: &'a crate::BindingRegistry,
    pack: &'a GamePack,
    unsup: &'a mut Vec<UnsupportedEntry>,
    seen_ids: BTreeSet<SourceInstanceId>,
}

pub(crate) fn resolve_build_with_pack(
    out: &mut BuildSpec,
    pack: &GamePack,
    registry: &crate::BindingRegistry,
    buffs: &mut Vec<BuffInput>,
) -> Vec<UnsupportedEntry> {
    let mut unsup = Vec::new();
    let mut ctx = ResolveCtx {
        out,
        registry,
        pack,
        unsup: &mut unsup,
        seen_ids: BTreeSet::new(),
    };
    let mut keep = |id: &SourceInstanceId| {
        ctx.seen_ids.insert(id.clone()) || {
            ctx.unsup.log0(id.0.clone(), "", "duplicate_instance_id");
            false
        }
    };
    ctx.out.packets.retain(|p| keep(&p.instance_id));
    ctx.out.supports.retain(|s| keep(&s.packet.instance_id));
    resolve_ring_copies(ctx.out);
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
    if !ctx.out.allocated_passives.is_empty()
        || !ctx.out.passive_attribute_choices.is_empty()
        || !ctx.out.passive_variant_overrides.is_empty()
        || !ctx.out.socketed_jewels.is_empty()
        || !ctx.out.socketed_jewel_anoints.is_empty()
        || !ctx.out.radius_jewel_grants.is_empty()
    {
        ctx.resolve_passives();
    }
    if !ctx.out.equipped_bases.is_empty() {
        ctx.resolve_equipped_bases();
    }
    apply_quiver_mod_effect(ctx.out);
    if let Some((eid, _)) = &ctx.out.skill_level
        && let Some(set) = pack.primary_skill_set(eid)
        && !set.is_support
    {
        ctx.out.active_skill_types = set.skill_types.clone();
        ctx.out.active_minion_skill_types = set.minion_skill_types.clone();
        if has_ci(&set.skill_types, "Shapeshift") {
            ctx.out
                .scenario
                .conditions
                .insert(crate::rules::ConditionKey::Shapeshifted);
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
    ctx.resolve_linked_supports();
    // Resolve `use{Power,Frenzy,Endurance}Charges` flags to actual max charge counts
    // (3 + max_*_charges from passives/items) before Eviscerate/Barrage consume them.
    for (ci, (stat, var)) in [
        "max_power_charges",
        "max_frenzy_charges",
        "max_endurance_charges",
    ]
    .into_iter()
    .zip(crate::rules::ScenarioVar::CHARGES)
    .enumerate()
    {
        if ctx.out.use_max_charges[ci] {
            let bonus: f64 = ctx
                .out
                .packets
                .iter()
                .flat_map(|p| &p.slots)
                .filter(|s| s.stat_id == stat)
                .map(|s| s.value)
                .sum();
            ctx.out.scenario.vars.insert(var, (3.0 + bonus).max(0.0));
        }
    }
    // Derive automatic OnLowLife from persistent Life reservation (Atziri's Communion
    // reserving 0.66% max Life per Spirit, plus Infernalist Beidat nodes reserving 33% Life;
    // PoE2 LowPoolThreshold = 35%).
    let has_chaos_inoc = ctx
        .out
        .packets
        .iter()
        .flat_map(|p| &p.slots)
        .any(|s| s.stat_id == "keystone_chaos_inoculation" && s.value > 0.0);
    if !has_chaos_inoc {
        let sum_stat = |id| packet_sum(&ctx.out.packets, id);
        let mut total_life_res_pct =
            sum_stat("life_reserved_by_stat_only_for_midnight_bargain_and_infernalist_%");
        let base_eff = sum_stat("base_reservation_efficiency_+%")
            + sum_stat("base_life_reservation_efficiency_+%");
        for (skill_id, lv, others) in &ctx.out.life_reserved_groups {
            let per_spirit_pct: f64 = others
                .iter()
                .filter_map(|s| pack.primary_skill_set(s))
                .map(|ss| ss.life_reservation_per_spirit())
                .sum();
            if per_spirit_pct <= 0.0 {
                continue;
            }
            let Some(ss) = pack.primary_skill_set(skill_id) else {
                continue;
            };
            let is_blasphemy = has_ci(&ss.skill_types, "IsBlasphemy");
            let mut spirit_flat = if is_blasphemy {
                let curses = others
                    .iter()
                    .filter(|s| {
                        pack.primary_skill_set(s)
                            .is_some_and(|cs| has_ci(&cs.skill_types, "AppliesCurse"))
                    })
                    .count()
                    .max(1);
                60.0 * curses as f64
            } else {
                pack.find_skill_level(skill_id, 0, *lv)
                    .or_else(|| pack.skill_level_slice(skill_id, 0).first())
                    .map_or(0.0, |r| f64::from(r.spirit_reservation.max(0)))
            };
            let mut res_mult = 1.0_f64;
            for sup in others {
                if let Some(sl) = pack
                    .find_skill_level(sup, 0, 1)
                    .or_else(|| pack.skill_level_slice(sup, 0).first())
                {
                    if sl.spirit_reservation > 0 {
                        spirit_flat += f64::from(sl.spirit_reservation);
                    }
                    if sl.reservation_multiplier > 0 && sl.reservation_multiplier != 100 {
                        res_mult *= f64::from(sl.reservation_multiplier) / 100.0;
                    }
                }
            }
            if spirit_flat <= 0.0 {
                continue;
            }
            let mut eff = base_eff;
            if has_ci(&ss.skill_types, "Herald") {
                eff += sum_stat("reservation_efficiency_+%_of_herald_skills");
            }
            if has_ci(&ss.skill_types, "Aura") {
                eff += sum_stat("reservation_efficiency_+%_of_aura_skills");
            }
            if has_ci(&ss.skill_types, "Meta") {
                eff += sum_stat("reservation_efficiency_+%_of_meta_skills");
            }
            let pct =
                (spirit_flat * per_spirit_pct * res_mult / (1.0 + eff / 100.0).max(0.01)).max(0.0);
            total_life_res_pct += pct;
        }
        if total_life_res_pct > 0.0 && 100.0 - total_life_res_pct <= 35.0 {
            ctx.out
                .scenario
                .conditions
                .insert(crate::rules::ConditionKey::OnLowLife);
        }
    }
    let (p_bonus, p_q_bonus, m_bonus) = ctx.strip_gem_level_bonuses();
    if let Some((eid, lv)) = ctx.out.skill_level.clone() {
        ctx.resolve_skill_level(&eid, lv, p_bonus, p_q_bonus);
    } else {
        for (v, k, r) in [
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
            ctx.resolve_minion(m_bonus);
        }
    } else if ctx.out.minion.is_none() && (ctx.out.has_squire || !ctx.out.squire_weapons.is_empty())
    {
        ctx.resolve_squire();
    }
    if let Some(enemy_level) = ctx.out.scenario.enemy_level {
        ctx.resolve_monster_level(enemy_level);
    }
    let banner_meta = [
        "banner_aura_effect_+%",
        "defiance_banner_aura_effect_+%",
        "war_banner_aura_effect_+%",
        "dread_banner_aura_effect_+%",
        "base_banner_resist_all_elements_%_to_apply",
    ]
    .map(|k| strip_stat_sum(&mut ctx.out.packets, k));
    ctx.resolve_active_buffs(banner_meta, buffs);

    unsup
}

fn eval_actor_rpn(
    base_vec: &[String],
    sets: &[&crate::pack::SkillStatSetRecord],
    is_minion: bool,
) -> (Vec<bool>, Vec<bool>) {
    let n = sets.len();
    if base_vec.is_empty() {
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

fn gem_lv_matches(stem: &str, has: &dyn Fn(&str) -> bool) -> Option<bool> {
    const DIRECT: &str = "spell|attack|melee|projectile|minion|bow|slam|strike|curse|fire|cold|lightning|chaos|physical";
    const ELEMS: &str = "fire|cold|lightning|chaos|physical";
    const SUP: &str = "fire|cold|lightning|chaos|physical|minion";
    if matches!(stem, "all" | "supported_active") {
        Some(true)
    } else if DIRECT.split('|').any(|k| k == stem) {
        Some(has(stem))
    } else if let Some(el) = stem
        .strip_suffix("_spell")
        .filter(|e| ELEMS.split('|').any(|k| k == *e))
    {
        Some(has("Spell") && has(el))
    } else {
        stem.strip_prefix("supported_")
            .filter(|e| SUP.split('|').any(|k| k == *e))
            .map(has)
    }
}

fn packet_sum(packets: &[SourcePacket], id: &str) -> f64 {
    packets
        .iter()
        .flat_map(|p| &p.slots)
        .filter(|s| s.stat_id == id)
        .map(|s| s.value)
        .sum()
}

fn buff_stats<'a>(
    ss: &'a crate::SkillStatSetRecord,
    lv_rec: &'a crate::SkillLevelRecord,
    q: i64,
) -> BTreeMap<&'a str, f64> {
    let mut all_stats = BTreeMap::<&str, f64>::new();
    for (k, v) in ss
        .constant_stats
        .iter()
        .map(|(k, v)| (k.as_str(), *v))
        .chain(
            lv_rec
                .level_stats
                .iter()
                .map(|(k, v)| (k.as_str(), f64::from(*v))),
        )
        .chain(
            ss.quality_stats
                .iter()
                .filter(|_| q > 0)
                .map(|(k, pm)| (k.as_str(), (q * i64::from(*pm) / 1000) as f64)),
        )
    {
        *all_stats.entry(k).or_insert(0.0) += v;
    }
    all_stats
}

#[derive(Default)]
struct BuffBonus<'a> {
    player: Vec<(String, &'a crate::SkillStatSetRecord, Vec<StatSlot>)>,
    local: LocalBonuses,
    granted: Option<(&'a crate::SkillStatSetRecord, LocalBonuses)>,
    level: u16,
    quality: u16,
    aura: f64,
    curse: f64,
    herald_mult: f64,
    charges: f64,
}

impl BuffBonus<'_> {
    fn neutral() -> Self {
        Self {
            herald_mult: 1.0,
            ..Default::default()
        }
    }
}

fn strip_stat_sum(packets: &mut Vec<SourcePacket>, key: &str) -> f64 {
    let mut sum = 0.0_f64;
    packets.retain_mut(|pkt| {
        let had = !pkt.slots.is_empty();
        pkt.slots.retain(|s| {
            s.stat_id != key || {
                sum += s.value;
                false
            }
        });
        !had || !pkt.slots.is_empty()
    });
    sum
}

// A packet or base removal invalidates both sides of an imported reflection.
// Unpaired modifiers stay in the normal binding path and fail closed.
fn resolve_ring_copies(build: &mut BuildSpec) {
    use crate::build_code::REFLECT_RING;
    if !build
        .packets
        .iter()
        .any(|p| p.provenance.reflection.is_some())
    {
        return;
    }
    let rings = build
        .equipped_bases
        .iter()
        .filter(|(slot, id)| *slot == SlotKind::Jewellery && id.contains("/Rings/"))
        .count();
    let originals: BTreeMap<_, _> = build
        .packets
        .iter()
        .filter(|p| {
            p.provenance.reflection.is_none()
                && matches!(
                    p.domain,
                    SourceDomain::Clipboard {
                        slot: SlotKind::Jewellery,
                        ..
                    } | SourceDomain::Item {
                        slot: SlotKind::Jewellery,
                        ..
                    }
                )
        })
        .map(|p| (&p.instance_id, p))
        .collect();
    let mut matched = BTreeSet::new();
    let mut copies = BTreeSet::new();
    if rings >= 2 {
        for p in &build.packets {
            if let Some((owner, source)) = &p.provenance.reflection
                && owner != source
                && originals.get(owner).is_some_and(
                    |m| matches!(&m.slots[..], [s] if s.stat_id == REFLECT_RING && s.value == 1.0),
                )
                && let Some(src) = originals.get(source)
                && p.domain == src.domain
                && p.slots
                    .iter()
                    .map(|s| &s.stat_id)
                    .eq(src.slots.iter().map(|s| &s.stat_id))
            {
                matched.insert(owner.clone());
                copies.insert(p.instance_id.clone());
            }
        }
    }
    build.packets.retain(|p| {
        if p.provenance.reflection.is_some() {
            copies.contains(&p.instance_id)
        } else {
            !matched.contains(&p.instance_id)
        }
    });
}

/// Scales equipped quiver packets by total `quiver_mod_effect_+%` and strips the meta-stat.
fn apply_quiver_mod_effect(out: &mut BuildSpec) {
    let pct = strip_stat_sum(&mut out.packets, "quiver_mod_effect_+%");
    if pct <= 0.0 {
        return;
    }
    let off_quiv = out
        .equipped_bases
        .iter()
        .any(|(s, id)| *s == SlotKind::WeaponOff && id.contains("/Quivers/"));
    let mult = 1.0 + pct / 100.0;
    for pkt in &mut out.packets {
        if matches!(pkt.domain, SourceDomain::Clipboard { slot, .. } | SourceDomain::Item { slot, .. } if slot == SlotKind::Quiver || (off_quiv && slot == SlotKind::WeaponOff))
        {
            pkt.slots
                .iter_mut()
                .for_each(|s| s.value = (s.value * mult + 1e-9).floor());
        }
    }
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
    fn emit(&mut self, id: String, dom: SourceDomain, slots: Vec<StatSlot>, tgt: Option<u8>) {
        if slots.is_empty() {
            return;
        }
        if !self.seen_ids.insert(SourceInstanceId(id.clone())) {
            return self.unsup.log0(id, "", "duplicate_instance_id");
        }
        if let Some(t) = tgt {
            self.out.packet_targets.insert(id.clone(), t);
        }
        self.out.packets.push_src(id, dom, slots);
    }

    fn emit_skill(
        &mut self,
        id: String,
        set: &crate::pack::SkillStatSetRecord,
        mut slots: Vec<StatSlot>,
        tgt: Option<u8>,
    ) {
        // Spatial and movement parameters belong to the selected skill, not the character.
        // Keep separate names for a minion and its owner's simultaneous active skill.
        let minion = id.starts_with("minion_skill:");
        if minion || id.starts_with("active_skill:") {
            slots.retain(|s| {
                if !matches!(
                    s.stat_id.as_str(),
                    "active_skill_base_area_of_effect_radius"
                        | "active_skill_base_secondary_area_of_effect_radius"
                        | "active_skill_base_tertiary_area_of_effect_radius"
                        | "melee_conditional_step_distance"
                        | "spell_maximum_action_distance_+%"
                        | "attack_maximum_action_distance_+"
                        | "movement_speed_+%_final_while_performing_action"
                        | "movement_speed_acceleration_+%_per_second_while_performing_action"
                        | "movement_speed_while_performing_action_locked_duration_%"
                ) {
                    return true;
                }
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
        self.emit(id, dom, slots, tgt);
    }

    fn resolve_passives(&mut self) {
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
            let bad = [gid, ov].into_iter().find(|&id| pack.passive(id).is_none());
            if let Some(id) = bad {
                *slot = None;
                let (i, s) = (format!("passive:{gid}"), format!("passive_graph_id:{id}"));
                self.unsup
                    .log(i, s, f64::from(id), "unknown_passive_graph_id");
            }
        }
        let allocated_set: BTreeSet<u32> = self.out.allocated_passives.iter().copied().collect();
        let valid_sockets = |ids: &[u32], pfx: &str, u: &mut Vec<UnsupportedEntry>| {
            let mut m = BTreeMap::<u32, usize>::new();
            ids.iter().for_each(|&g| *m.entry(g).or_insert(0) += 1);
            let mut ok = BTreeSet::new();
            for (&g, &c) in &m {
                let k = format!("{pfx}:{g}");
                let r = if c > 1 {
                    "duplicate_jewel_socket"
                } else if let Some(n) = pack.passive(g) {
                    if n.is_jewel_socket {
                        if allocated_set.contains(&g) {
                            ok.insert(g);
                        }
                        continue;
                    }
                    "non_jewel_socket_node"
                } else {
                    "unknown_passive_graph_id"
                };
                u.log(k.clone(), k, f64::from(g), r);
            }
            ok
        };
        let mut seen = BTreeSet::new();
        let mut unique: Vec<u32> = self
            .out
            .allocated_passives
            .iter()
            .copied()
            .filter(|&id| seen.insert(id))
            .collect();
        let a_ids: Vec<u32> = self
            .out
            .socketed_jewel_anoints
            .iter()
            .map(|x| x.0)
            .collect();
        let a_ok = valid_sockets(&a_ids, "socket_jewel_anoint", self.unsup);
        for (s, gs) in self.out.socketed_jewel_anoints.clone() {
            for &ag in &gs {
                if pack.passive(ag).is_none() {
                    let (i, st) = (
                        format!("socket_jewel_anoint:{s}:{ag}"),
                        format!("passive_graph_id:{ag}"),
                    );
                    self.unsup
                        .log(i, st, f64::from(ag), "unknown_passive_graph_id");
                }
            }
            if a_ok.contains(&s) {
                unique.extend(
                    gs.into_iter()
                        .filter(|&id| pack.passive(id).is_some() && seen.insert(id)),
                );
            }
        }
        let stat_sum = |stat: &str| -> f64 {
            unique
                .iter()
                .filter_map(|id| pack.passive(*overrides.get(id).map_or(Some(id), Option::as_ref)?))
                .flat_map(|n| &n.stats)
                .filter(|(k, _)| k == stat)
                .map(|(_, v)| f64::from(*v))
                .sum()
        };
        let bonus_pct = stat_sum("small_passives_effect_+%");
        let phylactery_pct = stat_sum("phylactery_jewel_socket_effect_+%");
        // Effect modifiers also scale anointed nodes. Flat grants count allocated nodes only.
        let mut radius_bonus = BTreeMap::<u32, f64>::new();
        let mut rj_slots = Vec::new();
        for &(sock_gid, radius, notable_only, ref sid, val) in &self.out.radius_jewel_grants {
            if !allocated_set.contains(&sock_gid) {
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
            let scales = matches!(
                sid.as_str(),
                "local_jewel_notable_passive_in_radius_effect_+%"
                    | "local_jewel_small_passive_in_radius_effect_+%"
            );
            let mut count = 0u32;
            let mut incomplete = false;
            for &gid in &unique {
                if gid == sock_gid || (!scales && !allocated_set.contains(&gid)) {
                    continue;
                }
                let Some(node) = pack.passive(gid) else {
                    continue;
                };
                if node.is_keystone
                    || node.is_jewel_socket
                    || node.ascendancy.is_some()
                    || node.is_notable != notable_only
                {
                    continue;
                }
                let Some((nx, ny)) = node.pos else {
                    incomplete = true;
                    continue;
                };
                let (dx, dy) = (i64::from(nx.abs_diff(x)), i64::from(ny.abs_diff(y)));
                let r = i64::from(radius);
                if dx <= r && dy <= r && dx * dx + dy * dy <= r * r {
                    if scales {
                        *radius_bonus.entry(gid).or_default() += val;
                    } else {
                        count += 1;
                    }
                }
            }
            if incomplete {
                missing(self.unsup);
            }
            if count > 0 {
                rj_slots.push(global_slot(sid, val * f64::from(count)));
            }
        }

        let mut has_tw = false;
        for gid in unique {
            let (eff_id, is_ov) = match overrides.get(&gid) {
                Some(None) => continue,
                Some(Some(ov)) => (*ov, true),
                None => (gid, false),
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
            has_tw |= has_s("display_travellers_wisdom_extra_attribute_options");
            let is_small = !is_ov
                && !(node.is_keystone || node.is_notable || node.is_jewel_socket)
                && node.ascendancy.is_none()
                && !has_s("display_passive_attribute_text");
            let is_notable = !is_ov && node.is_notable && node.ascendancy.is_none();
            let mult = if is_small {
                let b = bonus_pct + radius_bonus.get(&gid).copied().unwrap_or(0.0);
                (1.0 + b / 100.0).max(0.0)
            } else if is_notable {
                let b = radius_bonus.get(&gid).copied().unwrap_or(0.0);
                (1.0 + b / 100.0).max(0.0)
            } else {
                1.0
            };
            let slots = node
                .stats
                .iter()
                .filter(|(k, _)| k != "small_passives_effect_+%")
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
            let Some(node) = pack.passive(gid) else {
                fail("unknown_passive_graph_id");
                continue;
            };
            let Some(&(_, w)) = node
                .stats
                .iter()
                .find(|(k, _)| k == "display_passive_attribute_text")
            else {
                fail("non_attribute_passive_override");
                continue;
            };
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
                attr_slots.push(global_slot(sid, 5.0 * f64::from(w.max(1))));
            }
        }
        self.emit(
            "tree_attribute_overrides".into(),
            SourceDomain::Passive,
            attr_slots,
            None,
        );
        let j_ids: Vec<u32> = self.out.socketed_jewels.iter().map(|x| x.0).collect();
        let j_ok = valid_sockets(&j_ids, "socket_jewel", self.unsup);
        for (gid, pkts) in self.out.socketed_jewels.clone() {
            if j_ok.contains(&gid) {
                let is_asc_sock = pack.passive(gid).is_some_and(|n| n.ascendancy.is_some());
                let j_mult = if is_asc_sock && phylactery_pct != 0.0 {
                    (1.0 + phylactery_pct / 100.0).max(0.0)
                } else {
                    1.0
                };
                for mut p in pkts {
                    if (j_mult - 1.0).abs() > 1e-9 {
                        for s in &mut p.slots {
                            let sc = s.value * j_mult;
                            s.value = if (s.value - s.value.round()).abs() < 1e-9 {
                                (sc + sc.signum() * 1e-9).trunc()
                            } else {
                                sc
                            };
                        }
                    }
                    if self.seen_ids.insert(p.instance_id.clone()) {
                        self.out.packets.push(p);
                    } else {
                        self.unsup
                            .log0(p.instance_id.0, "", "duplicate_instance_id");
                    }
                }
            }
        }
        self.emit(
            "radius_jewel_grants".into(),
            SourceDomain::Passive,
            rj_slots,
            None,
        );
    }

    fn resolve_equipped_bases(&mut self) {
        let pack = self.pack;
        let mut seen_weapon_slots = BTreeSet::new();
        let mut seen_flasks = BTreeSet::new();

        let fail_base = |u: &mut Vec<UnsupportedEntry>, i, b: String, r| {
            u.log0(format!("base:{i}:{b}"), b, r);
        };
        let slot_ok = |slot: SlotKind, base: &BaseItemRecord| {
            let id = base.id.as_str();
            let has = |ks: &str| ks.split('|').any(|k| id.contains(k));
            let is_charm =
                (id.contains("/Flasks/") && id.contains("Charm")) || id.contains("/Charms/");
            match slot {
                SlotKind::WeaponMain => base.weapon.is_some() || has("/Sceptres/|/Wands/|/Staves/"),
                SlotKind::WeaponOff => {
                    base.weapon.is_some()
                        || has("/Shields/|/Quivers/|/Foci/|/Focii/|/Sceptres/|/Wands/")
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
        };
        for (idx, (slot, base_id)) in self.out.equipped_bases.clone().into_iter().enumerate() {
            let Some(base) = pack.base_item(&base_id) else {
                fail_base(self.unsup, idx, base_id, "unknown_base_item_id");
                continue;
            };
            if !slot_ok(slot, base) {
                fail_base(self.unsup, idx, base_id, "slot_mismatch");
                continue;
            }

            if matches!(slot, SlotKind::Flask | SlotKind::Charm) {
                if base.flask.is_none() {
                    fail_base(self.unsup, idx, base_id, "missing_flask_properties");
                    continue;
                }
                if !seen_flasks.insert(base_id.clone()) {
                    fail_base(self.unsup, idx, base_id, "ambiguous_flask_base");
                    continue;
                }
            }
            let mut def = base.armour.map_or([0.0; 4], |a| {
                [a.armour, a.evasion, a.energy_shield, a.block].map(|v| f64::from(v.max(0)))
            });
            let ov = self
                .out
                .item_armour_overrides
                .iter()
                .find_map(|(s, oid, v)| (*s == slot && oid == &base.id).then_some(*v));
            if let Some(ov) = ov {
                for (d, v) in def.iter_mut().zip(ov) {
                    if v > 0.0 {
                        *d = v;
                    }
                }
            }
            let [d0, d1, d2, eff_blk] = def;
            if d0 + d1 + d2 > 0.0 {
                self.out.base_armour += d0;
                self.out.base_evasion += d1;
                self.out.base_es += d2;
                self.out
                    .resolved_slot_defences
                    .push((slot, base.id.clone(), [d0, d1, d2]));
            }
            if base.req_str > 0
                && slot == SlotKind::Armour
                && (base.id.contains("/Boots/")
                    || base.id.contains("/Gloves/")
                    || base.id.contains("/Helmets/"))
            {
                self.out.boots_gloves_helmet_req_str += f64::from(base.req_str);
            }
            if eff_blk > 0.0 && matches!(slot, SlotKind::Shield | SlotKind::WeaponOff) {
                let shield_blk_override = self
                    .out
                    .packets
                    .iter()
                    .flat_map(|p| &p.slots)
                    .find(|s| {
                        s.stat_id == "block_chance_from_equipped_shield_is_%" && s.value > 0.0
                    })
                    .map(|s| s.value);
                let final_blk = if let Some(ov_blk) = shield_blk_override {
                    ov_blk
                } else if ov.is_some_and(|v| v[3] > 0.0) {
                    eff_blk
                } else {
                    let (mut f, mut i) = (0.0, 0.0);
                    for s in shield_local_slots(&self.out.packets) {
                        match s.stat_id.as_str() {
                            "local_additional_block_chance_%" => f += s.value,
                            "local_block_chance_+%" => i += s.value,
                            _ => {}
                        }
                    }
                    ((eff_blk + f) * (1.0 + i / 100.0).max(0.0)).floor()
                };
                self.out.base_block_chance = self.out.base_block_chance.max(final_blk);
            }

            if let Some(wp) = base.weapon
                && matches!(slot, SlotKind::WeaponMain | SlotKind::WeaponOff)
            {
                if !seen_weapon_slots.insert(slot) {
                    fail_base(self.unsup, idx, base_id, "duplicate_weapon_slot");
                    continue;
                }
                let mut spec = WeaponSpec {
                    slot,
                    base_phys_min: f64::from(wp.damage_min),
                    base_phys_max: f64::from(wp.damage_max),
                    base_aps: rate_from_ms(wp.speed_ms),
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
            if self.out.skip_base_implicits {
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
                if base.flask.is_some()
                    && let Some(pkt) = self.out.packets.get_mut(start)
                {
                    pkt.provenance.entity_id.clone_from(&base_id);
                }
            }
        }
    }

    fn strip_gem_level_bonuses(&mut self) -> (i32, i32, i32) {
        let (out, pack, u) = (&mut *self.out, self.pack, &mut *self.unsup);
        let base_rec = out.skill_level.as_ref().and_then(|(eid, lv)| {
            (!pack.primary_skill_set(eid).is_some_and(|s| s.is_support))
                .then(|| pack.find_skill_level(eid, out.skill_set_index, *lv))
                .flatten()
        });
        let (has_p, has_m) = (
            base_rec.is_some(),
            out.active_minion.is_some() && out.minion.is_none(),
        );
        if !has_p && !has_m {
            return (0, 0, 0);
        }
        let (p_types, m_types) = (&out.active_skill_types, &out.active_minion_skill_types);
        let spell =
            base_rec.is_some_and(|r| r.level_stats.iter().any(|(k, _)| k.starts_with("spell_m")));
        let ranged = out.equipped_bases.iter().any(|(s, id)| {
            *s == SlotKind::WeaponMain && (id.contains("/Bows/") || id.contains("/Crossbows/"))
        });
        let p_has = |t: &str| {
            if !p_types.is_empty() {
                return has_ci(p_types, t);
            }
            matches!(
                (t, spell, ranged),
                ("Spell", true, _)
                    | ("Attack", false, _)
                    | ("Melee", false, false)
                    | ("Projectile" | "Bow", _, true)
            )
        };
        let m_has = |t: &str| t.eq_ignore_ascii_case("minion") || has_ci(m_types, t);
        let active_is_minion_gem = has_ci(p_types, "CreatesMinion") || has_ci(p_types, "Minion");
        let (mut p_bonus, mut p_q_bonus, mut m_bonus) = (0i32, 0i32, 0i32);
        let tgts = &out.packet_targets;
        let mut strip_pkt = |pkt: &mut SourcePacket| -> bool {
            let (had, inst) = (!pkt.slots.is_empty(), pkt.instance_id.0.clone());
            let tgt = tgts.get(&inst).copied().unwrap_or(0);
            let p_elig = has_p && (tgt == 0 || (tgt & PKT_PLAYER) != 0);
            let m_elig = has_m && (tgt == 0 || (tgt & PKT_MINION) != 0);
            pkt.slots.retain(|slot| {
                if slot.stat_id == "all_skill_gem_quality_+" {
                    if !has_p {
                        return true;
                    }
                    if p_elig && slot.value.is_finite() {
                        p_q_bonus = p_q_bonus.saturating_add(slot.value.round() as i32);
                    }
                    return false;
                }
                let Some(stem) = slot.stat_id.strip_suffix("_skill_gem_level_+") else {
                    return true;
                };
                let (Some(pm), Some(mm)) =
                    (gem_lv_matches(stem, &p_has), gem_lv_matches(stem, &m_has))
                else {
                    return true;
                };
                let (pa, ma) = (
                    p_elig && pm,
                    (m_elig && mm) || (has_m && active_is_minion_gem && p_elig && pm),
                );
                if pa || ma {
                    let v = slot.value;
                    if !v.is_finite() || (v - v.round()).abs() > 1e-9 || v.abs() > 100.0 {
                        u.log(inst.clone(), &slot.stat_id, v, "invalid_skill_level_bonus");
                    } else {
                        let d = v.round() as i32;
                        if pa {
                            p_bonus = p_bonus.saturating_add(d);
                        }
                        if ma {
                            m_bonus = m_bonus.saturating_add(d);
                        }
                    }
                }
                false
            });
            !had || !pkt.slots.is_empty()
        };
        out.packets.retain_mut(&mut strip_pkt);
        out.supports.retain_mut(|s| strip_pkt(&mut s.packet));
        (p_bonus, p_q_bonus, m_bonus)
    }

    fn resolve_skill_level(&mut self, eid: &str, level: u16, bonus_lv: i32, bonus_q: i32) {
        let (out, pack, u) = (&mut *self.out, self.pack, &mut *self.unsup);
        let err = |u: &mut Vec<UnsupportedEntry>, lv: u16, v: f64, r: &str| {
            let (i, s) = (
                format!("skill:{eid}:{lv}"),
                format!("skill_level:{eid}:{lv}"),
            );
            u.log(i, s, v, r);
        };
        if pack.primary_skill_set(eid).is_some_and(|s| s.is_support) {
            return err(u, level, f64::from(level), "support_as_active_skill");
        }
        let set_i = out.skill_set_index;
        let Some(base_rec) = pack.find_skill_level(eid, set_i, level) else {
            let r = if set_i > 0 {
                "unknown_skill_set_index"
            } else {
                "unknown_skill_level"
            };
            return err(u, level, f64::from(set_i), r);
        };
        let Some(target) = i32::from(level).checked_add(bonus_lv) else {
            return err(u, level, f64::from(bonus_lv), "invalid_skill_level_bonus");
        };
        let mut rec = if target <= 0 {
            return err(u, level, f64::from(target), "unknown_skill_level");
        } else if target != i32::from(level) {
            let sl = pack.skill_level_slice(eid, set_i);
            let lo = i32::from(sl.first().map_or(level, |r| r.level));
            let hi = i32::from(sl.last().map_or(level, |r| r.level));
            let cl = target.clamp(lo, hi) as u16;
            let Ok(i) = sl.binary_search_by_key(&cl, |r| r.level) else {
                return err(u, cl, f64::from(cl), "unknown_skill_level");
            };
            &sl[i]
        } else {
            base_rec
        };
        let mut selected_set = pack.skill_set(eid, set_i);
        let (mut spell_min, mut spell_max) = spell_base_ranges(rec, selected_set);
        if set_i == 0
            && spell_max.iter().sum::<f64>() == 0.0
            && rec.base_multiplier.unwrap_or(0) == 0
            && stat_of(rec, selected_set, "base_chaos_damage_to_deal_per_minute") == 0.0
            && let Some(alt_rec) = pack.find_skill_level(eid, 1, rec.level)
        {
            let alt_set = pack.skill_set(eid, 1);
            let (alt_min, alt_max) = spell_base_ranges(alt_rec, alt_set);
            let alt_atk = !is_no_dmg_set(alt_set)
                && (alt_rec.base_multiplier.is_some_and(|b| b != 0)
                    || (is_no_dmg_set(selected_set) && alt_rec.base_multiplier.is_some()));
            if alt_max.iter().sum::<f64>() > 0.0 || alt_atk {
                (rec, selected_set, spell_min, spell_max) = (alt_rec, alt_set, alt_min, alt_max);
            }
        }
        let skill_stat = |id: &str| stat_of(rec, selected_set, id);
        let chaos_dot_pm = skill_stat("base_chaos_damage_to_deal_per_minute");
        if chaos_dot_pm > 0.0 {
            out.base_chaos_dot_dps = chaos_dot_pm / 60.0;
            out.spell_dmg_applies_to_dot = selected_set.is_some_and(|s| {
                s.implicit_stats
                    .iter()
                    .any(|k| k == "spell_damage_modifiers_apply_to_skill_dot")
            });
        }
        let fake_hit_poison = selected_set.is_some_and(|s| {
            s.implicit_stats.iter().any(|k| {
                k == "display_fake_attack_hit_poison" || k == "display_fake_attack_hit_gas_poison"
            })
        });
        if spell_max.iter().sum::<f64>() > 0.0 {
            let m = |i| (spell_min[i] + spell_max[i]) * 0.5;
            out.spell_base = Some(crate::calc::SpellSpec {
                base_phys: m(0),
                base_fire: m(1),
                base_cold: m(2),
                base_lightning: m(3),
                base_chaos: m(4),
                base_min: Some(spell_min),
                base_max: Some(spell_max),
                base_cast_rate: rate_from_ms(rec.cast_time_ms),
                base_crit_pct: rec
                    .spell_crit_chance
                    .map_or(0.0, |bp| f64::from(bp) / 100.0),
            });
            // Support-granted inbuilt trigger cadence (e.g. Doedre's Undoing Witchtoads: zones / spawn_interval).
            if has_ci(&out.active_skill_types, "SkillGrantedBySupport") {
                for sup_id in &out.linked_supports {
                    if let Some(sup_ss) = pack.primary_skill_set(sup_id)
                        && let Some(&(_, interval_ms)) = sup_ss
                            .constant_stats
                            .iter()
                            .find(|(k, _)| k == "doedre_cursed_ground_toad_spawn_interval_ms")
                        && interval_ms > 0.0
                    {
                        let zones = sup_ss
                            .constant_stats
                            .iter()
                            .find(|(k, _)| k == "maximum_curse_zones_allowed")
                            .map_or(1.0, |&(_, v)| v.max(1.0));
                        out.fixed_trigger_rate = Some(zones * 1000.0 / interval_ms);
                        break;
                    }
                }
            }
        } else if (is_no_dmg_set(selected_set) && !fake_hit_poison) || chaos_dot_pm > 0.0 {
            out.deals_no_damage = true;
            if rec.cast_time_ms > 0 {
                out.skill_base_cast_rate = Some(rate_from_ms(rec.cast_time_ms));
            }
        } else {
            if is_no_dmg_set(selected_set) && fake_hit_poison {
                out.deals_no_hit_damage = true;
            }
            let eff_bm = if fake_hit_poison && set_i > 0 && rec.base_multiplier.unwrap_or(0) == 0 {
                pack.find_skill_level(eid, 0, rec.level)
                    .and_then(|r| r.base_multiplier)
                    .or(rec.base_multiplier)
            } else {
                rec.base_multiplier
            };
            match eff_bm {
                Some(bm) => {
                    out.skill_base_multiplier = Some((1.0 + f64::from(bm) / 10_000.0).max(0.0))
                }
                None => err(
                    u,
                    level,
                    f64::from(level),
                    "missing_primary_skill_base_multiplier",
                ),
            }
            let [oh_min, oh_max, s15_min, s15_max, s5_min, s5_max] =
                OFF_HAND_SHIELD_STATS.map(skill_stat);
            let (oh_max, s15_max, s5_max) =
                (oh_max.max(oh_min), s15_max.max(s15_min), s5_max.max(s5_min));
            if oh_max > 0.0 || s15_max > 0.0 || s5_max > 0.0 {
                let is_sh = |s: SlotKind, id: &str| {
                    matches!(s, SlotKind::Shield | SlotKind::WeaponOff) && id.contains("/Shields/")
                };
                if !out.equipped_bases.iter().any(|(s, id)| is_sh(*s, id)) {
                    out.weapons.clear();
                } else {
                    let mut sh_arm: f64 = out
                        .resolved_slot_defences
                        .iter()
                        .filter(|(s, id, _)| is_sh(*s, id))
                        .map(|(_, _, d)| d[0])
                        .sum();
                    if !out
                        .item_armour_overrides
                        .iter()
                        .any(|(s, id, d)| is_sh(*s, id) && d[0] > 0.0)
                    {
                        let (mut lf, mut li) = (0.0, 0.0);
                        for sl in shield_local_slots(&out.packets) {
                            match sl.stat_id.as_str() {
                                "local_base_physical_damage_reduction_rating"
                                | "local_base_armour" => lf += sl.value,
                                "local_physical_damage_reduction_rating_+%"
                                | "local_armour_and_evasion_+%"
                                | "local_armour_and_energy_shield_+%"
                                | "local_armour_evasion_and_energy_shield_+%" => li += sl.value,
                                _ => {}
                            }
                        }
                        sh_arm = ((sh_arm + lf) * (1.0 + li / 100.0)).max(0.0);
                    }
                    let (s15, s5) = (
                        (sh_arm / 15.0).floor().max(0.0),
                        (sh_arm / 5.0).floor().max(0.0),
                    );
                    out.weapons = vec![WeaponSpec {
                        slot: SlotKind::Shield,
                        base_phys_min: oh_min + s15_min * s15 + s5_min * s5,
                        base_phys_max: oh_max + s15_max * s15 + s5_max * s5,
                        base_aps: rate_from_ms(rec.attack_time_ms),
                        base_crit_pct: rec
                            .attack_crit_chance
                            .map_or(5.0, |bp| f64::from(bp) / 100.0),
                        ..Default::default()
                    }];
                    out.weapon_quality = [0.0, 0.0];
                }
            } else {
                let mh = MAIN_HAND_UNARMED_STATS.map(skill_stat);
                let has_mh = (0..5).any(|i| mh[i * 2] > 0.0 || mh[i * 2 + 1] > 0.0);
                if has_mh {
                    let aps_ms = if rec.attack_time_ms > 0 {
                        f64::from(rec.attack_time_ms)
                    } else {
                        f64::from(rec.cast_time_ms)
                    };
                    out.weapons = vec![WeaponSpec {
                        slot: SlotKind::WeaponMain,
                        base_phys_min: mh[0],
                        base_phys_max: mh[1].max(mh[0]),
                        base_aps: rate_from_ms(aps_ms),
                        base_crit_pct: rec
                            .attack_crit_chance
                            .map_or(5.0, |bp| f64::from(bp) / 100.0),
                        ..Default::default()
                    }];
                    out.weapon_quality = [0.0, 0.0];
                }
            }
        }
        // Populate SkillLifeCost when life-cost conversion (Atalui's Bloodletting / Blood Magic)
        // is active and the caller did not specify an explicit SkillLifeCost override.
        if rec.base_mana_cost > 0
            && !out
                .scenario
                .vars
                .contains_key(&crate::rules::ScenarioVar::SkillLifeCost)
        {
            let mut life_instead_pct = 0.0_f64;
            let mut gain_life_pct = 0.0_f64;
            let mut blood_magic = false;
            let mut sanguimancy = false;
            let mut cost_eff_inc = 0.0_f64;
            let mut cost_more = 1.0_f64;
            for p in &out.packets {
                for s in &p.slots {
                    match s.stat_id.as_str() {
                        "base_skill_cost_life_instead_of_mana_%" => life_instead_pct += s.value,
                        "base_skill_gain_life_cost_%_of_mana_cost" => gain_life_pct += s.value,
                        "keystone_blood_magic" if s.value != 0.0 => blood_magic = true,
                        "skill_cost_base_life_equal_to_base_mana" if s.value != 0.0 => {
                            sanguimancy = true
                        }
                        "base_mana_cost_-%" | "base_mana_cost_efficiency_+%" => {
                            cost_eff_inc += s.value
                        }
                        "blood_magic_skill_life_cost_+%_final"
                        | "support_inspiration_cost_+%_final" => {
                            cost_more *= (1.0 + s.value / 100.0).max(0.0);
                        }
                        _ => {}
                    }
                }
            }
            if blood_magic {
                life_instead_pct = 100.0;
            }
            let total_life_frac = (life_instead_pct / 100.0).min(1.0)
                + (gain_life_pct.max(0.0) / 100.0)
                + if sanguimancy { 1.0 } else { 0.0 };
            if total_life_frac > 0.0 {
                let mut sup_cost_mult = 1.0_f64;
                for sup in &out.linked_supports {
                    if let Some(sl) = pack
                        .find_skill_level(sup, 0, 1)
                        .or_else(|| pack.skill_level_slice(sup, 0).first())
                        && sl.cost_multiplier > 0
                    {
                        sup_cost_mult *= f64::from(sl.cost_multiplier) / 100.0;
                    }
                }
                let eff_mult = (1.0 - cost_eff_inc / 100.0).max(0.0);
                let life_cost = (f64::from(rec.base_mana_cost)
                    * sup_cost_mult
                    * eff_mult
                    * cost_more
                    * total_life_frac)
                    .round();
                if life_cost > 0.0 {
                    out.scenario
                        .vars
                        .insert(crate::rules::ScenarioVar::SkillLifeCost, life_cost);
                }
            }
        }
        out.skill_attack_speed_multiplier =
            Some((1.0 + f64::from(rec.attack_speed_multiplier) / 100.0).max(0.0));
        out.skill_added_attack_time_ms =
            (rec.added_attack_time_ms > 0).then(|| f64::from(rec.added_attack_time_ms));
        out.skill_cooldown_ms = (rec.cooldown_ms > 0).then(|| f64::from(rec.cooldown_ms));

        if let Some(set) = selected_set {
            if set
                .implicit_stats
                .iter()
                .any(|s| s == "display_skill_hits_with_both_weapons_when_dual_wielding")
            {
                out.dual_wield_mode = crate::calc::DualWieldMode::Simultaneous;
            }
            let mut slots = collect_skill_slots(set, &rec.level_stats, true);
            // Periodic-hit skills (Twister, Ball Lightning, Tornado, Firestorm, Solar Orb, etc.)
            // report hit DPS at `1000 / hit_interval_ms` while preserving attack/cast Speed.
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
            ];
            let mut hit_interval_ms = None;
            slots.retain(|s| {
                if HIT_INTERVAL_MS_STATS.contains(&s.stat_id.as_str()) {
                    if s.value > 0.0 && hit_interval_ms.is_none() {
                        hit_interval_ms = Some(s.value);
                    }
                    false
                } else {
                    true
                }
            });
            if let Some(ms) = hit_interval_ms {
                out.hit_rate_override = Some(1000.0 / ms);
            }
            for (i, e) in ["fire", "cold", "lightning", "chaos"]
                .into_iter()
                .enumerate()
            {
                let lo = skill_stat(MAIN_HAND_UNARMED_STATS[(i + 1) * 2]);
                let hi = skill_stat(MAIN_HAND_UNARMED_STATS[(i + 1) * 2 + 1]).max(lo);
                if hi > 0.0 {
                    slots.push(global_slot(format!("attack_minimum_added_{e}_damage"), lo));
                    slots.push(global_slot(format!("attack_maximum_added_{e}_damage"), hi));
                }
            }
            // Companion-only base attributes (e.g. SquireCompanionPlayer's `additional_all_attributes`)
            // belong to the companion via `resolve_squire()`, never the player's own attribute pool.
            if set
                .implicit_stats
                .iter()
                .any(|s| s == "mercenary_companion_equipment_and_skill_restriction")
            {
                slots.retain(|s| s.stat_id != "additional_all_attributes");
            }
            // Skills with an inherent poison burst set (e.g. Poisonburst Arrow / Gas Arrow) always poison on hit.
            let poison_set = if fake_hit_poison {
                Some(set)
            } else {
                (set_i == 0)
                    .then(|| pack.skill_set(eid, 1))
                    .flatten()
                    .filter(|sec| {
                        sec.implicit_stats
                            .iter()
                            .any(|k| k == "display_fake_attack_hit_poison")
                    })
            };
            if let Some(psec) = poison_set {
                out.skill_can_poison = true;
                slots.push(global_slot("base_chance_to_poison_on_hit_%", 100.0));
                if psec
                    .implicit_stats
                    .iter()
                    .any(|k| k == "poison_duration_is_skill_duration")
                    && let Some(&(_, dur_ms)) = psec
                        .constant_stats
                        .iter()
                        .find(|(k, _)| k == "base_skill_effect_duration")
                    && (dur_ms - 4000.0).abs() > f64::EPSILON
                {
                    slots.push(global_slot(
                        "base_poison_duration_+%",
                        (dur_ms / 4000.0 - 1.0) * 100.0,
                    ));
                }
            }
            let q = i64::from(i32::from(out.skill_quality).saturating_add(bonus_q).max(0));
            if q > 0 {
                slots.extend(set.quality_stats.iter().filter_map(|(sid, pm)| {
                    let qv = (q * i64::from(*pm) / 1000) as f64;
                    (qv != 0.0).then(|| global_slot(sid, qv))
                }));
            }
            // Stat-driven multi-flicker cadence (Eviscerate): 1 normal windup + N strikes at boosted flicker speed.
            if slots
                .iter()
                .any(|s| s.stat_id == "eviscerate_attack_speed_+%_final_while_flickering")
            {
                let per_charge: f64 = slots
                    .iter()
                    .filter(|s| {
                        s.stat_id == "eviscerate_number_of_flickers_per_frenzy_charges_consumed"
                    })
                    .map(|s| s.value)
                    .sum();
                let charges = out
                    .scenario
                    .vars
                    .get(&crate::rules::ScenarioVar::FrenzyCharges)
                    .copied()
                    .unwrap_or(1.0)
                    .max(1.0);
                let charge_double_pct: f64 = out
                    .packets
                    .iter()
                    .flat_map(|p| &p.slots)
                    .filter(|s| s.stat_id == "chance_%_to_double_effect_of_removing_charges")
                    .map(|s| s.value)
                    .sum();
                let eff_charges = charges * (1.0 + charge_double_pct.max(0.0) / 100.0);
                let strikes = (per_charge.max(1.0) * eff_charges).max(1.0);
                let mut per_flicker_dmg = 0.0_f64;
                for sl in &mut slots {
                    if sl.stat_id == "eviscerate_attack_speed_+%_final_while_flickering" {
                        let flicker_mult = (1.0 + sl.value / 100.0).max(0.01);
                        let avg_more_speed = strikes / (1.0 + strikes / flicker_mult);
                        sl.value = (avg_more_speed - 1.0) * 100.0;
                    } else if sl.stat_id == "skill_kill_zone_damage_+%_final_per_flicker" {
                        per_flicker_dmg += sl.value;
                        sl.value = 0.0;
                    }
                }
                if per_flicker_dmg > 0.0 && strikes > 1.0 {
                    slots.push(global_slot(
                        "active_skill_damage_+%_final",
                        (strikes - 1.0) * per_flicker_dmg * 0.5,
                    ));
                }
                slots.retain(|s| s.stat_id != "skill_kill_zone_damage_+%_final_per_flicker");
            }
            let id = format!("active_skill:{eid}:{level}");
            self.emit_skill(id, set, slots, None);
        }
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
        let scale_tbl = &pack.minion_level_scaling;
        let lo = i32::from(scale_tbl.first().map_or(1, |r| r.0));
        let hi = i32::from(scale_tbl.last().map_or(40, |r| r.0));
        let eff_gem = (i32::from(gem_lvl) + skill_bonus_levels).clamp(lo, hi) as u16;
        let Some(&(_, raw_ml)) = scale_tbl
            .iter()
            .any(|&(g, _)| g == gem_lvl)
            .then(|| scale_tbl.iter().find(|&&(g, _)| g == eff_gem))
            .flatten()
        else {
            return fail(f64::from(gem_lvl), "unknown_minion_level_scaling");
        };
        let mon_lvl = raw_ml.clamp(1, 100);
        let Ok(ml_idx) = pack
            .monster_levels
            .binary_search_by_key(&mon_lvl, |m| m.level)
        else {
            return fail(f64::from(mon_lvl), "unknown_minion_level");
        };
        let ml = &pack.monster_levels[ml_idx];
        let Some((ge_lv, ge_set)) = (match skill_idx
            .checked_sub(1)
            .and_then(|i| var.granted_effects.get(usize::from(i)))
        {
            Some(gid) => {
                let (set, lv) = (
                    pack.primary_skill_set(gid),
                    pack.find_skill_level(gid, 0, 1),
                );
                if set.is_none() && lv.is_none() {
                    return fail(f64::from(skill_idx), "unknown_minion_skill_effect");
                }
                if lv.is_none() && !pack.skill_level_slice(gid, 0).is_empty() {
                    return fail(f64::from(skill_idx), "unknown_minion_skill_level");
                }
                Some((lv, set))
            }
            None if skill_idx == 1 && var.granted_effects.is_empty() => Some((None, None)),
            None => None,
        }) else {
            return fail(f64::from(skill_idx), "unknown_minion_skill_index");
        };
        let deals_no_damage = is_no_dmg_set(ge_set);
        if let Some(set) = ge_set {
            let lv = ge_lv.map_or(&[][..], |r| r.level_stats.as_slice());
            let id = format!("minion_skill:{minion_id}:{skill_idx}");
            let slots = collect_skill_slots(set, lv, true);
            self.emit_skill(id, set, slots, Some(PKT_MINION | PKT_SKILL_SRC));
        }
        let skill_types = ge_set
            .map(|s| s.skill_types.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| self.out.active_minion_skill_types.clone());
        let ml1 = pack
            .monster_levels
            .first()
            .map_or(3.11, |m| m.minion_damage.max(0.01));
        let mut spec = crate::calc::MinionSpec {
            cooldown_ms: ge_lv.and_then(|l| (l.cooldown_ms > 0).then(|| f64::from(l.cooldown_ms))),
            base_life: f64::from(ml.ally_life.max(0)) * (f64::from(var.life_mult.max(0)) / 100.0),
            base_elem_resist: var.resists[..3].iter().map(|&r| f64::from(r)).sum::<f64>() / 3.0,
            skill_types,
            deals_no_damage,
            ..Default::default()
        };
        let spell_dmgs = ge_lv.map(|lv| {
            let (mn, mx) = spell_base_ranges(lv, None);
            std::array::from_fn::<f64, 5, _>(|i| (mn[i] + mx[i]) * 0.5 * (ml.minion_damage / ml1))
        });
        if let (Some(lv), Some(dmgs)) = (ge_lv, spell_dmgs)
            && dmgs.iter().sum::<f64>() > 0.0
        {
            spec.base_damage = dmgs.iter().sum();
            spec.base_damages = Some(dmgs);
            spec.base_aps = rate_from_ms(lv.cast_time_ms);
            spec.base_crit_pct = lv.spell_crit_chance.map_or(5.0, |bp| f64::from(bp) / 100.0);
            spec.damage_type = D::ALL.into_iter().find(|d| dmgs[d.idx()] > 0.0);
            spec.is_spell = true;
        } else {
            let atk_s = 1.0 / rate_from_ms(var.attack_speed_ms);
            let bm = ge_lv
                .and_then(|lv| lv.base_multiplier)
                .map_or(1.0, |b| (1.0 + f64::from(b) / 10_000.0).max(0.0));
            spec.base_damage =
                ml.minion_damage.floor() * (f64::from(var.damage_mult.max(0)) / 100.0) * atk_s * bm;
            spec.base_aps = 1.0 / atk_s;
            spec.base_crit_pct = f64::from(var.attack_crit_bp) / 100.0;
            spec.damage_type = Some(D::Physical);
        }
        self.out.minion = Some(spec);
    }

    fn resolve_squire(&mut self) {
        let pack = self.pack;
        let sq_lvl = u16::from(self.out.level).saturating_sub(1).clamp(1, 100);
        let ml = pack
            .monster_levels
            .binary_search_by_key(&sq_lvl, |m| m.level)
            .ok()
            .map(|i| &pack.monster_levels[i]);
        let var =
            find_minion_variety(pack, "Metadata/Monsters/Companions/SquirePlayerSummoned").ok();
        let life_mult = var.map_or(0.10, |v| f64::from(v.life_mult.max(0)) / 100.0);
        let crit_bp = var.map_or(500.0, |v| f64::from(v.attack_crit_bp));
        let base_str_life = pack
            .find_skill_level("SquireCompanionPlayer", 0, 20)
            .and_then(|r| {
                r.level_stats
                    .iter()
                    .find_map(|(k, v)| (k == "additional_all_attributes").then(|| f64::from(*v)))
            })
            .unwrap_or(0.0)
            * 2.0;
        let base_life =
            ml.map_or(500.0, |m| f64::from(m.ally_life.max(0)) * life_mult) + base_str_life;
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
            base_crit_pct: crit_bp / 100.0,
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

    fn resolve_linked_supports(&mut self) {
        let pack = self.pack;
        if self.out.linked_supports.is_empty()
            && self.out.supports.is_empty()
            && self.out.linked_support_levels.is_empty()
        {
            return;
        }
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
        let sup_level_stats = |id: &str, lv: u16| -> Option<&[(String, i32)]> {
            (lv > 0)
                .then(|| {
                    pack.find_skill_level(id, 0, lv)
                        .map(|r| r.level_stats.as_slice())
                })
                .flatten()
                .or_else(|| {
                    (pack.skill_level_slice(id, 0).is_empty() && lv == 1).then_some(&[][..])
                })
        };
        let (mut resolved_sets, mut seen) = (Vec::new(), BTreeSet::new());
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
            let lv_stats = if let Some(lv) = sup_lvs.remove(&sid) {
                let Some(st) = sup_level_stats(&sid, lv) else {
                    fl(u, idx, &sid, f64::from(lv), "unknown_support_level");
                    continue;
                };
                st
            } else {
                pack.find_skill_level(&sid, 0, 1)
                    .or_else(|| pack.skill_level_slice(&sid, 0).first())
                    .map_or(&[][..], |r| &r.level_stats)
            };
            resolved_sets.push((idx, sid, set, lv_stats));
        }
        for (id, lv) in sup_lvs {
            let r = match pack.primary_skill_set(&id) {
                None => "unknown_linked_support",
                Some(s) if !s.is_support => "non_support_linked_skill",
                Some(_) if sup_level_stats(&id, lv).is_some() => "orphan_support_level",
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
                Some(s) => pack_sups.push((idx, sup, s)),
            }
        }
        let all_sets: Vec<_> = resolved_sets
            .iter()
            .map(|x| x.2)
            .chain(pack_sups.iter().map(|x| x.2))
            .collect();
        let (pm, pc) = eval_actor_rpn(&out.active_skill_types, &all_sets, false);
        let (mm, mc) = eval_actor_rpn(&out.active_minion_skill_types, &all_sets, true);
        let mask_of =
            |i: usize| (if pm[i] { PKT_PLAYER } else { 0 }) | (if mm[i] { PKT_MINION } else { 0 });
        let linked_n = resolved_sets.len();
        for (k, (idx, sup, s)) in pack_sups.into_iter().enumerate() {
            let (i, mask) = (linked_n + k, mask_of(linked_n + k));
            if pc[i] || mc[i] {
                fc(u, idx, &sup.id, &s.effect_id, "conflicting_support_types");
            } else if mask == 0 {
                fc(u, idx, &sup.id, &s.effect_id, "inapplicable_support");
            } else {
                out.packet_targets
                    .insert(sup.packet.instance_id.0.clone(), mask | PKT_SKILL_SRC);
                kept.push(sup);
            }
        }
        out.supports = kept;
        for (i, (idx, sid, set, lv_stats)) in resolved_sets.into_iter().enumerate() {
            if pc[i] || mc[i] {
                fl(self.unsup, idx, &sid, 0.0, "conflicting_support_types");
                continue;
            }
            let mask = mask_of(i);
            if mask == 0 {
                fl(self.unsup, idx, &sid, 0.0, "inapplicable_support");
                continue;
            }
            let mut slots = collect_skill_slots(set, lv_stats, false);
            if slots.is_empty() {
                fl(self.unsup, idx, &sid, 0.0, "empty_support_effect");
                continue;
            }
            slots.retain_mut(|slot| {
                let Some(required) = other_supports_required(&slot.stat_id) else {
                    return true;
                };
                slot.stat_id = "supported_active_skill_gem_level_+".into();
                all_sets.len() == required + 1
            });
            let id = format!("linked_support:{idx}:{sid}");
            self.emit_skill(id, set, slots, Some(mask | PKT_SKILL_SRC));
        }
    }

    // Resolve each link once. A support may affect its own buff and emit player stats.
    fn buff_bonuses(
        &mut self,
        banner_planted: bool,
        remnant_age_ms: f64,
    ) -> BTreeMap<String, BuffBonus<'a>> {
        let pack = self.pack;
        let mut links = BTreeMap::<&str, BTreeMap<&str, _>>::new();
        for (bf, sup) in &self.out.active_buff_supports {
            let reason = match (pack.primary_skill_set(bf), pack.primary_skill_set(sup)) {
                (_, None) => "unknown_buff_support",
                (_, Some(s)) if !s.is_support => "non_support_linked_skill",
                (None, _) => "unknown_active_buff",
                _ if !self.out.active_buffs.iter().any(|(id, _)| id == bf) => "orphan_buff_support",
                (Some(buff), Some(support)) => {
                    let group = links.entry(&buff.effect_id).or_default();
                    if group.insert(&support.effect_id, support).is_none() {
                        continue;
                    }
                    "duplicate_linked_support"
                }
            };
            self.unsup
                .log0(format!("buff_support:{bf}:{sup}"), sup, reason);
        }

        let mut bonuses = BTreeMap::new();
        let mut global_supports = BTreeSet::new();
        for (bf, sups) in links {
            let Some(buff) = pack.primary_skill_set(bf) else {
                continue;
            };
            let has = |ty: &str| has_ci(&buff.skill_types, ty);
            if has("Banner") && !banner_planted {
                continue;
            }
            let mut bonus = BuffBonus::neutral();
            let count = sups.len();
            let sets: Vec<_> = sups.values().copied().collect();
            let (eligible, _) = eval_actor_rpn(&buff.skill_types, &sets, false);
            let child = match buff.additional_granted_effects.as_slice() {
                [id] => pack.primary_skill_set(id).filter(|s| !s.is_support),
                _ => None,
            };
            let granted = child.map(|s| (s, eval_actor_rpn(&s.skill_types, &sets, false).0));
            let distance = self.out.scenario.enemy_distance.is_some();
            for (i, ((sup, set), eligible)) in sups.into_iter().zip(eligible).enumerate() {
                let instance = format!("buff_support:{bf}:{sup}");
                let level = pack
                    .find_skill_level(sup, 0, 1)
                    .or_else(|| pack.skill_level_slice(sup, 0).first());
                let mut slots = collect_skill_slots(
                    set,
                    level.map_or(&[][..], |r| r.level_stats.as_slice()),
                    false,
                );
                if slots.is_empty() {
                    self.unsup.log0(instance, sup, "empty_support_effect");
                    continue;
                }
                if eligible && has("GeneratesRemnants") {
                    bonus.local.bind_delay(&mut slots, remnant_age_ms);
                }
                let mut player = Vec::new();
                for slot in slots {
                    let (id, v) = (slot.stat_id.as_str(), slot.value);
                    if v == 0.0 {
                        continue;
                    }
                    if let Some((_, dst)) = BUFF_SUP_PLAYER_MAP
                        .split('|')
                        .filter_map(|s| s.split_once(':'))
                        .find(|&(key, _)| key == id)
                    {
                        player.push(global_slot(dst, v));
                        continue;
                    }
                    match id {
                        _ if eligible && self.registry.grants_player_buff(id) => {
                            if global_supports.insert(sup) {
                                player.push(slot);
                            } else {
                                self.unsup
                                    .log(instance.clone(), id, v, "duplicate_global_support");
                            }
                        }
                        "curse_effect_+%" if has("AppliesCurse") => bonus.curse += v,
                        "aura_effect_+%" if has("Aura") || has("Banner") => bonus.aura += v,
                        "support_buffed_heralds_buff_effect_+%_final" if has("Herald") => {
                            bonus.herald_mult *= (1.0 + v / 100.0).max(0.0)
                        }
                        "chance_%_to_double_effect_of_removing_charges" => {
                            bonus.charges += v.max(0.0)
                        }
                        "supported_active_skill_gem_quality_%" => {
                            bonus.quality = bonus.quality.saturating_add(v as u16)
                        }
                        _ if eligible && let Some(required) = other_supports_required(id) => {
                            if count == required + 1 {
                                bonus.level = bonus.level.saturating_add(v as u16)
                            }
                        }
                        "skill_reserves_X_life_permyriad_per_spirit_instead_of_spirit"
                            if self.out.life_reserved_groups.iter().any(
                                |(skill, _, others)| {
                                    (skill == bf || others.iter().any(|id| id == bf))
                                        && others.iter().any(|id| id == sup)
                                },
                            ) => {}
                        _ if id
                            .strip_suffix("_skill_gem_level_+")
                            .and_then(|stem| gem_lv_matches(stem, &has))
                            == Some(true) =>
                        {
                            bonus.level = bonus.level.saturating_add(v as u16)
                        }
                        _ if eligible
                            && bonus.local.bind(&slot, buff, self.registry, pack, distance) => {}
                        _ if let Some((child, matched)) = &granted
                            && matched[i]
                            && bonus
                                .granted
                                .get_or_insert_with(|| (*child, LocalBonuses::default()))
                                .1
                                .bind(&slot, child, self.registry, pack, distance) => {}
                        _ => self
                            .unsup
                            .log(instance.clone(), id, v, "unmodeled_buff_support"),
                    }
                }
                if !player.is_empty() {
                    bonus.player.push((instance, set, player));
                }
            }
            bonuses.insert(bf.to_owned(), bonus);
        }
        bonuses
    }

    fn resolve_active_buffs(&mut self, banner_meta: [f64; 5], buffs: &mut Vec<BuffInput>) {
        let pack = self.pack;
        use crate::rules::{ConditionKey as C, ScenarioVar as V};
        if self.out.active_buffs.is_empty()
            && self.out.active_buff_qualities.is_empty()
            && self.out.active_buff_supports.is_empty()
        {
            return;
        }
        let banner_planted = self.out.scenario.conditions.contains(&C::BannerPlanted);
        let remnant_age_ms = self
            .out
            .scenario
            .vars
            .get(&V::SecondsSinceRemnantSpawn)
            .copied()
            .unwrap_or_default()
            .max(0.)
            * 1000.;
        let mut bonuses = self.buff_bonuses(banner_planted, remnant_age_ms);
        type CurseEffect = ([f64; 5], f64, Vec<(String, String, f64)>);
        let (mut seen, mut active_curses, mut max_banner_mult, mut qual_map) = (
            BTreeMap::new(),
            Vec::<CurseEffect>::new(),
            None::<f64>,
            BTreeMap::<String, u16>::new(),
        );
        for (id, q) in &self.out.active_buff_qualities {
            if qual_map.insert(id.clone(), *q).is_some_and(|p| p != *q) {
                let k = format!("active_buff_q:{id}");
                self.unsup
                    .log(k, id, f64::from(*q), "conflicting_duplicate_buff");
            }
        }
        let valour = self
            .out
            .scenario
            .vars
            .get(&V::BannerValour)
            .copied()
            .unwrap_or(0.0)
            .clamp(0.0, 100.0);
        let [gen_b, def_b, war_b, dread_b, banner_res_all] = banner_meta;
        let has_any = |t| {
            self.out.active_buffs.iter().any(|(e, _)| {
                pack.primary_skill_set(e)
                    .is_some_and(|s| has_ci(&s.skill_types, t))
            })
        };
        let aura_eff = if has_any("Aura") || has_any("Banner") {
            strip_stat_sum(&mut self.out.packets, "aura_effect_+%")
        } else {
            0.0
        };
        let (curse_effect, curse_limit) = if has_any("AppliesCurse") {
            let ce = strip_stat_sum(&mut self.out.packets, "curse_effect_+%");
            let cl = strip_stat_sum(&mut self.out.packets, "number_of_additional_curses_allowed")
                + if self.out.packets.iter().any(|p| {
                    p.slots
                        .iter()
                        .any(|s| s.stat_id == "keystone_hex_master" && s.value != 0.0)
                }) {
                    1.0
                } else {
                    0.0
                };
            (ce, (1.0 + cl).max(0.0) as usize)
        } else {
            (0.0, 1)
        };

        let has_ci_buff = packet_sum(&self.out.packets, "keystone_chaos_inoculation") > 0.0;
        let only_red_blue_flames = packet_sum(
            &self.out.packets,
            "can_only_spawn_red_flame_of_chayula_remnants",
        ) > 0.0
            || packet_sum(
                &self.out.packets,
                "can_only_spawn_blue_flame_of_chayula_remnants",
            ) > 0.0;
        let base_remnant_eff = packet_sum(&self.out.packets, "remnant_effect_+%");
        let demon_no_cap = packet_sum(&self.out.packets, "demon_form_has_no_max_stacks") > 0.0;
        let demon_cap = packet_sum(&self.out.packets, "max_demon_form_stacks");

        for (eff, base_lvl) in self.out.active_buffs.clone() {
            if has_ci_buff
                && (pack.primary_skill_set(&eff).is_some_and(|ss| {
                    ss.constant_stats
                        .iter()
                        .any(|(k, _)| k == "demon_form_spell_damage_+%_final_per_stack")
                }) || pack.find_skill_level(&eff, 0, base_lvl).is_some_and(|r| {
                    r.level_stats
                        .iter()
                        .any(|(k, _)| k == "demon_form_spell_damage_+%_final_per_stack")
                }))
            {
                continue;
            }
            let bonus = bonuses.remove(&eff).unwrap_or_else(BuffBonus::neutral);
            let lvl = base_lvl.saturating_add(bonus.level);
            let curse_mult = (1.0 + (curse_effect + bonus.curse) / 100.0).max(0.0);
            let inst = format!("active_buff:{eff}:{lvl}");
            let u = &mut *self.unsup;
            if let Some(prev) = seen.insert(eff.clone(), lvl) {
                if prev != lvl {
                    u.log(inst, &eff, f64::from(lvl), "conflicting_duplicate_buff");
                }
                continue;
            }
            let Some(ss) = pack.primary_skill_set(&eff) else {
                let s = format!("active_buff:{eff}");
                u.log(inst, s, f64::from(lvl), "unknown_active_buff");
                continue;
            };
            let Some(lv_rec) = pack.find_skill_level(&eff, 0, lvl) else {
                u.log(inst.clone(), inst, f64::from(lvl), "unknown_skill_level");
                continue;
            };
            let (is_banner, is_curse) = (
                has_ci(&ss.skill_types, "Banner"),
                has_ci(&ss.skill_types, "AppliesCurse"),
            );
            if is_banner && !banner_planted {
                continue;
            }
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
            let eff_aura = aura_eff + bonus.aura;
            let buff_scale = if is_banner {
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
                let m = (1.0 + (valour * 2.0 + eff_aura + gen_b + spec) / 100.0).max(0.0);
                max_banner_mult = Some(max_banner_mult.map_or(m, |c| c.max(m)));
                m
            } else if is_aura {
                (1.0 + eff_aura / 100.0).max(0.0)
            } else if is_herald {
                bonus.herald_mult
            } else {
                1.0
            };
            for (sid, var) in [
                ("wind_dancer_maximum_number_of_stages", V::WindDancerStacks),
                (
                    "scavenged_plating_maximum_stacks_display",
                    V::ScavengedPlatingStacks,
                ),
            ] {
                if let Some(&(_, val)) = ss.constant_stats.iter().find(|(k, _)| k == sid)
                    && let Some(v) = self.out.scenario.vars.get_mut(&var)
                {
                    *v = v.clamp(0.0, val.max(0.0));
                }
            }

            let (mut slots, mut c_res, mut c_arm, mut c_max, mut c_unmod) =
                (Vec::new(), [0.0_f64; 5], 0.0_f64, 0.0_f64, Vec::new());
            let q = i64::from(
                qual_map
                    .get(&eff)
                    .copied()
                    .unwrap_or(0)
                    .saturating_add(bonus.quality),
            );
            // Only a valid, active parent can grant character-wide modifiers.
            for (id, support, player) in bonus.player {
                self.emit_skill(id, support, player, Some(PKT_PLAYER));
            }
            if let Some((set, local)) = bonus.granted
                && !local.is_empty()
            {
                if let Some(level) = pack.find_skill_level(&set.effect_id, 0, lvl) {
                    let stats = buff_stats(set, level, q);
                    if let Some(input) = BuffInput::new(set, level, &stats, local, pack) {
                        buffs.push(input);
                    }
                } else {
                    self.unsup.log(
                        inst.clone(),
                        &set.effect_id,
                        f64::from(lvl),
                        "unknown_granted_skill_level",
                    );
                }
            }
            let mut all_stats = buff_stats(ss, lv_rec, q);
            let mut local = bonus.local;
            local.curse_inc = curse_effect + bonus.curse;
            if has_ci(&ss.skill_types, "GeneratesRemnants") {
                local.expired = all_stats
                    .get("base_remnant_duration_ms")
                    .is_some_and(|&duration| duration > 0. && remnant_age_ms >= duration);
                local.remnant_effect += all_stats.remove("remnant_effect_+%").unwrap_or_default();
                local.pickup += all_stats
                    .remove("remnant_pickup_range_+%")
                    .unwrap_or_default();
            }
            let buff_rem_eff = local.remnant_effect;
            let expired = local.expired;
            if let Some(input) = BuffInput::new(ss, lv_rec, &all_stats, local, pack) {
                buffs.push(input);
            }
            let u = &mut *self.unsup;
            for (sid, val) in all_stats.into_iter().filter(|(_, v)| *v != 0.0) {
                let body = sid
                    .strip_prefix("base_skill_buff_")
                    .or_else(|| sid.strip_prefix("base_skill_aura_buff_"))
                    .and_then(|s| s.strip_suffix("_to_apply"));
                if is_curse {
                    let sc = val.signum() * (val.abs() * curse_mult).floor();
                    match body {
                        Some("all_elements_resistance_%") => {
                            c_res[1..=3].iter_mut().for_each(|r| *r += sc)
                        }
                        Some("damage_+%_final") if self.out.scenario.enemy_hit().is_some() => {
                            if active_curses.len() < curse_limit {
                                slots.push(global_slot("enemy_damage_+%_final_from_curse", sc));
                            }
                        }
                        Some("fire_damage_resistance_%") => c_res[1] += sc,
                        Some("cold_damage_resistance_%") => c_res[2] += sc,
                        Some("lightning_damage_resistance_%") => c_res[3] += sc,
                        Some("chaos_damage_resistance_%") => c_res[4] += sc,
                        _ if sid == "skill_curses_cannot_apply_to_targets_above_level" => {
                            c_max = val
                        }
                        _ if sid == "base_skill_buff_total_armour_-_to_grant" => {
                            c_arm += sc.max(0.0)
                        }
                        _ if matches!(
                            sid,
                            "curse_delay_duration_ms"
                                | "base_skill_effect_duration"
                                | "active_skill_base_area_of_effect_radius"
                                | "curse_effect_+%"
                                | "base_skill_debuff_action_speed_+%_final_to_inflict"
                                | "base_temporal_chains_other_buff_time_passed_+%_to_apply"
                                | "curse_repulsion_applies_X_fragility"
                                | "repulsion_curse_when_detonated_prevent_curse_for_X_ms"
                        ) || sid.starts_with("movement_speed_") => {}
                        _ => c_unmod.push((inst.clone(), sid.to_owned(), val)),
                    }
                } else if let Some(body) = body {
                    let sc = if (buff_scale - 1.0).abs() > 1e-9 {
                        (val * buff_scale).floor()
                    } else {
                        val
                    };
                    if body == "armour_evasion_+%_final" {
                        slots.extend([
                            global_slot("physical_damage_reduction_rating_+%_final", sc),
                            global_slot("evasion_rating_+%_final", sc),
                        ]);
                    } else if let Some((_, dst)) = BUFF_STAT_MAP
                        .split('|')
                        .filter_map(|p| p.split_once(':'))
                        .find(|&(k, _)| k == body)
                    {
                        slots.push(global_slot(dst, sc));
                    } else {
                        u.log(inst.clone(), sid, val, "unmodeled_buff_stat");
                    }
                } else if sid == "skill_alchemists_boon_generate_x_charges_for_any_flask_per_minute"
                {
                    slots.push(global_slot(
                        "generate_x_charges_for_any_flask_per_minute",
                        val,
                    ));
                } else if DIRECT_BUFF_STATS.split('|').any(|k| k == sid) {
                    if sid == "trinity_damage_+%_final_to_grant_per_50_resonance"
                        && let Some(v) = self.out.scenario.vars.get_mut(&V::TrinityResonance)
                    {
                        *v = v.clamp(0.0, 300.0);
                    }
                    if sid == "demon_form_spell_damage_+%_final_per_stack" {
                        let entry = self
                            .out
                            .scenario
                            .vars
                            .entry(V::DemonFlameStacks)
                            .or_insert(10.0);
                        if !demon_no_cap && demon_cap > 0.0 {
                            *entry = entry.clamp(0.0, demon_cap);
                        }
                    }
                    let eff_val =
                        if sid == "empower_barrage_number_of_barrage_repeats_per_frenzy_charge" {
                            val * (1.0 + bonus.charges / 100.0)
                        } else if sid == "breach_flame_chaos_addition_%" {
                            if only_red_blue_flames || expired {
                                0.0
                            } else {
                                let stacks = self
                                    .out
                                    .scenario
                                    .vars
                                    .get(&V::PurpleFlames)
                                    .copied()
                                    .unwrap_or(10.0)
                                    .clamp(0.0, 10.0);
                                let rem_mult =
                                    (1.0 + (base_remnant_eff + buff_rem_eff) / 100.0).max(0.0);
                                (val * rem_mult).floor() * stacks
                            }
                        } else {
                            val
                        };
                    if eff_val != 0.0 {
                        slots.push(global_slot(sid, eff_val));
                    }
                } else if (matches!(
                    sid,
                    "spell_minimum_base_cold_damage" | "spell_maximum_base_cold_damage"
                ) && eff == "ArcticArmourPlayer")
                    || (matches!(
                        sid,
                        "secondary_minimum_base_fire_damage" | "secondary_maximum_base_fire_damage"
                    ) && eff == "FlamewalkerPlayer")
                {
                    // Retaliation / secondary ground hit damage of the buff skill itself, not a player buff.
                } else if !IGNORED_BUFF_STATS.split('|').any(|k| k == sid) {
                    u.log(inst.clone(), sid, val, "unmodeled_buff_stat");
                }
            }
            for imp in ss.implicit_stats.iter().filter(|i| {
                !is_metadata_implicit(i) && !IGNORED_BUFF_STATS.split('|').any(|k| k == *i)
            }) {
                if is_curse {
                    c_unmod.push((inst.clone(), imp.clone(), 1.0));
                } else if imp == "igneous_shield_gain_endurance_charge_on_block" {
                    slots.push(global_slot(imp.as_str(), 1.0));
                } else {
                    u.log(inst.clone(), imp, 1.0, "unmodeled_buff_stat");
                }
            }
            let el = self.out.scenario.enemy_level;
            if is_curse {
                if c_max > 0.0 && el.is_some_and(|l| f64::from(l) > c_max) {
                    continue;
                }
                active_curses.push((c_res, c_arm, c_unmod));
            }
            self.emit_skill(inst, ss, slots, Some(PKT_PLAYER));
        }

        for (id, q) in qual_map {
            if !seen.contains_key(&id) {
                let r = if pack.primary_skill_set(&id).is_none() {
                    "unknown_active_buff"
                } else {
                    "orphan_buff_quality"
                };
                self.unsup
                    .log(format!("active_buff_q:{id}"), &id, f64::from(q), r);
            }
        }
        let (sc, u) = (&mut self.out.scenario, &mut *self.unsup);
        for (res, arm_red, unmod) in active_curses.into_iter().take(curse_limit) {
            sc.enemy_resists
                .iter_mut()
                .zip(res)
                .for_each(|(d, r)| *d += r);
            sc.enemy_armour = (sc.enemy_armour - arm_red).max(0.0);
            unmod
                .into_iter()
                .for_each(|(i, s, v)| u.log(i, s, v, "unmodeled_curse_stat"));
        }
        if let Some(m) = max_banner_mult.filter(|_| banner_res_all > 0.0) {
            let dom = SourceDomain::Skill {
                effect_id: "BannerResistAll".into(),
                set_id: "primary".into(),
            };
            let s = vec![global_slot(
                "base_resist_all_elements_%",
                (banner_res_all * m).floor(),
            )];
            self.emit("active_buff:banner_resist_all".into(), dom, s, None);
        }
    }

    fn resolve_monster_level(&mut self, level: u16) {
        let Ok(idx) = self
            .pack
            .monster_levels
            .binary_search_by_key(&level, |m| m.level)
        else {
            let (i, s) = (format!("monster:{level}"), format!("monster_level:{level}"));
            return self
                .unsup
                .log(i, s, f64::from(level), "unknown_monster_level");
        };
        let (m, sc): (&MonsterLevelRecord, _) =
            (&self.pack.monster_levels[idx], &mut self.out.scenario);
        if sc.enemy_armour == 0.0 {
            sc.enemy_armour = f64::from(m.armour.max(0));
        }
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
}
