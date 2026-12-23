//! Read-only Web catalog projections, unified display localization, and
//! passive-tree connectivity JSON endpoints backed by `GameData` + `BuildData`.

use std::rc::Rc;

use pobr_gamedata::GameData;
use serde_json::Value;

use super::ApiError;
use super::catalog::gem_catalog_entries;
use super::item_ops::item_crafting_catalog_json;
use crate::BuildData;
use crate::locale::{LocaleSession, SOURCE_LANGUAGE};
use crate::web_data::{
    DisplayLocalizer, GameDisplayName, GameNameRequest, LocalizedText, NativeDisplayTexts,
    ReconcileJewelAllocationRequest, TreeConnectivityRequest, WebDataError,
    apply_native_craft_base_names, apply_native_gem_names, check_tree_connectivity, class_names,
    config_options, enemy_presets, gem_descriptions, jewel_bases, load_native_display_catalogs,
    passive_tree, passive_tree_meta, reconcile_jewel_allocation,
    trade_catalog_json as build_trade_catalog_json,
};

/// Host-owned cache for native display catalogs and the derived display localizer.
#[derive(Default)]
pub struct WebDataCache {
    native_catalogs: Option<Rc<Vec<NativeDisplayTexts>>>,
    display_localizer: Option<Rc<DisplayLocalizer>>,
}

impl WebDataCache {
    /// Drops cached native display catalogs and localizer indexes on data re-init.
    pub fn clear(&mut self) {
        self.native_catalogs = None;
        self.display_localizer = None;
    }

    pub fn native_catalogs_web_err(
        &mut self,
        game: &GameData,
    ) -> Result<Rc<Vec<NativeDisplayTexts>>, WebDataError> {
        if let Some(cached) = self.native_catalogs.clone() {
            return Ok(cached);
        }
        let loaded = Rc::new(load_native_display_catalogs(game)?);
        self.native_catalogs = Some(Rc::clone(&loaded));
        Ok(loaded)
    }

    pub fn native_catalogs(
        &mut self,
        game: &GameData,
    ) -> Result<Rc<Vec<NativeDisplayTexts>>, ApiError> {
        self.native_catalogs_web_err(game)
            .map_err(map_web_data_error)
    }

    pub fn display_localizer(
        &mut self,
        game: &GameData,
        data: &BuildData,
    ) -> Result<Rc<DisplayLocalizer>, ApiError> {
        if let Some(cached) = self.display_localizer.clone() {
            return Ok(cached);
        }
        let catalogs = self.native_catalogs(game)?;
        // Use the unmerged base gem catalog names so `GameTextLocalizer` matches the
        // exact alias set previously assembled in JS (`loadDisplayLocalizer`).
        let zh_names = game.base_item_names("zh-TW").unwrap_or_default();
        let cn_names = game.base_item_names("zh-CN").unwrap_or_default();
        let gem_names: Vec<GameDisplayName> = gem_catalog_entries(data, &zh_names, &cn_names)
            .into_iter()
            .map(|entry| GameDisplayName {
                name: entry.name,
                name_zh_cn: entry.name_zh_cn,
                name_zh_tw: entry.name_zh_tw,
            })
            .collect();
        let localizer = DisplayLocalizer::load_with_catalogs(game, (*catalogs).clone(), gem_names)
            .map_err(map_web_data_error)?;
        let rc = Rc::new(localizer);
        self.display_localizer = Some(Rc::clone(&rc));
        Ok(rc)
    }
}

pub fn map_web_data_error(err: WebDataError) -> ApiError {
    match err {
        WebDataError::Data(load_err) => ApiError::from(load_err),
        WebDataError::TreeUnavailable(version) => ApiError::unsupported_tree(&version),
        WebDataError::InvalidSidecar(message) => ApiError::from(message),
    }
}

fn to_json<T: serde::Serialize>(value: &T) -> Result<String, ApiError> {
    serde_json::to_string(value).map_err(|e| ApiError::from(e.to_string()))
}

/// Returns the staged `overlay/trade_catalog.json` document as a validated JSON string.
pub fn trade_catalog_json(game: &GameData) -> Result<String, ApiError> {
    build_trade_catalog_json(game).map_err(map_web_data_error)
}

