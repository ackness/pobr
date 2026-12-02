//! Read-only Web catalog projections, unified display localization, and
//! passive-tree connectivity queries backed by staged `GameData` + `BuildData`.
//!
//! All endpoints here follow the `build_api` contract: JSON in / JSON out,
//! errors encoded as single-wrapped [`ApiError`] JSON strings, no caching of
//! transient failures, and full invalidation through [`clear_web_data_caches`].

use std::cell::RefCell;
use std::rc::Rc;

use pobr_build::locale::SOURCE_LANGUAGE;
use pobr_build::web_data::{
    DisplayLocalizer, GameDisplayName, GameNameRequest, LocalizedText, NativeDisplayTexts,
    ReconcileJewelAllocationRequest, TreeConnectivityRequest, WebDataError,
    apply_native_craft_base_names, apply_native_gem_names, check_tree_connectivity, class_names,
    config_options, enemy_presets, gem_descriptions, jewel_bases, load_native_display_catalogs,
    passive_tree, passive_tree_meta, reconcile_jewel_allocation,
    trade_catalog_json as build_trade_catalog_json,
};
use serde::Deserialize;
use serde_json::Value;

use super::ApiError;
use crate::{locales, state};

#[derive(Default)]
struct WebDataCache {
    native_catalogs: Option<Rc<Vec<NativeDisplayTexts>>>,
    display_localizer: Option<Rc<DisplayLocalizer>>,
}

thread_local! {
    static WEB_DATA_CACHE: RefCell<WebDataCache> = RefCell::new(WebDataCache::default());
}

/// Drops cached native display catalogs and localizer indexes on data re-init.
pub(crate) fn clear_web_data_caches() {
    WEB_DATA_CACHE.with_borrow_mut(|cache| {
        cache.native_catalogs = None;
        cache.display_localizer = None;
    });
}

fn map_web_data_error(err: WebDataError) -> ApiError {
    match err {
        WebDataError::Data(load_err) => ApiError::from(load_err),
        WebDataError::TreeUnavailable(version) => ApiError::bad_request(format!(
            "Passive tree {version} is unavailable in the loaded data."
        )),
        WebDataError::InvalidSidecar(message) => ApiError::from(message),
    }
}

fn to_json<T: serde::Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string(value).map_err(|e| ApiError::from(e.to_string()).into_json())
}

fn native_catalogs_web_err(
    game: &pobr_gamedata::GameData,
) -> Result<Rc<Vec<NativeDisplayTexts>>, WebDataError> {
    if let Some(cached) = WEB_DATA_CACHE.with_borrow(|c| c.native_catalogs.clone()) {
        return Ok(cached);
    }
    let loaded = Rc::new(load_native_display_catalogs(game)?);
    WEB_DATA_CACHE.with_borrow_mut(|c| {
        c.native_catalogs = Some(Rc::clone(&loaded));
    });
    Ok(loaded)
}

fn native_catalogs(
    game: &pobr_gamedata::GameData,
) -> Result<Rc<Vec<NativeDisplayTexts>>, ApiError> {
    native_catalogs_web_err(game).map_err(map_web_data_error)
}

#[derive(Deserialize)]
struct RawGemDisplayName {
    name: String,
    #[serde(default)]
    name_zh_cn: Option<String>,
    #[serde(default)]
    name_zh_tw: Option<String>,
}

fn display_localizer(game: &pobr_gamedata::GameData) -> Result<Rc<DisplayLocalizer>, String> {
    if let Some(cached) = WEB_DATA_CACHE.with_borrow(|c| c.display_localizer.clone()) {
        return Ok(cached);
    }
    let catalogs = native_catalogs(game).map_err(ApiError::into_json)?;
    // Use the unmerged base gem catalog names so `GameTextLocalizer` matches the
    // exact alias set previously assembled in JS (`loadDisplayLocalizer`).
    let raw_gems_json = crate::build_api::gem_catalog_json()?;
    let raw_gems: Vec<RawGemDisplayName> = serde_json::from_str(&raw_gems_json)
        .map_err(|e| ApiError::from(format!("parse gem catalog: {e}")).into_json())?;
    let gem_names: Vec<GameDisplayName> = raw_gems
        .into_iter()
        .map(|entry| GameDisplayName {
            name: entry.name,
            name_zh_cn: entry.name_zh_cn,
            name_zh_tw: entry.name_zh_tw,
        })
        .collect();
    let localizer = DisplayLocalizer::load_with_catalogs(game, (*catalogs).clone(), gem_names)
        .map_err(|e| map_web_data_error(e).into_json())?;
    let rc = Rc::new(localizer);
    WEB_DATA_CACHE.with_borrow_mut(|c| {
        c.display_localizer = Some(Rc::clone(&rc));
    });
    Ok(rc)
}

