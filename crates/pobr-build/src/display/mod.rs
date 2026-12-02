//! Display catalog, panel-specific display extractors, and derived detail views.
//!
//! Lives in `pobr-build` (above `pobr-calc` and `pobr-rules`) so the pure math
//! kernel stays completely free of display schemas, UI panel labels, and
//! breakdown presentation queries.

pub mod ailment_display;
pub mod catalog;
pub mod detail;
mod detail_views;
pub mod effect_views;
pub mod hit_display;
pub mod limit_display;

pub use catalog::{display_catalog, display_catalog_ref, display_value, extract_display_values};
pub use detail::{DERIVED_STATS, DerivedDetail, SessionDetailExt, SourceGroup, source_names};
