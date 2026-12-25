//! Trade query builder, marginal affix weights, equipment scoring, beam affix search,
//! gem upgrade planning, and slot upgrade priority ranking.
//!
//! Mirrors `web/src/lib/trade.ts`, `equipmentScore.ts`, `tradeMechanics.ts`,
//! `affixTiers.ts`, `tradeOptimizer.ts`, `tradeMarket.ts`, `tradePriority.ts`,
//! and `utilityItems.ts`.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::item_text::{clean_line_text, strip_brace_tags};
use super::objective::{
    Objective, VariantEvaluator, all_stats_finite, cmp_f64_asc, cmp_f64_desc,
    compare_objective_stats, feasible_of, minimum_deficit, objective_collect_stats,
    parse_api_error_from_str, score_of,
};
use super::support::{
    SupportMetadata, TradeGem, eligible_supports, eligible_supports_with_data, lineage_available,
    preserve_skill_selection, same_support_family, support_sets_compatible_with_judge,
};
use crate::BuildData;
use crate::api::ApiError;
use crate::api::analysis::VariantInput;
use crate::api::catalog::gem_catalog_entries;
use crate::api::request::{
    CalculateBuildRequest, GemInput, JewelInput, SlotItemInput, SocketGroupInput, UtilitySlotInput,
};

// ---------------------------------------------------------------------------
// Utility slot helper (utilityItems.ts) & squire slot mapping
// ---------------------------------------------------------------------------

pub const SQUIRE_SLOTS: &[&str] = &[
    "squire_weapon1",
    "squire_weapon2",
    "squire_helmet",
    "squire_bodyarmour",
    "squire_gloves",
    "squire_boots",
];

pub fn is_squire_slot(slot: &str) -> bool {
    SQUIRE_SLOTS.contains(&slot)
}

pub fn squire_base_slot(slot: &str) -> &str {
    if is_squire_slot(slot) {
        slot.strip_prefix("squire_").unwrap_or(slot)
    } else {
        slot
    }
}

/// Returns the raw equipped item text for any player, flask/charm, jewel, or squire slot.
pub(crate) fn equipped_text_for_slot<'a>(
    request: &'a CalculateBuildRequest,
    slot: &str,
) -> Option<&'a str> {
    if let Some(node_str) = slot.strip_prefix("Jewel@") {
        let socket_node = node_str.parse::<u32>().ok()?;
        request
            .jewels
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .find(|j| j.socket_node == socket_node)
            .map(|j| j.text.as_str())
    } else if slot.starts_with("Flask ") || slot.starts_with("Charm ") {
        request
            .flasks
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .find(|f| f.slot == slot)
            .map(|f| f.text.as_str())
    } else if is_squire_slot(slot) {
        request
            .squire_items
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .find(|i| i.slot == slot)
            .map(|i| i.text.as_str())
    } else {
        request
            .items
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .find(|i| i.slot == slot)
            .map(|i| i.text.as_str())
    }
}

/// Updates an existing utility slot in place while keeping its `active` flag,
/// or appends a newly equipped utility with `active: true`. `None` removes it.
pub fn replace_utility(
    items: &[UtilitySlotInput],
    slot: &str,
    text: Option<&str>,
) -> Vec<UtilitySlotInput> {
    let Some(text) = text else {
        return items
            .iter()
            .filter(|item| item.slot != slot)
            .cloned()
            .collect();
    };
    if let Some(index) = items.iter().position(|item| item.slot == slot) {
        let mut out = Vec::with_capacity(items.len());
        out.extend(items[..index].iter().cloned());
        out.push(UtilitySlotInput {
            slot: slot.to_owned(),
            text: text.to_owned(),
            active: items[index].active,
        });
        out.extend(
            items[index + 1..]
                .iter()
                .filter(|item| item.slot != slot)
                .cloned(),
        );
        out
    } else {
        let mut out = items.to_vec();
        out.push(UtilitySlotInput {
            slot: slot.to_owned(),
            text: text.to_owned(),
            active: true,
        });
        out
    }
}

