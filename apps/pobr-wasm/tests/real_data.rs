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
