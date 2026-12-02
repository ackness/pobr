//! Offline PoB2 parity comparison, exporter-rule pruning, corpus diagnostics,
//! and L2 snapshot runner.
//!
//! This tool crate is intentionally kept out of the production dependency trees
//! of `apps/pobr-cli` and `apps/pobr-wasm`. All PoB2-specific conventions
//! (`pob_key`, `ExporterCoverage`, `--reference-basis`, `beyond_pob2`, and
//! reference corpus agreement) live here.

pub mod accuracy;
pub mod basis;
pub mod calculate;
pub mod corpus;
pub mod diagnose;
pub mod exporter_impact;
pub mod exporter_rules;
pub mod mod_audit;
pub mod pob_keys;
pub mod reference_check;
pub mod snapshot;

pub use basis::{on_reference_basis, reference_conditions};
pub use exporter_impact::{ExporterRuleImpact, exporter_rule_impacts};
pub use exporter_rules::{
    ABSENT_COMBO_STATS, ABSENT_SKILL_STATS, DODGE_ROLL_DISTANCE_RULE_ID, ExporterCoverage,
    ExporterRule, ExporterRuleError, ParityData, cached_parity_data,
    load_special_mod_exporter_rules, validate_special_mods_exporter_file,
};
pub use pob_keys::{all_pob_keys, pob_key, sidebar_catalog_pob_keys};
pub use reference_check::{
    ReferenceRow, compare_build_to_reference, compare_minion_to_reference, compare_to_reference,
    damage_row,
};
