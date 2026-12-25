//! pobr-build: Build state machine / PoB Build Code compatible codec / calculation orchestration.
//!
//! Module overview:
//! - [`error`] — three error layers ([`BuildCodeError`] / [`XmlError`] / [`BuildError`]).
//! - [`build_code`] — PoB Build Code codec (URL-safe Base64 + zlib, padding-tolerant + bomb guard).
//! - [`import_detect`] — quick-import recognition (Build Code / XML / pobb.in link / raw item).
//! - [`import_report`] — what an import dropped, and the reference values a build code carries.
//! - [`build_config`] — [`BuildConfig`] + `to_calc_config` (adapts to REAL [`pobr_calc::CalcConfig`]).
//! - [`build`] — [`Build`] in-memory state (uses REAL `pobr_data` types + a simplified [`SocketGroup`]).
//! - [`xml_serde`] — PoB Build XML header parsing (quick-xml).
//! - [`xml_write`] — deterministic PoB Build XML export from edit state.
//! - [`build_file`] — decoded build DTOs and Build Planner / WeGame dispatch.
//! - [`planner_file`] — game planner `.build` import/export interpretation (grammar, validation, hints).
//! - [`wegame`] — public WeGame share and trade/profile item JSON import domain.
//! - [`item_edit`] — shared item augment, rune reforge, unique draft, and crafting orchestration.
//! - [`xml_build`] — PoB Build XML → full [`Build`] (passive tree / item slots / skill gem groups).
//! - [`snapshot`] — read-only snapshot of calculation input + deterministic content hash.
//! - [`build_data`] — projects [`pobr_gamedata::GameData`] into the in-memory indexes the orchestrator needs (nodes/gems/class attributes).
//! - [`calc_orchestrator`] — drives a [`Build`] through [`pobr_calc::calc::CalculationSession`]
//!   (text-only `calculate` + end-to-end attribution `calculate_with_data`).
//! - [`calc_cache`] — result cache keyed by content hash.
//! - [`breakdown`] — how a finished calculation arrives at a displayed stat (steps and
//!   modifier lines), serializable; shared by the web contract and the CLI.
//! - [`comparison`] — scalar field diff between two [`pobr_calc::calc::OutputTable`]s.
//! - [`usage`] — what a calculation did with each of a build's lines: applied, left out and
//!   why, never read, or not parsed; serializable, shared by the web contract and the CLI.
//!
//! Design constraints: deterministic, immutable, zero network I/O (share links are only
//! recognized and their key extracted; fetching is left to the caller).

pub mod ablate;
pub mod api;
pub mod audit;
pub mod breakdown;
pub mod build;
pub mod build_code;
pub mod build_config;
pub mod build_data;
pub mod build_file;
pub mod build_session;
pub mod calc_cache;
pub mod calc_orchestrator;
pub mod comparison;
pub(crate) mod config_resolve;
pub mod craft_odds;
pub mod display;
pub mod encyclopedia;
pub mod error;
pub mod ground;
pub mod handlers;
pub mod import_detect;
pub mod import_report;
pub mod item_edit;
pub mod item_input;
pub mod jewel_tree;
pub mod loadout;
pub mod locale;
pub mod party;
pub mod planner;
pub mod planner_file;
pub mod provenance;
pub mod regex_compiler;
pub mod snapshot;
pub mod support;
pub mod usage;
pub mod web_data;
pub mod wegame;
pub mod xml_build;
pub mod xml_merge;
mod xml_scan;
pub mod xml_serde;
pub mod xml_write;

pub use build::{Build, CharacterIdentity, SocketGroup, WeaponSet};
pub use build_code::{decode_pob_code, encode_pob_code};
pub use build_config::BuildConfig;
pub use build_data::{
    BuildData, ClassBaseAttributes, EffectStats, ResolvedSkillLevel, load_runtime_constants,
};
pub use calc_cache::{CalcCache, DataCalcCache};
pub use calc_orchestrator::{
    CalculationReport, DataOrchestratorOptions, Diagnosis, LineFate, MainSkillSummary, ModifierRef,
    OrchestratorOptions, ReceivedLine, SkillMetrics, SkillMetricsReport, StatMapCompareRecord,
    StatMapMode, TreeVersionReport, UnmappedStat, UnsetCondition, calculate,
    calculate_skill_metrics, calculate_with_data, calculate_with_data_report,
    calculate_with_data_session, calculate_with_data_session_prepared, diagnose,
    diagnose_tree_version, main_skill_minion, main_skill_minion_in_view,
    resolve_main_skill_selection,
};
pub use comparison::{FieldDiff, OutputComparison, compare_outputs};
pub use display::catalog as display_catalog;
pub use display::catalog::{
    display_catalog, display_catalog_ref, display_value, extract_display_values,
};
pub use display::detail::SessionDetailExt;
pub use error::{BuildCodeError, BuildError, XmlError};
pub use import_detect::{ImportKind, ShareService, detect_import};
pub use import_report::{ImportReport, ImportedBuild, SkippedItem, UnmodelledSlot};
pub use item_edit::ItemEditError;
pub use loadout::{
    BuildSets, Loadout, SetRef, SetSelection, active_selection, derive_loadouts, select_sets,
};
pub use snapshot::BuildSnapshot;
pub use xml_build::{
    RawItemsView, default_quest_stat_reward_texts, default_true_condition_keys, import_build,
    import_build_from_code, import_build_from_code_with_classes, import_build_with_allocated_nodes,
    parse_build, parse_build_from_code, parse_build_sets, parse_build_with_allocated_nodes,
    parse_custom_modifier_blocks, parse_notes, parse_raw_items_view, quest_reward_lines,
    radius_jewel_from_text,
};
pub use xml_merge::{
    SetKind, duplicate_set, manage_named_set, merge_active_sets, remove_set, rename_set,
};
pub use xml_serde::{ParsedBuildHeader, is_pob_xml, parse_build_header};

/// Deserialize a JSON value via `SliceRead` so `serde_json::Value`'s `Deserializer`
/// is not monomorphized alongside `from_slice` in WASM builds.
pub(crate) fn from_json_value<T: serde::de::DeserializeOwned>(
    value: &serde_json::Value,
) -> Result<T, serde_json::Error> {
    let bytes = serde_json::to_vec(value)?;
    serde_json::from_slice(&bytes)
}

#[cfg(test)]
fn synthetic_game() -> pobr_gamedata::GameData {
    pobr_gamedata::GameData::new(pobr_rules::parse::mod_parser::synthetic_pack_dir())
}

#[cfg(test)]
fn synthetic_build_data() -> BuildData {
    static DATA: std::sync::LazyLock<BuildData> = std::sync::LazyLock::new(|| {
        BuildData::load(&synthetic_game()).expect("load the synthetic game pack")
    });
    DATA.clone()
}

// Integration assertions that need private calculation state; not a runtime API.
#[cfg(all(feature = "test-real-data", not(test)))]
#[doc(hidden)]
pub mod real_data {
    pub use crate::calc_orchestrator::real_data as orchestrator;
    pub use crate::config_resolve::real_data as config;
}
