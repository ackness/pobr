//! pobr-wasm: the Web/WASM API (calculation / localized line / build contracts).
//!
//! Core capabilities are wrapped as pure Rust functions taking/returning
//! either JSON strings or plain strings. Under the default features,
//! **wasm-bindgen is not pulled in**, so the host can `cargo build` /
//! `cargo test` directly without a wasm toolchain.
//!
//! When the `wasm` feature is enabled, the [`wasm`] module additionally
//! exposes same-named wrappers via `#[wasm_bindgen]`, bridging to JS.
//!
//! Web frontend contract: `web/` only consumes this crate's
//! JSON shapes — [`decode_build_json`] / [`calculate_build_json`] /
//! [`attribution_json`] and the data-initialization entry points ([`state`]).
//! The shapes are pinned by `tests/contract_golden.rs`.

pub mod build_api;
pub mod locales;
pub mod session;
pub mod state;

pub use build_api::{
    affinity_catalog_json, check_tree_connectivity_json, class_names_json, config_options_json,
    enemy_presets_json, gem_descriptions_json, jewel_bases_json, localize_lines_detailed_json,
    localize_names_detailed_json, localized_gem_catalog_json, localized_item_crafting_catalog_json,
    passive_tree_json, passive_tree_meta_json, preview_tree_edit_json,
    reconcile_jewel_allocation_json, support_groups_compatible_json, trade_catalog_json,
};
pub use build_api::{
    attribution_json, available_locales_json, breakdown_descriptors_json, build_affinity_tags_json,
    calculate_build_json, classify_item_lines_json, data_info_json, decode_build_file_json,
    decode_build_json, decode_build_loadout_json, display_catalog_json, encode_build_file_json,
    encode_build_json, game_name, gem_catalog_json, import_party_member_json,
    import_trade_items_json, item_augment_info_json, item_crafting_catalog_json, line_usage_json,
    manage_loadout_json, minion_catalog_json, node_power_json, normalize_item_draft_json,
    optimize_variants_json, parse_localized_lines_json, plan_json, reforge_runes_json,
    rune_catalog_json, skill_metrics_json, translate_lines_detailed_json, translate_lines_json,
    unique_catalog_json, unique_item_draft_json,
};
pub use session::calculate_json;
pub use state::{
    init_data_from_dir, init_staged_data, init_staged_data_verified, is_data_ready,
    stage_data_bytes, stage_data_file,
};

/// The JSON contract version. **Any** breaking change to a response or
/// request shape must bump this by 1, kept in sync with
/// `EXPECTED_SCHEMA_VERSION` in `web/src/api/types.ts`. The frontend
/// compares them at boot (see [`wasm::schema_version`]); a mismatch prompts
/// a hard refresh — closing the door on "stale frontend cache + new wasm
/// assets" silently breaking.
pub const SCHEMA_VERSION: u32 = 30;

/// wasm-bindgen bindings: compiled only under the `wasm` feature, exposing
/// functions with the same names as the host API to JS.
#[cfg(feature = "wasm")]
pub mod wasm {
    use wasm_bindgen::prelude::*;

    /// JS entry point: `schemaVersion() -> number` (the JSON contract version, for the boot handshake).
    #[wasm_bindgen(js_name = schemaVersion)]
    pub fn schema_version() -> u32 {
        crate::SCHEMA_VERSION
    }

