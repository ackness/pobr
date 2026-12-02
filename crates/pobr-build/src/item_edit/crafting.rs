//! Manual crafting over a live data snapshot: the crafting catalogue and
//! hand-crafted draft normalization. The domain projections and validation
//! live in [`pobr_item::crafting`]; this module binds them to [`GameData`]
//! and [`BuildData`].

use pobr_gamedata::GameData;
use pobr_item::augments::MAX_ITEM_BYTES;
use pobr_item::crafting::{CraftBase, CraftCatalog, CraftMod};
use pobr_item::{ItemDraft, ItemEditError};

use crate::BuildData;

/// The crafting catalogue: bases with inherited class tags (the shared
/// loader supplies tags absent from leaf base records) and spawnable mods.
pub fn crafting_catalog(game: &GameData) -> Result<CraftCatalog, ItemEditError> {
    // The shared loader supplies inherited class tags absent from leaf base records.
    let bases: Vec<_> = game
        .base_items()
        .map_err(|e| ItemEditError::DataLoad(e.to_string()))?
        .into_iter()
        .map(CraftBase::from_game)
        .collect();
    let mods: Vec<_> = game
        .mods()
        .map_err(|e| ItemEditError::DataLoad(e.to_string()))?
        .into_iter()
        .filter_map(CraftMod::from_game)
        .collect();
    Ok(CraftCatalog { bases, mods })
}

/// Parses and validates a hand-crafted item draft, returning it for the
/// lossless writer. Canonical text for preview, library storage and export
/// uses the same draft writer.
pub fn normalize_item_draft(text: &str, data: &BuildData) -> Result<ItemDraft, ItemEditError> {
    if text.len() > MAX_ITEM_BYTES {
        return Err(ItemEditError::ItemTooLarge);
    }
    let draft = ItemDraft::parse(text).map_err(|_| ItemEditError::InvalidItem)?;
    validate_item_draft(&draft, data)?;
    Ok(draft)
}

/// Validates a parsed hand-crafted item draft against the base map and the
/// plausibility bounds (see [`validate_item_draft`] in `pobr_item::crafting`).
pub fn validate_item_draft(draft: &ItemDraft, data: &BuildData) -> Result<(), ItemEditError> {
    validate_item_draft_impl(draft, &data.base_items)
}

use pobr_item::crafting::validate_item_draft as validate_item_draft_impl;
