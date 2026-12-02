//! Thin adapter over `pobr_build::item_edit`'s crafting catalogue and draft
//! normalization: state reads, JSON (de)serialization and the `ApiError`
//! mapping. Domain projections and validation live in `pobr_item::crafting`.
use pobr_build::item_edit;
use pobr_item::ItemEditError;

use super::ApiError;
use crate::state;

fn map_edit_error(error: ItemEditError) -> ApiError {
    match error {
        ItemEditError::DataLoad(message) => ApiError::from(message),
        other => ApiError::bad_request(other.message()),
    }
}

pub fn item_crafting_catalog_json() -> Result<String, String> {
    (|| {
        let game = state::game_data().map_err(ApiError::not_initialized)?;
        let catalog = item_edit::crafting_catalog(&game).map_err(map_edit_error)?;
        serde_json::to_string(&catalog).map_err(|e| ApiError::bad_request(e.to_string()))
    })()
    .map_err(ApiError::into_json)
}

/// Canonical text for preview, library storage and export uses the same draft writer.
pub fn normalize_item_draft_json(text: &str) -> Result<String, String> {
    (|| {
        if text.len() > 131_072 {
            return Err(ApiError::bad_request("item_too_large"));
        }
        // Text parsing precedes the state read: a headerless input is
        // `bad_request` even before initialization, matching the contract.
        let draft =
            pobr_item::ItemDraft::parse(text).map_err(|_| ApiError::bad_request("invalid_item"))?;
        let data = state::build_data().map_err(ApiError::not_initialized)?;
        item_edit::validate_item_draft(&draft, &data).map_err(map_edit_error)?;
        serde_json::to_string(&super::augments::ItemTextResponse {
            text: draft.build_raw(),
        })
        .map_err(|e| ApiError::bad_request(e.to_string()))
    })()
    .map_err(ApiError::into_json)
}