// ---------------------------------------------------------------------------
// Trade catalog & query types (trade.ts + tradeOptimizer.ts)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TradeStatTemplate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    pub id: String,
    pub line: String,
    pub value: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trade_line: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_lines: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_indices: Option<Vec<usize>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WeightedStat {
    #[serde(flatten)]
    pub template: TradeStatTemplate,
    pub weight: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeBase {
    pub name: String,
    pub category: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub level: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requirement_known: Option<bool>,
    #[serde(default)]
    pub implicits: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub affix_limit: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AffixKind {
    Prefix,
    Suffix,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TradeAffix {
    pub id: String,
    pub group: String,
    pub kind: AffixKind,
    #[serde(default)]
    pub level: u32,
    #[serde(default)]
    pub lines: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roll_lines: Option<Vec<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        alias = "nativeMidpoint"
    )]
    pub native_midpoint: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", alias = "rollSteps")]
    pub roll_steps: Option<Vec<Vec<String>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desecrated: Option<bool>,
    #[serde(default)]
    pub weights: Vec<(String, i64)>,
    #[serde(default)]
    pub stats: Vec<TradeStatTemplate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JewelSearchType {
    Base,
    Radius,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TradeSearchMod {
    pub id: String,
    pub source: String,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jewel_types: Option<Vec<JewelSearchType>>,
    #[serde(default)]
    pub level: u32,
    #[serde(default)]
    pub lines: Vec<String>,
    #[serde(default)]
    pub stats: Vec<TradeStatTemplate>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TradeCatalog {
    #[serde(default)]
    pub bases: Vec<TradeBase>,
    #[serde(default)]
    pub mods: Vec<TradeAffix>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search_mods: Option<Vec<TradeSearchMod>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gems: Option<Vec<TradeGem>>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TradeRealm {
    #[default]
    Intl,
    Tw,
    Cn,
}

impl TradeRealm {
    pub fn host(self) -> &'static str {
        match self {
            Self::Intl => "https://www.pathofexile.com",
            Self::Tw => "https://pathofexile.tw",
            Self::Cn => "https://poe.game.qq.com",
        }
    }

    pub fn default_league(self) -> &'static str {
        match self {
            Self::Intl => "Forbidden Rites",
            Self::Tw => "Standard",
            Self::Cn => "周年庆巅峰挑战",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TradePriceCap {
    pub max: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TradeQueryOptions {
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub realm: TradeRealm,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<TradePriceCap>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        alias = "minimumWeight"
    )]
    pub minimum_weight: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none", alias = "maxLevel")]
    pub max_level: Option<u32>,
    #[serde(default, alias = "includeUnique")]
    pub include_unique: bool,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        alias = "requiredStats"
    )]
    pub required_stats: Vec<String>,
    /// Listing availability filter (`securable` for instant buyout, `online`, `any`).
    /// When absent, defaults to `online` for Intl/Tw and `any` for Cn for legacy parity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GemTradeFilter {
    pub name: String,
    pub level: u32,
    pub quality: u32,
}

// ---------------------------------------------------------------------------
// Line normalization, number extraction & URI encoding (trade.ts)
// ---------------------------------------------------------------------------

/// Strips `{...}` annotations, trims, and replaces unsigned numbers with `#`.
pub fn normalize_trade_line(line: &str) -> String {
    let stripped = strip_brace_tags(line);
    let trimmed = stripped.trim();
    let bytes = trimmed.as_bytes();
    let mut out = String::with_capacity(trimmed.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            out.push('#');
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if i + 1 < bytes.len() && bytes[i] == b'.' && bytes[i + 1].is_ascii_digit() {
                i += 1;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
            }
        } else {
            let ch = trimmed[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

/// Scans a signed float (`-?\d+(?:\.\d+)?`) starting at byte index `start`.
fn scan_signed_number(s: &str, start: usize) -> Option<(f64, usize)> {
    let bytes = s.as_bytes();
    let mut i = start;
    if i < bytes.len() && bytes[i] == b'-' {
        i += 1;
    }
    let digits_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == digits_start {
        return None;
    }
    if i + 1 < bytes.len() && bytes[i] == b'.' && bytes[i + 1].is_ascii_digit() {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
    }
    let val = s[start..i].parse::<f64>().ok()?;
    Some((val, i))
}

fn extract_signed_numbers(s: &str) -> Vec<f64> {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let is_num_start = bytes[i].is_ascii_digit()
            || (bytes[i] == b'-' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit());
        if is_num_start && let Some((val, end)) = scan_signed_number(s, i) {
            out.push(val);
            i = end;
            continue;
        }
        i += 1;
    }
    out
}

/// Representative numeric value: midpoint of `A to B` range, else first signed number.
pub fn line_value(line: &str) -> Option<f64> {
    let clean = strip_brace_tags(line);
    let bytes = clean.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if (bytes[i].is_ascii_digit()
            || (bytes[i] == b'-' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit()))
            && let Some((first, end1)) = scan_signed_number(&clean, i)
        {
            if let Some(after_to) = clean[end1..].strip_prefix(" to ").or_else(|| {
                clean
                    .get(end1..end1 + 4)
                    .filter(|s| s.eq_ignore_ascii_case(" to "))
                    .map(|_| &clean[end1 + 4..])
            }) && let Some((second, _)) = scan_signed_number(after_to, 0)
            {
                return Some((first + second) / 2.0);
            }
            i = end1;
            continue;
        }
        i += 1;
    }
    extract_signed_numbers(&clean).into_iter().next()
}

/// Matches JS `Math.round(x * 1000) / 1000`.
#[inline]
pub fn round_3(x: f64) -> f64 {
    let r = (x * 1000.0 + 0.5).floor() / 1000.0;
    if r == 0.0 { 0.0 } else { r }
}

/// Rounds weights to 3 decimals, skips non-finite/zero/duplicates, caps at 32 filters.
pub fn trade_query_weights(weighted: &[WeightedStat]) -> Vec<WeightedStat> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for stat in weighted {
        let id = stat.template.id.trim();
        let weight = round_3(stat.weight);
        if id.is_empty() || !weight.is_finite() || weight == 0.0 || !seen.insert(id) {
            continue;
        }
        out.push(WeightedStat {
            template: stat.template.clone(),
            weight,
        });
        if out.len() >= 32 {
            break;
        }
    }
    out
}

/// Percent-encoding matching JS `encodeURIComponent`.
pub fn encode_uri_component(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len() * 2);
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            )
        {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    out
}

/// Builds the official trade2 search JSON query object.
pub fn build_trade_query(
    weighted: &[WeightedStat],
    options: &TradeQueryOptions,
) -> Result<Value, ApiError> {
    if options.category.is_empty() {
        return Err(ApiError::bad_request(
            "Select an item category before searching",
        ));
    }
    let weights = trade_query_weights(weighted);
    let mut stats_groups = Vec::new();
    if !weights.is_empty() {
        let mut group = serde_json::Map::new();
        group.insert("type".into(), json!("weight"));
        if let Some(min_w) = options.minimum_weight
            && min_w.is_finite()
            && min_w > 0.0
        {
            let rounded = round_3(min_w);
            if rounded.is_finite() && rounded > 0.0 {
                group.insert("value".into(), json!({ "min": rounded }));
            }
        }
        let filters: Vec<Value> = weights
            .iter()
            .map(|w| json!({ "id": w.template.id, "value": { "weight": w.weight } }))
            .collect();
        group.insert("filters".into(), Value::Array(filters));
        stats_groups.push(Value::Object(group));
    } else {
        stats_groups.push(json!({ "type": "and", "filters": [] }));
    }
    if !options.required_stats.is_empty() {
        let mut seen = BTreeSet::new();
        let filters: Vec<Value> = options
            .required_stats
            .iter()
            .map(|id| id.trim())
            .filter(|id| !id.is_empty() && seen.insert(*id))
            .map(|id| json!({ "id": id }))
            .collect();
        if !filters.is_empty() {
            stats_groups.push(json!({ "type": "and", "filters": filters }));
        }
    }

    let mut type_inner = serde_json::Map::new();
    type_inner.insert("category".into(), json!({ "option": options.category }));
    if !options.include_unique && !options.category.starts_with("gem") {
        type_inner.insert("rarity".into(), json!({ "option": "nonunique" }));
    }
    let mut filters_map = serde_json::Map::new();
    filters_map.insert(
        "type_filters".into(),
        json!({ "filters": Value::Object(type_inner) }),
    );
    if let Some(price) = &options.price
        && price.max.is_finite()
        && price.max > 0.0
    {
        let mut price_obj = serde_json::Map::new();
        price_obj.insert("max".into(), json!(price.max));
        if let Some(currency) = &price.currency
            && !currency.is_empty()
            && currency != "equiv"
        {
            price_obj.insert("option".into(), json!(currency));
        }
        filters_map.insert(
            "trade_filters".into(),
            json!({ "filters": { "price": Value::Object(price_obj) } }),
        );
    }
    if let Some(max_level) = options.max_level
        && max_level > 0
    {
        filters_map.insert(
            "req_filters".into(),
            json!({ "filters": { "lvl": { "max": max_level } } }),
        );
    }

    let sort = if !weights.is_empty() {
        json!({ "statgroup.0": "desc" })
    } else {
        json!({ "price": "asc" })
    };
    let status_option = options
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(match options.realm {
            TradeRealm::Cn => "any",
            TradeRealm::Intl | TradeRealm::Tw => "online",
        });

    Ok(json!({
        "query": {
            "status": { "option": status_option },
            "stats": stats_groups,
            "filters": Value::Object(filters_map),
        },
        "sort": sort,
    }))
}

fn validate_league_segment(league: &str) -> Result<&str, ApiError> {
    let trimmed = league.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains(['/', '\\', '?', '#'])
    {
        return Err(ApiError::bad_request(format!(
            "invalid trade league: {league:?}"
        )));
    }
    Ok(trimmed)
}

pub(crate) fn encode_trade_url_from_query(
    league: &str,
    query: &Value,
    realm: TradeRealm,
) -> Result<String, ApiError> {
    let league = validate_league_segment(league)?;
    let mut payload = query.clone();
    payload
        .as_object_mut()
        .ok_or_else(|| ApiError::bad_request("trade query must be an object"))?
        .insert("engine".into(), json!("new"));
    let encoded_query = serde_json::to_string(&payload)
        .map_err(|e| ApiError::from(format!("serialize trade query: {e}")))?;
    Ok(format!(
        "{}/trade2/search/poe2/{}?q={}",
        realm.host(),
        encode_uri_component(league),
        encode_uri_component(&encoded_query)
    ))
}

/// Builds a trade2 search URL with encoded `?q=` payload.
pub fn build_trade_url(
    league: &str,
    weighted: &[WeightedStat],
    options: &TradeQueryOptions,
) -> Result<String, ApiError> {
    let query = build_trade_query(weighted, options)?;
    encode_trade_url_from_query(league, &query, options.realm)
}

/// Builds a gem trade2 search URL with exact gem name, level, and quality filters.
pub fn gem_trade_url(
    league: &str,
    gem: &GemTradeFilter,
    options: &TradeQueryOptions,
) -> Result<String, ApiError> {
    let league = validate_league_segment(league)?;
    if gem.name.trim().is_empty() {
        return Err(ApiError::bad_request("gem name must not be empty"));
    }
    let mut query = build_trade_query(&[], options)?;
    let root = query.as_object_mut().expect("query root");
    root.insert("engine".into(), json!("new"));
    let inner = root
        .get_mut("query")
        .and_then(Value::as_object_mut)
        .expect("query inner");
    inner.insert("type".into(), json!(gem.name.trim()));
    let filters = inner
        .get_mut("filters")
        .and_then(Value::as_object_mut)
        .expect("filters");
    if let Some(type_filters) = filters
        .get_mut("type_filters")
        .and_then(|v| v.get_mut("filters"))
        .and_then(Value::as_object_mut)
    {
        type_filters.insert("quality".into(), json!({ "min": gem.quality }));
    }
    filters.insert(
        "misc_filters".into(),
        json!({ "filters": { "gem_level": { "min": gem.level } } }),
    );
    let encoded_query = serde_json::to_string(&query)
        .map_err(|e| ApiError::from(format!("serialize gem trade query: {e}")))?;
    Ok(format!(
        "{}/trade2/search/poe2/{}?q={}",
        options.realm.host(),
        encode_uri_component(league),
        encode_uri_component(&encoded_query)
    ))
}

// ---------------------------------------------------------------------------
// Equipment scoring & stat removals (equipmentScore.ts)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemScoreContribution {
    pub id: String,
    pub line: String,
    pub value: f64,
    pub weight: f64,
    pub score: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EquipmentScore {
    pub score: f64,
    pub complete: bool,
    pub matched_lines: usize,
    pub total_lines: usize,
    pub contributions: Vec<ItemScoreContribution>,
    pub unscored_lines: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StatRemoval {
    pub text: String,
    pub value: f64,
}

struct ParsedItemLine {
    index: usize,
    line: String,
    namespace: &'static str,
    implicit_header: Option<usize>,
    uncertain: bool,
}

fn is_rarity_line(line: &str) -> Option<&str> {
    let trimmed = line.trim();
    let (key, val) = split_colon_pair(trimmed)?;
    if key.eq_ignore_ascii_case("Rarity") || key == "稀有度" {
        let v = val.trim();
        (!v.is_empty()).then_some(v)
    } else {
        None
    }
}

fn parse_implicits_header(line: &str) -> Option<usize> {
    let (key, val) = split_colon_pair(line.trim())?;
    if key.eq_ignore_ascii_case("Implicits") || key == "固有词缀" || key == "固有詞綴" {
        let digits: String = val
            .trim()
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        digits.parse::<usize>().ok()
    } else {
        None
    }
}

pub(crate) fn split_colon_pair(s: &str) -> Option<(&str, &str)> {
    let pos = s.find([':', '：'])?;
    let sep_len = s[pos..].chars().next()?.len_utf8();
    Some((s[..pos].trim(), &s[pos + sep_len..]))
}

const METADATA_KEYS: &[&str] = &[
    "Item Class",
    "Rarity",
    "Item Level",
    "Requirements",
    "Level",
    "LevelReq",
    "Str",
    "Dex",
    "Int",
    "Sockets",
    "Rune",
    "Soul Core",
    "Charm Slots",
    "Armour",
    "Evasion",
    "Evasion Rating",
    "Energy Shield",
    "Spirit",
    "Ward",
    "Runic Ward",
    "Block",
    "Block Chance",
    "Quality",
    "Physical Damage",
    "Elemental Damage",
    "Chaos Damage",
    "Critical Hit Chance",
    "Critical Strike Chance",
    "Attacks per Second",
    "Weapon Range",
    "Unique ID",
    "Item ID",
    "Note",
    "Selected Variant",
    "Variant",
    "Radius",
    "Talisman Tier",
    "Limited to",
    "Crafted",
    "Prefix",
    "Suffix",
    "Catalyst",
    "CatalystQuality",
    "物品类别",
    "物品類別",
    "稀有度",
    "物品等级",
    "物品等級",
    "需求",
    "需求等级",
    "需求等級",
    "需求力量",
    "需求敏捷",
    "需求智慧",
    "插槽",
    "符文",
    "灵核",
    "靈魂核心",
    "咒符插槽",
    "護符插槽",
    "护甲",
    "護甲",
    "闪避",
    "闪避值",
    "閃避",
    "閃避值",
    "能量护盾",
    "能量護盾",
    "精魂",
    "结界",
    "結界",
    "格挡几率",
    "格擋機率",
    "品质",
    "品質",
    "物理伤害",
    "物理傷害",
    "元素伤害",
    "元素傷害",
    "混沌伤害",
    "混沌傷害",
    "暴击几率",
    "暴擊機率",
    "每秒攻击次数",
    "每秒攻擊次數",
    "武器范围",
    "武器範圍",
    "唯一 ID",
    "范围",
    "範圍",
    "限装",
    "限裝",
];

const METADATA_FLAGS: &[&str] = &[
    "Corrupted",
    "Twice Corrupted",
    "Mirrored",
    "Unidentified",
    "Split",
    "Sanctified",
    "Has Alt Variant",
    "已腐化",
    "已汙染",
    "二次腐化",
    "二次汙染",
    "已镜像",
    "已複製",
    "未鉴定",
    "未鑑定",
    "已分割",
    "已圣化",
    "已聖化",
];

fn is_metadata_line(raw: &str) -> bool {
    let trimmed = raw.trim();
    if let Some((key, _)) = split_colon_pair(trimmed)
        && METADATA_KEYS.iter().any(|k| key.eq_ignore_ascii_case(k))
    {
        return true;
    }
    if METADATA_FLAGS.iter().any(|&flag| {
        if flag.eq_ignore_ascii_case("Has Alt Variant") {
            trimmed
                .get(..flag.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(flag))
        } else {
            trimmed.eq_ignore_ascii_case(flag)
        }
    }) {
        return true;
    }
    if trimmed
        .get(..8)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("Requires"))
    {
        let next = trimmed.get(8..).and_then(|rest| rest.chars().next());
        if next.is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_') {
            return true;
        }
    }
    false
}

fn has_source_marker(line: &str, source: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    if lower.contains(&format!("{{{source}}}")) || lower.contains(&format!("({source})")) {
        return true;
    }
    match source {
        "rune" => {
            line.contains("（符文）")
                || line.contains("(符文)")
                || line.contains("（灵核）")
                || line.contains("(灵核)")
                || line.contains("（靈魂核心）")
                || line.contains("(靈魂核心)")
        }
        "enchant" => {
            line.contains("（已附魔）")
                || line.contains("(已附魔)")
                || line.contains("（附魔）")
                || line.contains("(附魔)")
        }
        "implicit" => {
            line.contains("（固定）")
                || line.contains("(固定)")
                || line.contains("（固有）")
                || line.contains("(固有)")
        }
        _ => false,
    }
}

fn clean_score_line(line: &str) -> String {
    let stripped = strip_brace_tags(line);
    let mut out = String::with_capacity(stripped.len());
    let mut i = 0;
    while i < stripped.len() {
        let rest = &stripped[i..];
        let ws_len = rest
            .find(|c: char| !c.is_whitespace())
            .unwrap_or(rest.len());
        let after_ws = &rest[ws_len..];
        // Match \s*\((?:[a-z]+|tier:\s*\d+)\)
        if let Some(after_open) = after_ws.strip_prefix('(')
            && let Some(close) = after_open.find(')')
        {
            let inner = &after_open[..close];
            let is_alpha = !inner.is_empty() && inner.bytes().all(|b| b.is_ascii_alphabetic());
            let is_tier = inner
                .get(..5)
                .is_some_and(|p| p.eq_ignore_ascii_case("tier:"))
                && {
                    let tail = inner[5..].trim_start();
                    !tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit())
                };
            if is_alpha || is_tier {
                i += ws_len + 1 + close + 1;
                continue;
            }
        }
        // Match \s*（[^）]+）
        if let Some(after_open) = after_ws.strip_prefix('（')
            && let Some(close) = after_open.find('）')
            && close > 0
        {
            i += ws_len + '（'.len_utf8() + close + '）'.len_utf8();
            continue;
        }
        // Match \s*\[(?:augmented|crafted|fractured)\]
        if let Some(after_open) = after_ws.strip_prefix('[')
            && let Some(close) = after_open.find(']')
        {
            let inner = &after_open[..close];
            if inner.eq_ignore_ascii_case("augmented")
                || inner.eq_ignore_ascii_case("crafted")
                || inner.eq_ignore_ascii_case("fractured")
            {
                i += ws_len + 1 + close + 1;
                continue;
            }
        }
        let ch = rest.chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out.trim().to_owned()
}

fn item_lines(text: &str) -> Vec<ParsedItemLine> {
    let lines: Vec<&str> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).trim())
        .collect();
    let Some(rarity_idx) = lines.iter().position(|line| is_rarity_line(line).is_some()) else {
        return Vec::new();
    };
    let separator = lines[rarity_idx + 1..]
        .iter()
        .position(|&line| line == "--------")
        .map(|offset| rarity_idx + 1 + offset);
    let rarity_upper = lines[rarity_idx].to_ascii_uppercase();
    let max_names = if rarity_upper.contains("RARE")
        || rarity_upper.contains("UNIQUE")
        || lines[rarity_idx].contains("稀有")
        || lines[rarity_idx].contains("传奇")
        || lines[rarity_idx].contains("傳奇")
    {
        2
    } else {
        1
    };
    let mut start = rarity_idx + 1;
    let mut names = 0;
    while start < lines.len() && names < max_names && !is_metadata_line(lines[start]) {
        if !lines[start].is_empty() {
            names += 1;
        }
        start += 1;
    }
    if max_names == 1 && lines.get(start) == lines.get(rarity_idx + 1) {
        start += 1;
    }
    if let Some(sep) = separator
        && start <= sep
        && !lines[start..sep].iter().any(|l| is_metadata_line(l))
    {
        start = sep + 1;
    }
    let mut implicits = 0usize;
    let mut implicit_header = None;
    let mut result = Vec::new();
    for (index, &raw) in lines.iter().enumerate().skip(start) {
        if raw.is_empty() || raw == "--------" {
            continue;
        }
        if let Some(count) = parse_implicits_header(raw) {
            implicits = count;
            implicit_header = Some(index);
            continue;
        }
        if is_metadata_line(raw) {
            continue;
        }
        let counted = implicits > 0;
        if counted {
            implicits -= 1;
        }
        let namespace = if has_source_marker(raw, "rune") {
            "rune"
        } else if has_source_marker(raw, "enchant") {
            "enchant"
        } else if counted || has_source_marker(raw, "implicit") {
            "implicit"
        } else {
            "explicit"
        };
        result.push(ParsedItemLine {
            index,
            line: clean_score_line(raw),
            namespace,
            implicit_header: counted.then_some(implicit_header).flatten(),
            uncertain: raw.contains("{variant:"),
        });
    }
    result
}

