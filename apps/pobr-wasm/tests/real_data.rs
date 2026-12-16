//! Test the language package and gem aliases in the active release.
#[path = "real_data/locale.rs"]
mod locale;

#[test]
fn gem_catalog_names_survive_shared_base_names() {
    pobr_wasm::build_api::real_data::catalog::gem_catalog_names_survive_shared_base_names();
}

#[test]
fn gem_catalog_canonical_rows_ignore_insertion_order() {
    pobr_wasm::build_api::real_data::catalog::gem_catalog_canonical_rows_ignore_insertion_order();
}

#[test]
fn input_text_is_parsed_only_where_a_locale_wrote_it() {
    pobr_wasm::build_api::real_data::localize::input_text_is_parsed_only_where_a_locale_wrote_it();
}

#[test]
fn input_text_translates_passive_node_names_via_parser_tables() {
    pobr_wasm::build_api::real_data::localize::input_text_translates_passive_node_names_via_parser_tables();
}

#[test]
fn input_text_reads_a_description_written_on_two_lines_together() {
    pobr_wasm::build_api::real_data::localize::input_text_reads_a_description_written_on_two_lines_together();
}

#[test]
fn equipment_edits_parse_only_the_changed_slot_and_preserve_issue_order() {
    pobr_wasm::build_api::real_data::edit_session::equipment_edits_parse_only_the_changed_slot_and_preserve_issue_order();
}

#[test]
fn failed_equipment_render_restores_the_item_diagnostics_and_revision() {
    pobr_wasm::build_api::real_data::edit_session::failed_equipment_render_restores_the_item_diagnostics_and_revision();
}

#[test]
fn config_edits_retain_parsed_items_and_imported_defaults() {
    pobr_wasm::build_api::real_data::edit_session::config_edits_retain_parsed_items_and_imported_defaults();
}

#[test]
fn tree_edits_repartition_jewels_and_weapon_set_nodes_without_reparsing() {
    pobr_wasm::build_api::real_data::edit_session::tree_edits_repartition_jewels_and_weapon_set_nodes_without_reparsing();
}

#[test]
fn skill_edits_update_groups_main_selection_and_full_dps_atomically() {
    pobr_wasm::build_api::real_data::edit_session::skill_edits_update_groups_main_selection_and_full_dps_atomically();
}

#[test]
fn multi_slot_equipment_and_weapon_swap_parse_only_changed_rows() {
    pobr_wasm::build_api::real_data::edit_session::multi_slot_equipment_and_weapon_swap_parse_only_changed_rows();
}

#[test]
fn character_custom_mods_and_calc_options_restore_defaults() {
    pobr_wasm::build_api::real_data::edit_session::character_custom_mods_and_calc_options_restore_defaults();
}

#[test]
fn flask_active_toggles_repartition_in_input_order_without_reparsing() {
    pobr_wasm::build_api::real_data::edit_session::flask_active_toggles_repartition_in_input_order_without_reparsing();
}

#[test]
fn failed_calc_options_render_rolls_back_request_inputs_and_revision() {
    pobr_wasm::build_api::real_data::edit_session::failed_calc_options_render_rolls_back_request_inputs_and_revision();
}

#[test]
fn weapon_swap_compound_issues_retention_and_flask_pruning_stay_consistent() {
    pobr_wasm::build_api::real_data::edit_session::weapon_swap_compound_issues_retention_and_flask_pruning_stay_consistent();
}
