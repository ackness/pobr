//! The web frontend's JSON contract: build decoding / full calculation / breakdown / attribution.
//!
//! Contract principle: the frontend only consumes the JSON
//! shapes defined here — it never imports Rust types and never re-implements
//! any calculation. Every value is computed by this module calling into
//! existing crate capabilities. JSON shapes are pinned by
//! `tests/contract_golden.rs`. The host-only `typescript` tests generate the
//! TypeScript DTOs in `web/src/api/generated/` and check for drift. The web WASM contract test also
//! exercises the actual frontend request conversion against the compiled engine.
//!
//! Every entry point is `&str -> Result<String, String>` (JSON in, JSON
//! out). **The Err side is also JSON**: [`ApiError`] encodes
//! `{code, message, slot?}` (a wasm `JsError` can only carry a string), and
//! the web side's `wasmBackend` parses it back into a typed error, dispatching by code.
//!
//! Split into submodules by domain: [`decode`] (build code / .build file
//! decoding), [`request`] (calculation request DTOs plus shared assembly),
//! [`calculate`] (full calculation / full DPS), [`analysis`] (node power /
//! variant optimization / attribution), [`encode`] (edit state -> a share
//! code), [`catalog`] (gem/rune catalogs, per-line coloring, translation),
//! [`usage`] (what the calculation does with each line of a build).
//! Small shared utilities stay in this file.

mod analysis;
mod augments;
mod calculate;
mod catalog;
mod config_context;
mod crafting;
mod decode;
mod edit_session;
mod encode;
mod request;
mod support;
#[cfg(test)]
mod typescript;
mod uniques;
mod usage;
mod web_data;
pub use support::support_groups_compatible_json;
pub use uniques::{unique_catalog_json, unique_item_draft_json};
pub use usage::line_usage_json;
pub(crate) use web_data::clear_web_data_caches;
pub use web_data::{
    check_tree_connectivity_json, class_names_json, config_options_json, enemy_presets_json,
    gem_descriptions_json, jewel_bases_json, localize_lines_detailed_json,
    localize_names_detailed_json, localized_gem_catalog_json, localized_item_crafting_catalog_json,
    passive_tree_json, passive_tree_meta_json, reconcile_jewel_allocation_json, trade_catalog_json,
};

pub use analysis::{AttributionRequest, attribution_json, node_power_json, optimize_variants_json};
pub use augments::{item_augment_info_json, reforge_runes_json, rune_catalog_json};
pub(crate) use calculate::clear_snapshots;
pub use calculate::{breakdown_descriptors_json, calculate_build_json, skill_metrics_json};
pub use catalog::{
    available_locales_json, classify_item_lines_json, display_catalog_json, game_name,
    gem_catalog_json, minion_catalog_json, parse_localized_lines_json,
    translate_lines_detailed_json, translate_lines_json,
};
pub use crafting::{item_crafting_catalog_json, normalize_item_draft_json};
pub use decode::{
    decode_build_file_json, decode_build_json, decode_build_loadout_json, encode_build_file_json,
    import_trade_items_json, manage_loadout_json,
};
pub(crate) use edit_session::clear_edit_session;
pub use edit_session::{apply_build_patch_json, start_build_session_json};
pub use encode::encode_build_json;
pub use request::{
    CalculateBuildRequest, CharacterOverride, GemInput, JewelInput, SlotItemInput,
    SocketGroupInput, UtilitySlotInput,
};

use pobr_data::item::{EquipmentSlot, LimbSlot};
use serde::Serialize;

use crate::state;

/// The outward-facing error contract: `{code, message, slot?}`, serialized
/// to a JSON string on an entry point's Err side.
///
/// `code` values (kept in sync with web/src/api/types.ts):
/// - `not_initialized` — game data hasn't been initialized; run the init flow first
/// - `bad_request` — the request JSON is malformed / a field value is invalid (a client bug)
/// - `decode_error` — PoB code / .build file decoding failed (bad user input)
/// - `unknown_tree_version` — no PoBR tree label is registered for this game version
/// - `tree_version_mismatch` — the imported compatibility label disagrees with PoBR's rule
/// - `internal` — every other calculation/serialization error (the catch-all, `From<String>` lands here automatically)
///
/// Note: a single equipment/jewel/flask's **text** failing to parse doesn't
/// go through Err — it degrades to `item_errors` in the response (that item
/// is skipped and the calculation continues), see [`request::apply_request_overrides`].
#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "ApiErrorJson"))]
pub(crate) struct ApiError {
    #[cfg_attr(
        test,
        ts(
            type = "'not_initialized' | 'bad_request' | 'decode_error' | 'internal' | 'unknown_tree_version' | 'tree_version_mismatch'"
        )
    )]
    code: &'static str,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    slot: Option<String>,
}

impl ApiError {
    pub(crate) fn bad_request(message: impl Into<String>) -> Self {
        Self {
            code: "bad_request",
            message: message.into(),
            slot: None,
        }
    }

    pub(crate) fn not_initialized(message: String) -> Self {
        Self {
            code: "not_initialized",
            message,
            slot: None,
        }
    }

