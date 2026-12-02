//! Validate real parser rule provenance and compatibility.

#[test]
fn body_armour_crit_rule_has_effective_common_provenance() {
    precompile_mods::check::real_data::body_armour_crit_rule_has_effective_common_provenance();
}

#[test]
fn repo_overlay_passes_check() {
    precompile_mods::check::real_data::repo_overlay_passes_check();
}
