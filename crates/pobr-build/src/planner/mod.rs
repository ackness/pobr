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
pub mod support;
pub mod trade;

use std::collections::BTreeMap;

use pobr_data::catalog::{BaseItemDef, PassiveNodeDef};
use pobr_gamedata::GameData;

use crate::BuildData;
use crate::api::ApiError;
use crate::api::catalog::gem_catalog_entries;

/// Deterministic sorted list of passive tree nodes from [`BuildData`].
pub fn sorted_passive_nodes(data: &BuildData) -> Vec<PassiveNodeDef> {
    let mut nodes: Vec<PassiveNodeDef> = data.passive_nodes.values().cloned().collect();
    nodes.sort_by_key(|node| node.skill);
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
    bases.sort_by(|a, b| a.name.cmp(&b.name));
    bases
}

fn trade_category_for_base(base: &BaseItemDef) -> Option<(&'static str, &'static str)> {
    let cat = match base.item_class.as_str() {
        "Helmet" => ("armour.helmet", "equipment"),
        "Body Armour" => ("armour.chest", "equipment"),
        "Gloves" => ("armour.gloves", "equipment"),
        "Boots" => ("armour.boots", "equipment"),
        "Shield" | "Buckler" => ("armour.shield", "equipment"),
        "Focus" => ("armour.focus", "equipment"),
        "Quiver" => ("armour.quiver", "equipment"),
        "Amulet" => ("accessory.amulet", "equipment"),
        "Ring" => ("accessory.ring", "equipment"),
        "Belt" => ("accessory.belt", "equipment"),
        "Bow" => ("weapon.bow", "equipment"),
        "Crossbow" => ("weapon.crossbow", "equipment"),
        "Flail" => ("weapon.flail", "equipment"),
        "One Hand Mace" => ("weapon.onemace", "equipment"),
        "Two Hand Mace" => ("weapon.twomace", "equipment"),
        "Sceptre" => ("weapon.sceptre", "equipment"),
        "Spear" => ("weapon.spear", "equipment"),
        "Staff" => ("weapon.staff", "equipment"),
        "Talisman" => ("weapon.talisman", "equipment"),
        "Wand" => ("weapon.wand", "equipment"),
        "Quarterstaff" | "Warstaff" => ("weapon.warstaff", "equipment"),
        "One Hand Sword" => ("weapon.onesword", "equipment"),
        "Two Hand Sword" => ("weapon.twosword", "equipment"),
        "One Hand Axe" => ("weapon.oneaxe", "equipment"),
        "Two Hand Axe" => ("weapon.twoaxe", "equipment"),
        "Claw" => ("weapon.claw", "equipment"),
        "Dagger" => ("weapon.dagger", "equipment"),
        "Jewel" => ("jewel", "jewel"),
        "Life Flask" => ("flask.life", "flask"),
        "Mana Flask" => ("flask.mana", "flask"),
        "Charm" => ("flask.charm", "charm"),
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
    bases.sort_by(|a, b| a.name.cmp(&b.name));

    let empty = BTreeMap::new();
    let gems: Vec<support::TradeGem> = gem_catalog_entries(data, &empty, &empty)
        .into_iter()
        .map(|entry| {
            let effect = data.granted_effects.get(&entry.skill_id);
            support::TradeGem {
                skill_id: entry.skill_id.clone(),
                name: entry.name.clone(),
                family: entry.name.clone(),
                is_support: entry.is_support,
                max_level: if entry.is_support { 1 } else { 20 },
                level_requirements: entry.support_level_requirement.map(|lvl| vec![lvl]),
                description: None,
                is_lineage: Some(entry.is_lineage),
                skill_types: effect.map(|e| e.skill_types.clone()),
                require_skill_types: effect.map(|e| e.require_skill_types.clone()),
                exclude_skill_types: effect.map(|e| e.exclude_skill_types.clone()),
                add_skill_types: effect.map(|e| e.add_skill_types.clone()),
                support_gems_only: effect.map(|e| e.support_gems_only),
                cannot_be_supported: effect.map(|e| e.cannot_be_supported),
                compatibility_known: Some(effect.is_some()),
                families: None,
            }
        })
        .collect();

    trade::TradeCatalog {
        bases,
        mods: Vec::new(),
        search_mods: None,
        gems: Some(gems),
    }
}

/// Loads `overlay/trade_catalog.json` from [`GameData`] when available, falling back
/// to [`synthesize_trade_catalog`] if `game` is absent or lacks the trade catalog overlay.
pub fn load_trade_catalog(
    data: &BuildData,
    game: Option<&GameData>,
    explicit: Option<&trade::TradeCatalog>,
) -> Result<trade::TradeCatalog, ApiError> {
    if let Some(catalog) = explicit {
        return Ok(catalog.clone());
    }
    if let Some(game) = game
        && let Ok(json) = game.trade_catalog_json()
    {
        return serde_json::from_str(&json)
            .map_err(|e| ApiError::from(format!("parse trade_catalog.json: {e}")));
    }
    Ok(synthesize_trade_catalog(data))
}