    pub(crate) fn decode_error(message: impl Into<String>) -> Self {
        Self {
            code: "decode_error",
            message: message.into(),
            slot: None,
        }
    }

    pub(crate) fn with_slot(mut self, slot: impl Into<String>) -> Self {
        self.slot = Some(slot.into());
        self
    }

    /// Serializes at the Err boundary (falls back to the bare message if
    /// self-serialization fails; the frontend has a non-JSON fallback for that).
    pub(crate) fn into_json(self) -> String {
        serde_json::to_string(&self).unwrap_or(self.message)
    }
}

/// Every string error not explicitly classified lands in `internal` — this
/// keeps existing internal code's `?` usage unchanged.
impl From<String> for ApiError {
    fn from(message: String) -> Self {
        Self {
            code: "internal",
            message,
            slot: None,
        }
    }
}

impl From<pobr_gamedata::LoadError> for ApiError {
    fn from(error: pobr_gamedata::LoadError) -> Self {
        let code = match &error {
            pobr_gamedata::LoadError::UnknownTreeVersion { .. } => "unknown_tree_version",
            pobr_gamedata::LoadError::TreeVersionMismatch { .. } => "tree_version_mismatch",
            _ => "internal",
        };
        Self {
            code,
            message: error.to_string(),
            slot: None,
        }
    }
}

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct DataInfo {
    pub data_version: String,
    pub tree_version: String,
    pub locales: Vec<crate::locales::LocaleInfo>,
}

/// The initialized pack's identity and PoBR-owned passive-tree label.
pub fn data_info_json() -> Result<String, String> {
    let read = || -> Result<DataInfo, ApiError> {
        let game = state::game_data().map_err(ApiError::not_initialized)?;
        Ok(DataInfo {
            data_version: game.validate_manifest()?.poe_version,
            tree_version: game.tree_version()?.to_string(),
            locales: crate::locales::available_locales(),
        })
    };
    let info = read().map_err(ApiError::into_json)?;
    serde_json::to_string(&info).map_err(|e| ApiError::from(e.to_string()).into_json())
}

/// Stable equipment-slot id -> [`EquipmentSlot`] (the inverse of `EquipmentSlot::id()`).
fn slot_from_id(id: &str) -> Result<EquipmentSlot, String> {
    EquipmentSlot::ALL
        .into_iter()
        .find(|s| s.id() == id)
        .ok_or_else(|| format!("unknown equipment slot: {id}"))
}

/// A Transcendent limb slot by its stable id (`arm1` … `leg2`).
fn limb_slot_from_id(id: &str) -> Result<LimbSlot, String> {
    LimbSlot::from_id(id).ok_or_else(|| format!("unknown limb slot: {id}"))
}

/// Localized input preprocessing: a line written in one of the data pack's
/// locales (decided by that locale's templates and names) attempts
/// "template reverse lookup -> canonical English" translation; if
/// unrecognized, or no locale has templates, it's kept as-is (the parser
/// marks it unsupported, visible to the frontend).
///
/// Text that no declared locale could have written (no letter English lacks,
/// and no locale sharing English's script) is returned without loading any
/// locale; text in which no line changes is returned byte for byte.
fn localize_input_text(text: &str) -> String {
    let locales = crate::locales::input_locales();
    if locales.codes.is_empty()
        || !pobr_i18n::lines::may_contain_localized_text(text, locales.shares_english_script)
    {
        return text.to_string();
    }
    let parsers = crate::locales::input_parsers();
    let span = |line: &str| parsers.iter().map(|p| p.span_from(line)).max().unwrap_or(1);
    pobr_i18n::lines::parse_text_with(text, span, |line| {
        parsers
            .iter()
            .filter(|parser| parser.is_localized(line))
            .find_map(|parser| parser.translate_line(line))
    })
    .into_owned()
}

mod tree_edit;
pub use tree_edit::preview_tree_edit_json;

mod tree_convert;
pub use tree_convert::preview_tree_conversion_json;

/// Resolves a member's outgoing party blocks from their build code.
pub fn import_party_member_json(code: &str) -> Result<String, String> {
    let data = state::build_data().map_err(|e| ApiError::not_initialized(e).into_json())?;
    let member = pobr_build::party::import_member(code, &data)
        .map_err(|e| ApiError::decode_error(e.to_string()).into_json())?;
    serde_json::to_string(&member).map_err(|e| ApiError::from(e.to_string()).into_json())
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

        let bad_lines = parse_api_error(translate_lines_json("zh-CN", "{}").unwrap_err());
        assert_eq!(bad_lines["code"], "bad_request");

        let bad_kind = parse_api_error(game_name("zh-CN", "unknown_kind", "key").unwrap_err());
        assert_eq!(bad_kind["code"], "bad_request");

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

    pub use super::real_localize as localize;
}

#[cfg(all(feature = "test-real-data", not(test)))]
#[doc(hidden)]
#[path = "../../tests/real_data/localize.rs"]
pub mod real_localize;
