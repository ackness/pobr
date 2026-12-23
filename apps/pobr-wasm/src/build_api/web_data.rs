//! Thin adapter over [`pobr_build::api::web_data`], owning the thread-local
//! cache for native display catalogs and the derived display localizer.

use std::cell::RefCell;

use pobr_build::api::web_data::{self as api_web, WebDataCache};

use super::ApiError;
use crate::{locales, state};

thread_local! {
    static WEB_DATA_CACHE: RefCell<WebDataCache> = RefCell::new(WebDataCache::default());
}

/// Drops cached native display catalogs and localizer indexes on data re-init.
pub(crate) fn clear_web_data_caches() {
    WEB_DATA_CACHE.with_borrow_mut(WebDataCache::clear);
}

fn game_data() -> Result<std::rc::Rc<pobr_gamedata::GameData>, ApiError> {
    state::game_data().map_err(ApiError::not_initialized)
}

fn build_data() -> Result<std::rc::Rc<pobr_build::BuildData>, ApiError> {
    state::build_data().map_err(ApiError::not_initialized)
}

pub fn trade_catalog_json() -> Result<String, String> {
    game_data()
        .and_then(|game| api_web::trade_catalog_json(&game))
        .map_err(ApiError::into_json)
}

pub fn jewel_bases_json() -> Result<String, String> {
    game_data()
        .and_then(|game| api_web::jewel_bases_json(&game))
        .map_err(ApiError::into_json)
}

pub fn affinity_catalog_json() -> Result<String, String> {
    build_data()
        .and_then(|data| api_web::affinity_catalog_json(&data))
        .map_err(ApiError::into_json)
}

pub fn passive_tree_json(tree_version: &str) -> Result<String, String> {
    (|| api_web::passive_tree_json(&*game_data()?, &*build_data()?, tree_version))()
        .map_err(ApiError::into_json)
}

pub fn passive_tree_meta_json() -> Result<String, String> {
    game_data()
        .and_then(|game| api_web::passive_tree_meta_json(&game))
        .map_err(ApiError::into_json)
}

pub fn config_options_json() -> Result<String, String> {
    game_data()
        .and_then(|game| api_web::config_options_json(&game))
        .map_err(ApiError::into_json)
}

pub fn enemy_presets_json() -> Result<String, String> {
    game_data()
        .and_then(|game| api_web::enemy_presets_json(&game))
        .map_err(ApiError::into_json)
}

pub fn class_names_json() -> Result<String, String> {
    WEB_DATA_CACHE
        .with_borrow_mut(|cache| api_web::class_names_json(&*game_data()?, cache))
        .map_err(ApiError::into_json)
}

pub fn gem_descriptions_json() -> Result<String, String> {
    WEB_DATA_CACHE
        .with_borrow_mut(|cache| {
            api_web::gem_descriptions_json(&*game_data()?, &*build_data()?, cache)
        })
        .map_err(ApiError::into_json)
}

pub fn localized_gem_catalog_json() -> Result<String, String> {
    WEB_DATA_CACHE
        .with_borrow_mut(|cache| {
            api_web::localized_gem_catalog_json(&*game_data()?, &*build_data()?, cache)
        })
        .map_err(ApiError::into_json)
}

pub fn localized_item_crafting_catalog_json() -> Result<String, String> {
    WEB_DATA_CACHE
        .with_borrow_mut(|cache| {
            api_web::localized_item_crafting_catalog_json(&*game_data()?, cache)
        })
        .map_err(ApiError::into_json)
}

pub fn localize_lines_detailed_json(lang: &str, lines_json: &str) -> Result<String, String> {
    WEB_DATA_CACHE
        .with_borrow_mut(|cache| {
            api_web::localize_lines_detailed_json(
                lang,
                lines_json,
                game_data,
                build_data,
                cache,
                |f| locales::with_session(f),
            )
        })
        .map_err(ApiError::into_json)
}

pub fn localize_names_detailed_json(lang: &str, requests_json: &str) -> Result<String, String> {
    WEB_DATA_CACHE
        .with_borrow_mut(|cache| {
            api_web::localize_names_detailed_json(
                lang,
                requests_json,
                game_data,
                build_data,
                cache,
                |f| locales::with_session(f),
            )
        })
        .map_err(ApiError::into_json)
}

pub fn reconcile_jewel_allocation_json(request_json: &str) -> Result<String, String> {
    api_web::reconcile_jewel_allocation_json(request_json, build_data).map_err(ApiError::into_json)
}

pub fn check_tree_connectivity_json(request_json: &str) -> Result<String, String> {
    api_web::check_tree_connectivity_json(request_json, build_data).map_err(ApiError::into_json)
}