/// Returns the staged `overlay/trade_catalog.json` document as a validated JSON string.
pub fn trade_catalog_json() -> Result<String, String> {
    let game = state::game_data().map_err(|e| ApiError::not_initialized(e).into_json())?;
    build_trade_catalog_json(&game).map_err(|e| map_web_data_error(e).into_json())
}

/// Returns all `Jewel` base items (`[{name, drop_level, tags, implicits}]`).
pub fn jewel_bases_json() -> Result<String, String> {
    let game = state::game_data().map_err(|e| ApiError::not_initialized(e).into_json())?;
    let bases = jewel_bases(&game).map_err(|e| map_web_data_error(e).into_json())?;
    to_json(&bases)
}

/// Projects the passive tree for `tree_version` (empty / `"Default"` / current
/// version label -> active tree; historical labels -> `versioned_passive_nodes`).
pub fn passive_tree_json(tree_version: &str) -> Result<String, String> {
    let game = state::game_data().map_err(|e| ApiError::not_initialized(e).into_json())?;
    let build = state::build_data().map_err(|e| ApiError::not_initialized(e).into_json())?;
    let req = (!tree_version.trim().is_empty()).then_some(tree_version);
    let nodes = passive_tree(&game, &build, req).map_err(|e| map_web_data_error(e).into_json())?;
    to_json(&nodes)
}

/// Returns `base/passive_tree_meta.json`.
pub fn passive_tree_meta_json() -> Result<String, String> {
    let game = state::game_data().map_err(|e| ApiError::not_initialized(e).into_json())?;
    let meta = passive_tree_meta(&game).map_err(|e| map_web_data_error(e).into_json())?;
    to_json(&meta)
}

/// Returns `overlay/config_options.json`'s raw `options` array in pack order.
pub fn config_options_json() -> Result<String, String> {
    let game = state::game_data().map_err(|e| ApiError::not_initialized(e).into_json())?;
    let options = config_options(&game).map_err(|e| map_web_data_error(e).into_json())?;
    to_json(&options)
}

/// Returns `base/enemy_presets.json`, or `"null"` when absent from the snapshot.
pub fn enemy_presets_json() -> Result<String, String> {
    let game = state::game_data().map_err(|e| ApiError::not_initialized(e).into_json())?;
    let presets = enemy_presets(&game).map_err(|e| map_web_data_error(e).into_json())?;
    to_json(&presets)
}

/// Returns merged class/ascendancy display names (`i18n/zh-CN/classes.json` +
/// native `display_texts.json` scopes).
pub fn class_names_json() -> Result<String, String> {
    let game = state::game_data().map_err(|e| ApiError::not_initialized(e).into_json())?;
    let catalogs = native_catalogs(&game).map_err(ApiError::into_json)?;
    let names = class_names(&game, &catalogs).map_err(|e| map_web_data_error(e).into_json())?;
    to_json(&names)
}

/// Returns the compact gem-description lookup index, or `"null"` when
/// `overlay/gem_descriptions.json` is absent from the snapshot.
pub fn gem_descriptions_json() -> Result<String, String> {
    let game = state::game_data().map_err(|e| ApiError::not_initialized(e).into_json())?;
    let build = state::build_data().map_err(|e| ApiError::not_initialized(e).into_json())?;
    let index = gem_descriptions(&game, &build, || {
        native_catalogs_web_err(&game).map(|rc| (*rc).clone())
    })
    .map_err(|e| map_web_data_error(e).into_json())?;
    to_json(&index)
}

/// Returns the gem catalog with native `BaseItemTypes.Name` display names applied.
pub fn localized_gem_catalog_json() -> Result<String, String> {
    let game = state::game_data().map_err(|e| ApiError::not_initialized(e).into_json())?;
    let build = state::build_data().map_err(|e| ApiError::not_initialized(e).into_json())?;
    let raw = crate::build_api::gem_catalog_json()?;
    let catalogs = native_catalogs(&game).map_err(ApiError::into_json)?;
    if catalogs.is_empty() || build.skill_gems.is_empty() {
        return Ok(raw);
    }
    let mut entries: Vec<Value> = serde_json::from_str(&raw)
        .map_err(|e| ApiError::from(format!("parse gem catalog: {e}")).into_json())?;
    apply_native_gem_names(&mut entries, &build, &catalogs);
    to_json(&entries)
}

