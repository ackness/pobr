//! Validate real parser rule provenance and compatibility.

use pobr_parity::mod_audit::check::{check, inspect};
use pobr_parity::mod_audit::compile_parser_rules;

#[test]
fn body_armour_crit_rule_has_effective_common_provenance() {
    let version = pobr_gamedata::data_version();
    let data = pobr_gamedata::repo_data_root().join(&version);
    let report = inspect(&data).unwrap();
    let rules = compile_parser_rules(&data).unwrap();
    let parsed = pobr_rules::parse::mod_parser::parse_mod_engine(
        "Body Armour grants Hits against you have 50% reduced Critical Damage Bonus",
        &rules,
    );
    let id = parsed.special_meta.unwrap().entry_id;
    assert_eq!(id, "body_armour_grants_reduced_crit_damage_bonus_100");
    let origin = report.effective_rules.iter().find(|r| r.id == id).unwrap();
    assert_eq!(origin.files, ["overlay-common/special_mods.json"]);
    assert!(origin.replaced_files.is_empty());
    assert!(origin.non_effective_fields.is_empty());
    assert_eq!(report.input_sha256[&origin.files[0]].len(), 64);
}

/// The prepared active package must pass the parser-rule check.
#[test]
fn repo_overlay_passes_check() {
    let version = pobr_gamedata::data_version();
    let data_dir = pobr_gamedata::repo_data_root().join(&version);
    check(&data_dir).unwrap_or_else(|e| panic!("prepared {version} JSON should pass --check: {e}"));
}
