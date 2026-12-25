//! Shared, deterministic build planning, optimization, comparison, crafting-text,
//! and config-resolution engine used by both `pobr-cli` and `pobr-wasm`.
//!
//! All modules execute directly against [`BuildData`] (and optional [`GameData`]) in
//! memory with deterministic `BTreeMap`/`BTreeSet` iteration and explicit sort keys.

pub mod compare;
pub mod config;
pub mod equipment;
pub mod item_text;
pub mod jewel_passive;
pub mod objective;
pub mod passive;
pub mod solvers;
pub mod support;
pub mod trade;

use std::collections::BTreeSet;

use pobr_data::catalog::{BaseItemDef, PassiveNodeDef};
use pobr_gamedata::{GameData, LoadError};

use crate::BuildData;
use crate::api::ApiError;

pub(crate) fn union_preserving_order(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(a.len() + b.len());
    for &id in a.iter().chain(b) {
        if seen.insert(id) {
            out.push(id);
        }
    }
    out
}

/// Deterministic sorted list of passive tree nodes from [`BuildData`].
pub fn sorted_passive_nodes(data: &BuildData) -> Vec<PassiveNodeDef> {
    let mut nodes: Vec<PassiveNodeDef> = data.passive_nodes.values().cloned().collect();
    nodes.sort_unstable_by_key(|node| node.skill);
    nodes
}

/// Projects all `Jewel` base items from [`BuildData`] into deterministic [`trade::TradeBase`] entries.
pub fn jewel_trade_bases(data: &BuildData) -> Vec<trade::TradeBase> {
    let mut bases: Vec<trade::TradeBase> = data
        .base_items
        .values()
        .filter(|base| base.item_class == "Jewel")
        .map(|base| trade::TradeBase {
            name: base.name.clone(),
            category: "jewel".to_owned(),
            tags: base.tags.clone(),
            level: base.drop_level,
            requirement_known: Some(true),
            implicits: base.implicits.clone(),
            domain: Some("jewel".to_owned()),
            affix_limit: None,
            radius: None,
        })
        .collect();
    bases.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    bases
}

fn trade_category_for_base(base: &BaseItemDef) -> Option<(&'static str, &'static str)> {
    if let Some(category) = item_text::equipment_category(base.item_class.as_str()) {
        return Some((category, "equipment"));
    }
    let cat = match base.item_class.as_str() {
        "Jewel" => ("jewel", "jewel"),
        "LifeFlask" | "Life Flask" => ("flask.life", "flask"),
        "ManaFlask" | "Mana Flask" => ("flask.mana", "flask"),
        "UtilityFlask" | "Charm" => ("flask.charm", "charm"),
        _ => return None,
    };
    Some(cat)
}

/// Synthesizes a fallback [`trade::TradeCatalog`] from [`BuildData`] when `overlay/trade_catalog.json`
/// is unavailable (for direct [`BuildData`]-only callers and tests).
pub fn synthesize_trade_catalog(data: &BuildData) -> trade::TradeCatalog {
    let mut bases: Vec<trade::TradeBase> = data
        .base_items
        .values()
        .filter_map(|base| {
            let (category, domain) = trade_category_for_base(base)?;
            Some(trade::TradeBase {
                name: base.name.clone(),
                category: category.to_owned(),
                tags: base.tags.clone(),
                level: base.drop_level,
                requirement_known: Some(true),
                implicits: base.implicits.clone(),
                domain: Some(domain.to_owned()),
                affix_limit: None,
                radius: None,
            })
        })
        .collect();
    bases.sort_unstable_by(|a, b| a.name.cmp(&b.name));

    trade::TradeCatalog {
        bases,
        mods: Vec::new(),
        search_mods: None,
        // Leave `gems` as `None` so `build_support_catalog` uses its native `strip_roman_tier`
        // family grouping and `is_unique_only` / level-requirement gating.
        gems: None,
    }
}

/// Loads `overlay/trade_catalog.json` from [`GameData`] when available, falling back
/// to [`synthesize_trade_catalog`] only when `game` is absent or the overlay file is missing.
pub fn load_trade_catalog(
    data: &BuildData,
    game: Option<&GameData>,
    explicit: Option<&trade::TradeCatalog>,
) -> Result<trade::TradeCatalog, ApiError> {
    if let Some(catalog) = explicit {
        return Ok(catalog.clone());
    }
    if let Some(game) = game {
        match game.trade_catalog_json() {
            Ok(json) => {
                return serde_json::from_slice(json.as_bytes())
                    .map_err(|e| ApiError::from(format!("parse trade_catalog.json: {e}")));
            }
            Err(LoadError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => {
                return Err(ApiError::from(format!("load trade_catalog.json: {err}")));
            }
        }
    }
    Ok(synthesize_trade_catalog(data))
}
