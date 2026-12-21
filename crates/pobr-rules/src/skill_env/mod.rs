//! Skill environment — pure data access for skill-group → modifier translation,
//! decoupled from `Build`/`BuildData`.
//!
//! The orchestrator (pobr-build) assembles a [`SkillEnv`] from `BuildData` and passes
//! it to the engine-semantics functions. This lets the same functions be reused by
//! WASM, CLI, and test harnesses without going through the full orchestrator.

mod buff_specs;
pub mod buff_stat_map;
mod buffs;
mod item_text;
mod lookup;
mod minions;
mod mods;
mod resolve;
mod stat_map;
mod support;
mod triggers;
mod weapon;

pub use buff_specs::{
    BuffEnv, SkillExposure, SupportHost, buff_skill_specs, flame_wall_buff_specs, gem_judgements,
    gem_judgements_for_gem, group_consumed_charge_benefit_double_chance, group_judgement,
    group_judgement_with_weapons, group_prevents_infusion, skill_crushing_on_hit, skill_exposures,
    skill_inflicting_incision, skill_inflicting_withered, skill_judgements_for_gem,
    strongest_skill_blind, support_buff_specs, support_buff_specs_filtered, support_host_index,
    support_modifiers, support_modifiers_with_limits, support_modifiers_with_limits_and_weapons,
    support_targets, supported_gem_index, trap_throw_host_effect, warcry_skill_specs,
};
pub use buffs::{
    ReservationDb, ReservationLookup, buff_skill_name, herald_skill_names,
    self_buff_offensive_modifiers, spirit_reservation_modifiers,
};
pub use item_text::{
    clean_item_text, contains_ascii_ci, first_kept_char, is_local_spirit_mod, is_weapon_local_mod,
    item_local_block_chance, item_local_defences, item_local_defences_from_base,
    item_local_ward_flat, item_local_ward_inc, item_per_level_defence,
    item_per_level_defence_at_level, parse_adds_physical, parse_adds_with_suffix,
    parse_has_per_level_defence, parse_has_per_level_defence_step, parse_local_block_chance,
    parse_local_defence_flat, parse_local_defence_inc, parse_local_reload_speed,
    parse_local_ward_flat, parse_local_ward_inc, parse_weapon_local_crit,
    weapon_has_no_physical_damage, weapon_local_attack_speed, weapon_local_phys_adds,
    weapon_local_phys_inc, weapon_local_reload_speed, weapon_mod_texts,
};
pub use lookup::{
    ArmourBaseLookup, BaseItemLookup, CostTypeLookup, CostTypeRef, EffectLookup, EffectStats,
    EnabledGroup, EquipmentView, GemDefLookup, MinionLookup, ParserRulesLookup, PassiveNodeLookup,
    QualityApplicabilityIssue, SelectedSetLevelRow, SocketGroupView, StatMapLookup, StatSetLookup,
    TriggerConfigLookup, UnarmedDataLookup, UnselectedSetStats, WeaponBaseLookup, WeaponTypeLookup,
};
pub use minions::{
    MinionEnv, MinionSession, SQUIRE_SUMMON_ID, SQUIRE_SUPPORT_ID, is_used_by_squire,
    spawn_minions, squire_incompatible_weapon_note, squire_selected_socketed_skill,
    summoned_minions,
};
pub use mods::{
    ActiveEffect, CorruptedJewelEffect, GemInput, GemPropertyBonus, GemPropertyKind,
    STAT_IS_AREA_DAMAGE, STAT_IS_PROJECTILE, additional_resource_cost_modifiers, clean_grant_text,
    crossbow_ammo_cost_modifiers, crossbow_ammo_sibling, crossbow_reload_modifiers,
    dot_flag_modifiers, gem_level_category_matches, gem_tags_match_category, group_active_effects,
    group_active_effects_with_sets, is_attribute_node, is_damage_skill,
    is_off_hand_weapon_base_stat, mk_trigger_flag, mk_trigger_mod, parse_gem_level_bonus,
    parse_gem_property_bonus, pick_group_main_skill, resolve_gem_stat_set_index,
    resolved_enemy_level, scale_trunc_2dp, set_skips_slam_aftershocks, skill_base_modifiers,
    skill_keyword_flags, skill_name_from_id, skill_type_bits, skill_type_flags, stat_set_hit_flags,
    support_mana_multiplier_modifier, vendor_scale_mod_value,
};
pub use resolve::{
    GemPropertyLookup, GemPropertyScanView, GrantedPassiveLookup, ResolvedCost, ResolvedSkillLevel,
    SkillLevelLookup, additional_gem_levels, gem_property_applies, gem_property_bonuses,
    gemling_quality_flag, granted_passive_stats, resolve_skill_level, support_granted_gem_levels,
    support_granted_gem_quality, support_stat_set_index,
};
pub use stat_map::{
    StatMapCompareRecord, StatMapCtx, StatMapMode, curse_stat_modifiers, debuff_stat_modifiers,
    has_debuff_payload, has_exposure_inflict_stats, mapped_effect_stat_modifiers,
    mapped_stat_modifiers, player_buff_stat_modifiers,
};
pub use support::{
    CompatibleSupport, GroupSupportJudgement, RejectedSupport, SupportCandidate,
    judge_group_supports, judge_group_supports_with_weapons,
};
pub use triggers::{
    RecognizedTrigger, TriggerCtx, TriggerEnv, TriggerSubCalc, is_invoked_by_meta,
    push_source_stat_mods, recognize_trigger_config, source_cond_matches, trigger_modifiers,
};
pub(crate) use weapon::parse_per_shield_defence_stat;
pub use weapon::{
    WeaponContribution, WeaponContributionLookup, WeaponDamage, WeaponItemLookup, can_dual_wield,
    copied_weapon_damage, dual_wield_off_hand_contribution,
    dual_wield_off_hand_contribution_with_giants_blood, non_weapon_attack_contribution,
    off_hand_defence, per_shield_defence_scale, push_weapon_type_conditions,
    shield_elemental_damage_modifiers, unarmed_contribution, uses_shield_attack_source,
    weapon_contribution, weapon_item_contribution,
};
