//! Full-package regression assertions. Run `mise run data:prepare` first.

use pobr_build::BuildData;
use pobr_gamedata::{GameData, current_data_dir};

#[path = "real_data/build.rs"]
mod build;

fn load_build_data() -> BuildData {
    BuildData::load(&GameData::new(current_data_dir()))
        .expect("load the active game pack (run `mise run data:prepare`)")
}

#[test]
fn crafting_catalog_uses_native_explicit_rolls() {
    let game = GameData::new(current_data_dir());
    let catalog = pobr_build::item_edit::crafting_catalog(&game).unwrap();
    for (id, level, lines, rolls) in [
        (
            "Strength1",
            1,
            &["+6 to Strength"][..],
            &["+(5-8) to Strength"][..],
        ),
        (
            "GlobalChaosSpellGemsLevelTwoHandWeaponPrefix5",
            78,
            &["+5 to Level of all Chaos Spell Skills"],
            &["+5 to Level of all Chaos Spell Skills"],
        ),
        (
            "ReducedMovementSpeedPenalty1",
            55,
            &["15% reduced Movement Speed Penalty from using Skills while moving"],
            &["(10-20)% reduced Movement Speed Penalty from using Skills while moving"],
        ),
        (
            "AddedColdDamage9",
            75,
            &["Adds 22 to 34 Cold damage to Attacks"],
            &["Adds (21-24) to (32-37) Cold damage to Attacks"],
        ),
        (
            "AbyssModTrapKurgalSuffixTrapCooldownRecoveryRate",
            65,
            &["20% increased Cooldown Recovery Rate for throwing Traps"],
            &["(15-25)% increased Cooldown Recovery Rate for throwing Traps"],
        ),
        (
            "AbyssModRadiusJewelPrefixCharmChargesPerSecond",
            1,
            &["Charms gain 0.1 charges per Second"],
            &["Charms gain 0.1 charges per Second"],
        ),
        (
            "LocalIncreasedPhysicalDamagePercent1",
            1,
            &["44% increased Physical Damage"],
            &["(40-49)% increased Physical Damage"],
        ),
        (
            "LocalIncreasedPhysicalDamagePercentAndAccuracyRating8",
            81,
            &["77% increased Physical Damage", "+187 to Accuracy Rating"],
            &[
                "(75-79)% increased Physical Damage",
                "+(175-200) to Accuracy Rating",
            ],
        ),
        (
            "FlaskChargesUsed1",
            1,
            &["16% reduced Charges per use"],
            &["(15-17)% reduced Charges per use"],
        ),
        (
            "AdditionalAmmo1",
            55,
            &["Loads an additional bolt"],
            &["Loads an additional bolt"],
        ),
    ] {
        let affix = catalog.mods.iter().find(|affix| affix.id == id).unwrap();
        assert_eq!(affix.level, level, "{id}");
        assert_eq!(affix.lines.as_deref().unwrap_or_default(), lines, "{id}");
        assert_eq!(
            affix.roll_lines.as_deref().unwrap_or_default(),
            rolls,
            "{id}"
        );
    }

    let crossbow = catalog
        .bases
        .iter()
        .find(|base| base.name == "Varnished Crossbow")
        .unwrap();
    assert_eq!(
        crossbow.implicits.as_deref().unwrap_or_default(),
        ["Loads an additional bolt"]
    );
    assert_eq!(crossbow.missing_implicits, None);

    let incomplete = catalog
        .mods
        .iter()
        .find(|affix| affix.id == "AbyssModJewelPrefixMinionAreaAndLife")
        .unwrap();
    let json = serde_json::to_value(incomplete).unwrap();
    assert!(json.get("lines").is_none());
    assert!(json.get("roll_lines").is_none());
}

// Keep each private assertion individually collected and reported by libtest.
macro_rules! regressions {
    ($module:ident: $($name:ident),+ $(,)?) => {$(
        #[test]
        fn $name() { pobr_build::real_data::$module::$name(); }
    )+};
}

