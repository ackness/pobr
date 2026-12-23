//! Thin WASM adapter for the web frontend's JSON API contract.
//!
//! Domain logic, DTOs, and error classification live in [`pobr_build::api`].
//! This module only wires the thread-local [`crate::state`] / [`crate::locales`]
//! runtime caches into those shared functions and formats errors as JSON strings.

mod calculate;
mod catalog;
mod edit_session;
mod request;
#[cfg(test)]
mod typescript;
mod web_data;

pub(crate) use pobr_build::api::ApiError;
pub use pobr_build::api::DataInfo;
pub use pobr_build::api::analysis::AttributionRequest;

pub(crate) use calculate::clear_snapshots;
pub use calculate::{breakdown_descriptors_json, calculate_build_json, skill_metrics_json};
pub use catalog::{
    available_locales_json, classify_item_lines_json, display_catalog_json, game_name,
    gem_catalog_json, minion_catalog_json, parse_localized_lines_json,
    translate_lines_detailed_json, translate_lines_json,
};
pub(crate) use edit_session::clear_edit_session;
pub use edit_session::{apply_build_patch_json, start_build_session_json};
pub use request::{
    CalculateBuildRequest, CharacterOverride, GemInput, JewelInput, SlotItemInput,
    SocketGroupInput, UtilitySlotInput,
};
pub(crate) use web_data::clear_web_data_caches;
pub use web_data::{
    affinity_catalog_json, check_tree_connectivity_json, class_names_json, config_options_json,
    enemy_presets_json, gem_descriptions_json, jewel_bases_json, localize_lines_detailed_json,
    localize_names_detailed_json, localized_gem_catalog_json, localized_item_crafting_catalog_json,
    passive_tree_json, passive_tree_meta_json, reconcile_jewel_allocation_json, trade_catalog_json,
};

use pobr_build::api;

use crate::{locales, state};

fn build_data() -> Result<std::rc::Rc<pobr_build::BuildData>, ApiError> {
    state::build_data().map_err(ApiError::not_initialized)
}

fn game_data() -> Result<std::rc::Rc<pobr_gamedata::GameData>, ApiError> {
    state::game_data().map_err(ApiError::not_initialized)
}

fn localize_input_text(text: &str) -> String {
    locales::with_session(|session| api::localize_input_text_with_session(session, text))
        .unwrap_or_else(|| text.to_string())
}

fn translate_wegame_line(line: &str) -> Option<String> {
    locales::with_session(|session| session.translate_line(pobr_build::wegame::WEGAME_LOCALE, line))
        .flatten()
}

pub fn data_info_json() -> Result<String, String> {
    game_data()
        .and_then(|game| api::data_info_json(&game, locales::available_locales()))
        .map_err(ApiError::into_json)
}

pub fn import_party_member_json(code: &str) -> Result<String, String> {
    build_data()
        .and_then(|data| api::import_party_member_json(code, &data))
        .map_err(ApiError::into_json)
}

pub fn decode_build_json(code: &str) -> Result<String, String> {
    let data = state::build_data().ok();
    api::decode::decode_build_json_with_classes(
        code,
        data.as_ref()
            .map_or(&[], |data| data.passive_classes.as_slice()),
    )
    .map_err(ApiError::into_json)
}

pub fn decode_build_loadout_json(request_json: &str) -> Result<String, String> {
    let data = state::build_data().ok();
    api::decode::decode_build_loadout_json_with_classes(
        request_json,
        data.as_ref()
            .map_or(&[], |data| data.passive_classes.as_slice()),
    )
    .map_err(ApiError::into_json)
}

pub fn manage_loadout_json(request_json: &str) -> Result<String, String> {
    api::decode::manage_loadout_json(request_json).map_err(ApiError::into_json)
}

pub fn decode_build_file_json(content: &str) -> Result<String, String> {
    api::decode::decode_build_file_json(content, build_data, game_data, translate_wegame_line)
        .map_err(ApiError::into_json)
}

pub fn encode_build_file_json(request: &str) -> Result<String, String> {
    api::decode::encode_build_file_json(request, build_data, game_data).map_err(ApiError::into_json)
}

pub fn import_trade_items_json(input: &str) -> Result<String, String> {
    api::decode::import_trade_items_json(input, || state::game_data().ok(), translate_wegame_line)
        .map_err(ApiError::into_json)
}

pub fn encode_build_json(request_json: &str) -> Result<String, String> {
    api::encode::encode_build_json(request_json, build_data, game_data, localize_input_text)
        .map_err(ApiError::into_json)
}

pub fn node_power_json(request_json: &str) -> Result<String, String> {
    state::cached_response("node_power", request_json, || {
        api::analysis::node_power_json(request_json, build_data, localize_input_text)
            .map_err(ApiError::into_json)
    })
}

pub fn optimize_variants_json(request_json: &str) -> Result<String, String> {
    state::cached_response("optimize_variants", request_json, || {
        api::analysis::optimize_variants_json(request_json, build_data, localize_input_text)
            .map_err(ApiError::into_json)
    })
}

pub fn build_affinity_tags_json(request_json: &str) -> Result<String, String> {
    state::cached_response("build_affinity_tags", request_json, || {
        api::analysis::build_affinity_tags_json(request_json, build_data, localize_input_text)
            .map_err(ApiError::into_json)
    })
}

pub fn attribution_json(request_json: &str) -> Result<String, String> {
    state::cached_response("attribution", request_json, || {
        api::analysis::attribution_json(request_json, build_data, localize_input_text)
            .map_err(ApiError::into_json)
    })
}