fn has_unresolved_roll_range(line: &str) -> bool {
    let mut rest = line;
    while let Some(open) = rest.find('(') {
        let after_open = &rest[open + 1..];
        if let Some(close) = after_open.find(')') {
            let inside = &after_open[..close];
            if let Some((_, end1)) = scan_signed_number(inside, 0) {
                let tail = inside[end1..].trim_start();
                if let Some(after_dash) = tail.strip_prefix('-') {
                    let after_dash = after_dash.trim_start();
                    if let Some((_, end2)) = scan_signed_number(after_dash, 0)
                        && end2 == after_dash.len()
                    {
                        return true;
                    }
                }
            }
            rest = &after_open[close + 1..];
        } else {
            break;
        }
    }
    false
}

fn numeric_value(line: &str, template: &TradeStatTemplate, reference_line: &str) -> Option<f64> {
    let Some(indices) = &template.value_indices else {
        return line_value(&line.to_ascii_lowercase());
    };
    if indices.is_empty() {
        return Some(1.0);
    }
    let numbers = extract_signed_numbers(line);
    let reference = extract_signed_numbers(reference_line);
    if numbers.len() != reference.len() {
        return None;
    }
    for (idx, (&n, &r)) in numbers.iter().zip(&reference).enumerate() {
        if !indices.contains(&idx) && n != r {
            return None;
        }
    }
    let mut sum = 0.0;
    for &idx in indices {
        sum += *numbers.get(idx)?;
    }
    Some(sum / indices.len() as f64)
}

/// Pre-indexed trade stat template lookup keyed by `(namespace, normalized_signature)`.
struct TemplateIndex<'a> {
    by_sig: BTreeMap<(&'a str, String), Vec<(&'a TradeStatTemplate, &'a str)>>,
    max_lines: usize,
}

impl<'a> TemplateIndex<'a> {
    fn build(templates: &'a [TradeStatTemplate]) -> Self {
        let mut by_sig: BTreeMap<(&'a str, String), Vec<(&'a TradeStatTemplate, &'a str)>> =
            BTreeMap::new();
        let mut max_lines = 1usize;
        for stat in templates {
            if let Some(lines) = &stat.source_lines {
                max_lines = max_lines.max(lines.len());
            }
            let Some((ns, _)) = stat.id.split_once('.') else {
                continue;
            };
            for candidate in std::iter::once(stat.line.as_str()).chain(stat.trade_line.as_deref()) {
                let sig = normalize_trade_line(&clean_score_line(candidate)).to_ascii_lowercase();
                by_sig.entry((ns, sig)).or_default().push((stat, candidate));
            }
        }
        Self { by_sig, max_lines }
    }

    fn match_stat(&self, line: &str, namespace: &str) -> Option<(String, f64)> {
        if has_unresolved_roll_range(line) {
            return None;
        }
        let signature = normalize_trade_line(line).to_ascii_lowercase();
        let candidates = self.by_sig.get(&(namespace, signature))?;
        let mut matched_id: Option<&str> = None;
        let mut first_match: Option<(&TradeStatTemplate, &str)> = None;
        for &(stat, candidate) in candidates {
            if numeric_value(line, stat, candidate).is_some() {
                if let Some(prev_id) = matched_id {
                    if prev_id != stat.id {
                        return None;
                    }
                } else {
                    matched_id = Some(stat.id.as_str());
                    first_match = Some((stat, candidate));
                }
            }
        }
        let (template, candidate) = first_match?;
        let value = numeric_value(line, template, candidate)?;
        let reference = numeric_value(candidate, template, candidate)?;
        if reference == 0.0 {
            return None;
        }
        Some((template.id.clone(), value * template.value / reference))
    }
}

struct MatchedLineGroup {
    rows: Vec<ParsedItemLine>,
    line: String,
    matched: Option<(String, f64)>,
}

fn matched_item_stats(
    text: &str,
    namespaces: &BTreeSet<String>,
    templates: &[TradeStatTemplate],
) -> Vec<MatchedLineGroup> {
    let index_table = TemplateIndex::build(templates);
    let lines: Vec<ParsedItemLine> = item_lines(text)
        .into_iter()
        .filter(|row| {
            namespaces.contains(row.namespace)
                && !(row.namespace == "enchant"
                    && row
                        .line
                        .get(..10)
                        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("Allocates ")))
        })
        .collect();
    let max_lines = index_table.max_lines;
    let mut groups = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        let mut chosen_count = 1usize;
        let mut chosen_line = lines[index].line.clone();
        let mut chosen_match = None;
        let upper = max_lines.min(lines.len() - index);
        for count in (1..=upper).rev() {
            let slice = &lines[index..index + count];
            let valid_span = slice.iter().enumerate().all(|(offset, row)| {
                !row.uncertain
                    && row.namespace == slice[0].namespace
                    && (offset == 0 || row.index == slice[offset - 1].index + 1)
            });
            if !valid_span {
                continue;
            }
            let joined = slice
                .iter()
                .map(|r| r.line.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            if let Some(m) = index_table.match_stat(&joined, slice[0].namespace) {
                chosen_count = count;
                chosen_line = joined;
                chosen_match = Some(m);
                break;
            }
        }
        let rows: Vec<ParsedItemLine> = lines[index..index + chosen_count]
            .iter()
            .map(|r| ParsedItemLine {
                index: r.index,
                line: r.line.clone(),
                namespace: r.namespace,
                implicit_header: r.implicit_header,
                uncertain: r.uncertain,
            })
            .collect();
        groups.push(MatchedLineGroup {
            rows,
            line: chosen_line,
            matched: chosen_match,
        });
        index += chosen_count;
    }
    groups
}

/// Scores an item's lines against the rounded trade query weights (max 32 filters).
pub fn score_equipment(
    text: &str,
    weighted: &[WeightedStat],
    templates: &[TradeStatTemplate],
) -> EquipmentScore {
    let query_weights = trade_query_weights(weighted);
    let weights: BTreeMap<&str, f64> = query_weights
        .iter()
        .map(|s| (s.template.id.as_str(), s.weight))
        .collect();
    let mut namespaces = BTreeSet::from(["explicit".to_owned()]);
    for stat in &query_weights {
        if let Some((ns, _)) = stat.template.id.split_once('.') {
            namespaces.insert(ns.to_owned());
        }
    }
    let groups = matched_item_stats(text, &namespaces, templates);
    let mut contributions = Vec::new();
    let mut unscored_lines = Vec::new();
    for group in &groups {
        let Some((id, value)) = &group.matched else {
            unscored_lines.push(group.line.clone());
            continue;
        };
        let weight = weights.get(id.as_str()).copied().unwrap_or(0.0);
        if weight != 0.0 {
            contributions.push(ItemScoreContribution {
                id: id.clone(),
                line: group.line.clone(),
                value: *value,
                weight,
                score: value * weight,
            });
        }
    }
    let has_rarity = text
        .split('\n')
        .any(|l| is_rarity_line(l.strip_suffix('\r').unwrap_or(l)).is_some());
    EquipmentScore {
        score: contributions.iter().map(|c| c.score).sum(),
        complete: has_rarity && unscored_lines.is_empty(),
        matched_lines: groups.len() - unscored_lines.len(),
        total_lines: groups.len(),
        contributions,
        unscored_lines,
    }
}

/// Builds per-stat removal item texts for marginal contribution probes.
pub fn trade_stat_removals(
    text: &str,
    templates: &[TradeStatTemplate],
) -> BTreeMap<String, StatRemoval> {
    let namespaces: BTreeSet<String> = templates
        .iter()
        .filter_map(|s| s.id.split_once('.').map(|(ns, _)| ns.to_owned()))
        .collect();
    let groups = matched_item_stats(text, &namespaces, templates);
    let raw_lines: Vec<&str> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    let mut ids = BTreeSet::new();
    for g in &groups {
        if let Some((id, _)) = &g.matched {
            ids.insert(id.clone());
        }
    }
    let mut result = BTreeMap::new();
    for id in ids {
        let mut removed = BTreeSet::new();
        let mut implicit_counts: BTreeMap<usize, usize> = BTreeMap::new();
        let mut total_value = 0.0;
        for g in &groups {
            if let Some((gid, val)) = &g.matched
                && *gid == id
            {
                total_value += *val;
                for row in &g.rows {
                    removed.insert(row.index);
                    if let Some(hdr) = row.implicit_header {
                        *implicit_counts.entry(hdr).or_insert(0) += 1;
                    }
                }
            }
        }
        let rewritten: Vec<String> = raw_lines
            .iter()
            .enumerate()
            .filter(|&(idx, _)| !removed.contains(&idx))
            .map(|(idx, &line)| {
                if let Some(&delta) = implicit_counts.get(&idx)
                    && let Some(old_count) = parse_implicits_header(line)
                    && let Some(pos) = line.find([':', '：'])
                {
                    let sep_len = line[pos..].chars().next().map_or(1, char::len_utf8);
                    let after = &line[pos + sep_len..];
                    let ws = after
                        .find(|c: char| !c.is_whitespace())
                        .unwrap_or(after.len());
                    let new_count = old_count.saturating_sub(delta);
                    let rest_after_num =
                        after[ws..].trim_start_matches(|c: char| c.is_ascii_digit());
                    return format!(
                        "{}{}{new_count}{rest_after_num}",
                        &line[..pos + sep_len],
                        &after[..ws]
                    );
                }
                line.to_owned()
            })
            .collect();
        result.insert(
            id,
            StatRemoval {
                text: rewritten.join("\n"),
                value: total_value,
            },
        );
    }
    result
}

const ROLLED_DEFENCE_KEYS: &[&str] = &[
    "Armour",
    "Evasion",
    "Evasion Rating",
    "Energy Shield",
    "Spirit",
    "Ward",
    "Runic Ward",
    "护甲",
    "護甲",
    "闪避",
    "闪避值",
    "閃避",
    "閃避值",
    "能量护盾",
    "能量護盾",
    "精魂",
    "结界",
    "結界",
];