/// Returns all `Jewel` base items (`[{name, drop_level, tags, implicits}]`).
pub fn jewel_bases_json(game: &GameData) -> Result<String, ApiError> {
    let bases = jewel_bases(game).map_err(map_web_data_error)?;
    to_json(&bases)
}

/// Returns the in-memory `Pale Sovereign's Demand` Affinity catalog (`tiers`, `types`, `entries`)
/// without initializing the lazy stat-description equipment tag index.
pub fn affinity_catalog_json(data: &BuildData) -> Result<String, ApiError> {
    let tier_rank = |tier: &str| {
        data.affinity_tiers
            .iter()
            .position(|t| t.id == tier)
            .unwrap_or(usize::MAX)
    };
    let mut entries: Vec<_> = data.affinities.values().cloned().collect();
    entries.sort_by(|a, b| {
        tier_rank(&a.tier)
            .cmp(&tier_rank(&b.tier))
            .then_with(|| a.key.cmp(&b.key))
            .then_with(|| a.id.cmp(&b.id))
    });
    let catalog = pobr_data::catalog::jewel_tables::AffinityTablesDef {
        tiers: data.affinity_tiers.clone(),
        types: data.affinity_types.clone(),
        entries,
    };
    to_json(&catalog)
}

/// Projects the passive tree for `tree_version`.
pub fn passive_tree_json(
    game: &GameData,
    build: &BuildData,
    tree_version: &str,
) -> Result<String, ApiError> {
    let req = (!tree_version.trim().is_empty()).then_some(tree_version);
    let nodes = passive_tree(game, build, req).map_err(map_web_data_error)?;
    to_json(&nodes)
}

/// Returns `base/passive_tree_meta.json`.
pub fn passive_tree_meta_json(game: &GameData) -> Result<String, ApiError> {
    let meta = passive_tree_meta(game).map_err(map_web_data_error)?;
    to_json(&meta)
}

/// Returns the options used for this patch in the pack's display order.
pub fn config_options_json(game: &GameData) -> Result<String, ApiError> {
    let options = config_options(game).map_err(map_web_data_error)?;
    to_json(&options)
}

/// Returns `base/enemy_presets.json`, or `"null"` when absent from the snapshot.
pub fn enemy_presets_json(game: &GameData) -> Result<String, ApiError> {
    let presets = enemy_presets(game).map_err(map_web_data_error)?;
    to_json(&presets)
}

/// Returns merged class/ascendancy display names (`i18n/zh-CN/classes.json` +
/// native `display_texts.json` scopes).
pub fn class_names_json(game: &GameData, cache: &mut WebDataCache) -> Result<String, ApiError> {
    let catalogs = cache.native_catalogs(game)?;
    let names = class_names(game, &catalogs).map_err(map_web_data_error)?;
    to_json(&names)
}

/// Returns the compact gem-description lookup index, or `"null"` when
/// `overlay/gem_descriptions.json` is absent from the snapshot.
pub fn gem_descriptions_json(
    game: &GameData,
    build: &BuildData,
    cache: &mut WebDataCache,
) -> Result<String, ApiError> {
    let index = gem_descriptions(game, build, || {
        cache.native_catalogs_web_err(game).map(|rc| (*rc).clone())
    })
    .map_err(map_web_data_error)?;
    to_json(&index)
}

/// Returns the gem catalog with native `BaseItemTypes.Name` display names applied.
pub fn localized_gem_catalog_json(
    game: &GameData,
    build: &BuildData,
    cache: &mut WebDataCache,
) -> Result<String, ApiError> {
    let raw = super::catalog::gem_catalog_json(|| Ok(build), || Ok(game))?;
    let catalogs = cache.native_catalogs(game)?;
    if catalogs.is_empty() || build.skill_gems.is_empty() {
        return Ok(raw);
    }
    let mut entries: Vec<Value> = serde_json::from_slice(raw.as_bytes())
        .map_err(|e| ApiError::from(format!("parse gem catalog: {e}")))?;
    apply_native_gem_names(&mut entries, build, &catalogs);
    to_json(&entries)
}

