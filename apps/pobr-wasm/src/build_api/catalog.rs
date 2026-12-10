//! Thin adapter over [`pobr_build::api::catalog`].

use pobr_build::api::catalog as api_catalog;
#[cfg(all(feature = "test-real-data", not(test)))]
use pobr_build::api::catalog::gem_catalog_entries;

use super::ApiError;
use crate::{locales, state};

pub fn display_catalog_json() -> Result<String, String> {
    api_catalog::display_catalog_json().map_err(ApiError::into_json)
}

pub fn classify_item_lines_json(text: &str) -> Result<String, String> {
    // Oversized text skips normalization; the shared API rejects it.
    let normalized = (text.len() <= pobr_item::augments::MAX_ITEM_BYTES)
        .then(|| locales::with_session(|session| session.normalize_input(text)))
        .flatten();
    api_catalog::classify_item_lines_json(
        normalized
            .as_ref()
            .map_or(text, |input| input.text.as_str()),
        normalized.as_ref().map(|input| input.line_spans.as_slice()),
        state::tier_index,
        state::base_item_tags,
        state::special_affix_ids,
        state::catalyst_display_data,
    )
    .map_err(ApiError::into_json)
}

pub fn gem_catalog_json() -> Result<String, String> {
    api_catalog::gem_catalog_json(
        || state::build_data().map_err(ApiError::not_initialized),
        || state::game_data().map_err(ApiError::from),
    )
    .map_err(ApiError::into_json)
}

pub fn translate_lines_json(lang: &str, lines_json: &str) -> Result<String, String> {
    api_catalog::translate_lines_json(lines_json, || locales::line_renderer(lang))
        .map_err(ApiError::into_json)
}

pub fn translate_lines_detailed_json(lang: &str, lines_json: &str) -> Result<String, String> {
    api_catalog::translate_lines_detailed_json(lines_json, || locales::line_renderer(lang))
        .map_err(ApiError::into_json)
}

pub fn parse_localized_lines_json(lang: &str, lines_json: &str) -> Result<String, String> {
    api_catalog::parse_localized_lines_json(lines_json, || locales::line_parser(lang))
        .map_err(ApiError::into_json)
}

pub fn available_locales_json() -> Result<String, String> {
    api_catalog::available_locales_json(&locales::available_locales()).map_err(ApiError::into_json)
}

pub fn game_name(lang: &str, kind: &str, key: &str) -> Result<Option<String>, String> {
    api_catalog::game_name(kind, |kind| locales::game_name(lang, kind, key))
        .map_err(ApiError::into_json)
}

pub fn minion_catalog_json() -> Result<String, String> {
    api_catalog::minion_catalog_json(|| state::build_data().map_err(ApiError::not_initialized))
        .map_err(ApiError::into_json)
}

#[cfg(all(feature = "test-real-data", not(test)))]
#[path = "../../tests/real_data/catalog.rs"]
pub mod real_data;