/// Strips rolled defence property lines before local-affix marginal probes.
pub fn item_for_affix_probes(text: &str) -> String {
    text.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .filter(|line| {
            split_colon_pair(line.trim()).is_none_or(|(key, _)| !ROLLED_DEFENCE_KEYS.contains(&key))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// ---------------------------------------------------------------------------
// Trade mechanics & affix tiers (tradeMechanics.ts + affixTiers.ts)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SituationalKind {
    Projectiles,
    Area,
    Debuff,
    Buff,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SituationalAffix {
    pub id: String,
    pub line: String,
    pub value: f64,
    pub kind: SituationalKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta: Option<f64>,
}

fn contains_word_ci(haystack: &str, word: &str) -> bool {
    let lower = haystack.to_ascii_lowercase();
    let needle = word.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find(&needle) {
        let start = pos + rel;
        let end = start + needle.len();
        let left_ok =
            start == 0 || !bytes[start - 1].is_ascii_alphanumeric() && bytes[start - 1] != b'_';
        let right_ok =
            end == bytes.len() || !bytes[end].is_ascii_alphanumeric() && bytes[end] != b'_';
        if left_ok && right_ok {
            return true;
        }
        pos = start + 1;
    }
    false
}

/// Classifies utility/situational affixes separately from direct DPS/EHP weights.
pub fn situational_affix(
    stat: &TradeStatTemplate,
    before: &BTreeMap<String, f64>,
    after: &BTreeMap<String, f64>,
) -> Option<SituationalAffix> {
    let lower = stat.line.to_ascii_lowercase();
    if lower.contains(
        "surpassing chance to gain a puppet master stack whenever you use a command skill",
    ) {
        return Some(SituationalAffix {
            id: stat.id.clone(),
            line: stat.line.clone(),
            value: stat.value,
            kind: SituationalKind::Buff,
            delta: None,
        });
    }
    for (metric, kind) in [
        ("ProjectileCount", SituationalKind::Projectiles),
        ("AoeRadius", SituationalKind::Area),
    ] {
        let prev = before.get(metric).copied().unwrap_or(0.0);
        let next = after.get(metric).copied().unwrap_or(0.0);
        let delta = next - prev;
        if prev > 0.0 && delta.is_finite() && delta > 0.0 {
            return Some(SituationalAffix {
                id: stat.id.clone(),
                line: stat.line.clone(),
                value: stat.value,
                kind,
                delta: Some(delta),
            });
        }
    }
    let is_debuff = ["exposure", "wither", "withered", "intimidate", "unnerve"]
        .iter()
        .any(|w| contains_word_ci(&stat.line, w))
        || lower.contains("curse enemies")
        || (lower.contains("enemies you ") && lower.contains("curse"))
        || [
            "chance to shock",
            "chance to chill",
            "chance to freeze",
            "chance to electrocute",
        ]
        .iter()
        .any(|p| lower.contains(p));
    if is_debuff {
        return Some(SituationalAffix {
            id: stat.id.clone(),
            line: stat.line.clone(),
            value: stat.value,
            kind: SituationalKind::Debuff,
            delta: None,
        });
    }
    None
}

pub fn max_affix_item_level(character_level: u32) -> u32 {
    let raw = (((character_level as f64 + 1.0) / 0.8).ceil() as u32).saturating_sub(1);
    raw.min(100)
}

fn affix_signature(line: &str) -> String {
    let stripped = clean_line_text(&strip_brace_tags(line));
    let cleaned = clean_score_line(&stripped);
    let normalized = normalize_trade_line(&cleaned).to_lowercase();
    normalized.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Evaluates an affix's `roll_lines` at normalized roll `0.0..=1.0`.
pub fn affix_roll_lines(affix: &TradeAffix, roll: f64) -> Result<Vec<String>, ApiError> {
    let Some(roll_lines) = &affix.roll_lines else {
        return Err(ApiError::bad_request("missing-ranges"));
    };
    if !roll.is_finite() || !(0.0..=1.0).contains(&roll) {
        return Err(ApiError::bad_request("invalid-roll"));
    }
    if roll == 0.5
        && let Some(mid) = &affix.native_midpoint
    {
        return Ok(mid.clone());
    }
    let mut range_index = 0usize;
    let out = roll_lines
        .iter()
        .map(|line| {
            let mut result = String::with_capacity(line.len());
            let mut rest = line.as_str();
            while let Some(open) = rest.find('(') {
                result.push_str(&rest[..open]);
                let after_open = &rest[open + 1..];
                if let Some(close) = after_open.find(')') {
                    let inside = &after_open[..close];
                    if let Some((low_val, end1)) = scan_signed_number(inside, 0)
                        && let Some(after_dash) = inside[end1..].strip_prefix('-')
                        && let Some((high_val, end2)) = scan_signed_number(after_dash, 0)
                        && end2 == after_dash.len()
                    {
                        let low_str = &inside[..end1];
                        let high_str = after_dash;
                        let step_idx = range_index;
                        range_index += 1;
                        if let Some(steps) = affix
                            .roll_steps
                            .as_ref()
                            .and_then(|all| all.get(step_idx))
                            .filter(|s| !s.is_empty())
                        {
                            let idx = (roll * (steps.len() - 1) as f64).round() as usize;
                            result.push_str(&steps[idx.min(steps.len() - 1)]);
                        } else {
                            let precision = if affix.native_midpoint.is_some() {
                                let p1 = low_str.split('.').nth(1).map_or(0, str::len);
                                let p2 = high_str.split('.').nth(1).map_or(0, str::len);
                                p1.max(p2)
                            } else {
                                4
                            };
                            let interp = low_val + (high_val - low_val) * roll;
                            let formatted = format!("{interp:.precision$}");
                            let trimmed = formatted
                                .parse::<f64>()
                                .map(|v| format!("{v}"))
                                .unwrap_or(formatted);
                            result.push_str(&trimmed);
                        }
                        rest = &after_open[close + 1..];
                        continue;
                    }
                }
                result.push('(');
                rest = after_open;
            }
            result.push_str(rest);
            result
        })
        .collect();
    Ok(out)
}

/// All tiers belonging to the same affix family, ranked strongest (T1) first.
pub fn affix_family<'a>(affix: &TradeAffix, pool: &'a [TradeAffix]) -> Vec<&'a TradeAffix> {
    let mut key_lines: Vec<String> = affix.lines.iter().map(|l| affix_signature(l)).collect();
    key_lines.sort_unstable();
    let key = key_lines.join("\n");
    let magnitude = |candidate: &TradeAffix| -> f64 {
        let lines = candidate
            .roll_lines
            .as_ref()
            .and_then(|_| affix_roll_lines(candidate, 1.0).ok())
            .unwrap_or_else(|| candidate.lines.clone());
        lines
            .iter()
            .flat_map(|l| extract_signed_numbers(l))
            .map(f64::abs)
            .sum()
    };
    let mut matches: Vec<&TradeAffix> = pool
        .iter()
        .filter(|c| {
            if c.domain != affix.domain || c.group != affix.group || c.kind != affix.kind {
                return false;
            }
            let mut c_lines: Vec<String> = c.lines.iter().map(|l| affix_signature(l)).collect();
            c_lines.sort_unstable();
            c_lines.join("\n") == key
        })
        .collect();
    matches.sort_by(|a, b| {
        b.level
            .cmp(&a.level)
            .then_with(|| cmp_f64_desc(magnitude(a), magnitude(b)))
            .then_with(|| b.id.cmp(&a.id))
    });
    matches
}

// ---------------------------------------------------------------------------
// Catalog slot/base/affix pool filters (tradeOptimizer.ts)
// ---------------------------------------------------------------------------

const SQUIRE_MAIN_HAND_CATEGORIES: &[&str] = &[
    "weapon.onesword",
    "weapon.twosword",
    "weapon.onemace",
    "weapon.twomace",
    "weapon.warstaff",
    "weapon.spear",
    "weapon.dagger",
    "weapon.flail",
    "weapon.oneaxe",
    "weapon.twoaxe",
];

const SQUIRE_OFF_HAND_CATEGORIES: &[&str] = &[
    "weapon.onesword",
    "weapon.onemace",
    "weapon.spear",
    "weapon.dagger",
    "weapon.flail",
    "weapon.oneaxe",
    "armour.shield",
    "armour.buckler",
];

const WEAPON2_CATEGORIES: &[&str] = &[
    "armour.quiver",
    "armour.shield",
    "armour.buckler",
    "armour.focus",
    "weapon.onemace",
    "weapon.wand",
    "weapon.sceptre",
    "weapon.flail",
    "weapon.spear",
    "weapon.claw",
    "weapon.dagger",
    "weapon.onesword",
    "weapon.oneaxe",
];

pub fn bases_for_slot<'a>(catalog: &'a TradeCatalog, slot: &str) -> Vec<&'a TradeBase> {
    let is_squire = is_squire_slot(slot);
    if slot.starts_with("squire_") && !is_squire {
        return Vec::new();
    }
    let normalized = squire_base_slot(slot);
    catalog
        .bases
        .iter()
        .filter(|base| {
            if let Some(node_str) = normalized.strip_prefix("Jewel@") {
                return node_str.parse::<u32>().is_ok() && base.category == "jewel";
            }
            if normalized == "Flask 1" {
                return base.category == "flask.life";
            }
            if normalized == "Flask 2" {
                return base.category == "flask.mana";
            }
            if pobr_calc::calc::utility::CHARM_SLOTS.contains(&normalized) {
                return base.domain.as_deref() == Some("charm");
            }
            if normalized == "weapon1" {
                return if is_squire {
                    SQUIRE_MAIN_HAND_CATEGORIES.contains(&base.category.as_str())
                } else {
                    base.category.starts_with("weapon.")
                };
            }
            if normalized == "weapon2" {
                return if is_squire {
                    SQUIRE_OFF_HAND_CATEGORIES.contains(&base.category.as_str())
                } else {
                    WEAPON2_CATEGORIES.contains(&base.category.as_str())
                };
            }
            match normalized {
                "helmet" => base.category == "armour.helmet",
                "bodyarmour" => base.category == "armour.chest",
                "gloves" => base.category == "armour.gloves",
                "boots" => base.category == "armour.boots",
                "amulet" => base.category == "accessory.amulet",
                "ring1" | "ring2" | "ring3" => base.category == "accessory.ring",
                "belt" => base.category == "accessory.belt",
                _ => false,
            }
        })
        .collect()
}

pub fn jewel_search_type(base: &TradeBase) -> JewelSearchType {
    if base.tags.iter().any(|t| t == "radius_jewel") {
        JewelSearchType::Radius
    } else {
        JewelSearchType::Base
    }
}

pub fn reference_base<'a>(
    catalog: &'a TradeCatalog,
    slot: &str,
    item_text: &str,
    category: Option<&str>,
    max_level: u32,
    jewel_type: Option<JewelSearchType>,
) -> Option<&'a TradeBase> {
    let mut available: Vec<&TradeBase> = bases_for_slot(catalog, slot)
        .into_iter()
        .filter(|base| jewel_type.is_none_or(|jt| jewel_search_type(base) == jt))
        .collect();
    if slot.starts_with("Jewel@") {
        available.sort_by_key(|b| b.tags.len());
    }
    let lines: BTreeSet<&str> = item_text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).trim())
        .collect();
    let equipped = available
        .iter()
        .copied()
        .find(|base| lines.contains(base.name.as_str()));
    let search_category = category.or_else(|| equipped.map(|b| b.category.as_str()));
    if let Some(eq) = equipped
        && eq.level <= max_level
        && category.is_none_or(|cat| eq.category == cat)
    {
        return Some(eq);
    }
    available.into_iter().find(|base| {
        base.level <= max_level && search_category.is_none_or(|cat| base.category == cat)
    })
}

fn first_matching_weight(affix: &TradeAffix, tags: &[String]) -> i64 {
    affix
        .weights
        .iter()
        .find(|(tag, _)| tags.iter().any(|t| t == tag))
        .map_or(0, |&(_, w)| w)
}

/// First matching spawn weight wins (including zero exclusions), keeping highest tier per effect.
pub fn affix_pool(catalog: &TradeCatalog, base: &TradeBase, item_level: u32) -> Vec<TradeAffix> {
    let mut strongest: BTreeMap<String, &TradeAffix> = BTreeMap::new();
    for affix in &catalog.mods {
        if affix.domain != base.domain {
            continue;
        }
        if affix.level > item_level || first_matching_weight(affix, &base.tags) <= 0 {
            continue;
        }
        let norm_lines: Vec<String> = affix
            .lines
            .iter()
            .map(|l| normalize_trade_line(l))
            .collect();
        let key = format!("{}:{}", affix.group, norm_lines.join("\n"));
        match strongest.get(&key) {
            Some(&prev)
                if prev.level > affix.level
                    || (prev.level == affix.level && prev.id >= affix.id) => {}
            _ => {
                strongest.insert(key, affix);
            }
        }
    }
    let mut out: Vec<TradeAffix> = strongest.into_values().cloned().collect();
    out.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    out
}

pub fn category_affix_pool(
    catalog: &TradeCatalog,
    category: &str,
    item_level: u32,
    max_level: u32,
    jewel_type: Option<JewelSearchType>,
) -> Vec<TradeAffix> {
    let mut seen_profiles: BTreeSet<(Option<&str>, &[String])> = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for base in catalog.bases.iter().filter(|base| {
        base.category == category
            && base.level <= max_level
            && jewel_type.is_none_or(|jt| jewel_search_type(base) == jt)
    }) {
        if !seen_profiles.insert((base.domain.as_deref(), base.tags.as_slice())) {
            continue;
        }
        for affix in affix_pool(catalog, base, item_level) {
            if seen.insert(affix.id.clone()) {
                out.push(affix);
            }
        }
    }
    out
}

pub fn category_affix_tiers(
    catalog: &TradeCatalog,
    category: &str,
    max_level: u32,
    jewel_type: Option<JewelSearchType>,
) -> Vec<TradeAffix> {
    let mut seen_profiles: BTreeSet<(Option<&str>, &[String])> = BTreeSet::new();
    let bases: Vec<&TradeBase> = catalog
        .bases
        .iter()
        .filter(|base| {
            base.category == category
                && base.level <= max_level
                && jewel_type.is_none_or(|jt| jewel_search_type(base) == jt)
                && seen_profiles.insert((base.domain.as_deref(), base.tags.as_slice()))
        })
        .collect();
    catalog
        .mods
        .iter()
        .filter(|affix| {
            bases.iter().any(|base| {
                affix.domain == base.domain && first_matching_weight(affix, &base.tags) > 0
            })
        })
        .cloned()
        .collect()
}

pub fn category_search_mods(
    catalog: &TradeCatalog,
    category: &str,
    item_level: u32,
    jewel_type: Option<JewelSearchType>,
) -> Vec<TradeSearchMod> {
    catalog
        .search_mods
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .filter(|m| {
            m.categories.iter().any(|c| c == category)
                && m.level <= item_level
                && jewel_type.is_none_or(|jt| {
                    m.jewel_types
                        .as_ref()
                        .is_none_or(|types| types.contains(&jt))
                })
        })
        .cloned()
        .collect()
}

