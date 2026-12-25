use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::pack::{CsdRecord, GamePack, is_valid_sha256_hex};

pub const LOCALE_SCHEMA_VERSION: u32 = 1;

/// Logical metadata for a decoupled `LocalePack`.
/// Supports international client languages (`en`, `zh-TW`, `ja`, `ko`, etc.)
/// and China realm (`zh-CN` / `realm = "china"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocaleMeta {
    pub schema_version: u32,
    pub lang: String,
    pub realm: String,
    pub game_patch: String,
    pub facts_sha256: String,
}

/// Standalone, optional localization pack completely decoupled from `GamePack`.
/// Core calculation never depends on `LocalePack`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalePack {
    pub meta: LocaleMeta,
    #[serde(default)]
    pub base_items: BTreeMap<String, String>,
    #[serde(default)]
    pub passives: BTreeMap<String, String>,
    #[serde(default)]
    pub active_skills: BTreeMap<String, String>,
    #[serde(default)]
    pub ascendancies: BTreeMap<String, String>,
    #[serde(default)]
    pub csd: Vec<CsdRecord>,
}

impl LocalePack {
    /// Deserializes a `LocalePack` from JSON bytes, validating schema version and metadata.
    pub fn from_json_slice(bytes: &[u8]) -> Result<Self, String> {
        let pack: Self =
            serde_json::from_slice(bytes).map_err(|e| format!("invalid locale-pack json: {e}"))?;
        (pack.meta.schema_version == LOCALE_SCHEMA_VERSION).ok_or_else(|| {
            format!(
                "unsupported locale-pack schema_version: {} (expected {LOCALE_SCHEMA_VERSION})",
                pack.meta.schema_version
            )
        })?;
        (!pack.meta.lang.is_empty()).ok_or("locale-pack meta.lang must be non-empty")?;
        (!pack.meta.game_patch.is_empty())
            .ok_or("locale-pack meta.game_patch must be non-empty")?;
        matches!(pack.meta.realm.as_str(), "international" | "china")
            .ok_or_else(|| format!("unsupported locale-pack meta.realm '{}'", pack.meta.realm))?;
        is_valid_sha256_hex(&pack.meta.facts_sha256)
            .ok_or("locale-pack meta.facts_sha256 must be a 64-char hex digest")?;
        Ok(pack)
    }

    /// Validates that this `LocalePack` matches the given `GamePack`'s patch and facts digest.
    pub fn validate_against(&self, game: &GamePack) -> Result<(), String> {
        (self.meta.game_patch == game.meta.game_patch).ok_or_else(|| {
            format!(
                "locale-pack patch '{}' does not match game-pack patch '{}'",
                self.meta.game_patch, game.meta.game_patch
            )
        })?;
        (self.meta.facts_sha256 == game.meta.facts_sha256).ok_or_else(|| {
            format!(
                "locale-pack facts_sha256 '{}' does not match game-pack '{}'",
                self.meta.facts_sha256, game.meta.facts_sha256
            )
        })?;
        Ok(())
    }

    pub fn display_base_item<'a>(&'a self, id: &str, fallback: &'a str) -> &'a str {
        self.base_items
            .get(id)
            .map(String::as_str)
            .unwrap_or(fallback)
    }

    pub fn display_passive<'a>(&'a self, id: &str, fallback: &'a str) -> &'a str {
        self.passives
            .get(id)
            .map(String::as_str)
            .unwrap_or(fallback)
    }

    pub fn display_active_skill<'a>(&'a self, id: &str, fallback: &'a str) -> &'a str {
        self.active_skills
            .get(id)
            .map(String::as_str)
            .unwrap_or(fallback)
    }
}
