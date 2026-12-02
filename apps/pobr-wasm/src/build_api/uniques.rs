//! Thin adapter over `pobr_build::item_edit`'s unique catalogue: state
//! reads, JSON (de)serialization and the `ApiError` mapping. Variant/version
//! selection and draft generation live in `pobr_item::uniques`.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use pobr_build::item_edit;
use pobr_item::ItemEditError;
use pobr_item::uniques::UniqueSelection;

use super::ApiError;
use crate::state;

fn map_edit_error(error: ItemEditError) -> ApiError {
    match error {
        ItemEditError::DataLoad(message) => ApiError::from(message),
        other => ApiError::bad_request(other.message()),
    }
}

pub fn unique_catalog_json() -> Result<String, String> {
    (|| {
        let game = state::game_data().map_err(ApiError::not_initialized)?;
        let data = state::build_data().map_err(ApiError::not_initialized)?;
        let entries = item_edit::unique_catalog(&data, &game).map_err(map_edit_error)?;
        serde_json::to_string(&entries).map_err(|e| ApiError::bad_request(e.to_string()))
    })()
    .map_err(ApiError::into_json)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "UniqueSelection"))]
#[cfg_attr(test, ts(optional_fields))]
pub(super) struct UniqueRequest {
    id: usize,
    #[serde(default)]
    variant: Option<u32>,
    #[serde(default)]
    alts: Vec<u32>,
    #[serde(default)]
    version: Option<u32>,
    #[serde(default)]
    groups: BTreeMap<u32, u32>,
    #[serde(default)]
    rolls: BTreeMap<usize, f64>,
}

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub(super) struct UniqueDraft {
    base: String,
    required_level: Option<u32>,
    text: String,
}

pub fn unique_item_draft_json(request: &str) -> Result<String, String> {
    unique_draft(request).map_err(ApiError::into_json)
}

fn unique_draft(request: &str) -> Result<String, ApiError> {
    if request.len() > 131_072 {
        return Err(ApiError::bad_request("invalid_request"));
    }
    let req: UniqueRequest =
        serde_json::from_str(request).map_err(|_| ApiError::bad_request("invalid_request"))?;
    let game = state::game_data().map_err(ApiError::not_initialized)?;
    let data = state::build_data().map_err(ApiError::not_initialized)?;
    let selection = UniqueSelection {
        variant: req.variant,
        alts: req.alts,
        version: req.version,
        groups: req.groups,
        rolls: req.rolls,
    };
    let draft =
        item_edit::unique_item_draft(req.id, &selection, &data, &game).map_err(map_edit_error)?;
    serde_json::to_string(&UniqueDraft {
        base: draft.base,
        required_level: draft.required_level,
        text: draft.draft.build_raw(),
    })
    .map_err(|e| ApiError::bad_request(e.to_string()))
}
