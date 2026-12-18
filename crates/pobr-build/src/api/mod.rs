//! Shared JSON API domain layer used by both `pobr-wasm` and `pobr-cli`.
//!
//! All functions take `&BuildData`, `&GameData`, `&mut LocaleSession`, or explicit
//! callbacks instead of reading process/thread globals. DTOs derive `ts_rs::TS`
//! only under the opt-in `ts-rs` feature so runtime WASM builds never link `ts-rs`.

pub mod analysis;
pub mod calculate;
pub mod catalog;
pub mod config_context;
pub mod decode;
pub mod edit_session;
pub mod encode;
pub mod item_ops;
pub mod minimal;
pub mod planner;
pub mod request;
pub mod tree;
pub mod usage;
pub mod web_data;

use pobr_data::item::{EquipmentSlot, LimbSlot, SquireSlot};
use pobr_gamedata::GameData;
use serde::Serialize;

use crate::BuildData;
use crate::locale::{LocaleDescriptor, LocaleSession};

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
/// is skipped and the calculation continues), see [`request::apply_request_overrides_with`].
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "ApiErrorJson"))]
pub struct ApiError {
    #[cfg_attr(
        feature = "ts-rs",
        ts(
            type = "'not_initialized' | 'bad_request' | 'decode_error' | 'internal' | 'unknown_tree_version' | 'tree_version_mismatch'"
        )
    )]
    pub code: &'static str,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub slot: Option<String>,
}

impl ApiError {
    pub(crate) fn unsupported_tree(version: &str) -> Self {
        Self {
            code: "unknown_tree_version",
            message: crate::error::XmlError::UnsupportedTree(version.to_owned()).to_string(),
            slot: None,
        }
    }

    pub(crate) fn validate_tree(version: Option<&str>) -> Result<(), Self> {
        if let Some(v) = version
            && !pobr_gamedata::supported_build_tree(v)
        {
            return Err(Self::unsupported_tree(v));
        }
        Ok(())
    }

    pub(crate) fn build_xml(error: crate::error::XmlError) -> Self {
        match error {
            crate::error::XmlError::UnsupportedTree(v) => Self::unsupported_tree(&v),
            other => Self::decode_error(format!("parse build: {other}")),
        }
    }

    pub fn bad_request(message: impl Into<String>) -> Self {
        Self {
            code: "bad_request",
            message: message.into(),
            slot: None,
        }
    }

    pub fn not_initialized(message: impl Into<String>) -> Self {
        Self {
            code: "not_initialized",
            message: message.into(),
            slot: None,
        }
    }

    pub fn decode_error(message: impl Into<String>) -> Self {
        Self {
            code: "decode_error",
            message: message.into(),
            slot: None,
        }
    }

    pub fn with_slot(mut self, slot: impl Into<String>) -> Self {
        self.slot = Some(slot.into());
        self
    }

    /// Serializes at the Err boundary (falls back to the bare message if
    /// self-serialization fails; the frontend has a non-JSON fallback for that).
    pub fn into_json(self) -> String {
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

/// One locale the data pack declares, as `available_locales` reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct LocaleInfo {
    /// The locale code (`zh-CN`, ...).
    pub code: String,
    /// The fallbacks its `_meta.json` declares, in order.
    pub fallback: Vec<String>,
    /// The locales that answer for it: itself, then its declared fallbacks
    /// followed through the other declared locales (English ends every chain
    /// implicitly and is not listed).
    pub chain: Vec<String>,
    /// Whether its own pack publishes mod-line templates (`stat_lines.json`).
    pub templates: bool,
}

impl From<LocaleDescriptor> for LocaleInfo {
    fn from(info: LocaleDescriptor) -> Self {
        Self {
            code: info.code,
            fallback: info.fallback,
            chain: info.chain,
            templates: info.templates,
        }
    }
}

#[derive(Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct DataInfo {
    pub data_version: String,
    pub tree_version: String,
    pub locales: Vec<LocaleInfo>,
}

/// The initialized pack's identity and PoBR-owned passive-tree label.
pub fn data_info_json(game: &GameData, locales: Vec<LocaleInfo>) -> Result<String, ApiError> {
    let info = DataInfo {
        data_version: game.validate_manifest()?.poe_version,
        tree_version: game.tree_version()?.to_string(),
        locales,
    };
    serde_json::to_string(&info).map_err(|e| ApiError::from(e.to_string()))
}

/// Resolves a member's outgoing party blocks from their build code.
pub fn import_party_member_json(code: &str, data: &BuildData) -> Result<String, ApiError> {
    let member = crate::party::import_member(code, data)
        .map_err(|e| ApiError::decode_error(e.to_string()))?;
    serde_json::to_string(&member).map_err(|e| ApiError::from(e.to_string()))
}

/// Stable equipment-slot id -> [`EquipmentSlot`] (the inverse of `EquipmentSlot::id()`).
pub fn slot_from_id(id: &str) -> Result<EquipmentSlot, String> {
    EquipmentSlot::ALL
        .into_iter()
        .find(|s| s.id() == id)
        .ok_or_else(|| format!("unknown equipment slot: {id}"))
}

/// A Transcendent limb slot by its stable id (`arm1` … `leg2`).
pub fn limb_slot_from_id(id: &str) -> Result<LimbSlot, String> {
    LimbSlot::from_id(id).ok_or_else(|| format!("unknown limb slot: {id}"))
}

/// A Summon Squire equipment slot by its stable id (`squire_weapon1` … `squire_boots`).
pub fn squire_slot_from_id(id: &str) -> Result<SquireSlot, String> {
    SquireSlot::from_id(id).ok_or_else(|| format!("unknown squire slot: {id}"))
}

/// Localized input preprocessing using an explicit [`LocaleSession`].
pub fn localize_input_text_with_session(session: &mut LocaleSession, text: &str) -> String {
    let shares_english_script = session.input_locales().shares_english_script;
    if crate::item_input::is_canonical_input(text, shares_english_script) {
        return text.to_string();
    }
    session.normalize_input(text).text
}
