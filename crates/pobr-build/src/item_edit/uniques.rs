//! Unique-catalogue access over a live data snapshot. The domain logic
//! (variant/version selection, roll freezing, base resolution) lives in
//! [`pobr_item::uniques`]; this module binds it to [`GameData`] and
//! [`BuildData`].

use pobr_gamedata::GameData;
use pobr_item::ItemEditError;
use pobr_item::uniques::{
    UniqueCatalogEntry, UniqueDraft, UniqueSelection, draft_unique_item, unique_catalog_entries,
};

use crate::BuildData;

/// The unique catalogue with base-name lines resolved against the base map.
pub fn unique_catalog(
    data: &BuildData,
    game: &GameData,
) -> Result<Vec<UniqueCatalogEntry>, ItemEditError> {
    let uniques = game
        .uniques()
        .map_err(|e| ItemEditError::DataLoad(e.to_string()))?
        .ok_or(ItemEditError::MissingUniqueData)?;
    Ok(unique_catalog_entries(&uniques, &data.base_items))
}

/// Builds the frozen item draft for unique catalogue index `id` under the
/// caller's selection.
pub fn unique_item_draft(
    id: usize,
    selection: &UniqueSelection,
    data: &BuildData,
    game: &GameData,
) -> Result<UniqueDraft, ItemEditError> {
    let uniques = game
        .uniques()
        .map_err(|e| ItemEditError::DataLoad(e.to_string()))?
        .ok_or(ItemEditError::MissingUniqueData)?;
    let unique = uniques
        .uniques
        .get(id)
        .ok_or(ItemEditError::UnknownUnique)?;
    draft_unique_item(unique, selection, &data.base_items)
}