pub fn combination_legal(mods: &[&TradeAffix], limit: usize) -> bool {
    let mut groups = BTreeSet::new();
    let mut prefixes = 0usize;
    let mut suffixes = 0usize;
    for m in mods {
        if !groups.insert(m.group.as_str()) {
            return false;
        }
        match m.kind {
            AffixKind::Prefix => prefixes += 1,
            AffixKind::Suffix => suffixes += 1,
        }
    }
    prefixes <= limit && suffixes <= limit
}

pub fn combination_text(base: &TradeBase, mods: &[&TradeAffix], item_level: u32) -> String {
    let mut lines = Vec::new();
    if base.affix_limit == Some(1) {
        lines.push("Rarity: MAGIC".to_owned());
        lines.push(base.name.clone());
    } else {
        lines.push("Rarity: RARE".to_owned());
        lines.push("Upgrade Reference".to_owned());
        lines.push(base.name.clone());
    }
    lines.push(format!("Item Level: {item_level}"));
    if let Some(radius) = &base.radius
        && !radius.is_empty()
    {
        lines.push(format!("Radius: {radius}"));
    }
    lines.push(format!("Implicits: {}", base.implicits.len()));
    lines.extend(base.implicits.iter().cloned());
    for m in mods {
        lines.extend(m.lines.iter().cloned());
    }
    lines.join("\n")
}

/// Builds a [`VariantInput`] replacing only `slot` while retaining all other equipped sources.
pub fn trade_item_variant(request: &CalculateBuildRequest, slot: &str, text: &str) -> VariantInput {
    if let Some(node_str) = slot.strip_prefix("Jewel@")
        && let Ok(socket_node) = node_str.parse::<u32>()
    {
        let mut jewels: Vec<JewelInput> = request
            .jewels
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .filter(|j| j.socket_node != socket_node)
            .cloned()
            .collect();
        jewels.push(JewelInput {
            socket_node,
            text: text.to_owned(),
            timeless_choices: BTreeMap::new(),
        });
        return VariantInput {
            jewels: Some(jewels),
            ..Default::default()
        };
    }
    if slot.starts_with("Flask ") || slot.starts_with("Charm ") {
        return VariantInput {
            flasks: Some(replace_utility(
                request.flasks.as_deref().unwrap_or(&[]),
                slot,
                Some(text),
            )),
            ..Default::default()
        };
    }
    VariantInput {
        set_items: vec![SlotItemInput {
            slot: slot.to_owned(),
            text: text.to_owned(),
        }],
        ..Default::default()
    }
}