/// Returns the item-crafting catalog with native `BaseItemTypes.Name` display
/// names merged into `bases[].display_names`.
pub fn localized_item_crafting_catalog_json() -> Result<String, String> {
    let game = state::game_data().map_err(|e| ApiError::not_initialized(e).into_json())?;
    let raw = crate::build_api::item_crafting_catalog_json()?;
    let catalogs = native_catalogs(&game).map_err(ApiError::into_json)?;
    if catalogs.is_empty() {
        return Ok(raw);
    }
    let mut value: Value = serde_json::from_str(&raw)
        .map_err(|e| ApiError::from(format!("parse item crafting catalog: {e}")).into_json())?;
    apply_native_craft_base_names(&mut value, &catalogs);
    to_json(&value)
}

/// Localizes English mod/display lines using the pack's template renderer,
/// native `display_texts.json` literals, proper-name index, and mention extraction.
pub fn localize_lines_detailed_json(lang: &str, lines_json: &str) -> Result<String, String> {
    let lines: Vec<String> = serde_json::from_str(lines_json)
        .map_err(|e| ApiError::bad_request(format!("parse lines: {e}")).into_json())?;
    let game = state::game_data().map_err(|e| ApiError::not_initialized(e).into_json())?;
    if lang == SOURCE_LANGUAGE || lines.is_empty() {
        let plain: Vec<LocalizedText> = lines
            .into_iter()
            .map(|text| LocalizedText {
                text,
                origin: None,
                script_convert: false,
                mentions: Vec::new(),
            })
            .collect();
        return to_json(&plain);
    }
    let localizer = display_localizer(&game)?;
    let out =
        locales::with_session(|session| localizer.localize_lines_detailed(session, &lines, lang))
            .ok_or_else(|| {
            ApiError::not_initialized("game data not initialized".to_string()).into_json()
        })?;
    to_json(&out)
}

/// Localizes id-scoped game name requests (`passive`, `base`, `itemClass`,
/// `monster`), falling back to line localization only where unowned or where a
/// supplement yields to an official text translation.
pub fn localize_names_detailed_json(lang: &str, requests_json: &str) -> Result<String, String> {
    let requests: Vec<GameNameRequest> = serde_json::from_str(requests_json)
        .map_err(|e| ApiError::bad_request(format!("parse name requests: {e}")).into_json())?;
    let game = state::game_data().map_err(|e| ApiError::not_initialized(e).into_json())?;
    if lang == SOURCE_LANGUAGE || requests.is_empty() {
        let plain: Vec<LocalizedText> = requests
            .into_iter()
            .map(|req| LocalizedText {
                text: req.name().to_string(),
                origin: None,
                script_convert: false,
                mentions: Vec::new(),
            })
            .collect();
        return to_json(&plain);
    }
    let localizer = display_localizer(&game)?;
    let out = locales::with_session(|session| {
        localizer.localize_names_detailed(session, &requests, lang)
    })
    .ok_or_else(|| {
        ApiError::not_initialized("game data not initialized".to_string()).into_json()
    })?;
    to_json(&out)
}

/// Reconciles retained passive allocations after changing jewels.
pub fn reconcile_jewel_allocation_json(request_json: &str) -> Result<String, String> {
    let req: ReconcileJewelAllocationRequest = serde_json::from_str(request_json)
        .map_err(|e| ApiError::bad_request(format!("parse reconcile request: {e}")).into_json())?;
    let build = state::build_data().map_err(|e| ApiError::not_initialized(e).into_json())?;
    let res =
        reconcile_jewel_allocation(&build, &req).map_err(|e| map_web_data_error(e).into_json())?;
    to_json(&res)
}

/// Checks passive-tree connectivity and returns radius-free nodes accessible
/// from connected jewel sockets.
pub fn check_tree_connectivity_json(request_json: &str) -> Result<String, String> {
    let req: TreeConnectivityRequest = serde_json::from_str(request_json).map_err(|e| {
        ApiError::bad_request(format!("parse connectivity request: {e}")).into_json()
    })?;
    let build = state::build_data().map_err(|e| ApiError::not_initialized(e).into_json())?;
    let res =
        check_tree_connectivity(&build, &req).map_err(|e| map_web_data_error(e).into_json())?;
    to_json(&res)
}