/// Returns the item-crafting catalog with native `BaseItemTypes.Name` display
/// names merged into `bases[].display_names`.
pub fn localized_item_crafting_catalog_json(
    game: &GameData,
    cache: &mut WebDataCache,
) -> Result<String, ApiError> {
    let raw = item_crafting_catalog_json(game)?;
    let catalogs = cache.native_catalogs(game)?;
    if catalogs.is_empty() {
        return Ok(raw);
    }
    let mut value: Value = serde_json::from_slice(raw.as_bytes())
        .map_err(|e| ApiError::from(format!("parse item crafting catalog: {e}")))?;
    apply_native_craft_base_names(&mut value, &catalogs);
    to_json(&value)
}

/// Localizes English mod/display lines using the pack's template renderer,
/// native `display_texts.json` literals, proper-name index, and mention extraction.
pub fn localize_lines_detailed_json<D, G>(
    lang: &str,
    lines_json: &str,
    get_game: impl FnOnce() -> Result<G, ApiError>,
    get_data: impl FnOnce() -> Result<D, ApiError>,
    cache: &mut WebDataCache,
    with_session: impl FnOnce(
        &dyn Fn(&mut LocaleSession) -> Vec<LocalizedText>,
    ) -> Option<Vec<LocalizedText>>,
) -> Result<String, ApiError>
where
    D: std::ops::Deref<Target = BuildData>,
    G: std::ops::Deref<Target = GameData>,
{
    let lines: Vec<String> = serde_json::from_slice(lines_json.as_bytes())
        .map_err(|e| ApiError::bad_request(format!("parse lines: {e}")))?;
    let game = get_game()?;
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
    let data = get_data()?;
    let localizer = cache.display_localizer(&game, &data)?;
    let out = with_session(&|session| localizer.localize_lines_detailed(session, &lines, lang))
        .ok_or_else(|| ApiError::not_initialized("game data not initialized"))?;
    to_json(&out)
}

/// Localizes id-scoped game name requests (`passive`, `base`, `itemClass`,
/// `monster`), falling back to line localization only where unowned or where a
/// supplement yields to an official text translation.
pub fn localize_names_detailed_json<D, G>(
    lang: &str,
    requests_json: &str,
    get_game: impl FnOnce() -> Result<G, ApiError>,
    get_data: impl FnOnce() -> Result<D, ApiError>,
    cache: &mut WebDataCache,
    with_session: impl FnOnce(
        &dyn Fn(&mut LocaleSession) -> Vec<LocalizedText>,
    ) -> Option<Vec<LocalizedText>>,
) -> Result<String, ApiError>
where
    D: std::ops::Deref<Target = BuildData>,
    G: std::ops::Deref<Target = GameData>,
{
    let requests: Vec<GameNameRequest> = serde_json::from_slice(requests_json.as_bytes())
        .map_err(|e| ApiError::bad_request(format!("parse name requests: {e}")))?;
    let game = get_game()?;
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
    let data = get_data()?;
    let localizer = cache.display_localizer(&game, &data)?;
    let out = with_session(&|session| localizer.localize_names_detailed(session, &requests, lang))
        .ok_or_else(|| ApiError::not_initialized("game data not initialized"))?;
    to_json(&out)
}

/// Reconciles retained passive allocations after changing jewels.
pub fn reconcile_jewel_allocation_json<D>(
    request_json: &str,
    get_data: impl FnOnce() -> Result<D, ApiError>,
) -> Result<String, ApiError>
where
    D: std::ops::Deref<Target = BuildData>,
{
    let req: ReconcileJewelAllocationRequest = serde_json::from_slice(request_json.as_bytes())
        .map_err(|e| ApiError::bad_request(format!("parse reconcile request: {e}")))?;
    let build = get_data()?;
    let res = reconcile_jewel_allocation(&build, &req).map_err(map_web_data_error)?;
    to_json(&res)
}

/// Checks passive-tree connectivity and returns radius-free nodes accessible
/// from connected jewel sockets.
pub fn check_tree_connectivity_json<D>(
    request_json: &str,
    get_data: impl FnOnce() -> Result<D, ApiError>,
) -> Result<String, ApiError>
where
    D: std::ops::Deref<Target = BuildData>,
{
    let req: TreeConnectivityRequest = serde_json::from_slice(request_json.as_bytes())
        .map_err(|e| ApiError::bad_request(format!("parse connectivity request: {e}")))?;
    let build = get_data()?;
    let res = check_tree_connectivity(&build, &req).map_err(map_web_data_error)?;
    to_json(&res)
}