// ---------------------------------------------------------------------------
// Affix weight & beam combination optimizer (tradeOptimizer.ts)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeAffixTierRow {
    pub tier: usize,
    pub level: u32,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeAffixReference {
    pub mod_id: String,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<usize>,
    pub tiers: Vec<TradeAffixTierRow>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeightedAffixResult {
    #[serde(flatten)]
    pub weighted: WeightedStat,
    pub gain: f64,
    pub gain_percent: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<TradeAffixReference>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TradeCombination {
    pub mods: Vec<TradeAffix>,
    pub text: String,
    pub stats: BTreeMap<String, f64>,
    pub score: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TradeOptimizationResult {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub situational: Vec<SituationalAffix>,
    pub baseline: BTreeMap<String, f64>,
    pub weighted: Vec<WeightedAffixResult>,
    pub combinations: Vec<TradeCombination>,
    pub evaluated: usize,
    pub limited: bool,
    pub minimum_weight: f64,
    pub unsupported: Vec<String>,
    pub current_item_score: Option<EquipmentScore>,
    pub score_warnings: Vec<String>,
}

pub struct OptimizeTradeAffixesOptions<'a> {
    pub request: &'a CalculateBuildRequest,
    pub slot: &'a str,
    pub base: &'a TradeBase,
    pub pool: &'a [TradeAffix],
    pub search_mods: &'a [TradeSearchMod],
    pub item_level: u32,
    pub objective: &'a Objective,
    pub max_evaluations: usize,
    pub beam_width: usize,
    pub combinations: bool,
    pub combination_pool: Option<&'a [TradeAffix]>,
    pub tier_pool: Option<&'a [TradeAffix]>,
    pub special_tier_pool: Option<&'a [TradeAffix]>,
    pub search_tier_pool: Option<&'a [TradeSearchMod]>,
}

fn suffix_after_colon(id: &str) -> &str {
    id.find(':').map_or(id, |idx| &id[idx + 1..])
}

/// Whole-item marginal affix weighting and optional bounded beam combination search.
/// Mirrors `web/src/lib/tradeOptimizer.ts::optimizeTradeAffixes`.
pub fn optimize_trade_affixes(
    options: &OptimizeTradeAffixesOptions<'_>,
    evaluator: &mut impl VariantEvaluator,
    normalize_item: impl Fn(&str) -> String,
) -> Result<TradeOptimizationResult, ApiError> {
    optimize_trade_affixes_with_stats(options, &[], evaluator, normalize_item)
}

pub(crate) fn optimize_trade_affixes_with_stats(
    options: &OptimizeTradeAffixesOptions<'_>,
    extra_stats: &[&str],
    evaluator: &mut impl VariantEvaluator,
    normalize_item: impl Fn(&str) -> String,
) -> Result<TradeOptimizationResult, ApiError> {
    let request = options.request;
    let slot = options.slot;
    let base = options.base;
    let objective = options.objective;
    let mut cap = options.max_evaluations;
    let width = options.beam_width;
    let mut evaluated = 0usize;
    let mut limited = false;
    let mut baseline = BTreeMap::new();

    let mut collect_stats = objective_collect_stats(objective);
    for &stat in extra_stats {
        if !stat.is_empty() && !collect_stats.contains(&stat) {
            collect_stats.push(stat);
        }
    }
    let mut run_variants = |variants: &[VariantInput],
                            evaluated: &mut usize,
                            baseline: &mut BTreeMap<String, f64>|
     -> Result<Vec<super::objective::VariantEvalRow>, ApiError> {
        let mut results = Vec::with_capacity(variants.len());
        for (chunk_idx, chunk) in variants.chunks(512).enumerate() {
            let start = chunk_idx * 512;
            let batch = evaluator.evaluate(request, chunk, &collect_stats)?;
            if *evaluated == 0 {
                *baseline = batch.baseline;
            }
            for mut row in batch.results {
                row.index += start;
                results.push(row);
            }
            *evaluated += chunk.len();
        }
        Ok(results)
    };

    // Map each template (preserving insertion order, sorting by abs(value) ascending) to its source.
    enum SourceMod<'a> {
        Ordinary(&'a TradeAffix),
        Special(&'a TradeSearchMod),
    }

    let mut templates_with_source: Vec<(TradeStatTemplate, SourceMod<'_>)> = Vec::new();
    for m in options.pool {
        for stat in &m.stats {
            templates_with_source.push((stat.clone(), SourceMod::Ordinary(m)));
        }
    }
    for m in options.search_mods {
        for stat in &m.stats {
            templates_with_source.push((stat.clone(), SourceMod::Special(m)));
        }
    }

    let templates: Vec<TradeStatTemplate> = templates_with_source
        .iter()
        .map(|(s, _)| s.clone())
        .collect();

    // Sort by abs(value) ascending; Map dedup keeps the LAST occurrence per stat.id (matching JS Map).
    let mut indexed_templates: Vec<usize> = (0..templates_with_source.len()).collect();
    indexed_templates.sort_by(|&a, &b| {
        cmp_f64_asc(
            templates_with_source[a].0.value.abs(),
            templates_with_source[b].0.value.abs(),
        )
        .then_with(|| a.cmp(&b))
    });
    let mut probe_order: Vec<String> = Vec::new();
    let mut probe_by_id: BTreeMap<String, usize> = BTreeMap::new();
    for idx in indexed_templates {
        let id = templates_with_source[idx].0.id.clone();
        if !probe_by_id.contains_key(&id) {
            probe_order.push(id.clone());
        }
        probe_by_id.insert(id, idx);
    }
    let probe_indices: Vec<usize> = probe_order.iter().map(|id| probe_by_id[id]).collect();
    let probes: Vec<&TradeStatTemplate> = probe_indices
        .iter()
        .map(|&idx| &templates_with_source[idx].0)
        .collect();

    let naturally_rollable = |m: &TradeAffix| -> bool {
        m.domain == base.domain && first_matching_weight(m, &base.tags) > 0
    };
    let ordinary_tier_pool: Option<Vec<TradeAffix>> = options.tier_pool.map(|pool| {
        pool.iter()
            .filter(|m| naturally_rollable(m))
            .cloned()
            .collect()
    });
    let reference_of = |template_idx: usize| -> Option<TradeAffixReference> {
        let (_, src) = templates_with_source.get(template_idx)?;
        match *src {
            SourceMod::Ordinary(candidate) => {
                let family = ordinary_tier_pool
                    .as_deref()
                    .filter(|tp| tp.iter().any(|e| e.id == candidate.id))
                    .map(|tp| affix_family(candidate, tp))
                    .unwrap_or_default();
                let position = family.iter().position(|e| e.id == candidate.id);
                Some(TradeAffixReference {
                    mod_id: candidate.id.clone(),
                    source: "ordinary".to_owned(),
                    tier: position.map(|p| p + 1),
                    tiers: family
                        .into_iter()
                        .enumerate()
                        .map(|(i, e)| TradeAffixTierRow {
                            tier: i + 1,
                            level: e.level,
                            lines: e.roll_lines.clone().unwrap_or_else(|| e.lines.clone()),
                        })
                        .collect(),
                })
            }
            SourceMod::Special(candidate) => {
                let special_ids: BTreeSet<&str> = options
                    .search_tier_pool
                    .unwrap_or(&[])
                    .iter()
                    .filter(|e| e.source == candidate.source)
                    .map(|e| suffix_after_colon(&e.id))
                    .collect();
                let source_pool: Option<Vec<TradeAffix>> = options.special_tier_pool.map(|pool| {
                    pool.iter()
                        .filter(|e| {
                            e.domain == base.domain
                                && special_ids.contains(suffix_after_colon(&e.id))
                        })
                        .cloned()
                        .collect()
                });
                let found_mod = source_pool.as_ref().and_then(|sp| {
                    sp.iter()
                        .find(|e| suffix_after_colon(&e.id) == suffix_after_colon(&candidate.id))
                });
                let tier_pool_vec: Option<Vec<TradeAffix>> = match found_mod {
                    Some(m) if naturally_rollable(m) => ordinary_tier_pool.clone(),
                    Some(_) => source_pool.as_ref().map(|sp| {
                        sp.iter()
                            .filter(|e| !naturally_rollable(e))
                            .cloned()
                            .collect()
                    }),
                    None => None,
                };
                let family = match (found_mod, tier_pool_vec.as_deref()) {
                    (Some(m), Some(tp)) if tp.iter().any(|e| e.id == m.id) => affix_family(m, tp),
                    _ => Vec::new(),
                };
                let position = found_mod.and_then(|m| family.iter().position(|e| e.id == m.id));
                Some(TradeAffixReference {
                    mod_id: candidate.id.clone(),
                    source: candidate.source.clone(),
                    tier: position.map(|p| p + 1),
                    tiers: family
                        .into_iter()
                        .enumerate()
                        .map(|(i, e)| TradeAffixTierRow {
                            tier: i + 1,
                            level: e.level,
                            lines: e.roll_lines.clone().unwrap_or_else(|| e.lines.clone()),
                        })
                        .collect(),
                })
            }
        }
    };

    let raw_current_text = equipped_text_for_slot(request, slot);

    let current_text: Option<String> = raw_current_text.map(|raw| {
        if raw
            .bytes()
            .any(|b| !(b == b'\t' || b == b'\n' || b == b'\r' || (0x20..=0x7E).contains(&b)))
        {
            normalize_item(raw)
        } else {
            raw.to_owned()
        }
    });
    let current_lines: Vec<&str> = current_text
        .as_deref()
        .map(|t| {
            t.split('\n')
                .map(|l| l.strip_suffix('\r').unwrap_or(l).trim())
                .collect()
        })
        .unwrap_or_default();
    let same_base = current_lines.iter().any(|&line| line == base.name);
    let quality = if same_base {
        current_lines.iter().copied().find(|&line| {
            split_colon_pair(line)
                .is_some_and(|(k, _)| k == "Quality" || k == "品质" || k == "品質")
        })
    } else {
        None
    };
    let blank = match quality {
        Some(q) => format!("{}\n{q}", combination_text(base, &[], options.item_level)),
        None => combination_text(base, &[], options.item_level),
    };
    let current = if same_base {
        current_text.as_deref().map(item_for_affix_probes)
    } else {
        None
    };
    let contexts: Vec<String> = match &current {
        Some(cur) => vec![blank.clone(), cur.clone()],
        None => vec![blank.clone()],
    };
    let current_removals: BTreeMap<String, StatRemoval> = current
        .as_deref()
        .map(|cur| trade_stat_removals(cur, &templates))
        .unwrap_or_default();
    let removals: Vec<Option<&StatRemoval>> = probes
        .iter()
        .map(|stat| current_removals.get(&stat.id))
        .collect();
    let passive_ids: BTreeSet<&str> = probes
        .iter()
        .filter(|s| s.kind.as_deref() == Some("granted_passive"))
        .map(|s| s.id.as_str())
        .collect();
    let mut passive_reference = current.clone();
    for id in current_removals.keys() {
        if passive_ids.contains(id.as_str())
            && let Some(ref cur_ref) = passive_reference
            && let Some(removed) = trade_stat_removals(cur_ref, &templates).remove(id)
        {
            passive_reference = Some(removed.text);
        }
    }
    let separate_passive_reference = passive_reference != current;
    let passive_reference_index = (probes.len() + 1) * contexts.len();

    let mut probe_variants = Vec::with_capacity(
        (probes.len() + 1) * contexts.len() + usize::from(separate_passive_reference),
    );
    for (ctx_idx, ctx_text) in contexts.iter().enumerate() {
        probe_variants.push(trade_item_variant(request, slot, ctx_text));
        for (probe_idx, stat) in probes.iter().enumerate() {
            let text = if ctx_idx == 1 && stat.kind.as_deref() == Some("granted_passive") {
                format!(
                    "{}\n{}",
                    passive_reference.as_deref().unwrap_or(""),
                    stat.line
                )
            } else if ctx_idx == 1
                && let Some(rem) = removals[probe_idx]
            {
                rem.text.clone()
            } else {
                let tag = if stat.id.starts_with("enchant.") {
                    "{enchant}"
                } else {
                    ""
                };
                format!("{ctx_text}\n{tag}{}", stat.line)
            };
            probe_variants.push(trade_item_variant(request, slot, &text));
        }
    }
    if separate_passive_reference && let Some(ref pref) = passive_reference {
        probe_variants.push(trade_item_variant(request, slot, pref));
    }
    // When `combinations` is requested, ensure the combination search receives a positive
    // budget even on large affix pools (e.g. body armour with ~940 probes) unless the caller
    // passed a tight cap below the probe count.
    if options.combinations {
        cap = cap.max(probe_variants.len().saturating_add(cap.min(256)));
    } else {
        cap = cap.max(probe_variants.len());
    }
    let probe_results = run_variants(&probe_variants, &mut evaluated, &mut baseline)?;

    let probe_by_row: BTreeMap<usize, &super::objective::VariantEvalRow> =
        probe_results.iter().map(|r| (r.index, r)).collect();
    let Some(&empty) = probe_by_row.get(&0) else {
        return Err(ApiError::from("Unable to evaluate item base".to_owned()));
    };
    if let Some(err) = &empty.error {
        return Err(parse_api_error_from_str(err.clone()));
    }
    let empty_score = score_of(&empty.stats, objective);
    let baseline_score = score_of(&baseline, objective);
    let scale = 1000.0 / baseline_score.abs().max(empty_score.abs()).max(1.0);
    let mut nonlinear = false;
    let mut skipped_unmodeled = false;

    let is_modeled_probe = |reference: &super::objective::VariantEvalRow,
                            result: &super::objective::VariantEvalRow|
     -> bool {
        let before_set: BTreeSet<&str> = reference.unsupported.iter().map(String::as_str).collect();
        let after_set: BTreeSet<&str> = result.unsupported.iter().map(String::as_str).collect();
        before_set == after_set
    };

    let empty_map = BTreeMap::new();
    let mut raw_weighted: Vec<WeightedAffixResult> = Vec::new();
    for (probe_idx, &stat) in probes.iter().enumerate() {
        if situational_affix(stat, &empty_map, &empty_map)
            .is_some_and(|s| s.kind == SituationalKind::Buff)
        {
            skipped_unmodeled = true;
            continue;
        }
        let mut unit_gains = Vec::with_capacity(contexts.len());
        for ctx_idx in 0..contexts.len() {
            let offset = ctx_idx * (probes.len() + 1);
            let passive = ctx_idx == 1 && stat.kind.as_deref() == Some("granted_passive");
            let ref_idx = if passive && separate_passive_reference {
                passive_reference_index
            } else {
                offset
            };
            let Some(&reference) = probe_by_row.get(&ref_idx) else {
                continue;
            };
            let Some(&result) = probe_by_row.get(&(offset + probe_idx + 1)) else {
                continue;
            };
            if reference.error.is_some() || result.error.is_some() {
                continue;
            }
            if !is_modeled_probe(reference, result) {
                skipped_unmodeled = true;
                continue;
            }
            let removed = if ctx_idx == 1 && !passive {
                removals[probe_idx]
            } else {
                None
            };
            let value = removed.map_or(stat.value, |r| r.value);
            if value == 0.0 {
                continue;
            }
            let delta = score_of(&result.stats, objective) - score_of(&reference.stats, objective);
            unit_gains.push((if removed.is_some() { -delta } else { delta }) / value);
        }
        if unit_gains.len() == 2 {
            let max_abs = unit_gains[0].abs().max(unit_gains[1].abs()).max(1e-9);
            if (unit_gains[0] - unit_gains[1]).abs() > max_abs * 0.25 {
                nonlinear = true;
            }
        }
        if unit_gains.is_empty() || stat.value == 0.0 {
            continue;
        }
        let avg_unit = unit_gains.iter().sum::<f64>() / unit_gains.len() as f64;
        let gain = avg_unit * stat.value;
        if !gain.is_finite() || gain <= 0.0 {
            continue;
        }
        raw_weighted.push(WeightedAffixResult {
            weighted: WeightedStat {
                template: stat.clone(),
                weight: gain / stat.value * scale,
            },
            gain,
            gain_percent: gain / baseline_score.abs().max(1.0) * 100.0,
            reference: reference_of(probe_indices[probe_idx]),
        });
    }

    raw_weighted.sort_by(|a, b| {
        cmp_f64_desc(
            a.weighted.weight * a.weighted.template.value,
            b.weighted.weight * b.weighted.template.value,
        )
        .then_with(|| a.weighted.template.id.cmp(&b.weighted.template.id))
    });

    // Apply tradeQueryWeights rounding, dedup, and 32-filter cap while keeping gain/reference metadata.
    let mut seen_weight_ids = BTreeSet::new();
    let mut weighted = Vec::new();
    for mut entry in raw_weighted {
        let w = round_3(entry.weighted.weight);
        if !w.is_finite() || w == 0.0 || !seen_weight_ids.insert(entry.weighted.template.id.clone())
        {
            continue;
        }
        entry.weighted.weight = w;
        weighted.push(entry);
        if weighted.len() >= 32 {
            break;
        }
    }

    let weighted_ids: BTreeSet<&str> = weighted
        .iter()
        .map(|w| w.weighted.template.id.as_str())
        .collect();
    let mut situational = Vec::new();
    for (probe_idx, &stat) in probes.iter().enumerate() {
        if weighted_ids.contains(stat.id.as_str()) {
            continue;
        }
        if let Some(cond) = situational_affix(stat, &empty_map, &empty_map)
            && cond.kind == SituationalKind::Buff
        {
            situational.push(cond);
            continue;
        }
        let Some(&result) = probe_by_row.get(&(probe_idx + 1)) else {
            continue;
        };
        if result.error.is_some() || !is_modeled_probe(empty, result) {
            continue;
        }
        if let Some(cond) = situational_affix(stat, &empty.stats, &result.stats) {
            situational.push(cond);
        }
    }

    let mut unsupported_seen = BTreeSet::new();
    let mut unsupported = Vec::new();
    for row in &probe_results {
        if row.index % (probes.len() + 1) == 0 {
            for line in &row.unsupported {
                if unsupported_seen.insert(line.clone()) {
                    unsupported.push(line.clone());
                }
            }
        }
    }

    let weighted_stats: Vec<WeightedStat> = weighted.iter().map(|w| w.weighted.clone()).collect();
    let current_item_score = current_text
        .as_deref()
        .map(|text| score_equipment(text, &weighted_stats, &templates));
    let minimum_weight = current_item_score
        .as_ref()
        .map_or(0.0, |score| ((score.score - 1e-9) * 1000.0).ceil() / 1000.0)
        .max(0.0);

    let mut score_warnings = Vec::new();
    if current_item_score.as_ref().is_some_and(|s| !s.complete) {
        score_warnings.push("partial-current-score".to_owned());
    }
    if nonlinear {
        score_warnings.push("nonlinear".to_owned());
    }
    if base.category.starts_with("weapon.")
        || base.category.starts_with("armour.")
        || !base.implicits.is_empty()
    {
        score_warnings.push("base-dependent".to_owned());
    }
    if !objective.constraints.is_empty() || !objective.soft_minimums.is_empty() {
        score_warnings.push("constraints-not-in-query".to_owned());
    }
    if skipped_unmodeled {
        score_warnings.push("unmodeled-candidates".to_owned());
    }

    if !options.combinations {
        return Ok(TradeOptimizationResult {
            situational,
            baseline,
            weighted,
            combinations: Vec::new(),
            evaluated,
            limited: false,
            minimum_weight,
            unsupported,
            current_item_score,
            score_warnings,
        });
    }

    let baseline_unsupported: BTreeSet<&str> = unsupported.iter().map(String::as_str).collect();
    let mut beam: Vec<TradeCombination> = vec![TradeCombination {
        mods: Vec::new(),
        text: blank,
        stats: empty.stats.clone(),
        score: empty_score,
    }];
    let mut all: Vec<TradeCombination> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let weight_by_id: BTreeMap<&str, f64> = weighted
        .iter()
        .map(|s| (s.weighted.template.id.as_str(), s.weighted.weight))
        .collect();
    let estimate = |m: &TradeAffix| -> f64 {
        m.stats
            .iter()
            .map(|s| weight_by_id.get(s.id.as_str()).copied().unwrap_or(0.0) * s.value)
            .sum()
    };
    let legal_pool = options.combination_pool.unwrap_or(options.pool);
    let mut extension_pool: Vec<&TradeAffix> = legal_pool.iter().collect();
    extension_pool.sort_unstable_by(|a, b| {
        cmp_f64_desc(estimate(a), estimate(b)).then_with(|| a.id.cmp(&b.id))
    });
    let affix_limit = (base.affix_limit.unwrap_or(3) as usize).min(16);
    let max_depth = affix_limit.saturating_mul(2);

    for depth in 1..=max_depth {
        let remaining = cap.saturating_sub(evaluated);
        let allowance = (remaining / (max_depth + 1 - depth)).max(1);
        let limit = remaining.min(allowance);
        let mut candidates: Vec<Vec<TradeAffix>> = Vec::new();
        'outer: for parent in &beam {
            for &m in &extension_pool {
                let mut mods_refs: Vec<&TradeAffix> = parent.mods.iter().collect();
                mods_refs.push(m);
                mods_refs.sort_unstable_by(|a, b| a.id.cmp(&b.id));
                if !combination_legal(&mods_refs, affix_limit) {
                    continue;
                }
                let key = mods_refs
                    .iter()
                    .map(|e| e.id.as_str())
                    .collect::<Vec<_>>()
                    .join("|");
                if seen.insert(key) {
                    if candidates.len() >= limit {
                        limited = true;
                        break 'outer;
                    }
                    candidates.push(mods_refs.into_iter().cloned().collect());
                }
            }
        }
        if candidates.is_empty() {
            break;
        }
        let selected = candidates;
        let texts: Vec<String> = selected
            .iter()
            .map(|mods| {
                let refs: Vec<&TradeAffix> = mods.iter().collect();
                let body = combination_text(base, &refs, options.item_level);
                match quality {
                    Some(q) => format!("{body}\n{q}"),
                    None => body,
                }
            })
            .collect();
        let variants: Vec<VariantInput> = texts
            .iter()
            .map(|t| trade_item_variant(request, slot, t))
            .collect();
        let results = run_variants(&variants, &mut evaluated, &mut baseline)?;
        let mut ranked: Vec<TradeCombination> = Vec::new();
        for row in results {
            if row
                .unsupported
                .iter()
                .any(|line| !baseline_unsupported.contains(line.as_str()))
            {
                skipped_unmodeled = true;
                continue;
            }
            if row.error.is_some() || !all_stats_finite(&row.stats) {
                continue;
            }
            let score = score_of(&row.stats, objective);
            ranked.push(TradeCombination {
                mods: selected[row.index].clone(),
                text: texts[row.index].clone(),
                stats: row.stats,
                score,
            });
        }
        ranked.sort_unstable_by(|a, b| {
            compare_objective_stats(&a.stats, &b.stats, objective).then_with(|| a.text.cmp(&b.text))
        });
        all.extend(ranked.iter().cloned());
        if depth == 1 {
            let ranked_ids: BTreeSet<String> =
                ranked.iter().map(|e| e.mods[0].id.clone()).collect();
            let mut next_pool: Vec<&TradeAffix> = ranked
                .iter()
                .filter_map(|e| legal_pool.iter().find(|m| m.id == e.mods[0].id))
                .collect();
            for m in extension_pool {
                if !ranked_ids.contains(&m.id) {
                    next_pool.push(m);
                }
            }
            extension_pool = next_pool;
            beam = ranked;
        } else {
            if depth < max_depth && ranked.len() > width {
                limited = true;
            }
            ranked.truncate(width);
            beam = ranked;
        }
        if evaluated >= cap {
            break;
        }
    }

    if skipped_unmodeled && !score_warnings.iter().any(|w| w == "unmodeled-candidates") {
        score_warnings.push("unmodeled-candidates".to_owned());
    }
    let mut combinations: Vec<TradeCombination> = all
        .into_iter()
        .filter(|entry| feasible_of(&entry.stats, objective))
        .collect();
    combinations.sort_unstable_by(|a, b| {
        compare_objective_stats(&a.stats, &b.stats, objective).then_with(|| a.text.cmp(&b.text))
    });
    combinations.truncate(5);

    Ok(TradeOptimizationResult {
        situational,
        baseline,
        weighted,
        combinations,
        evaluated,
        limited,
        minimum_weight,
        unsupported,
        current_item_score,
        score_warnings,
    })
}

// ---------------------------------------------------------------------------
// Gem upgrade planner (tradeMarket.ts)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GemAcquisition {
    SkillAdjustment,
    MarketLineage,
    MarketSkill,
}

pub fn gem_acquisition(gem: &TradeGem) -> GemAcquisition {
    if !gem.is_support {
        GemAcquisition::MarketSkill
    } else if gem.is_lineage == Some(true) {
        GemAcquisition::MarketLineage
    } else {
        GemAcquisition::SkillAdjustment
    }
}

pub fn usable_gem_level(gem: &TradeGem, character_level: u32) -> u32 {
    gem.level_requirements
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .enumerate()
        .fold(0u32, |best, (index, &required)| {
            if required <= character_level {
                (index + 1) as u32
            } else {
                best
            }
        })
}

pub fn gem_variant(
    request: &CalculateBuildRequest,
    group_index: usize,
    position: usize,
    gem: &TradeGem,
    level: u32,
    quality: u32,
) -> VariantInput {
    let groups = request.socket_groups.as_deref().unwrap_or(&[]);
    let next_groups: Vec<SocketGroupInput> = groups
        .iter()
        .enumerate()
        .map(|(idx, entry)| {
            if idx != group_index {
                return entry.clone();
            }
            let mut next = entry.clone();
            let base_gem = next
                .gems
                .get(position)
                .filter(|g| g.skill_id == gem.skill_id)
                .cloned()
                .unwrap_or_default();
            let updated = GemInput {
                skill_id: gem.skill_id.clone(),
                level,
                quality,
                ..base_gem
            };
            if position < next.gems.len() {
                next.gems[position] = updated;
            } else {
                next.gems.push(updated);
            }
            next
        })
        .collect();
    VariantInput {
        socket_groups: Some(next_groups),
        ..Default::default()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GemPlan {
    pub acquisition: GemAcquisition,
    pub gem: TradeGem,
    pub group: usize,
    pub position: usize,
    pub level: u32,
    pub quality: u32,
    pub variant: VariantInput,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gain_percent: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gain: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stats: Option<BTreeMap<String, f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline: Option<BTreeMap<String, f64>>,
}

/// Plans single-gem support replacements and active/support level/quality upgrades.
pub fn plan_gem_upgrades_with_hooks(
    request: &CalculateBuildRequest,
    catalog: &TradeCatalog,
    effect_catalog: &[crate::api::catalog::GemCatalogEntry],
    group_index: usize,
    objective: &Objective,
    evaluator: &mut impl VariantEvaluator,
    judge: impl FnMut(&[SocketGroupInput]) -> Vec<bool>,
) -> Result<Vec<GemPlan>, ApiError> {
    plan_gem_upgrades_inner(
        request,
        catalog,
        effect_catalog,
        None,
        group_index,
        objective,
        &[],
        evaluator,
        judge,
    )
}

#[allow(clippy::too_many_arguments)]
fn plan_gem_upgrades_inner(
    request: &CalculateBuildRequest,
    catalog: &TradeCatalog,
    effect_catalog: &[crate::api::catalog::GemCatalogEntry],
    data: Option<&BuildData>,
    group_index: usize,
    objective: &Objective,
    extra_stats: &[&str],
    evaluator: &mut impl VariantEvaluator,
    mut judge: impl FnMut(&[SocketGroupInput]) -> Vec<bool>,
) -> Result<Vec<GemPlan>, ApiError> {
    let groups = request.socket_groups.as_deref().unwrap_or(&[]);
    let Some(current) = groups.get(group_index) else {
        return Ok(Vec::new());
    };
    if !current.enabled || current.source.is_some() || current.gems.is_empty() {
        return Ok(Vec::new());
    }
    let effects: BTreeMap<&str, &[String]> = effect_catalog
        .iter()
        .map(|g| (g.skill_id.as_str(), g.active_effect_ids.as_slice()))
        .collect();
    let trade_gems = catalog.gems.as_deref().unwrap_or(&[]);
    let trade_by_id: BTreeMap<&str, &TradeGem> = trade_gems
        .iter()
        .map(|g| (g.skill_id.as_str(), g))
        .collect();
    let gems: Vec<SupportMetadata> = trade_gems
        .iter()
        .filter_map(|gem| {
            effects
                .get(gem.skill_id.as_str())
                .map(|ids| SupportMetadata::from_trade_gem(gem, ids.to_vec()))
        })
        .collect();
    let by_id: BTreeMap<String, SupportMetadata> = gems
        .iter()
        .map(|g| (g.skill_id.clone(), g.clone()))
        .collect();
    let native_supports: BTreeSet<&str> = effect_catalog
        .iter()
        .filter(|g| g.is_support)
        .map(|g| g.skill_id.as_str())
        .collect();
    let has_uncatalogued_support = current.gems.iter().any(|g| {
        native_supports.contains(g.skill_id.as_str())
            && !by_id.get(&g.skill_id).is_some_and(|e| e.is_support)
    });
    let supports: Vec<usize> = current
        .gems
        .iter()
        .enumerate()
        .filter_map(|(i, g)| {
            by_id
                .get(&g.skill_id)
                .is_some_and(|e| e.is_support)
                .then_some(i)
        })
        .collect();
    let capacity = supports.len().clamp(2, 5);
    let character_level = request
        .character
        .as_ref()
        .and_then(|c| c.level)
        .unwrap_or(1);

    let mut plans: Vec<GemPlan> = Vec::new();
    let mut add = |meta: &SupportMetadata, position: usize, level: u32, quality: u32| {
        if meta.is_support && has_uncatalogued_support {
            return;
        }
        let Some(&trade_gem) = trade_by_id.get(meta.skill_id.as_str()) else {
            return;
        };
        let mut variant = gem_variant(request, group_index, position, trade_gem, level, quality);
        let replacement = {
            let candidate_group = &variant.socket_groups.as_ref().unwrap()[group_index];
            preserve_skill_selection(current, candidate_group, &by_id)
        };
        let Some(replacement) = replacement else {
            return;
        };
        if meta.is_support {
            let lineage_bad = replacement
                .gems
                .iter()
                .filter_map(|g| by_id.get(&g.skill_id).filter(|e| e.is_support))
                .any(|e| !lineage_available(e, groups, group_index, 1));
            if lineage_bad {
                return;
            }
        }
        variant.socket_groups.as_mut().unwrap()[group_index] = replacement;
        plans.push(GemPlan {
            acquisition: gem_acquisition(trade_gem),
            gem: trade_gem.clone(),
            group: group_index,
            position,
            level,
            quality,
            variant,
            gain_percent: None,
            gain: None,
            stats: None,
            baseline: None,
        });
    };

    let pool = match data {
        Some(data) => eligible_supports_with_data(current, &gems, data, character_level, true),
        None => eligible_supports(current, &gems, character_level, true),
    };
    for gem in pool.gems {
        if !lineage_available(&gem, groups, group_index, 1) {
            continue;
        }
        let Some(&trade_gem) = trade_by_id.get(gem.skill_id.as_str()) else {
            continue;
        };
        let level = gem
            .max_level
            .min(usable_gem_level(trade_gem, character_level));
        let mut positions = supports.clone();
        if supports.len() < capacity {
            positions.push(current.gems.len());
        }
        for position in positions {
            if current
                .gems
                .get(position)
                .is_some_and(|g| g.skill_id == gem.skill_id)
            {
                continue;
            }
            let conflict = supports.iter().any(|&idx| {
                idx != position
                    && by_id
                        .get(&current.gems[idx].skill_id)
                        .is_some_and(|other| same_support_family(other, &gem))
            });
            if conflict {
                continue;
            }
            add(&gem, position, level, 0);
        }
    }

    for (position, entry) in current.gems.iter().enumerate() {
        let Some(meta) = by_id.get(&entry.skill_id) else {
            continue;
        };
        let Some(&trade_gem) = trade_by_id.get(meta.skill_id.as_str()) else {
            continue;
        };
        if entry.quality < 20 {
            add(meta, position, entry.level, 20);
        }
        let level = meta
            .max_level
            .saturating_add(1)
            .min(usable_gem_level(trade_gem, character_level));
        if !meta.is_support && entry.level < level {
            add(meta, position, level, entry.quality.max(20));
        }
    }

    if plans.is_empty() {
        return Ok(Vec::new());
    }
    let support_sets: Vec<Vec<GemInput>> = plans
        .iter()
        .map(|plan| {
            plan.variant.socket_groups.as_ref().unwrap()[group_index]
                .gems
                .iter()
                .filter(|g| by_id.get(&g.skill_id).is_some_and(|m| m.is_support))
                .cloned()
                .collect()
        })
        .collect();
    let compatible = support_sets_compatible_with_judge(current, &support_sets, &gems, &mut judge);
    plans = plans
        .into_iter()
        .zip(compatible)
        .filter_map(|(plan, ok)| (!plan.gem.is_support || ok).then_some(plan))
        .collect();
    if plans.is_empty() {
        return Ok(Vec::new());
    }

    let mut collect_stats = objective_collect_stats(objective);
    for &stat in extra_stats {
        if !stat.is_empty() && !collect_stats.contains(&stat) {
            collect_stats.push(stat);
        }
    }
    let identity = evaluator.evaluate(request, &[VariantInput::default()], &collect_stats)?;
    if let Some(err) = identity.results.first().and_then(|r| r.error.as_ref()) {
        return Err(ApiError::from(err.clone()));
    }
    let baseline_unsupported: BTreeSet<String> = identity
        .results
        .first()
        .map(|r| r.unsupported.iter().cloned().collect())
        .unwrap_or_default();

    let mut ranked = Vec::new();
    for chunk in plans.chunks(512) {
        let variants: Vec<VariantInput> = chunk.iter().map(|p| p.variant.clone()).collect();
        let result = evaluator.evaluate(request, &variants, &collect_stats)?;
        let base_score = score_of(&result.baseline, objective);
        for row in result.results {
            if row.error.is_some()
                || row
                    .unsupported
                    .iter()
                    .any(|line| !baseline_unsupported.contains(line))
            {
                continue;
            }
            let gain = score_of(&row.stats, objective) - base_score;
            if !gain.is_finite()
                || !feasible_of(&row.stats, objective)
                || !compare_objective_stats(&row.stats, &result.baseline, objective).is_lt()
            {
                continue;
            }
            let mut plan = chunk[row.index].clone();
            plan.gain = Some(gain);
            plan.gain_percent = Some(gain / base_score.abs().max(1.0) * 100.0);
            plan.stats = Some(row.stats);
            plan.baseline = Some(result.baseline.clone());
            ranked.push(plan);
        }
    }

    ranked.sort_by(|a, b| {
        compare_objective_stats(
            a.stats.as_ref().unwrap(),
            b.stats.as_ref().unwrap(),
            objective,
        )
        .then_with(|| a.gem.skill_id.cmp(&b.gem.skill_id))
        .then_with(|| a.level.cmp(&b.level))
        .then_with(|| a.quality.cmp(&b.quality))
    });
    let mut seen_keys = BTreeSet::new();
    let mut counts: BTreeMap<GemAcquisition, usize> = BTreeMap::new();
    let mut out = Vec::new();
    for plan in ranked {
        let key = format!("{}:{}:{}", plan.gem.skill_id, plan.level, plan.quality);
        if !seen_keys.insert(key) {
            continue;
        }
        let count = counts.entry(plan.acquisition).or_insert(0);
        if *count < 3 {
            *count += 1;
            out.push(plan);
        }
    }
    Ok(out)
}

pub fn plan_gem_upgrades(
    data: &BuildData,
    request: &CalculateBuildRequest,
    catalog: &TradeCatalog,
    group_index: usize,
    objective: &Objective,
    evaluator: &mut impl VariantEvaluator,
) -> Result<Vec<GemPlan>, ApiError> {
    plan_gem_upgrades_with_stats(
        data,
        request,
        catalog,
        group_index,
        objective,
        &[],
        evaluator,
    )
}

pub(crate) fn plan_gem_upgrades_with_stats(
    data: &BuildData,
    request: &CalculateBuildRequest,
    catalog: &TradeCatalog,
    group_index: usize,
    objective: &Objective,
    extra_stats: &[&str],
    evaluator: &mut impl VariantEvaluator,
) -> Result<Vec<GemPlan>, ApiError> {
    let effect_catalog = gem_catalog_entries(data, &BTreeMap::new(), &BTreeMap::new());
    plan_gem_upgrades_inner(
        request,
        catalog,
        &effect_catalog,
        Some(data),
        group_index,
        objective,
        extra_stats,
        evaluator,
        |groups| super::support::engine_judge_groups(data, groups),
    )
}

// ---------------------------------------------------------------------------
// Trade priority ranking (tradePriority.ts)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PositionAnalysis {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weights: Option<TradeOptimizationResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gems: Option<Vec<GemPlan>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RankedUpgradePosition {
    pub slot: String,
    pub gain: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gain_percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub balanced_percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dps_percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ehp_percent: Option<f64>,
    pub life_delta: f64,
    pub dps_delta: f64,
    pub ehp_delta: f64,
    pub deficit: f64,
    pub reference: String,
    pub limited: bool,
}

/// Ranks upgrade slots by `(soft-minimum deficit asc, objective gain desc, slot asc)`.
pub fn rank_upgrade_positions(
    results: &BTreeMap<String, PositionAnalysis>,
    objective: &Objective,
    damage_stat: &str,
) -> Vec<RankedUpgradePosition> {
    let mut ranked = Vec::new();
    for (slot, result) in results {
        let best = result.weights.as_ref().and_then(|w| w.combinations.first());
        let best_gem = result.gems.as_ref().and_then(|gems| {
            let mut valid: Vec<&GemPlan> = gems
                .iter()
                .filter(|g| g.stats.is_some() && g.baseline.is_some())
                .collect();
            valid.sort_by(|a, b| {
                compare_objective_stats(
                    a.stats.as_ref().unwrap(),
                    b.stats.as_ref().unwrap(),
                    objective,
                )
            });
            valid.into_iter().next()
        });
        let stats = best
            .map(|b| &b.stats)
            .or_else(|| best_gem.and_then(|g| g.stats.as_ref()));
        let baseline = result
            .weights
            .as_ref()
            .map(|w| &w.baseline)
            .or_else(|| best_gem.and_then(|g| g.baseline.as_ref()));
        let (Some(stats), Some(baseline)) = (stats, baseline) else {
            continue;
        };
        if !feasible_of(stats, objective)
            || !compare_objective_stats(stats, baseline, objective).is_lt()
        {
            continue;
        }
        let original_score = score_of(baseline, objective);
        let gain = score_of(stats, objective) - original_score;
        if !gain.is_finite() {
            continue;
        }
        let balanced = Objective {
            stat: damage_stat.to_owned(),
            secondary_stat: Some("TotalEHP".to_owned()),
            ..Default::default()
        };
        let balanced_before = score_of(baseline, &balanced);
        let percent = |stat: &str| -> Option<f64> {
            let b = baseline.get(stat).copied()?;
            let a = stats.get(stat).copied()?;
            (b > 0.0).then_some((a - b) / b * 100.0)
        };
        let balanced_percent = if balanced_before > 0.0
            && stats.contains_key(damage_stat)
            && stats.contains_key("TotalEHP")
        {
            Some((score_of(stats, &balanced) - balanced_before) / balanced_before * 100.0)
        } else {
            None
        };
        ranked.push(RankedUpgradePosition {
            slot: slot.clone(),
            gain,
            gain_percent: (original_score != 0.0).then_some(gain / original_score.abs() * 100.0),
            balanced_percent,
            dps_percent: percent(damage_stat),
            ehp_percent: percent("TotalEHP"),
            life_delta: stats.get("Life").copied().unwrap_or(0.0)
                - baseline.get("Life").copied().unwrap_or(0.0),
            dps_delta: stats.get(damage_stat).copied().unwrap_or(0.0)
                - baseline.get(damage_stat).copied().unwrap_or(0.0),
            ehp_delta: stats.get("TotalEHP").copied().unwrap_or(0.0)
                - baseline.get("TotalEHP").copied().unwrap_or(0.0),
            deficit: minimum_deficit(stats, objective),
            reference: best.map(|b| b.text.clone()).unwrap_or_default(),
            limited: result.weights.as_ref().is_none_or(|w| w.limited),
        });
    }
    ranked.sort_unstable_by(|a, b| {
        cmp_f64_asc(a.deficit, b.deficit)
            .then_with(|| cmp_f64_desc(a.gain, b.gain))
            .then_with(|| a.slot.cmp(&b.slot))
    });
    ranked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::planner::objective::{StatConstraint, VariantEvalBatch, VariantEvalRow};

    #[test]
    fn normalize_line_value_and_trade_urls_match_ts() {
        assert_eq!(normalize_trade_line("+37 to Strength"), "+# to Strength");
        assert_eq!(
            normalize_trade_line("Adds 2 to 5 Physical Damage"),
            "Adds # to # Physical Damage"
        );
        assert_eq!(
            normalize_trade_line("{tags:life}12% increased maximum Life"),
            "#% increased maximum Life"
        );
        assert_eq!(line_value("+37 to Strength"), Some(37.0));
        assert_eq!(line_value("12.5% increased Attack Speed"), Some(12.5));
        assert_eq!(line_value("Cannot be Frozen"), None);
        assert_eq!(line_value("Adds 2 to 10 Physical Damage"), Some(6.0));
        assert_eq!(line_value("-10% to Fire Resistance"), Some(-10.0));

        let url = build_trade_url(
            "深渊崛起",
            &[WeightedStat {
                template: TradeStatTemplate {
                    id: "explicit.stat_1".into(),
                    line: "x".into(),
                    value: 10.0,
                    ..Default::default()
                },
                weight: 1.0,
            }],
            &TradeQueryOptions {
                category: "armour.quiver".into(),
                realm: TradeRealm::Cn,
                max_level: Some(71),
                price: Some(TradePriceCap {
                    max: 100.0,
                    currency: Some("exalted".into()),
                }),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(url.starts_with(&format!(
            "https://poe.game.qq.com/trade2/search/poe2/{}?q=",
            encode_uri_component("深渊崛起")
        )));

        let gem_url = gem_trade_url(
            "Test League",
            &GemTradeFilter {
                name: "Fireball".into(),
                level: 16,
                quality: 20,
            },
            &TradeQueryOptions {
                category: "gem".into(),
                realm: TradeRealm::Cn,
                max_level: Some(71),
                price: Some(TradePriceCap {
                    max: 50.0,
                    currency: Some("exalted".into()),
                }),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(gem_url.contains("Fireball"));
        assert!(gem_url.contains("gem_level"));
    }

    #[test]
    fn score_equipment_and_removals_match_ts_cases() {
        let stats = vec![
            WeightedStat {
                template: TradeStatTemplate {
                    id: "explicit.life".into(),
                    line: "+100 to maximum Life".into(),
                    value: 100.0,
                    ..Default::default()
                },
                weight: 1.23456,
            },
            WeightedStat {
                template: TradeStatTemplate {
                    id: "explicit.fire".into(),
                    line: "+50% to Fire Resistance".into(),
                    value: 50.0,
                    ..Default::default()
                },
                weight: 2.34567,
            },
            WeightedStat {
                template: TradeStatTemplate {
                    id: "explicit.flat".into(),
                    line: "Adds 10 to 30 Physical Damage".into(),
                    value: 20.0,
                    ..Default::default()
                },
                weight: 0.50123,
            },
        ];
        let templates: Vec<TradeStatTemplate> = stats.iter().map(|s| s.template.clone()).collect();
        let text = "Rarity: RARE\nReference\nIron Ring\nItem Level: 80\nImplicits: 1\n+30% to Fire Resistance\n{enchant}{rune}+20 to maximum Life\n+75 to maximum Life\n+40% to Fire Resistance\nAdds 4 to 16 Physical Damage";
        let scored = score_equipment(text, &stats, &templates);
        assert!(scored.complete);
        assert_eq!(scored.total_lines, 3);
        assert!((scored.score - (75.0 * 1.235 + 40.0 * 2.346 + 10.0 * 0.501)).abs() < 1e-9);

        let mixed = [
            "稀有度：稀有",
            "测试戒指",
            "钢铁戒指",
            "物品等级：82",
            "护甲：600",
            "固有词缀：1",
            "+20% to Fire Resistance（固定）",
            "+70 to maximum Life（亵渎）",
            "已腐化",
        ]
        .join("\r\n");
        let mixed_score = score_equipment(&mixed, &stats, &templates);
        assert!(mixed_score.complete);
        assert_eq!(mixed_score.matched_lines, 1);
        assert!((mixed_score.score - 70.0 * 1.235).abs() < 1e-9);
        assert!(!item_for_affix_probes(&mixed).contains("护甲：600"));
    }

    #[test]
    fn optimize_trade_affixes_discovers_synergy_and_ranks_priority() {
        let base = TradeBase {
            name: "Broadhead Quiver".into(),
            category: "armour.quiver".into(),
            tags: vec!["quiver".into(), "default".into()],
            level: 1,
            implicits: Vec::new(),
            ..Default::default()
        };
        let mk = |id: &str, kind: AffixKind| TradeAffix {
            id: id.into(),
            group: id.into(),
            kind,
            level: 1,
            lines: vec![format!("10 {id}")],
            roll_lines: None,
            native_midpoint: None,
            roll_steps: None,
            desecrated: None,
            weights: vec![("quiver".into(), 1), ("default".into(), 0)],
            stats: vec![TradeStatTemplate {
                id: format!("explicit.{id}"),
                line: format!("10 {id}"),
                value: 10.0,
                ..Default::default()
            }],
            domain: None,
        };
        let pool = vec![
            mk("flat", AffixKind::Prefix),
            mk("speed", AffixKind::Suffix),
            mk("crit", AffixKind::Suffix),
        ];
        struct TextEval;
        impl VariantEvaluator for TextEval {
            fn evaluate(
                &mut self,
                _request: &CalculateBuildRequest,
                variants: &[VariantInput],
                _stats: &[&str],
            ) -> Result<VariantEvalBatch, ApiError> {
                let results = variants
                    .iter()
                    .enumerate()
                    .map(|(index, v)| {
                        let text = &v.set_items[0].text;
                        let score = 100.0
                            + if text.contains("flat") { 10.0 } else { 0.0 }
                            + if text.contains("speed") && text.contains("crit") {
                                100.0
                            } else {
                                0.0
                            };
                        VariantEvalRow {
                            index,
                            label: None,
                            stats: BTreeMap::from([
                                ("TotalDPS".into(), score),
                                ("TotalEHP".into(), 1000.0),
                            ]),
                            error: None,
                            unsupported: Vec::new(),
                        }
                    })
                    .collect();
                Ok(VariantEvalBatch {
                    baseline: BTreeMap::from([
                        ("TotalDPS".into(), 100.0),
                        ("TotalEHP".into(), 1000.0),
                    ]),
                    results,
                })
            }
        }
        let objective = Objective {
            stat: "TotalDPS".into(),
            constraints: vec![StatConstraint {
                stat: "TotalEHP".into(),
                min: Some(1000.0),
                max: None,
            }],
            ..Default::default()
        };
        let res = optimize_trade_affixes(
            &OptimizeTradeAffixesOptions {
                request: &CalculateBuildRequest::default(),
                slot: "weapon2",
                base: &base,
                pool: &pool,
                search_mods: &[],
                item_level: 82,
                objective: &objective,
                max_evaluations: 2048,
                beam_width: 12,
                combinations: true,
                combination_pool: None,
                tier_pool: None,
                special_tier_pool: None,
                search_tier_pool: None,
            },
            &mut TextEval,
            str::to_owned,
        )
        .unwrap();
        assert_eq!(res.combinations[0].score, 210.0);
        let mut ids: Vec<String> = res.combinations[0]
            .mods
            .iter()
            .map(|m| m.id.clone())
            .collect();
        ids.sort();
        assert_eq!(ids, vec!["crit", "flat", "speed"]);
        assert!(!res.limited);
    }
}
