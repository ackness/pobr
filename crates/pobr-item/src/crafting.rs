//! Manual crafting support: the spawnable-mod projection of the game's mod
//! pool and validation/normalization of hand-crafted item drafts.
//!
//! The catalogue projection ([`CraftMod`]) keeps only the mods a player can
//! actually roll (prefix/suffix generation types with a resolved group);
//! [`validate_item_draft`] enforces the plausibility bounds the item editor
//! relies on (known base, recognized rarity, sane item level and quality)
//! before the lossless draft writer canonicalizes the text.

use std::collections::HashMap;

use pobr_data::catalog::{BaseItemDef, ModDef, SpawnWeight};
use serde::Serialize;

use crate::ItemDraft;
use crate::edit::ItemEditError;

/// One base item in the crafting catalogue.
///
/// Serde field order is part of the serialized output contract — do not reorder.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct CraftBase {
    pub id: String,
    pub item_class: String,
    pub mod_domain: u32,
    pub name: String,
    pub tags: Vec<String>,
    /// Equipment only. Drop level is not a character-level requirement.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub drop_level: Option<u32>,
    /// Renderable implicit lines at the upper displayed roll, in base order.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub implicits: Option<Vec<String>>,
    /// Preserve incomplete coverage, including skill grants without text.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub missing_implicits: Option<u32>,
}

impl CraftBase {
    /// Projects a base definition into its crafting-catalogue shape.
    pub fn from_game(base: BaseItemDef) -> Self {
        Self {
            id: base.id,
            item_class: base.item_class,
            mod_domain: base.mod_domain,
            name: base.name,
            tags: base.tags,
            drop_level: (base.mod_domain == 1).then_some(base.drop_level),
            implicits: None,
            missing_implicits: None,
        }
    }
}

/// One spawnable mod in the crafting catalogue.
///
/// Serde field order is part of the serialized output contract — do not reorder.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct CraftMod {
    pub domain: u32,
    pub group: String,
    pub id: String,
    #[cfg_attr(feature = "ts-rs", ts(type = "'prefix' | 'suffix'"))]
    pub kind: &'static str,
    pub level: u32,
    pub spawn_weights: Vec<SpawnWeight>,
    /// Canonical English item lines at a valid representative roll.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub lines: Option<Vec<String>>,
    /// Display ranges, in the same line order as `lines`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub roll_lines: Option<Vec<String>>,
}

/// The crafting catalogue: every base with its inherited class tags, and
/// every spawnable mod.
///
/// Serde field order is part of the serialized output contract — do not reorder.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct CraftCatalog {
    pub bases: Vec<CraftBase>,
    pub mods: Vec<CraftMod>,
}

impl CraftMod {
    /// Projects a mod definition into its crafting-catalogue shape, dropping
    /// mods without a prefix/suffix generation type or a resolved group.
    pub fn from_game(value: ModDef) -> Option<Self> {
        Self::from_game_with_lines(value, |_| None)
    }

    /// Projects a mod and its optional source-rendered text.
    pub fn from_game_with_lines(
        value: ModDef,
        render: impl FnOnce(&ModDef) -> Option<(Vec<String>, Vec<String>)>,
    ) -> Option<Self> {
        let kind = match value.generation_type? {
            1 => "prefix",
            2 => "suffix",
            _ => return None,
        };
        value.group.as_ref()?;
        let (lines, roll_lines) = render(&value).unzip();
        Some(Self {
            kind,
            domain: value.domain,
            group: value.group?,
            id: value.id,
            level: value.level,
            spawn_weights: value.spawn_weights,
            lines,
            roll_lines,
        })
    }
}

/// Validates a hand-crafted item draft against the known bases and the
/// plausibility bounds the editor guarantees: a recognized rarity, an item
/// level of 1..=100 when present and quality of at most 100.
pub fn validate_item_draft(
    draft: &ItemDraft,
    base_items: &HashMap<String, BaseItemDef>,
) -> Result<(), ItemEditError> {
    if !base_items.contains_key(&draft.header.base_name)
        || !matches!(
            draft.header.rarity.as_str(),
            "NORMAL" | "MAGIC" | "RARE" | "UNIQUE" | "RELIC"
        )
        || draft
            .header
            .item_level
            .is_some_and(|level| !(1..=100).contains(&level))
        || draft.header.quality.is_some_and(|quality| quality > 100)
    {
        return Err(ItemEditError::InvalidItem);
    }
    Ok(())
}
