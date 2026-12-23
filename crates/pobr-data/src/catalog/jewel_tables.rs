//! Jewel physical tables and resolved affinity catalog (`base/jewel_tables.json`).

use serde::{Deserialize, Serialize};

/// Top-level document for `base/jewel_tables.json` (`schema: "jewel_tables/v1"`).
///
/// The raw `tables` object preserves source physical rows and ordinals for
/// provenance and timeless-jewel consumers. Runtime affinity calculation reads
/// the pre-resolved `affinities` catalog validated against `Stats` and `Tags`
/// during `pobr-pack`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JewelTablesDef {
    #[serde(default)]
    pub schema: String,
    #[serde(default)]
    pub seed_tables: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub affinities: Option<AffinityTablesDef>,
}

/// Resolved affinity definitions from `AffinityTiers`, `AffinityStats`,
/// `AffinityTypes`, and `Affinities`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct AffinityTablesDef {
    pub tiers: Vec<AffinityTierDef>,
    pub types: Vec<AffinityTypeDef>,
    pub entries: Vec<AffinityEntryDef>,
}

/// One affinity tier (`AffinityTiers` joined with `AffinityStats`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct AffinityTierDef {
    /// Internal tier identifier (`Lesser`, `Medium`, `Greater`).
    pub id: String,
    /// Number of sequential bonus slots unlocked at 1..=`bonus_count` matching items.
    pub bonus_count: u32,
    /// Total selectable affinities in this tier.
    pub affinity_count: u32,
    /// Selector stat ID on the jewel (e.g. `unique_jewel_conquerors_demand_medium_affinity_selection`).
    pub selector_stat: String,
}

/// One affinity tag type (`AffinityTypes`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct AffinityTypeDef {
    /// Modifier tag ID (`Tags.Id`, e.g. `cold`, `physical`, `aura`).
    pub tag: String,
    /// Stat ID counting equipped items carrying a modifier with `tag`.
    pub item_count_stat: String,
    /// Stat ID enabling tracking for `tag`.
    pub tracking_stat: String,
}

/// One selectable affinity (`Affinities`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct AffinityEntryDef {
    /// Display/identifier name (e.g. `Lesser Impact Affinity`, `Moderate Glacial Affinity`).
    pub id: String,
    /// Internal tier ID (`Lesser`, `Medium`, `Greater`).
    pub tier: String,
    /// 1-based selection key within the tier.
    pub key: u32,
    /// Required modifier tag (`Tags.Id`).
    pub tag: String,
    /// Sequential bonuses unlocked at 1..=`bonuses.len()` matching equipped items.
    /// Source order, duplicate stat IDs, and negative values are preserved verbatim.
    pub bonuses: Vec<AffinityBonusDef>,
}

/// One sequential bonus slot inside an [`AffinityEntryDef`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct AffinityBonusDef {
    /// Stable game stat ID (`Stats.Id`).
    pub stat_id: String,
    /// Signed raw integer stat value from `Affinities.Value1..7`.
    pub value: i32,
    /// Canonical English text rendered from the game's CSD, when present in the
    /// item or passive stat description scopes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub text: Option<String>,
}
