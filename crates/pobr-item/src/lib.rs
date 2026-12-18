//! Item text parsing for calculation and editing, and display-only affix tiers.
//!
//! [`ParsedItem`] retains the original text and supplies both the structured
//! [`ItemDraft`] for editing and a `pobr_data::item::Item` for calculation.
//! Local modifier text readers live in [`local`]; mapping general modifiers to
//! rules, attributing them to equipment slots and applying them to a character
//! remain engine responsibilities.

pub mod annotations;
pub mod apply_range;
pub mod augments;
pub mod build_raw;
pub mod calculation;
pub mod crafting;
pub mod draft;
pub mod edit;
pub mod local;
mod selection;
mod text;
pub mod tier;
pub mod uniques;

pub use annotations::{ModLineAnnotations, parse_mod_line, round_to};
pub use augments::{ItemAugmentInfo, analyze_item_augments, reforge_runes, rune_catalog_entry};
pub use draft::{
    CatalystState, DisplayLine, DisplayLineKind, DraftError, DraftHeader, ItemDraft, ItemStates,
    LineBucket, ModLineDraft, VariantState, classify_display_lines,
};
pub use edit::ItemEditError;
pub use selection::ItemSelection;
pub use text::ParsedItem;
pub use tier::{TierIndex, TierInfo};

pub(crate) fn parse_finite_f64(s: &str) -> Option<f64> {
    s.parse::<f64>().ok().filter(|v| v.is_finite())
}
