//! JSON API endpoints for item editing (augments, runes, crafting, uniques)
//! and batch support-group compatibility.

use std::collections::BTreeMap;

use pobr_gamedata::GameData;
use pobr_item::ItemEditError;
use pobr_item::uniques::UniqueSelection;
use serde::{Deserialize, Serialize};

use super::ApiError;
use super::request::{SocketGroupInput, socket_group_from_input};
use crate::{BuildData, item_edit};

fn map_edit_error(error: ItemEditError) -> ApiError {
    match error {
        ItemEditError::DataLoad(message) => ApiError::from(message),
        other => ApiError::bad_request(other.message()),
    }
}

pub fn item_augment_info_json(
    text: &str,
    localize: impl Fn(&str) -> String,
    data: &BuildData,
    game: &GameData,
) -> Result<String, ApiError> {
    let info = item_edit::item_augment_info(text, localize, data, game).map_err(map_edit_error)?;
    serde_json::to_string(&info).map_err(|e| ApiError::bad_request(e.to_string()))
}

pub fn rune_catalog_json(
    text: &str,
    localize: impl Fn(&str) -> String,
    data: &BuildData,
    game: &GameData,
) -> Result<String, ApiError> {
    let entries = item_edit::rune_catalog(text, localize, data, game).map_err(map_edit_error)?;
    serde_json::to_string(&entries).map_err(|e| ApiError::bad_request(e.to_string()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(optional_fields = nullable))]
pub struct ReforgeRequest {
    pub text: String,
    pub runes: Vec<String>,
    #[serde(default)]
    pub sockets: Option<u32>,
}

#[derive(Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct ItemTextResponse {
    pub text: String,
}

pub fn reforge_runes_json<D, G>(
    request: &str,
    localize: impl Fn(&str) -> String,
    get_game: impl FnOnce() -> Result<G, ApiError>,
    get_data: impl FnOnce() -> Result<D, ApiError>,
) -> Result<String, ApiError>
where
    D: std::ops::Deref<Target = BuildData>,
    G: std::ops::Deref<Target = GameData>,
{
    if request.len() > pobr_item::augments::MAX_ITEM_BYTES * 2 {
        return Err(ApiError::bad_request("item_too_large"));
    }
    let req: ReforgeRequest = serde_json::from_slice(request.as_bytes())
        .map_err(|_| ApiError::bad_request("invalid_request"))?;
    let game = get_game()?;
    let data = get_data()?;
    let draft =
        item_edit::reforge_runes(&req.text, &req.runes, req.sockets, localize, &data, &game)
            .map_err(map_edit_error)?;
    serde_json::to_string(&ItemTextResponse {
        text: draft.build_raw(),
    })
    .map_err(|e| ApiError::bad_request(e.to_string()))
}

pub fn item_crafting_catalog_json(game: &GameData) -> Result<String, ApiError> {
    let catalog = item_edit::crafting_catalog(game).map_err(map_edit_error)?;
    serde_json::to_string(&catalog).map_err(|e| ApiError::bad_request(e.to_string()))
}

/// Canonical text for preview, library storage and export uses the same draft writer.
pub fn normalize_item_draft_json<D>(
    text: &str,
    localize: impl FnOnce(&str) -> String,
    get_data: impl FnOnce() -> Result<D, ApiError>,
) -> Result<String, ApiError>
where
    D: std::ops::Deref<Target = BuildData>,
{
    if text.len() > 131_072 {
        return Err(ApiError::bad_request("item_too_large"));
    }
    // Text parsing precedes the state read: a headerless input is
    // `bad_request` even before initialization, matching the contract.
    let draft = pobr_item::ItemDraft::parse(&localize(text))
        .map_err(|_| ApiError::bad_request("invalid_item"))?;
    let data = get_data()?;
    item_edit::validate_item_draft(&draft, &data).map_err(map_edit_error)?;
    serde_json::to_string(&ItemTextResponse {
        text: draft.build_raw(),
    })
    .map_err(|e| ApiError::bad_request(e.to_string()))
}

pub fn unique_catalog_json(data: &BuildData, game: &GameData) -> Result<String, ApiError> {
    let entries = item_edit::unique_catalog(data, game).map_err(map_edit_error)?;
    serde_json::to_string(&entries).map_err(|e| ApiError::bad_request(e.to_string()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "UniqueSelection"))]
#[cfg_attr(feature = "ts-rs", ts(optional_fields))]
pub struct UniqueRequest {
    pub id: usize,
    #[serde(default)]
    pub variant: Option<u32>,
    #[serde(default)]
    pub alts: Vec<u32>,
    #[serde(default)]
    pub version: Option<u32>,
    #[serde(default)]
    pub groups: BTreeMap<u32, u32>,
    #[serde(default)]
    pub rolls: BTreeMap<usize, f64>,
}

#[derive(Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct UniqueDraft {
    pub base: String,
    pub required_level: Option<u32>,
    pub text: String,
}

pub fn unique_item_draft_json<D, G>(
    request: &str,
    get_game: impl FnOnce() -> Result<G, ApiError>,
    get_data: impl FnOnce() -> Result<D, ApiError>,
) -> Result<String, ApiError>
where
    D: std::ops::Deref<Target = BuildData>,
    G: std::ops::Deref<Target = GameData>,
{
    if request.len() > 131_072 {
        return Err(ApiError::bad_request("invalid_request"));
    }
    let req: UniqueRequest = serde_json::from_slice(request.as_bytes())
        .map_err(|_| ApiError::bad_request("invalid_request"))?;
    let game = get_game()?;
    let data = get_data()?;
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "SupportGroupsRequest"))]
pub struct SupportGroupsRequest {
    pub groups: Vec<SocketGroupInput>,
}

/// Returns one boolean per input group, preserving order (including duplicate groups).
/// Unknown effects and groups without an active skill are incompatible.
pub fn support_groups_compatible_json<D>(
    input: &str,
    get_data: impl FnOnce() -> Result<D, ApiError>,
) -> Result<String, ApiError>
where
    D: std::ops::Deref<Target = BuildData>,
{
    let request: SupportGroupsRequest = serde_json::from_slice(input.as_bytes())
        .map_err(|err| ApiError::bad_request(err.to_string()))?;
    let data = get_data()?;
    let compatible: Vec<_> = request
        .groups
        .iter()
        .map(|group| {
            if group.gems.iter().any(|gem| gem.skill_id.is_empty()) {
                return false;
            }
            crate::support::support_group_compatible(&socket_group_from_input(group, &data), &data)
        })
        .collect();
    serde_json::to_string(&compatible).map_err(|err| ApiError::from(err.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn json_group_source_controls_gem_only_supports() {
        let mut data = BuildData::empty();
        for value in [
            json!({"id":"Spell", "is_support":false, "skill_types":["Spell"]}),
            json!({"id":"GemOnly", "is_support":true, "support_gems_only":true}),
        ] {
            let effect: pobr_data::catalog::GrantedEffectDef =
                serde_json::from_value(value).unwrap();
            data.granted_effects.insert(effect.id.clone(), effect);
        }
        for source in [None, Some("Item:weapon1")] {
            let input: SocketGroupInput = serde_json::from_value(json!({
                "source": source,
                "gems": [{"skill_id":"Spell"}, {"skill_id":"GemOnly"}],
            }))
            .unwrap();
            let group = socket_group_from_input(&input, &data);
            assert_eq!(
                crate::support::support_group_compatible(&group, &data),
                source.is_none()
            );
        }
    }
}
