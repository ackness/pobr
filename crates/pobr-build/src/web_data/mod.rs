//! Single-brain Web/WASM data catalog, display localization, and tree
//! connectivity queries backed directly by [`GameData`], [`BuildData`], and
//! [`LocaleSession`].
//!
//! This module replaces the JavaScript-side `readAgainAfterBoot()` JSON cache
//! and duplicate display/name/tree implementations so that browsers, workers,
//! and `display-audit` consume one authoritative Rust projection.

pub mod catalogs;
pub mod display;
pub mod tree;

#[cfg(test)]
mod tests;

use pobr_gamedata::LoadError;

pub use catalogs::{
    ClassNamesView, GemDescriptionCatalog, GemDescriptionIndex, JewelBaseView, LocaleClassNames,
    PassiveNodeView, apply_native_craft_base_names, apply_native_gem_names, class_names,
    config_options, enemy_presets, gem_descriptions, jewel_bases, passive_tree, passive_tree_meta,
    trade_catalog_json,
};
pub use display::{
    DisplayLocalizer, GameDisplayName, GameNameRequest, LocalizedText, MentionReplacement,
    NativeDisplayTexts, load_native_display_catalogs, validate_item_class_names,
    validate_native_display_texts,
};
pub use tree::{
    JewelAllocationGrant, ReconcileJewelAllocationRequest, ReconcileJewelAllocationResult,
    TreeConnectivityRequest, TreeConnectivityResult, check_tree_connectivity,
    reconcile_jewel_allocation,
};

/// Errors produced by Web/WASM data and display queries.
#[derive(Debug, thiserror::Error)]
pub enum WebDataError {
    /// A required or declared snapshot file could not be loaded or parsed.
    #[error(transparent)]
    Data(#[from] LoadError),
    /// A requested historical passive tree version is not present in the pack.
    #[error("Passive tree {0} is unavailable in the loaded data.")]
    TreeUnavailable(String),
    /// A declared display/description sidecar failed shape or identity checks.
    #[error("{0}")]
    InvalidSidecar(String),
}