    /// JS entry point: `dataInfo() -> string` (loaded data, tree label and locales).
    #[wasm_bindgen(js_name = dataInfo)]
    pub fn data_info() -> Result<String, JsError> {
        crate::data_info_json().map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `calculateJson(inputJson) -> string` (minimal scalar input plus modifier text).
    #[wasm_bindgen(js_name = calculateJson)]
    pub fn calculate_json(input_json: &str) -> Result<String, JsError> {
        crate::session::calculate_json(input_json).map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `stageDataFile(path, content)` — injects data files one at a time (from JS fetch results).
    #[wasm_bindgen(js_name = stageDataFile)]
    pub fn stage_data_file(path: &str, content: &str) {
        crate::state::stage_data_file(path, content);
    }

    /// JS entry point: `stageDataBytes(path, bytes)` — like `stageDataFile`, from a
    /// `Uint8Array` (no string decoding on the way in).
    #[wasm_bindgen(js_name = stageDataBytes)]
    pub fn stage_data_bytes(path: &str, bytes: Vec<u8>) {
        crate::state::stage_data_bytes(path, bytes);
    }

    /// JS entry point: `initStagedData()` — builds game data from the
    /// injected files (a one-time step, zero I/O afterward).
    #[wasm_bindgen(js_name = initStagedData)]
    pub fn init_staged_data() -> Result<(), JsError> {
        crate::state::init_staged_data().map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `initStagedDataVerified()` — `initStagedData` for a caller that
    /// has already compared every file the manifest lists with its SHA-256 digest.
    #[wasm_bindgen(js_name = initStagedDataVerified)]
    pub fn init_staged_data_verified() -> Result<(), JsError> {
        crate::state::init_staged_data_verified().map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `isDataReady() -> bool`.
    #[wasm_bindgen(js_name = isDataReady)]
    pub fn is_data_ready() -> bool {
        crate::state::is_data_ready()
    }

    /// JS entry point: `decodeBuildJson(pobCode) -> string` (structured build JSON).
    #[wasm_bindgen(js_name = decodeBuildJson)]
    pub fn decode_build_json(code: &str) -> Result<String, JsError> {
        crate::build_api::decode_build_json(code).map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `calculateBuildJson(requestJson) -> string` (the full display_catalog plus breakdown).
    #[wasm_bindgen(js_name = calculateBuildJson)]
    pub fn calculate_build_json(request_json: &str) -> Result<String, JsError> {
        crate::build_api::calculate_build_json(request_json).map_err(|err| JsError::new(&err))
    }

    #[wasm_bindgen(js_name = startBuildSessionJson)]
    pub fn start_build_session_json(request_json: &str) -> Result<String, JsError> {
        crate::build_api::start_build_session_json(request_json).map_err(|err| JsError::new(&err))
    }

    #[wasm_bindgen(js_name = applyBuildPatchJson)]
    pub fn apply_build_patch_json(revision: u32, patch_json: &str) -> Result<String, JsError> {
        crate::build_api::apply_build_patch_json(revision, patch_json)
            .map_err(|err| JsError::new(&err))
    }

    /// JS entry point: batch group compatibility for the editor and support planner.
    #[wasm_bindgen(js_name = supportGroupsCompatibleJson)]
    pub fn support_groups_compatible_json(input: &str) -> Result<String, JsError> {
        crate::support_groups_compatible_json(input).map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `breakdownDescriptorsJson() -> string` (the detail kind of every
    /// display stat; static, callable before data is loaded).
    #[wasm_bindgen(js_name = breakdownDescriptorsJson)]
    pub fn breakdown_descriptors_json() -> Result<String, JsError> {
        crate::build_api::breakdown_descriptors_json().map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `displayCatalogJson() -> string` (static display metadata).
    #[wasm_bindgen(js_name = displayCatalogJson)]
    pub fn display_catalog_json() -> Result<String, JsError> {
        crate::build_api::display_catalog_json().map_err(|err| JsError::new(&err))
    }

    #[wasm_bindgen(js_name = importPartyMemberJson)]
    pub fn import_party_member_json(code: &str) -> Result<String, JsError> {
        crate::build_api::import_party_member_json(code).map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `skillMetricsJson(requestJson) -> string` (independent active-effect metrics).
    #[wasm_bindgen(js_name = skillMetricsJson)]
    pub fn skill_metrics_json(request_json: &str) -> Result<String, JsError> {
        crate::build_api::skill_metrics_json(request_json).map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `encodeBuildJson(requestJson) -> string` (edit state -> a PoB2 share code).
    #[wasm_bindgen(js_name = encodeBuildJson)]
    pub fn encode_build_json(request_json: &str) -> Result<String, JsError> {
        crate::build_api::encode_build_json(request_json).map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `attributionJson(requestJson) -> string` (source-contribution attribution).
    #[wasm_bindgen(js_name = attributionJson)]
    pub fn attribution_json(request_json: &str) -> Result<String, JsError> {
        crate::build_api::attribution_json(request_json).map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `lineUsageJson(requestJson) -> string` (what the
    /// calculation does with each line of the build; costs more than a calculation).
    #[wasm_bindgen(js_name = lineUsageJson)]
    pub fn line_usage_json(request_json: &str) -> Result<String, JsError> {
        crate::build_api::line_usage_json(request_json).map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `gemCatalogJson() -> string` (the gem picker's catalog,
    /// with native `BaseItemTypes.Name` display names merged when present).
    #[wasm_bindgen(js_name = gemCatalogJson)]
    pub fn gem_catalog_json() -> Result<String, JsError> {
        crate::build_api::localized_gem_catalog_json().map_err(|err| JsError::new(&err))
    }

    #[wasm_bindgen(js_name = minionCatalogJson)]
    pub fn minion_catalog_json() -> Result<String, JsError> {
        crate::build_api::minion_catalog_json().map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `decodeBuildLoadoutJson(requestJson) -> string` —
    /// switches to a specified loadout and re-decodes (`{code, tree, item, skill}`,
    /// with indices taken from the response's `loadouts[]`).
    #[wasm_bindgen(js_name = decodeBuildLoadoutJson)]
    pub fn decode_build_loadout_json(request_json: &str) -> Result<String, JsError> {
        crate::build_api::decode_build_loadout_json(request_json).map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `manageLoadoutJson(requestJson) -> string` — copies,
    /// renames, or deletes a loadout, returning the new build code
    /// (`{code, op, name?, tree?, item?, skill?}`).
    #[wasm_bindgen(js_name = manageLoadoutJson)]
    pub fn manage_loadout_json(request_json: &str) -> Result<String, JsError> {
        crate::build_api::manage_loadout_json(request_json).map_err(|err| JsError::new(&err))
    }

    #[wasm_bindgen(js_name = encodeBuildFileJson)]
    pub fn encode_build_file_json(request: &str) -> Result<String, JsError> {
        crate::build_api::encode_build_file_json(request).map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `decodeBuildFileJson(content) -> string` (a game planner file or WeGame share -> a structured build).
    #[wasm_bindgen(js_name = decodeBuildFileJson)]
    pub fn decode_build_file_json(content: &str) -> Result<String, JsError> {
        crate::build_api::decode_build_file_json(content).map_err(|err| JsError::new(&err))
    }

    #[wasm_bindgen(js_name = importTradeItemsJson)]
    pub fn import_trade_items_json(input: &str) -> Result<String, JsError> {
        crate::build_api::import_trade_items_json(input).map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `translateLines(lang, linesJson) -> string` (English mod lines -> `lang` display).
    #[wasm_bindgen(js_name = translateLines)]
    pub fn translate_lines_json(lang: &str, lines_json: &str) -> Result<String, JsError> {
        crate::build_api::translate_lines_json(lang, lines_json).map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `translateLinesDetailed(lang, linesJson) -> string`: `translateLines`'
    /// texts as `[{text, origin}]`, `origin` `"agent"` / `"human"` for the translation
    /// repository's own supplement text and `null` for official text or a line kept in English.
    #[wasm_bindgen(js_name = translateLinesDetailed)]
    pub fn translate_lines_detailed_json(lang: &str, lines_json: &str) -> Result<String, JsError> {
        crate::build_api::translate_lines_detailed_json(lang, lines_json)
            .map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `parseLocalizedLines(lang, linesJson) -> string` (`lang` mod lines -> English canonical lines).
    #[wasm_bindgen(js_name = parseLocalizedLines)]
    pub fn parse_localized_lines_json(lang: &str, lines_json: &str) -> Result<String, JsError> {
        crate::build_api::parse_localized_lines_json(lang, lines_json)
            .map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `availableLocales() -> string` (JSON `[{code, fallback, chain, templates}]`:
    /// the locales the data pack declares, with their fallback chains).
    #[wasm_bindgen(js_name = availableLocales)]
    pub fn available_locales() -> Result<String, JsError> {
        crate::build_api::available_locales_json().map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `gameName(lang, kind, id) -> string | undefined` (a name from the
    /// locale's `kind` table, following its declared fallbacks; undefined when none names it).
    #[wasm_bindgen(js_name = gameName)]
    pub fn game_name(lang: &str, kind: &str, id: &str) -> Result<Option<String>, JsError> {
        crate::build_api::game_name(lang, kind, id).map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `classifyItemLinesJson(text) -> string` (item text -> per-line categories, for Items panel coloring).
    #[wasm_bindgen(js_name = classifyItemLinesJson)]
    pub fn classify_item_lines_json(text: &str) -> Result<String, JsError> {
        crate::build_api::classify_item_lines_json(text).map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `runeCatalogJson(itemText) -> string` (the rune/soul
    /// core picker's catalog; when itemText is non-empty, each rune gets its
    /// applicable effect lines for that item attached).
    #[wasm_bindgen(js_name = runeCatalogJson)]
    pub fn rune_catalog_json(item_text: &str) -> Result<String, JsError> {
        crate::build_api::rune_catalog_json(item_text).map_err(|err| JsError::new(&err))
    }

    /// Inspect applicable augments and safe socket capacity for one item.
    #[wasm_bindgen(js_name = itemAugmentInfoJson)]
    pub fn item_augment_info_json(item_text: &str) -> Result<String, JsError> {
        crate::build_api::item_augment_info_json(item_text).map_err(|err| JsError::new(&err))
    }

    #[wasm_bindgen(js_name = uniqueCatalogJson)]
    pub fn unique_catalog_json() -> Result<String, JsError> {
        crate::build_api::unique_catalog_json().map_err(|err| JsError::new(&err))
    }

    #[wasm_bindgen(js_name = uniqueItemDraftJson)]
    pub fn unique_item_draft_json(request: &str) -> Result<String, JsError> {
        crate::build_api::unique_item_draft_json(request).map_err(|err| JsError::new(&err))
    }

    #[wasm_bindgen(js_name = itemCraftingCatalogJson)]
    pub fn item_crafting_catalog_json() -> Result<String, JsError> {
        crate::build_api::localized_item_crafting_catalog_json().map_err(|err| JsError::new(&err))
    }

    #[wasm_bindgen(js_name = normalizeItemDraftJson)]
    pub fn normalize_item_draft_json(text: &str) -> Result<String, JsError> {
        crate::build_api::normalize_item_draft_json(text).map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `reforgeRunesJson(requestJson) -> string` (re-socket runes -> rewritten item text).
    #[wasm_bindgen(js_name = reforgeRunesJson)]
    pub fn reforge_runes_json(request_json: &str) -> Result<String, JsError> {
        crate::build_api::reforge_runes_json(request_json).map_err(|err| JsError::new(&err))
    }

    /// Preview and validate one connected shared/weapon-set passive edit.
    #[wasm_bindgen(js_name = previewTreeEditJson)]
    pub fn preview_tree_edit_json(request_json: &str) -> Result<String, JsError> {
        crate::build_api::preview_tree_edit_json(request_json).map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `nodePowerJson(requestJson) -> string` (the tree node power heatmap).
    #[wasm_bindgen(js_name = nodePowerJson)]
    pub fn node_power_json(request_json: &str) -> Result<String, JsError> {
        crate::build_api::node_power_json(request_json).map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `optimizeVariantsJson(requestJson) -> string`
    /// (generic variant evaluation: the compute side of the optimization framework).
    #[wasm_bindgen(js_name = optimizeVariantsJson)]
    pub fn optimize_variants_json(request_json: &str) -> Result<String, JsError> {
        crate::build_api::optimize_variants_json(request_json).map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `buildAffinityTagsJson(requestJson) -> string`
    /// (per-tag equipped gear counts for `Pale Sovereign's Demand` Affinity search).
    #[wasm_bindgen(js_name = buildAffinityTagsJson)]
    pub fn build_affinity_tags_json(request_json: &str) -> Result<String, JsError> {
        crate::build_api::build_affinity_tags_json(request_json).map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `affinityCatalogJson() -> string` (`base/jewel_tables.json` affinities).
    #[wasm_bindgen(js_name = affinityCatalogJson)]
    pub fn affinity_catalog_json() -> Result<String, JsError> {
        crate::build_api::affinity_catalog_json().map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `tradeCatalogJson() -> string` (`overlay/trade_catalog.json`).
    #[wasm_bindgen(js_name = tradeCatalogJson)]
    pub fn trade_catalog_json() -> Result<String, JsError> {
        crate::build_api::trade_catalog_json().map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `jewelBasesJson() -> string` (`Jewel` entries from `base/base_items.json`).
    #[wasm_bindgen(js_name = jewelBasesJson)]
    pub fn jewel_bases_json() -> Result<String, JsError> {
        crate::build_api::jewel_bases_json().map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `passiveTreeJson(treeVersion) -> string` (in-memory passive tree projection).
    #[wasm_bindgen(js_name = passiveTreeJson)]
    pub fn passive_tree_json(tree_version: &str) -> Result<String, JsError> {
        crate::build_api::passive_tree_json(tree_version).map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `passiveTreeMetaJson() -> string` (`base/passive_tree_meta.json`).
    #[wasm_bindgen(js_name = passiveTreeMetaJson)]
    pub fn passive_tree_meta_json() -> Result<String, JsError> {
        crate::build_api::passive_tree_meta_json().map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `configOptionsJson() -> string` (`overlay/config_options.json` options array).
    #[wasm_bindgen(js_name = configOptionsJson)]
    pub fn config_options_json() -> Result<String, JsError> {
        crate::build_api::config_options_json().map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `enemyPresetsJson() -> string` (`base/enemy_presets.json` or `"null"`).
    #[wasm_bindgen(js_name = enemyPresetsJson)]
    pub fn enemy_presets_json() -> Result<String, JsError> {
        crate::build_api::enemy_presets_json().map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `classNamesJson() -> string` (class/ascendancy names with native scopes).
    #[wasm_bindgen(js_name = classNamesJson)]
    pub fn class_names_json() -> Result<String, JsError> {
        crate::build_api::class_names_json().map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `gemDescriptionsJson() -> string` (compact gem description index or `"null"`).
    #[wasm_bindgen(js_name = gemDescriptionsJson)]
    pub fn gem_descriptions_json() -> Result<String, JsError> {
        crate::build_api::gem_descriptions_json().map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `localizeLinesDetailedJson(lang, linesJson) -> string`.
    #[wasm_bindgen(js_name = localizeLinesDetailedJson)]
    pub fn localize_lines_detailed_json(lang: &str, lines_json: &str) -> Result<String, JsError> {
        crate::build_api::localize_lines_detailed_json(lang, lines_json)
            .map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `localizeNamesDetailedJson(lang, requestsJson) -> string`.
    #[wasm_bindgen(js_name = localizeNamesDetailedJson)]
    pub fn localize_names_detailed_json(
        lang: &str,
        requests_json: &str,
    ) -> Result<String, JsError> {
        crate::build_api::localize_names_detailed_json(lang, requests_json)
            .map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `reconcileJewelAllocationJson(requestJson) -> string`.
    #[wasm_bindgen(js_name = reconcileJewelAllocationJson)]
    pub fn reconcile_jewel_allocation_json(request_json: &str) -> Result<String, JsError> {
        crate::build_api::reconcile_jewel_allocation_json(request_json)
            .map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `checkTreeConnectivityJson(requestJson) -> string`.
    #[wasm_bindgen(js_name = checkTreeConnectivityJson)]
    pub fn check_tree_connectivity_json(request_json: &str) -> Result<String, JsError> {
        crate::build_api::check_tree_connectivity_json(request_json)
            .map_err(|err| JsError::new(&err))
    }

    /// JS entry point: `planJson(requestJson) -> string` (unified planner/optimizer engine).
    #[wasm_bindgen(js_name = planJson)]
    pub fn plan_json(request_json: &str) -> Result<String, JsError> {
        crate::build_api::plan_json(request_json).map_err(|err| JsError::new(&err))
    }
}
