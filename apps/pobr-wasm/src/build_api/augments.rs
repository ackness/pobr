//! Thin adapter over `pobr_build::item_edit`'s rune socket editing: state
//! reads, localized-input preprocessing, JSON (de)serialization and the
//! `ApiError` mapping. Domain logic lives in `pobr_item::augments`.
use serde::{Deserialize, Serialize};

use pobr_build::item_edit;
use pobr_item::ItemEditError;

use super::{ApiError, localize_input_text};
use crate::state;

fn map_edit_error(error: ItemEditError) -> ApiError {
    match error {
        ItemEditError::DataLoad(message) => ApiError::from(message),
        other => ApiError::bad_request(other.message()),
    }
}

pub fn item_augment_info_json(text: &str) -> Result<String, String> {
    (|| {
        let game = state::game_data().map_err(ApiError::not_initialized)?;
        let data = state::build_data().map_err(ApiError::not_initialized)?;
        let info = item_edit::item_augment_info(text, localize_input_text, &data, &game)
            .map_err(map_edit_error)?;
        serde_json::to_string(&info).map_err(|e| ApiError::bad_request(e.to_string()))
    })()
    .map_err(ApiError::into_json)
}

/// The older picker still receives the complete catalog, including empty lines for nonmatching entries.
pub fn rune_catalog_json(text: &str) -> Result<String, String> {
    (|| {
        let game = state::game_data().map_err(ApiError::not_initialized)?;
        let data = state::build_data().map_err(ApiError::not_initialized)?;
        let entries = item_edit::rune_catalog(text, localize_input_text, &data, &game)
            .map_err(map_edit_error)?;
        serde_json::to_string(&entries).map_err(|e| ApiError::bad_request(e.to_string()))
    })()
    .map_err(ApiError::into_json)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(optional_fields = nullable))]
pub(super) struct ReforgeRequest {
    text: String,
    runes: Vec<String>,
    #[serde(default)]
    sockets: Option<u32>,
}

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub(super) struct ItemTextResponse {
    pub(super) text: String,
}

pub fn reforge_runes_json(request: &str) -> Result<String, String> {
    reforge(request).map_err(ApiError::into_json)
}

fn reforge(request: &str) -> Result<String, ApiError> {
    if request.len() > pobr_item::augments::MAX_ITEM_BYTES * 2 {
        return Err(ApiError::bad_request("item_too_large"));
    }
    let req: ReforgeRequest =
        serde_json::from_str(request).map_err(|_| ApiError::bad_request("invalid_request"))?;
    let game = state::game_data().map_err(ApiError::not_initialized)?;
    let data = state::build_data().map_err(ApiError::not_initialized)?;
    let draft = item_edit::reforge_runes(
        &req.text,
        &req.runes,
        req.sockets,
        localize_input_text,
        &data,
        &game,
    )
    .map_err(map_edit_error)?;
    serde_json::to_string(&ItemTextResponse {
        text: draft.build_raw(),
    })
    .map_err(|e| ApiError::bad_request(e.to_string()))
}