pub fn line_usage_json(request_json: &str) -> Result<String, String> {
    state::cached_response("line_usage", request_json, || {
        api::usage::line_usage_json(request_json, build_data, localize_input_text)
            .map_err(ApiError::into_json)
    })
}

pub fn item_augment_info_json(text: &str) -> Result<String, String> {
    (|| {
        api::item_ops::item_augment_info_json(
            text,
            localize_input_text,
            &*build_data()?,
            &*game_data()?,
        )
    })()
    .map_err(ApiError::into_json)
}

pub fn rune_catalog_json(text: &str) -> Result<String, String> {
    (|| {
        api::item_ops::rune_catalog_json(text, localize_input_text, &*build_data()?, &*game_data()?)
    })()
    .map_err(ApiError::into_json)
}

pub fn reforge_runes_json(request: &str) -> Result<String, String> {
    api::item_ops::reforge_runes_json(request, localize_input_text, game_data, build_data)
        .map_err(ApiError::into_json)
}

pub fn item_crafting_catalog_json() -> Result<String, String> {
    game_data()
        .and_then(|game| api::item_ops::item_crafting_catalog_json(&game))
        .map_err(ApiError::into_json)
}

pub fn normalize_item_draft_json(text: &str) -> Result<String, String> {
    api::item_ops::normalize_item_draft_json(text, localize_input_text, build_data)
        .map_err(ApiError::into_json)
}

pub fn unique_catalog_json() -> Result<String, String> {
    (|| api::item_ops::unique_catalog_json(&*build_data()?, &*game_data()?))()
        .map_err(ApiError::into_json)
}

pub fn unique_item_draft_json(request: &str) -> Result<String, String> {
    api::item_ops::unique_item_draft_json(request, game_data, build_data)
        .map_err(ApiError::into_json)
}

pub fn support_groups_compatible_json(input: &str) -> Result<String, String> {
    api::item_ops::support_groups_compatible_json(input, build_data).map_err(ApiError::into_json)
}

pub fn preview_tree_edit_json(input: &str) -> Result<String, String> {
    api::tree::preview_tree_edit_json(input, build_data, game_data, localize_input_text)
        .map_err(ApiError::into_json)
}

pub fn plan_json(request_json: &str) -> Result<String, String> {
    api::planner::plan_json_with_data(
        request_json,
        build_data,
        || Ok(state::game_data().ok()),
        localize_input_text,
    )
    .map_err(ApiError::into_json)
}

#[cfg(test)]
mod api_error_tests {
    use super::*;

    fn parse_api_error(raw: String) -> serde_json::Value {
        let value: serde_json::Value =
            serde_json::from_str(&raw).expect("error must be valid ApiError JSON");
        let message = value["message"].as_str().expect("ApiError message string");
        assert!(
            serde_json::from_str::<serde_json::Value>(message).is_err(),
            "ApiError message must not contain nested JSON: {raw}"
        );
        value
    }

    #[test]
    fn endpoints_return_single_wrapped_api_error_json() {
        let bad_calc = parse_api_error(calculate_build_json("{not json").unwrap_err());
        assert_eq!(bad_calc["code"], "bad_request");

        let bad_plan = parse_api_error(plan_json("{not json").unwrap_err());
        assert_eq!(bad_plan["code"], "bad_request");

        let bad_lines = parse_api_error(translate_lines_json("zh-CN", "{}").unwrap_err());
        assert_eq!(bad_lines["code"], "bad_request");

        let bad_kind = parse_api_error(game_name("zh-CN", "unknown_kind", "key").unwrap_err());
        assert_eq!(bad_kind["code"], "bad_request");

        let bad_trade_json = parse_api_error(import_trade_items_json("{not json").unwrap_err());
        assert_eq!(bad_trade_json["code"], "bad_request");

        let too_many_trade = serde_json::to_string(&vec![serde_json::json!({}); 101]).unwrap();
        let bad_trade_limit =
            parse_api_error(import_trade_items_json(&too_many_trade).unwrap_err());
        assert_eq!(bad_trade_limit["code"], "bad_request");
        assert!(
            bad_trade_limit["message"]
                .as_str()
                .unwrap()
                .contains("100 trade items")
        );

        let internal = parse_api_error(ApiError::from("serialize: boom".to_string()).into_json());
        assert_eq!(internal["code"], "internal");
        assert_eq!(internal["message"], "serialize: boom");
        assert!(internal.get("slot").is_none());

        // Fresh thread guarantees uninitialized thread-local data even under --test-threads=1.
        let (minion_err, party_err) = std::thread::spawn(|| {
            (
                minion_catalog_json().unwrap_err(),
                import_party_member_json("invalid").unwrap_err(),
            )
        })
        .join()
        .unwrap();
        assert_eq!(parse_api_error(minion_err)["code"], "not_initialized");
        assert_eq!(parse_api_error(party_err)["code"], "not_initialized");
    }
}

#[cfg(all(feature = "test-real-data", not(test)))]
#[doc(hidden)]
pub mod real_data {
    pub use super::catalog::real_data as catalog;
    pub use super::edit_session::real_data as edit_session;

    pub use super::real_localize as localize;
}

#[cfg(all(feature = "test-real-data", not(test)))]
#[doc(hidden)]
#[path = "../../tests/real_data/localize.rs"]
pub mod real_localize;
