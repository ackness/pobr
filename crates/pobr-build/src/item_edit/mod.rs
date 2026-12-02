//! Item-editing entry points over a live data snapshot: rune socket editing
//! ([`augments`]), unique-catalogue drafts ([`uniques`]) and manual crafting
//! ([`crafting`]).
//!
//! These functions assemble the `pobr-item` domain operations from
//! [`GameData`](pobr_gamedata::GameData) and [`BuildData`]: they load the
//! catalogue domains, project the base-name sidecars and run the domain
//! logic, returning typed results ([`ItemEditError`] tokens) rather than a
//! transport encoding. Applications map the error tokens onto their own
//! error contract and serialize the returned values.

pub mod augments;
pub mod crafting;
pub mod uniques;

pub use augments::{item_augment_info, reforge_runes, rune_catalog};
pub use crafting::{crafting_catalog, normalize_item_draft, validate_item_draft};
pub use uniques::{unique_catalog, unique_item_draft};

pub use pobr_item::edit::ItemEditError;