regressions!(orchestrator:
    selected_tree_controls_gem_properties_and_equipment_effects,
    granted_anoint_notable_feeds_gem_property_scan,
    boss_rarity_damage_requires_effective_mode_in_full_build,
    mark_gem_injects_offensive_gain_as_buff,
    main_skill_quality_modifiers_truncate_and_attribute_gem_quality,
    additional_effect_preserves_selected_gem_quality_and_level_provenance,
    support_granted_effect_takes_the_level_of_the_supported_skill,
    builder_additional_effect_keeps_primary_gem_level_bonus_provenance,
    unselected_set_global_merge_does_not_inject_flame_wall_payloads,
    unselected_global_additional_quality_reaches_mapper_and_deduplicates,
    aura_gem_injects_defensive_buff,
    all_elemental_aura_modifiers_retain_expansion_scope,
    support_buff_specs_maps_precision_accuracy_inc,
    exposure_support_modifiers_detects_support_granted_inflict,
    support_granted_quality_applies_to_supported_active_skill,
    main_skill_quality_includes_alt_quality_stats,
    buff_skill_specs_apply_alt_quality_stats,
    buff_skill_specs_maps_banner_accuracy_from_statmap,
    buff_skill_specs_emits_buff_kind_for_pinnacle_of_power_flags,
    herald_skill_names_collects_and_normalizes_of,
    buff_skill_specs_classifies_aura_and_curse,
    buff_skill_specs_skips_curse_without_payload,
    buff_skill_specs_classifies_frost_bomb_debuff,
    buff_spec_injection_does_not_double_count_auras,
    buff_spec_aura_path_end_to_end_with_mode_buffs,
    buff_skill_specs_fill_curse_mods_from_statmap,
    curse_unmapped_stats_land_in_compare_report,
    curse_effect_amplifies_and_limit_truncates_end_to_end,
    trigger_subcalculation_populates_the_parents_selection_memo,
    trigger_subcalc_counts_support_granted_effects_before_source,
    trigger_subcalc_preserves_disabled_group_positions,
    trigger_subcalc_resolves_named_gems_before_scoped_quality,
    trigger_subcalc_applies_quality_bonuses_once,
    coc_group_recognized_and_trigger_rate_filled,
    trigger_subcalc_preserves_outer_exposure_supports,
    trigger_subcalc_recursion_guards,
    virtuous_motes_count_each_skill_gem_once,
    ring_and_amulet_bonuses_scale_their_gem_levels,
    a_reduced_focus_level_bonus_stays_at_least_one,
    text_path_reads_the_imported_monster_tables,
);

regressions!(config:
    every_catalog_minion_modifier_is_forwarded_once_with_attribution,
    enemy_condition_bridge_supplies_legacy_var,
    exposure_bridge_supplies_condition,
    quest_mods_excluded_from_injection,
    count_and_imply_coverage_opened,
    imply_does_not_override_explicit_false,
    frozen_enemy_is_immobilised_but_not_chilled,
    explicit_false_ailment_yields_to_another_enabled_option,
    enemy_numeric_overrides_opened,
    enemy_condition_unprefixed_bridge_for_referenced_vars,
    nearby_handlers_resolve_end_to_end,
    in_demon_form_resolves_condition,
    custom_mod_lines_passed_through,
);

#[test]
fn raw_edits_in_both_directions_match_independently_imported_final_state() {
    pobr_build::real_data::orchestrator::imported_condition_edits::raw_edits_in_both_directions_match_independently_imported_final_state();
}

#[test]
fn absence_no_raw_and_missing_catalog_preserve_legacy_state() {
    pobr_build::real_data::orchestrator::imported_condition_edits::absence_no_raw_and_missing_catalog_preserve_legacy_state();
}

#[test]
fn trigger_memo_reuses_exact_source_selection_only() {
    pobr_build::calc_cache::real_data::trigger_memo_reuses_exact_source_selection_only();
}
