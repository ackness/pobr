//! Equipment clipboard validation, augment limits, position fitting, and multi-slot upgrade planning.
//!
//! Mirrors `web/src/lib/itemClipboard.ts`, `equipmentSlots.ts`, `replacementAugments.ts`,
//! `itemReplacement.ts`, `equipmentFitting.ts`, and `equipmentPlanner.ts`.

use std::collections::{BTreeMap, BTreeSet};

use pobr_gamedata::GameData;
use pobr_item::augments::{ItemAugmentInfo, RuneCatalogEntry};
use serde::{Deserialize, Serialize};

use super::item_text::{ClassifiedLineInput, classify_and_build_edit_rows};
use super::objective::{
    COLLECT_STATS, Objective, PlannerBuildSnapshot, VARIANT_TOTAL_CAP, VariantEvaluator,
    all_stats_finite, calculate_planner_snapshot, compare_objective_stats, objective_collect_stats,
    parse_api_error_from_str,
};
use super::trade::{
    TradeBase, TradeCatalog, bases_for_slot, is_squire_slot, split_colon_pair, trade_item_variant,
};
use crate::BuildData;
use crate::api::ApiError;
use crate::api::analysis::VariantInput;
use crate::api::request::{CalculateBuildRequest, SlotItemInput, SocketGroupInput};

// ---------------------------------------------------------------------------
// Equipment slots (equipmentSlots.ts)
// ---------------------------------------------------------------------------

pub const DOLL_SLOTS: &[&str] = &[
    "weapon1",
    "weapon2",
    "helmet",
    "bodyarmour",
    "gloves",
    "boots",
    "amulet",
    "ring1",
    "ring2",
    "belt",
];
pub const COIN_SLOTS: &[&str] = &["coin1", "coin2"];
pub const PROSPERO_BLADE_NODE: u32 = 1053;
pub const UTILITY_SLOTS: &[&str] = &[
    "Flask 1", "Flask 2", "Charm 1", "Charm 2", "Charm 3", "Charm 4", "Charm 5", "Charm 6",
];
pub const LIMB_SLOTS: &[&str] = &["arm1", "arm2", "leg1", "leg2"];
pub const ESTEEMED_MENTOR_NODE: u32 = 52006;
pub const SQUIRE_SKILL_ID: &str = "SquireCompanionPlayer";

pub const EQUIPMENT_CANDIDATE_LIMIT: usize = 16;
pub const EQUIPMENT_MAX_REPLACEMENTS: usize = 10;
const BEAM_WIDTH: usize = 64;

pub fn is_limb_slot(slot: &str) -> bool {
    LIMB_SLOTS.contains(&slot)
}

pub fn charm_slot_cap(stats: &[(String, Option<f64>)]) -> usize {
    stats
        .iter()
        .find(|(id, _)| id == "CharmSlotCap")
        .and_then(|(_, v)| *v)
        .filter(|v| v.is_finite())
        .map_or(3, |v| (v.clamp(0.0, UTILITY_SLOTS.len() as f64)) as usize)
}

pub fn utility_slots_for(cap: usize, stored_slots: &[&str]) -> Vec<&'static str> {
    let limit = 2usize.saturating_add(cap);
    UTILITY_SLOTS
        .iter()
        .enumerate()
        .filter(|&(i, slot)| i < limit || stored_slots.contains(slot))
        .map(|(_, &slot)| slot)
        .collect()
}

pub fn coin_slots_for(allocated_nodes: &[u32], stored_slots: &[&str]) -> Vec<&'static str> {
    if allocated_nodes.contains(&PROSPERO_BLADE_NODE) {
        COIN_SLOTS.to_vec()
    } else {
        COIN_SLOTS
            .iter()
            .copied()
            .filter(|slot| stored_slots.contains(slot))
            .collect()
    }
}

pub fn squire_slots_for(
    allocated_nodes: &[u32],
    socket_groups: &[SocketGroupInput],
    stored: &[SlotItemInput],
) -> Vec<&'static str> {
    let active = allocated_nodes.contains(&ESTEEMED_MENTOR_NODE)
        || socket_groups
            .iter()
            .any(|g| g.gems.iter().any(|gem| gem.skill_id == SQUIRE_SKILL_ID))
        || !stored.is_empty();
    if active {
        super::trade::SQUIRE_SLOTS.to_vec()
    } else {
        Vec::new()
    }
}

// ---------------------------------------------------------------------------
// Clipboard normalization & required-level extraction (itemClipboard.ts)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum ItemRarity {
    Normal,
    Magic,
    Rare,
    Unique,
    Relic,
}

impl ItemRarity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "NORMAL",
            Self::Magic => "MAGIC",
            Self::Rare => "RARE",
            Self::Unique => "UNIQUE",
            Self::Relic => "RELIC",
        }
    }
}

pub fn item_rarity(header: &str) -> Option<ItemRarity> {
    let (key, val) = split_colon_pair(header.trim())?;
    if !key.eq_ignore_ascii_case("Rarity") && key != "稀有度" {
        return None;
    }
    let token = val.trim();
    if token.is_empty() || token.contains(char::is_whitespace) {
        return None;
    }
    match token.to_ascii_uppercase().as_str() {
        "NORMAL" | "普通" => Some(ItemRarity::Normal),
        "MAGIC" | "魔法" => Some(ItemRarity::Magic),
        "RARE" | "稀有" => Some(ItemRarity::Rare),
        "UNIQUE" | "传奇" | "傳奇" | "独特" | "獨特" => Some(ItemRarity::Unique),
        "RELIC" | "遗物" | "遺物" => Some(ItemRarity::Relic),
        _ => None,
    }
}

pub fn item_has_title(rarity: ItemRarity) -> bool {
    matches!(
        rarity,
        ItemRarity::Rare | ItemRarity::Unique | ItemRarity::Relic
    )
}

/// Normalizes fullwidth ASCII forms (`０`-`９`, `：`, `，`, `　`, etc.) to ASCII.
fn normalize_fullwidth(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\u{3000}' => out.push(' '),
            '\u{FF01}'..='\u{FF5E}' => {
                if let Some(ascii) = char::from_u32(ch as u32 - 0xFEE0) {
                    out.push(ascii);
                } else {
                    out.push(ch);
                }
            }
            _ => out.push(ch),
        }
    }
    out
}

/// Extracts all declared character-level requirements (`Level`, `LevelReq`, `需求等级`, `等级`),
/// never matching `Item Level`.
pub fn declared_required_levels(text: &str) -> Vec<u32> {
    let norm = normalize_fullwidth(text);
    let mut levels = Vec::new();
    for raw_line in norm.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        // Split on commas to inspect segments like `Requirements: Level: 60, Dex: 90` or `需求: 等级 80, 90敏捷`.
        for segment in line.split(',') {
            let mut s = segment.trim();
            // Optional leading `Requirements:` or `需求:`
            if let Some(rest) = strip_prefix_ci(s, "Requirements:") {
                s = rest.trim_start();
            } else if let Some(rest) = s.strip_prefix("需求:") {
                s = rest.trim_start();
            }
            // Optional `Requires `
            if let Some(rest) = strip_prefix_ci(s, "Requires")
                && rest.starts_with(char::is_whitespace)
            {
                s = rest.trim_start();
            }
            let after_key = strip_prefix_ci(s, "LevelReq")
                .or_else(|| strip_prefix_ci(s, "Level"))
                .or_else(|| s.strip_prefix("需求等级"))
                .or_else(|| s.strip_prefix("需求等級"))
                .or_else(|| s.strip_prefix("等级"))
                .or_else(|| s.strip_prefix("等級"));
            let Some(mut rest) = after_key else {
                continue;
            };
            rest = rest.trim_start();
            if let Some(after_colon) = rest.strip_prefix(':') {
                rest = after_colon.trim_start();
            }
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(lvl) = digits.parse::<u32>() {
                levels.push(lvl);
            }
        }
    }
    levels
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len()
        && s.is_char_boundary(prefix.len())
        && s[..prefix.len()].eq_ignore_ascii_case(prefix)
    {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

fn translate_requirement_value(value: &str) -> String {
    let mut parts = Vec::new();
    for seg in value.split(',') {
        let mut s = seg.trim().to_owned();
        for (cn, en) in [
            ("需求等级", "Level"),
            ("需求等級", "Level"),
            ("等级", "Level"),
            ("等級", "Level"),
            ("力量", "Str"),
            ("敏捷", "Dex"),
            ("智慧", "Int"),
            ("智力", "Int"),
        ] {
            if let Some(pos) = s.find(cn) {
                let after = s[pos + cn.len()..].trim_start();
                let after = after.strip_prefix(':').map_or(after, str::trim_start);
                s = format!("{}{en}: {after}", &s[..pos]);
            }
        }
        parts.push(s);
    }
    parts.join(", ")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopiedItem {
    pub source: String,
    pub normalized: String,
}

fn cn_header_key(key: &str) -> Option<&'static str> {
    match key {
        "品质" | "品質" => Some("Quality"),
        "需求" => Some("Requirements"),
        "需求等级" | "需求等級" | "等级" | "等級" => Some("Level"),
        "物品等级" | "物品等級" => Some("Item Level"),
        "护甲" | "護甲" => Some("Armour"),
        "闪避值" | "閃避值" => Some("Evasion Rating"),
        "能量护盾" | "能量護盾" => Some("Energy Shield"),
        "力量" => Some("Str"),
        "敏捷" => Some("Dex"),
        "智慧" | "智力" => Some("Int"),
        "插槽" => Some("Sockets"),
        _ => None,
    }
}

/// Normalizes clipboard item text while keeping `source` verbatim (except rewriting
/// legacy `Unmodeled market effect (pseudoMods):` lines to `Note:`).
pub fn read_copied_item(input: &str) -> Result<CopiedItem, ApiError> {
    if input.chars().count() > 50_000 {
        return Err(ApiError::bad_request("invalid-item"));
    }
    let source = input
        .split('\n')
        .map(|raw| {
            let trimmed = raw.trim_start_matches([' ', '\t']);
            let indent = &raw[..raw.len() - trimmed.len()];
            if let Some(rest) = trimmed.strip_prefix("Unmodeled market effect (pseudoMods):") {
                let rest = rest.trim_start_matches([' ', '\t']);
                format!("{indent}Note: {rest}")
            } else {
                raw.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");

    let cleaned = source.trim().replace('\r', "");
    let lines: Vec<String> = cleaned
        .split('\n')
        .map(|line| {
            let value = line.trim();
            if let Some(rarity) = item_rarity(value) {
                return format!("Rarity: {}", rarity.as_str());
            }
            if let Some((key, rest)) = split_colon_pair(value)
                && let Some(en_key) = cn_header_key(key)
            {
                let field = normalize_fullwidth(rest.trim_start());
                if en_key == "Requirements" {
                    return format!("{en_key}: {}", translate_requirement_value(&field))
                        .trim_end()
                        .to_owned();
                }
                return format!("{en_key}: {field}");
            }
            if value == "已腐化" {
                "Corrupted".to_owned()
            } else {
                value.to_owned()
            }
        })
        .collect();

    let rarity_count = lines
        .iter()
        .filter(|line| {
            split_colon_pair(line)
                .is_some_and(|(k, _)| k.eq_ignore_ascii_case("Rarity") || k == "稀有度")
        })
        .count();
    let start = lines.iter().position(|line| item_rarity(line).is_some());
    let Some(start) = start else {
        return Err(ApiError::bad_request("invalid-item"));
    };
    if rarity_count != 1 || lines.get(start + 1).is_none_or(|l| l.is_empty()) {
        return Err(ApiError::bad_request("invalid-item"));
    }
    Ok(CopiedItem {
        source,
        normalized: lines[start..].join("\n"),
    })
}

pub(crate) fn contains_cjk(s: &str) -> bool {
    s.chars().any(|c| ('\u{3400}'..='\u{9FFF}').contains(&c))
}

// ---------------------------------------------------------------------------
// Augment limits & replacement planning (replacementAugments.ts)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannerRuneEntry {
    pub name: String,
    #[serde(default)]
    pub name_zh_tw: Option<String>,
    #[serde(default)]
    pub name_zh_cn: Option<String>,
    #[serde(default)]
    pub is_soul_core: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_level: Option<u32>,
    #[serde(default)]
    pub lines: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_id: Option<String>,
}

impl From<&RuneCatalogEntry> for PlannerRuneEntry {
    fn from(entry: &RuneCatalogEntry) -> Self {
        Self {
            name: entry.name.clone(),
            name_zh_tw: entry.name_zh_tw.clone(),
            name_zh_cn: entry.name_zh_cn.clone(),
            is_soul_core: entry.is_soul_core,
            kind: entry.kind.clone(),
            required_level: entry.required_level,
            lines: entry.lines.clone(),
            limit: entry.limit,
            limit_id: entry.limit_id.clone(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannerAugmentInfo {
    pub sockets: u32,
    pub max_sockets: u32,
    #[serde(default)]
    pub runes: Vec<String>,
    #[serde(default)]
    pub editable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default)]
    pub options: Vec<PlannerRuneEntry>,
}

impl From<&ItemAugmentInfo> for PlannerAugmentInfo {
    fn from(info: &ItemAugmentInfo) -> Self {
        Self {
            sockets: info.sockets,
            max_sockets: info.max_sockets,
            runes: info.runes.clone(),
            editable: info.editable,
            reason: info.reason.map(str::to_owned),
            options: info.options.iter().map(PlannerRuneEntry::from).collect(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AugmentMode {
    #[default]
    Inherit,
    Original,
    Custom,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AugmentSelection {
    #[serde(default)]
    pub mode: AugmentMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sockets: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runes: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AugmentSource {
    Original,
    Inherited,
    Custom,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplacementAugments {
    pub info: PlannerAugmentInfo,
    pub selection: AugmentSelection,
    pub source: AugmentSource,
    pub sockets: u32,
    pub runes: Vec<String>,
    pub added_sockets: u32,
    pub skipped: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_warning: Option<String>,
}

pub struct AugmentUsage<'a> {
    pub catalog: &'a [PlannerRuneEntry],
    pub items: &'a [SlotItemInput],
    pub slot: &'a str,
}

pub struct EquippedAugmentLimits {
    pub info: PlannerAugmentInfo,
    pub remaining: BTreeMap<String, u32>,
    pub limit_warning: Option<String>,
    aliases: BTreeMap<String, String>,
    group_map: BTreeMap<String, String>,
}

impl EquippedAugmentLimits {
    pub fn group_of(&self, name: &str) -> String {
        let resolved = self.aliases.get(name).map(String::as_str).unwrap_or(name);
        self.group_map
            .get(resolved)
            .cloned()
            .unwrap_or_else(|| resolved.to_owned())
    }

    pub fn exceeds(&self, names: &[String]) -> bool {
        let mut counts: BTreeMap<String, u32> = BTreeMap::new();
        for name in names.iter().filter(|n| !n.is_empty()) {
            let group = self.group_of(name);
            let count = counts.entry(group.clone()).or_insert(0);
            *count += 1;
            if let Some(&rem) = self.remaining.get(&group)
                && *count > rem
            {
                return true;
            }
        }
        false
    }
}

fn has_orphan_rune_line(text: &str) -> bool {
    for raw in text.split('\n') {
        let trimmed = raw.strip_suffix('\r').unwrap_or(raw).trim_start();
        let mut rest = trimmed;
        while rest.starts_with('{') {
            if let Some(close) = rest.find('}') {
                let tag = &rest[1..close];
                if tag.eq_ignore_ascii_case("rune") {
                    return true;
                }
                rest = &rest[close + 1..];
            } else {
                break;
            }
        }
    }
    false
}

/// Applies whole-equipment augment limits (including shared `limit_id` groups and localized aliases).
pub fn apply_equipped_augment_limits(
    info: &PlannerAugmentInfo,
    usage: Option<&AugmentUsage<'_>>,
) -> EquippedAugmentLimits {
    let global_slice = usage.map_or(&[][..], |u| u.catalog);
    let mut canonical: BTreeMap<String, &PlannerRuneEntry> = BTreeMap::new();
    let mut global: BTreeMap<String, &PlannerRuneEntry> = BTreeMap::new();
    let mut aliases: BTreeMap<String, String> = BTreeMap::new();

    for entry in global_slice.iter().chain(&info.options) {
        canonical.insert(entry.name.clone(), entry);
        aliases.insert(entry.name.clone(), entry.name.clone());
        if let Some(cn) = &entry.name_zh_cn
            && !cn.is_empty()
        {
            aliases.insert(cn.clone(), entry.name.clone());
        }
        if let Some(tw) = &entry.name_zh_tw
            && !tw.is_empty()
        {
            aliases.insert(tw.clone(), entry.name.clone());
        }
    }
    for entry in global_slice {
        global.insert(entry.name.clone(), entry);
    }

    let mut group_map: BTreeMap<String, String> = BTreeMap::new();
    for name in canonical.keys() {
        let group = global
            .get(name)
            .and_then(|e| e.limit_id.as_ref())
            .or_else(|| canonical.get(name).and_then(|e| e.limit_id.as_ref()))
            .cloned()
            .unwrap_or_else(|| name.clone());
        group_map.insert(name.clone(), group);
    }
    let group_of = |name: &str| -> String {
        let resolved = aliases.get(name).map(String::as_str).unwrap_or(name);
        group_map
            .get(resolved)
            .cloned()
            .unwrap_or_else(|| resolved.to_owned())
    };

    let mut limits: BTreeMap<String, u32> = BTreeMap::new();
    for entry in global_slice {
        if let Some(lim) = entry.limit {
            let g = group_of(&entry.name);
            limits
                .entry(g)
                .and_modify(|prev| *prev = (*prev).min(lim))
                .or_insert(lim);
        }
    }
    let global_groups: BTreeSet<String> = limits.keys().cloned().collect();
    for entry in &info.options {
        if let Some(lim) = entry.limit {
            let g = group_of(&entry.name);
            if !global_groups.contains(&g) {
                limits
                    .entry(g)
                    .and_modify(|prev| *prev = (*prev).min(lim))
                    .or_insert(lim);
            }
        }
    }

    let mut occupied: BTreeMap<String, u32> = BTreeMap::new();
    let mut uncertain = false;
    if let Some(usage) = usage {
        for item in usage.items {
            if item.slot == usage.slot {
                continue;
            }
            let mut named = false;
            for raw in item.text.split('\n') {
                let line = raw
                    .strip_suffix('\r')
                    .unwrap_or(raw)
                    .trim_start_matches([' ', '\t']);
                let Some((key, val)) = split_colon_pair(line) else {
                    continue;
                };
                if !(key.eq_ignore_ascii_case("Rune")
                    || key.eq_ignore_ascii_case("Soul Core")
                    || key.eq_ignore_ascii_case("Idol"))
                {
                    continue;
                }
                let name = val.trim();
                if name.is_empty() || name.eq_ignore_ascii_case("none") {
                    continue;
                }
                named = true;
                let Some(resolved) = aliases.get(name) else {
                    uncertain = true;
                    continue;
                };
                let g = group_of(resolved);
                *occupied.entry(g).or_insert(0) += 1;
            }
            if !named && has_orphan_rune_line(&item.text) {
                uncertain = true;
            }
        }
    }

    let remaining: BTreeMap<String, u32> = limits
        .into_iter()
        .map(|(g, lim)| {
            let rem = if uncertain {
                0
            } else {
                lim.saturating_sub(occupied.get(&g).copied().unwrap_or(0))
            };
            (g, rem)
        })
        .collect();

    let mut adjusted = info.clone();
    for option in &mut adjusted.options {
        let g = group_of(&option.name);
        if let Some(&lim) = remaining.get(&g) {
            option.limit = Some(lim);
            option.limit_id = Some(g);
        }
    }

    EquippedAugmentLimits {
        info: adjusted,
        remaining,
        limit_warning: uncertain.then(|| "unknown-equipped-augments".to_owned()),
        aliases,
        group_map,
    }
}

/// Plans augment migration/customization for a replacement item.
pub fn plan_replacement_augments(
    info: &PlannerAugmentInfo,
    current: Option<&PlannerAugmentInfo>,
    level: u32,
    selection: &AugmentSelection,
    usage: Option<&AugmentUsage<'_>>,
) -> Result<ReplacementAugments, ApiError> {
    let limits = apply_equipped_augment_limits(info, usage);
    let adjusted_info = limits.info.clone();
    let limit_warning = limits.limit_warning.clone().or_else(|| {
        (adjusted_info.reason.as_deref() == Some("unknown_augments"))
            .then(|| "unknown-equipped-augments".to_owned())
    });
    let original = ReplacementAugments {
        info: adjusted_info.clone(),
        selection: selection.clone(),
        source: AugmentSource::Original,
        sockets: adjusted_info.sockets,
        runes: adjusted_info.runes.clone(),
        added_sockets: 0,
        skipped: Vec::new(),
        limit_warning,
    };

    let preserve_original = || -> Result<ReplacementAugments, ApiError> {
        if limits.exceeds(&adjusted_info.runes) {
            return Err(ApiError::bad_request("augment-limit"));
        }
        Ok(original.clone())
    };

    if selection.mode == AugmentMode::Original || !adjusted_info.editable {
        return preserve_original();
    }

    let allowed: BTreeMap<&str, &PlannerRuneEntry> = adjusted_info
        .options
        .iter()
        .filter(|opt| opt.required_level.unwrap_or(0) <= level)
        .map(|opt| (opt.name.as_str(), opt))
        .collect();

    if selection.mode == AugmentMode::Inherit {
        let has_listing_runes = adjusted_info.runes.iter().any(|r| !r.is_empty());
        let Some(cur) = current else {
            return preserve_original();
        };
        if has_listing_runes || (cur.sockets == 0 && cur.runes.is_empty()) {
            return preserve_original();
        }
        let sockets = adjusted_info
            .sockets
            .max(cur.sockets.min(adjusted_info.max_sockets));
        let mut counts: BTreeMap<String, u32> = BTreeMap::new();
        let mut excluded = Vec::new();
        let mut fitting = Vec::new();
        for name in cur.runes.iter().filter(|n| !n.is_empty()) {
            let group = limits.group_of(name);
            let next_count = counts.get(&group).copied().unwrap_or(0) + 1;
            let allowed_ok = allowed.contains_key(name.as_str());
            let limit_ok = limits
                .remaining
                .get(&group)
                .is_none_or(|&rem| next_count <= rem);
            if !allowed_ok || !limit_ok {
                excluded.push(name.clone());
            } else {
                counts.insert(group, next_count);
                fitting.push(name.clone());
            }
        }
        let socket_cap = sockets as usize;
        let runes: Vec<String> = fitting.iter().take(socket_cap).cloned().collect();
        let mut skipped = excluded;
        skipped.extend(fitting.into_iter().skip(socket_cap));
        if sockets == 0 && runes.is_empty() {
            return Ok(ReplacementAugments {
                skipped,
                ..original
            });
        }
        return Ok(ReplacementAugments {
            source: AugmentSource::Inherited,
            sockets,
            runes,
            added_sockets: sockets.saturating_sub(adjusted_info.sockets),
            skipped,
            ..original
        });
    }

    let sockets = selection.sockets.unwrap_or(adjusted_info.sockets);
    let runes = selection
        .runes
        .clone()
        .unwrap_or_else(|| adjusted_info.runes.clone());
    if sockets > adjusted_info.max_sockets
        || runes.len() > sockets as usize
        || runes
            .iter()
            .any(|name| !name.is_empty() && !allowed.contains_key(name.as_str()))
    {
        return Err(ApiError::bad_request("invalid-augments"));
    }
    if limits.exceeds(&runes) {
        return Err(ApiError::bad_request(if usage.is_some() {
            "augment-limit"
        } else {
            "invalid-augments"
        }));
    }
    Ok(ReplacementAugments {
        source: AugmentSource::Custom,
        sockets,
        runes,
        added_sockets: sockets.saturating_sub(adjusted_info.sockets),
        ..original
    })
}

// ---------------------------------------------------------------------------
// Base lookup & replacement validation (itemReplacement.ts + equipmentFitting.ts)
// ---------------------------------------------------------------------------

/// Pre-indexed base-item lookup avoiding O(|catalog|) map rebuilds across candidates.
struct BaseLookup<'a, 'b> {
    exact: BTreeMap<&'b str, &'a TradeBase>,
    aliases_desc: Vec<(&'b str, &'a TradeBase)>,
}

impl<'a, 'b> BaseLookup<'a, 'b>
where
    'a: 'b,
{
    fn new(catalog: &'a TradeCatalog, aliases: &'b BTreeMap<String, Vec<String>>) -> Self {
        let mut exact: BTreeMap<&'b str, &'a TradeBase> = BTreeMap::new();
        let mut aliases_desc: Vec<(&'b str, &'a TradeBase)> = Vec::new();
        for base in &catalog.bases {
            exact.entry(base.name.as_str()).or_insert(base);
            aliases_desc.push((base.name.as_str(), base));
            if let Some(names) = aliases.get(&base.name) {
                for alias in names {
                    if !alias.is_empty() {
                        exact.entry(alias.as_str()).or_insert(base);
                        aliases_desc.push((alias.as_str(), base));
                    }
                }
            }
        }
        aliases_desc.sort_by(|(a, _), (b, _)| {
            b.chars()
                .count()
                .cmp(&a.chars().count())
                .then_with(|| a.cmp(b))
        });
        Self {
            exact,
            aliases_desc,
        }
    }

    fn find(&self, raw: &str) -> Option<&'a TradeBase> {
        let lines: Vec<&str> = raw
            .split('\n')
            .map(|l| l.strip_suffix('\r').unwrap_or(l).trim())
            .filter(|l| !l.is_empty())
            .collect();
        let start = lines.iter().position(|line| {
            split_colon_pair(line)
                .is_some_and(|(k, _)| k.eq_ignore_ascii_case("Rarity") || k == "稀有度")
        })?;
        let rarity = item_rarity(lines[start])?;
        let magic = rarity == ItemRarity::Magic;
        let mut header = vec![
            lines
                .get(start + if item_has_title(rarity) { 2 } else { 1 })
                .copied()
                .unwrap_or(""),
        ];
        if magic && lines.get(start + 3).copied() == Some("--------") {
            header.push(lines.get(start + 2).copied().unwrap_or(""));
        }

        for &line in &header {
            if let Some(&base) = self.exact.get(line) {
                return Some(base);
            }
        }
        if !magic {
            return None;
        }
        self.aliases_desc.iter().find_map(|&(name, base)| {
            let is_cjk = contains_cjk(name);
            header
                .iter()
                .any(|line| {
                    line.ends_with(&format!(" {name}"))
                        || line.starts_with(&format!("{name} of "))
                        || line.contains(&format!(" {name} of "))
                        || (is_cjk && line.contains(name))
                })
                .then_some(base)
        })
    }
}

/// Matches an item's base header against `catalog` and optional localized aliases.
/// Exact header match wins first; magic affixed titles match longest alias.
pub fn find_base_in_catalog<'a>(
    raw: &str,
    catalog: &'a TradeCatalog,
    aliases: &BTreeMap<String, Vec<String>>,
) -> Option<&'a TradeBase> {
    BaseLookup::new(catalog, aliases).find(raw)
}

fn is_unidentified_item(text: &str) -> bool {
    text.split('\n').any(|raw| {
        let line = raw.strip_suffix('\r').unwrap_or(raw).trim();
        line.eq_ignore_ascii_case("Unidentified") || line == "未鉴定" || line == "未鑑定"
    })
}

fn validate_replacement_base_with_lookup<'a>(
    request: &CalculateBuildRequest,
    text: &str,
    lookup: &BaseLookup<'a, '_>,
) -> Result<(&'a TradeBase, u32), ApiError> {
    if is_unidentified_item(text) {
        return Err(ApiError::bad_request("unidentified-item"));
    }
    let Some(base) = lookup.find(text) else {
        return Err(ApiError::bad_request("unknown-base"));
    };
    if base.requirement_known == Some(false) {
        return Err(ApiError::bad_request("unknown-required-level"));
    }
    let required_level = declared_required_levels(text)
        .into_iter()
        .fold(base.level, u32::max);
    let char_level = request
        .character
        .as_ref()
        .and_then(|c| c.level)
        .unwrap_or(1);
    if required_level > char_level {
        return Err(ApiError::bad_request("item-level"));
    }
    Ok((base, required_level))
}

pub fn validate_replacement_base<'a>(
    request: &CalculateBuildRequest,
    text: &str,
    catalog: &'a TradeCatalog,
    aliases: &BTreeMap<String, Vec<String>>,
) -> Result<(&'a TradeBase, u32), ApiError> {
    validate_replacement_base_with_lookup(request, text, &BaseLookup::new(catalog, aliases))
}

fn weapon_pair_context<'a>(
    request: &'a CalculateBuildRequest,
    slot: &str,
) -> Option<(&'a [SlotItemInput], &'static str, &'static str)> {
    match slot {
        "weapon1" | "weapon2" => Some((
            request.items.as_deref().unwrap_or(&[]),
            "weapon1",
            "weapon2",
        )),
        "squire_weapon1" | "squire_weapon2" => Some((
            request.squire_items.as_deref().unwrap_or(&[]),
            "squire_weapon1",
            "squire_weapon2",
        )),
        _ => None,
    }
}

fn validate_slot_for_base_with_lookup(
    request: &CalculateBuildRequest,
    slot: &str,
    base: &TradeBase,
    catalog: &TradeCatalog,
    lookup: &BaseLookup<'_, '_>,
) -> Result<(), ApiError> {
    if let Some(node_str) = slot.strip_prefix("Jewel@") {
        let Ok(node_id) = node_str.parse::<u32>() else {
            return Err(ApiError::bad_request("wrong-slot"));
        };
        if !request
            .allocated_nodes
            .as_deref()
            .unwrap_or(&[])
            .contains(&node_id)
        {
            return Err(ApiError::bad_request("wrong-slot"));
        }
    }
    if !bases_for_slot(catalog, slot).contains(&base) {
        return Err(ApiError::bad_request("wrong-slot"));
    }
    if let Some((items, main_slot, off_slot)) = weapon_pair_context(request, slot) {
        let current = items
            .iter()
            .find(|i| i.slot == slot)
            .map(|i| i.text.as_str());
        let old_base = current.and_then(|t| lookup.find(t));
        if let Some(old) = old_base
            && base.category != old.category
        {
            return Err(ApiError::bad_request("weapon-type"));
        }
        let main_text = items
            .iter()
            .find(|i| i.slot == main_slot)
            .map(|i| i.text.as_str())
            .unwrap_or("");
        let main = lookup.find(main_text);
        if slot == off_slot
            && ((base.category == "armour.quiver"
                && main.is_none_or(|m| m.category != "weapon.bow"))
                || (main.is_some_and(|m| m.category == "weapon.bow")
                    && base.category != "armour.quiver"))
        {
            return Err(ApiError::bad_request("weapon-type"));
        }
    }
    Ok(())
}

pub fn validate_slot_for_base(
    request: &CalculateBuildRequest,
    slot: &str,
    base: &TradeBase,
    catalog: &TradeCatalog,
    aliases: &BTreeMap<String, Vec<String>>,
) -> Result<(), ApiError> {
    validate_slot_for_base_with_lookup(
        request,
        slot,
        base,
        catalog,
        &BaseLookup::new(catalog, aliases),
    )
}

fn validate_replacement_with_lookup<'a>(
    request: &CalculateBuildRequest,
    slot: &str,
    text: &str,
    catalog: &'a TradeCatalog,
    lookup: &BaseLookup<'a, '_>,
) -> Result<&'a TradeBase, ApiError> {
    let (base, _) = validate_replacement_base_with_lookup(request, text, lookup)?;
    validate_slot_for_base_with_lookup(request, slot, base, catalog, lookup)?;
    Ok(base)
}

pub fn validate_replacement<'a>(
    request: &CalculateBuildRequest,
    slot: &str,
    text: &str,
    catalog: &'a TradeCatalog,
    aliases: &BTreeMap<String, Vec<String>>,
) -> Result<&'a TradeBase, ApiError> {
    validate_replacement_with_lookup(
        request,
        slot,
        text,
        catalog,
        &BaseLookup::new(catalog, aliases),
    )
}

/// Conservative main/off-hand check for inline try-on without breaking Giant's Blood setups.
pub fn validate_fit_weapon_pair(
    request: &CalculateBuildRequest,
    slot: &str,
    base: &TradeBase,
    catalog: &TradeCatalog,
    aliases: &BTreeMap<String, Vec<String>>,
) -> Result<(), ApiError> {
    let Some((items, main_slot, off_slot)) = weapon_pair_context(request, slot) else {
        return Ok(());
    };
    let lookup = BaseLookup::new(catalog, aliases);
    let current_text = items
        .iter()
        .find(|i| i.slot == slot)
        .map(|i| i.text.as_str());
    let old_base = current_text.and_then(|t| lookup.find(t));
    let other_slot = if slot == main_slot {
        off_slot
    } else {
        main_slot
    };
    let other_text = items
        .iter()
        .find(|i| i.slot == other_slot)
        .map(|i| i.text.as_str());
    let other = other_text.and_then(|t| lookup.find(t));
    let (main, off) = if slot == main_slot {
        (Some(base), other)
    } else {
        (other, Some(base))
    };
    if off.is_some_and(|o| o.category == "armour.quiver") {
        if main.is_none_or(|m| m.category != "weapon.bow") {
            return Err(ApiError::bad_request("weapon-type"));
        }
        return Ok(());
    }
    if off.is_some() && main.is_some_and(|m| m.category == "weapon.bow") {
        return Err(ApiError::bad_request("weapon-type"));
    }
    if old_base.is_some() {
        return Ok(());
    }
    if other_text.is_some() && other.is_none() {
        return Err(ApiError::bad_request("weapon-pair-unverified"));
    }
    if off.is_some()
        && let Some(m) = main
        && m.tags
            .iter()
            .any(|t| t == "twohand" || t == "two_hand_weapon")
    {
        return Err(ApiError::bad_request("weapon-pair-unverified"));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Equipment services abstraction (backed by BuildData + optional GameData)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct LimbBaseInfo {
    pub name: String,
    pub item_class: String,
    pub display_names: Vec<String>,
}

pub trait EquipmentServices {
    fn augment_info(&mut self, text: &str) -> Result<PlannerAugmentInfo, ApiError>;
    fn rune_catalog(&mut self) -> Result<Vec<PlannerRuneEntry>, ApiError>;
    fn reforge_runes(
        &mut self,
        text: &str,
        runes: &[String],
        sockets: Option<u32>,
    ) -> Result<String, ApiError>;
    fn classify_lines(&mut self, text: &str) -> Vec<ClassifiedLineInput>;
    fn base_aliases(&mut self, base_names: &[String]) -> BTreeMap<String, Vec<String>>;
    fn limb_bases(&mut self) -> Vec<LimbBaseInfo>;
    fn calculate_build(
        &mut self,
        request: &CalculateBuildRequest,
    ) -> Result<PlannerBuildSnapshot, ApiError>;
}

/// Live in-memory [`EquipmentServices`] backed by [`BuildData`] and optional [`GameData`].
pub struct LiveEquipmentServices<'a, F> {
    data: &'a BuildData,
    game: Option<&'a GameData>,
    localize: F,
}

impl<'a, F> LiveEquipmentServices<'a, F>
where
    F: Fn(&str) -> String + Copy,
{
    pub fn new(data: &'a BuildData, game: Option<&'a GameData>, localize: F) -> Self {
        Self {
            data,
            game,
            localize,
        }
    }
}

impl<F> EquipmentServices for LiveEquipmentServices<'_, F>
where
    F: Fn(&str) -> String + Copy,
{
    fn augment_info(&mut self, text: &str) -> Result<PlannerAugmentInfo, ApiError> {
        if let Some(game) = self.game {
            let info = crate::item_edit::item_augment_info(text, self.localize, self.data, game)
                .map_err(|e| ApiError::bad_request(e.message()))?;
            return Ok(PlannerAugmentInfo::from(&info));
        }
        // Fallback without GameData: parse sockets/runes directly from BuildData::augments.
        let runes_def = (!self.data.augments.is_empty()).then(|| {
            let mut runes: Vec<_> = self.data.augments.values().cloned().collect();
            runes.sort_unstable_by(|a, b| a.name.cmp(&b.name));
            pobr_data::catalog::RunesDef { runes }
        });
        let empty = BTreeMap::new();
        let localized = (self.localize)(text);
        let normalized =
            pobr_item::augments::normalize_item_header(&localized, &self.data.base_items, &[])
                .map_err(|e| ApiError::bad_request(e.message()))?;
        let analysis = pobr_item::augments::analyze_item_augments(
            &normalized,
            &pobr_item::augments::AugmentAnalysisInput {
                base_items: &self.data.base_items,
                zh_tw_names: &empty,
                zh_cn_names: &empty,
                overrides: &|| Ok(None),
                runes: &|| Ok(runes_def.clone()),
            },
        )
        .map_err(|e| ApiError::bad_request(e.message()))?;
        Ok(PlannerAugmentInfo::from(&analysis.info))
    }

    fn rune_catalog(&mut self) -> Result<Vec<PlannerRuneEntry>, ApiError> {
        if let Some(game) = self.game {
            let entries = crate::item_edit::rune_catalog("", self.localize, self.data, game)
                .map_err(|e| ApiError::bad_request(e.message()))?;
            return Ok(entries.iter().map(PlannerRuneEntry::from).collect());
        }
        if self.data.augments.is_empty() {
            return Ok(Vec::new());
        }
        let mut runes: Vec<_> = self.data.augments.values().cloned().collect();
        runes.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        let runes_def = pobr_data::catalog::RunesDef { runes };
        let empty = BTreeMap::new();
        let entries = pobr_item::augments::rune_catalog_entries(
            &runes_def,
            &self.data.base_items,
            &[&empty, &empty],
            None,
        );
        Ok(entries.iter().map(PlannerRuneEntry::from).collect())
    }

    fn reforge_runes(
        &mut self,
        text: &str,
        runes: &[String],
        sockets: Option<u32>,
    ) -> Result<String, ApiError> {
        if let Some(game) = self.game {
            let draft = crate::item_edit::reforge_runes(
                text,
                runes,
                sockets,
                self.localize,
                self.data,
                game,
            )
            .map_err(|e| ApiError::bad_request(e.message()))?;
            return Ok(draft.build_raw());
        }
        Err(ApiError::bad_request(
            "reforge_runes requires GameData context",
        ))
    }

    fn classify_lines(&mut self, text: &str) -> Vec<ClassifiedLineInput> {
        classify_and_build_edit_rows(text)
            .into_iter()
            .filter_map(|row| row.line)
            .collect()
    }

    fn base_aliases(&mut self, _base_names: &[String]) -> BTreeMap<String, Vec<String>> {
        let Some(game) = self.game else {
            return BTreeMap::new();
        };
        let zh_cn = game.base_item_names("zh-CN").unwrap_or_default();
        let zh_tw = game.base_item_names("zh-TW").unwrap_or_default();
        let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (id, en_name) in &self.data.base_item_names {
            let entry = out.entry(en_name.clone()).or_default();
            if let Some(cn) = zh_cn.get(id)
                && !entry.contains(cn)
            {
                entry.push(cn.clone());
            }
            if let Some(tw) = zh_tw.get(id)
                && !entry.contains(tw)
            {
                entry.push(tw.clone());
            }
        }
        out
    }

    fn limb_bases(&mut self) -> Vec<LimbBaseInfo> {
        let (zh_cn, zh_tw) = self
            .game
            .map(|g| {
                (
                    g.base_item_names("zh-CN").unwrap_or_default(),
                    g.base_item_names("zh-TW").unwrap_or_default(),
                )
            })
            .unwrap_or_default();
        let mut out: Vec<LimbBaseInfo> = self
            .data
            .base_items
            .values()
            .filter(|b| b.item_class == "IncursionArm" || b.item_class == "IncursionLeg")
            .map(|b| {
                let mut display_names = Vec::new();
                if let Some(cn) = zh_cn.get(&b.id) {
                    display_names.push(cn.clone());
                }
                if let Some(tw) = zh_tw.get(&b.id) {
                    display_names.push(tw.clone());
                }
                LimbBaseInfo {
                    name: b.name.clone(),
                    item_class: b.item_class.clone(),
                    display_names,
                }
            })
            .collect();
        out.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        out
    }

    fn calculate_build(
        &mut self,
        request: &CalculateBuildRequest,
    ) -> Result<PlannerBuildSnapshot, ApiError> {
        calculate_planner_snapshot(self.data, request, self.localize)
    }
}

// ---------------------------------------------------------------------------
// Replacement position comparison & equipment fitting
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RejectedSlot {
    pub slot: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReplacementPosition {
    pub slot: String,
    pub variant: VariantInput,
    pub stats: BTreeMap<String, f64>,
    pub unsupported: Vec<String>,
    pub lines: Vec<ClassifiedLineInput>,
    pub augments: ReplacementAugments,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReplacementReport {
    pub text: String,
    pub base: TradeBase,
    pub required_level: u32,
    pub lines: Vec<ClassifiedLineInput>,
    pub baseline: BTreeMap<String, f64>,
    pub positions: Vec<ReplacementPosition>,
    pub rejected: Vec<RejectedSlot>,
}

pub struct CompareReplacementOptions<'a> {
    pub include_empty_slots: bool,
    pub charm_slot_cap: usize,
    pub destination_slots: Option<&'a [String]>,
    pub default_augments: AugmentSelection,
    pub augment_plans: BTreeMap<String, AugmentSelection>,
    pub jewel_socket_nodes: &'a [u32],
    pub fit_weapon_pair_guard: bool,
    pub stats: Option<&'a [&'a str]>,
}

impl Default for CompareReplacementOptions<'_> {
    fn default() -> Self {
        Self {
            include_empty_slots: false,
            charm_slot_cap: 3,
            destination_slots: None,
            default_augments: AugmentSelection {
                mode: AugmentMode::Inherit,
                sockets: None,
                runes: None,
            },
            augment_plans: BTreeMap::new(),
            jewel_socket_nodes: &[],
            fit_weapon_pair_guard: false,
            stats: None,
        }
    }
}

/// Discovers compatible slots for a copied item and evaluates every legal replacement in one batch.
pub fn compare_replacement_positions(
    request: &CalculateBuildRequest,
    raw_text: &str,
    catalog: &TradeCatalog,
    options: &CompareReplacementOptions<'_>,
    services: &mut impl EquipmentServices,
    evaluator: &mut impl VariantEvaluator,
) -> Result<ReplacementReport, ApiError> {
    let copied = read_copied_item(raw_text)?;
    let localized = contains_cjk(&copied.normalized)
        || request
            .items
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .any(|i| contains_cjk(&i.text));
    let aliases = if localized {
        services.base_aliases(&[])
    } else {
        BTreeMap::new()
    };
    let (base, required_level) =
        validate_replacement_base(request, &copied.normalized, catalog, &aliases)?;

    let allocated: BTreeSet<u32> = request
        .allocated_nodes
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .copied()
        .collect();
    let mut sockets: BTreeSet<u32> = options.jewel_socket_nodes.iter().copied().collect();
    for j in request.jewels.as_deref().unwrap_or(&[]) {
        sockets.insert(j.socket_node);
    }
    let squire_slots = squire_slots_for(
        request.allocated_nodes.as_deref().unwrap_or(&[]),
        request.socket_groups.as_deref().unwrap_or(&[]),
        request.squire_items.as_deref().unwrap_or(&[]),
    );

    let mut raw_slots: Vec<String> = Vec::new();
    let mut seen_slots: BTreeSet<String> = BTreeSet::new();
    let mut push_slot = |slot: String| {
        if seen_slots.insert(slot.clone()) {
            raw_slots.push(slot);
        }
    };
    if let Some(dest) = options.destination_slots {
        for s in dest {
            push_slot(s.clone());
        }
    } else {
        if options.include_empty_slots {
            for &s in DOLL_SLOTS {
                push_slot(s.to_owned());
            }
            for &s in &squire_slots {
                push_slot(s.to_owned());
            }
            for &s in &utility_slots_for(options.charm_slot_cap, &[]) {
                push_slot(s.to_owned());
            }
        }
        for &s in &squire_slots {
            push_slot(s.to_owned());
        }
        for item in request.items.as_deref().unwrap_or(&[]) {
            push_slot(item.slot.clone());
        }
        for item in request.squire_items.as_deref().unwrap_or(&[]) {
            push_slot(item.slot.clone());
        }
        for flask in request.flasks.as_deref().unwrap_or(&[]) {
            push_slot(flask.slot.clone());
        }
        for node in sockets.into_iter().filter(|n| allocated.contains(n)) {
            push_slot(format!("Jewel@{node}"));
        }
    }

    let candidate_slots: Vec<String> = raw_slots
        .into_iter()
        .filter(|slot| bases_for_slot(catalog, slot).contains(&base))
        .collect();
    let mut rejected = Vec::new();
    let mut compatible = Vec::new();
    for slot in candidate_slots {
        let check =
            validate_slot_for_base(request, &slot, base, catalog, &aliases).and_then(|()| {
                if options.fit_weapon_pair_guard {
                    validate_fit_weapon_pair(request, &slot, base, catalog, &aliases)
                } else {
                    Ok(())
                }
            });
        match check {
            Ok(()) => compatible.push(slot),
            Err(err) => rejected.push(RejectedSlot {
                slot,
                reason: err.message,
            }),
        }
    }
    if compatible.is_empty() {
        let reason = rejected
            .first()
            .map_or("no-compatible-slot", |r| r.reason.as_str());
        return Err(ApiError::bad_request(reason));
    }

    let lines = services.classify_lines(&copied.source);
    let info = services.augment_info(&copied.source)?;
    let augment_catalog = services.rune_catalog()?;
    let augment_level = info
        .runes
        .iter()
        .filter_map(|name| {
            info.options
                .iter()
                .find(|opt| opt.name == *name)
                .and_then(|opt| opt.required_level)
        })
        .max()
        .unwrap_or(0);
    let char_level = request
        .character
        .as_ref()
        .and_then(|c| c.level)
        .unwrap_or(1);
    if augment_level > char_level {
        return Err(ApiError::bad_request("item-level"));
    }

    struct PreparedSlot {
        slot: String,
        augments: ReplacementAugments,
        lines: Vec<ClassifiedLineInput>,
        variant: VariantInput,
    }
    let mut prepared = Vec::new();
    for slot in compatible {
        let selection = options
            .augment_plans
            .get(&slot)
            .unwrap_or(&options.default_augments);
        let slot_items = if is_squire_slot(&slot) {
            request.squire_items.as_deref().unwrap_or(&[])
        } else {
            request.items.as_deref().unwrap_or(&[])
        };
        let current_text = slot_items
            .iter()
            .find(|i| i.slot == slot)
            .map(|i| i.text.as_str());
        let current_info = if selection.mode == AugmentMode::Inherit
            && info.editable
            && !info.runes.iter().any(|r| !r.is_empty())
            && let Some(cur_text) = current_text
        {
            match services.augment_info(cur_text) {
                Ok(ci) => Some(ci),
                Err(err) => {
                    rejected.push(RejectedSlot {
                        slot,
                        reason: err.message,
                    });
                    continue;
                }
            }
        } else {
            None
        };
        let usage = AugmentUsage {
            catalog: &augment_catalog,
            items: slot_items,
            slot: &slot,
        };
        let augments = match plan_replacement_augments(
            &info,
            current_info.as_ref(),
            char_level,
            selection,
            Some(&usage),
        ) {
            Ok(a) => a,
            Err(err) => {
                rejected.push(RejectedSlot {
                    slot,
                    reason: err.message,
                });
                continue;
            }
        };
        let item_text = if augments.source == AugmentSource::Original {
            copied.source.clone()
        } else {
            match services.reforge_runes(&copied.source, &augments.runes, Some(augments.sockets)) {
                Ok(t) => t,
                Err(err) => {
                    rejected.push(RejectedSlot {
                        slot,
                        reason: err.message,
                    });
                    continue;
                }
            }
        };
        let item_lines = if item_text == copied.source {
            lines.clone()
        } else {
            services.classify_lines(&item_text)
        };
        let variant = trade_item_variant(request, &slot, &item_text);
        prepared.push(PreparedSlot {
            slot,
            augments,
            lines: item_lines,
            variant,
        });
    }

    if prepared.is_empty() {
        let reason = rejected
            .first()
            .map_or("invalid-augments", |r| r.reason.as_str());
        return Err(ApiError::bad_request(reason));
    }

    let variants: Vec<VariantInput> = prepared.iter().map(|p| p.variant.clone()).collect();
    let eval_stats = options.stats.unwrap_or(COLLECT_STATS);
    let eval = evaluator.evaluate(request, &variants, eval_stats)?;
    let mut positions = Vec::new();
    for row in eval.results {
        let Some(item) = prepared.get(row.index) else {
            continue;
        };
        if let Some(error) = row.error {
            rejected.push(RejectedSlot {
                slot: item.slot.clone(),
                reason: parse_api_error_from_str(error).message,
            });
            continue;
        }
        positions.push(ReplacementPosition {
            slot: item.slot.clone(),
            variant: item.variant.clone(),
            stats: row.stats,
            unsupported: row.unsupported,
            lines: item.lines.clone(),
            augments: item.augments.clone(),
        });
    }
    if positions.is_empty() {
        let reason = rejected
            .first()
            .map_or("No replacement result", |r| r.reason.as_str());
        return Err(ApiError::bad_request(reason));
    }

    Ok(ReplacementReport {
        text: copied.source,
        base: base.clone(),
        required_level: required_level.max(augment_level),
        lines,
        baseline: eval.baseline,
        positions,
        rejected,
    })
}

// ---------------------------------------------------------------------------
// Inline equipment fitting (equipmentFitting.ts)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FitStatValue {
    pub id: String,
    pub value: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FitPosition {
    pub slot: String,
    pub after: Vec<FitStatValue>,
    pub unsupported: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit_warning: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unchecked: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub charm_limit: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outside_pack: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EquipmentFitResult {
    pub text: String,
    pub before: Vec<FitStatValue>,
    pub positions: Vec<FitPosition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rejected: Vec<RejectedSlot>,
}

fn find_limb_base(text: &str, services: &mut impl EquipmentServices) -> Option<LimbBaseInfo> {
    let lines = services.classify_lines(text);
    let header = lines
        .iter()
        .find(|l| l.kind == "base")
        .or_else(|| lines.iter().find(|l| l.kind == "name"))
        .map(|l| l.text.trim())?;
    let magic = text
        .split('\n')
        .any(|l| item_rarity(l.strip_suffix('\r').unwrap_or(l)) == Some(ItemRarity::Magic));
    let mut bases = services.limb_bases();
    bases.sort_by(|a, b| {
        b.name
            .chars()
            .count()
            .cmp(&a.name.chars().count())
            .then_with(|| a.name.cmp(&b.name))
    });
    bases.into_iter().find(|b| {
        std::iter::once(b.name.as_str())
            .chain(b.display_names.iter().map(String::as_str))
            .any(|name| {
                header == name
                    || (magic
                        && (header.ends_with(&format!(" {name}"))
                            || header.starts_with(&format!("{name} of "))
                            || header.contains(&format!(" {name} of "))
                            || (contains_cjk(name) && header.contains(name))))
            })
    })
}

fn fit_limbs(
    request: &CalculateBuildRequest,
    before: &[FitStatValue],
    raw: &str,
    limb_slots: &[String],
    services: &mut impl EquipmentServices,
) -> Result<EquipmentFitResult, ApiError> {
    let copied = read_copied_item(raw)?;
    if is_unidentified_item(&copied.normalized) {
        return Err(ApiError::bad_request("unidentified-item"));
    }
    let Some(base) = find_limb_base(&copied.normalized, services) else {
        return Err(ApiError::bad_request("unknown-base"));
    };
    let family = match base.item_class.as_str() {
        "IncursionArm" => "arm",
        "IncursionLeg" => "leg",
        _ => return Err(ApiError::bad_request("wrong-slot")),
    };
    let targets: Vec<&str> = limb_slots
        .iter()
        .map(String::as_str)
        .filter(|slot| slot.starts_with(family))
        .collect();
    if targets.is_empty() {
        return Err(ApiError::bad_request("wrong-slot"));
    }
    let char_level = request
        .character
        .as_ref()
        .and_then(|c| c.level)
        .unwrap_or(1);
    if declared_required_levels(&copied.normalized)
        .into_iter()
        .any(|lvl| lvl > char_level)
    {
        return Err(ApiError::bad_request("item-level"));
    }
    let want_full_dps =
        crate::api::request::requests_full_dps(before.iter().map(|s| s.id.as_str()));
    let mut positions = Vec::with_capacity(targets.len());
    for slot in targets {
        let mut limbs: Vec<SlotItemInput> = request
            .limbs
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .filter(|i| i.slot != slot)
            .cloned()
            .collect();
        limbs.push(SlotItemInput {
            slot: slot.to_owned(),
            text: copied.source.clone(),
        });
        let mut next_req = request.clone();
        next_req.full_dps |= want_full_dps;
        next_req.limbs = Some(limbs);
        next_req.breakdowns = Some(Vec::new());
        let snap = services.calculate_build(&next_req)?;
        if let Some(issue) = snap.item_errors.iter().find(|i| i.slot == slot) {
            return Err(ApiError::bad_request(issue.message.clone()));
        }
        let after = snap
            .display_stats
            .into_iter()
            .map(|s| FitStatValue {
                id: s.id.as_str().to_owned(),
                value: Some(s.value),
            })
            .collect();
        positions.push(FitPosition {
            slot: slot.to_owned(),
            after,
            unsupported: snap.unsupported_modifiers,
            limit_warning: None,
            unchecked: None,
            charm_limit: None,
            outside_pack: None,
        });
    }
    Ok(EquipmentFitResult {
        text: copied.source,
        before: before.to_vec(),
        positions,
        rejected: Vec::new(),
    })
}

/// Inline try-on for standard equipment, utility, jewel, or grafted limb slots.
pub fn fit_equipment(
    request: &CalculateBuildRequest,
    before: &[FitStatValue],
    raw: &str,
    slots: &[String],
    catalog: &TradeCatalog,
    services: &mut impl EquipmentServices,
    evaluator: &mut impl VariantEvaluator,
) -> Result<EquipmentFitResult, ApiError> {
    if slots.is_empty() {
        return Err(ApiError::bad_request("no-compatible-slot"));
    }
    let limb_slots: Vec<String> = slots.iter().filter(|s| is_limb_slot(s)).cloned().collect();
    let standard_slots: Vec<String> = slots.iter().filter(|s| !is_limb_slot(s)).cloned().collect();
    if standard_slots.is_empty() {
        return fit_limbs(request, before, raw, &limb_slots, services);
    }

    let before_stat_ids: Vec<&str> = before.iter().map(|s| s.id.as_str()).collect();
    let options = CompareReplacementOptions {
        destination_slots: Some(&standard_slots),
        default_augments: AugmentSelection {
            mode: AugmentMode::Original,
            sockets: None,
            runes: None,
        },
        fit_weapon_pair_guard: true,
        stats: (!before_stat_ids.is_empty()).then_some(&before_stat_ids),
        ..Default::default()
    };
    match compare_replacement_positions(request, raw, catalog, &options, services, evaluator) {
        Ok(report) => {
            let before_pairs: Vec<(String, Option<f64>)> =
                before.iter().map(|s| (s.id.clone(), s.value)).collect();
            let cap = charm_slot_cap(&before_pairs);
            let valid_slots = utility_slots_for(cap, &[]);
            let positions = report
                .positions
                .into_iter()
                .map(|row| {
                    let utilities = row.variant.flasks.as_deref();
                    let unchecked = utilities
                        .map(|u| u.iter().any(|item| item.slot == row.slot && !item.active));
                    let limit = row.stats.get("CharmLimit").copied();
                    let outside_pack =
                        row.slot.starts_with("Charm ") && !valid_slots.contains(&row.slot.as_str());
                    let charm_index = utilities.and_then(|u| {
                        u.iter()
                            .filter(|item| {
                                item.slot.starts_with("Charm ")
                                    && valid_slots.contains(&item.slot.as_str())
                                    && item.active
                            })
                            .position(|item| item.slot == row.slot)
                    });
                    let charm_limit = if outside_pack {
                        Some(cap)
                    } else if let (Some(lim), Some(idx)) = (limit, charm_index)
                        && lim.is_finite()
                        && (idx as f64) >= lim
                    {
                        Some(lim as usize)
                    } else {
                        None
                    };
                    FitPosition {
                        slot: row.slot,
                        after: row
                            .stats
                            .into_iter()
                            .map(|(id, value)| FitStatValue {
                                id,
                                value: Some(value),
                            })
                            .collect(),
                        unsupported: row.unsupported,
                        limit_warning: Some(row.augments.limit_warning.is_some()),
                        unchecked,
                        charm_limit,
                        outside_pack: outside_pack.then_some(true),
                    }
                })
                .collect();
            Ok(EquipmentFitResult {
                text: report.text,
                before: report
                    .baseline
                    .into_iter()
                    .map(|(id, value)| FitStatValue {
                        id,
                        value: Some(value),
                    })
                    .collect(),
                positions,
                rejected: report.rejected,
            })
        }
        Err(err) if err.message == "unknown-base" => {
            if !limb_slots.is_empty() {
                return fit_limbs(request, before, raw, &limb_slots, services);
            }
            if let Ok(copied) = read_copied_item(raw)
                && let Some(base) = find_limb_base(&copied.normalized, services)
                && (base.item_class == "IncursionArm" || base.item_class == "IncursionLeg")
            {
                return Err(ApiError::bad_request("wrong-slot"));
            }
            Err(err)
        }
        Err(err) => Err(err),
    }
}

// ---------------------------------------------------------------------------
// Multi-slot equipment upgrade planner (equipmentPlanner.ts)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EquipmentCandidate {
    pub id: String,
    #[serde(alias = "itemId")]
    pub item_id: String,
    pub label: String,
    pub slot: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EquipmentPlan {
    pub candidate_ids: Vec<String>,
    pub items: Vec<SlotItemInput>,
    pub stats: BTreeMap<String, f64>,
    pub unsupported: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EquipmentPlanningResult {
    pub baseline: BTreeMap<String, f64>,
    pub plans: Vec<EquipmentPlan>,
    pub evaluated: usize,
    pub limited: bool,
    pub max_replacements: usize,
}

fn final_equipment(
    request: &CalculateBuildRequest,
    replacements: &[SlotItemInput],
) -> Vec<SlotItemInput> {
    let slots: BTreeSet<&str> = replacements.iter().map(|i| i.slot.as_str()).collect();
    let mut out: Vec<SlotItemInput> = request
        .items
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .filter(|i| !slots.contains(i.slot.as_str()))
        .cloned()
        .collect();
    out.extend(replacements.iter().cloned());
    out
}

fn candidate_compatible(
    group: &[usize],
    candidate_idx: usize,
    candidates: &[EquipmentCandidate],
) -> bool {
    let cand = &candidates[candidate_idx];
    group
        .iter()
        .all(|&i| candidates[i].slot != cand.slot && candidates[i].item_id != cand.item_id)
}

fn initial_combinations(
    candidates: &[EquipmentCandidate],
    max_replacements: usize,
) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = vec![Vec::new()];
    if max_replacements >= 1 {
        for i in 0..candidates.len() {
            groups.push(vec![i]);
        }
    }
    if max_replacements >= 2 {
        for first in 0..candidates.len() {
            for second in (first + 1)..candidates.len() {
                if candidates[first].slot != candidates[second].slot
                    && candidates[first].item_id != candidates[second].item_id
                {
                    groups.push(vec![first, second]);
                }
            }
        }
    }
    groups
}

fn further_combinations(
    valid_indices: &[usize],
    candidates: &[EquipmentCandidate],
    max_size: usize,
    limit: usize,
) -> Vec<Vec<usize>> {
    fn visit(
        valid: &[usize],
        candidates: &[EquipmentCandidate],
        max_size: usize,
        limit: usize,
        group: &mut Vec<usize>,
        next: usize,
        out: &mut Vec<Vec<usize>>,
    ) {
        if group.len() >= 3 {
            out.push(group.clone());
        }
        if group.len() == max_size || out.len() > limit {
            return;
        }
        for i in next..valid.len() {
            if out.len() > limit {
                break;
            }
            let cand_idx = valid[i];
            if candidate_compatible(group, cand_idx, candidates) {
                group.push(cand_idx);
                visit(valid, candidates, max_size, limit, group, i + 1, out);
                group.pop();
            }
        }
    }
    let mut out = Vec::new();
    let mut group = Vec::new();
    visit(
        valid_indices,
        candidates,
        max_size,
        limit,
        &mut group,
        0,
        &mut out,
    );
    out
}

fn maximum_compatible_size(
    valid_indices: &[usize],
    candidates: &[EquipmentCandidate],
    max_size: usize,
) -> usize {
    fn visit(
        valid: &[usize],
        candidates: &[EquipmentCandidate],
        max_size: usize,
        group: &mut Vec<usize>,
        next: usize,
        best: &mut usize,
    ) {
        *best = (*best).max(group.len());
        if *best == max_size || group.len() + valid.len() - next <= *best {
            return;
        }
        for i in next..valid.len() {
            if *best >= max_size {
                break;
            }
            let cand_idx = valid[i];
            if candidate_compatible(group, cand_idx, candidates) {
                group.push(cand_idx);
                visit(valid, candidates, max_size, group, i + 1, best);
                group.pop();
            }
        }
    }
    let mut best = 0;
    let mut group = Vec::new();
    visit(
        valid_indices,
        candidates,
        max_size,
        &mut group,
        0,
        &mut best,
    );
    best
}

/// Evaluates complete multi-slot equipment combinations, validating weapon pairs and
/// cross-item augment limits across the resulting loadout.
pub fn plan_equipment_upgrades(
    request: &CalculateBuildRequest,
    candidates: &[EquipmentCandidate],
    max_replacements: usize,
    objective: Option<&Objective>,
    catalog: &TradeCatalog,
    services: &mut impl EquipmentServices,
    evaluator: &mut impl VariantEvaluator,
) -> Result<EquipmentPlanningResult, ApiError> {
    if !(1..=EQUIPMENT_MAX_REPLACEMENTS).contains(&max_replacements) {
        return Err(ApiError::bad_request(format!(
            "Maximum equipment replacements must be 1–{EQUIPMENT_MAX_REPLACEMENTS}"
        )));
    }
    if candidates.len() > EQUIPMENT_CANDIDATE_LIMIT {
        return Err(ApiError::bad_request(format!(
            "Too many equipment candidates (maximum {EQUIPMENT_CANDIDATE_LIMIT})"
        )));
    }
    let unique_ids: BTreeSet<&str> = candidates.iter().map(|c| c.id.as_str()).collect();
    if unique_ids.len() != candidates.len()
        || candidates
            .iter()
            .any(|c| c.id.is_empty() || c.item_id.is_empty())
    {
        return Err(ApiError::bad_request(
            "Equipment candidates require distinct IDs and an item ID",
        ));
    }

    let runes = services.rune_catalog()?;
    let localized = candidates.iter().any(|c| contains_cjk(&c.text))
        || request
            .items
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .any(|i| contains_cjk(&i.text));
    let aliases = if localized {
        services.base_aliases(&[])
    } else {
        BTreeMap::new()
    };
    let lookup = BaseLookup::new(catalog, &aliases);
    let char_level = request
        .character
        .as_ref()
        .and_then(|c| c.level)
        .unwrap_or(1);

    struct InitialCheck {
        error: Option<String>,
        info: Option<PlannerAugmentInfo>,
    }
    let mut initial: Vec<InitialCheck> = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        if !DOLL_SLOTS.contains(&candidate.slot.as_str()) {
            initial.push(InitialCheck {
                error: Some("wrong-slot".to_owned()),
                info: None,
            });
            continue;
        }
        if candidate.text.chars().count() > 50_000 {
            initial.push(InitialCheck {
                error: Some("item-too-long".to_owned()),
                info: None,
            });
            continue;
        }
        match validate_replacement_with_lookup(
            request,
            &candidate.slot,
            &candidate.text,
            catalog,
            &lookup,
        )
        .and_then(|_| services.augment_info(&candidate.text))
        {
            Ok(info) => {
                let augment_level = info
                    .runes
                    .iter()
                    .filter_map(|name| {
                        info.options
                            .iter()
                            .find(|opt| opt.name == *name)
                            .and_then(|opt| opt.required_level)
                    })
                    .max()
                    .unwrap_or(0);
                if augment_level > char_level {
                    initial.push(InitialCheck {
                        error: Some("item-level".to_owned()),
                        info: None,
                    });
                } else {
                    initial.push(InitialCheck {
                        error: None,
                        info: Some(info),
                    });
                }
            }
            Err(err) => initial.push(InitialCheck {
                error: Some(err.message),
                info: None,
            }),
        }
    }

    let collect_stats: Vec<&str> =
        objective.map_or_else(|| COLLECT_STATS.to_vec(), objective_collect_stats);

    let mut plans: Vec<EquipmentPlan> = Vec::new();
    let mut evaluated = 0usize;
    let mut baseline: BTreeMap<String, f64> = BTreeMap::new();

    let mut add_and_evaluate = |groups: &[Vec<usize>],
                                plans: &mut Vec<EquipmentPlan>,
                                evaluated: &mut usize,
                                baseline: &mut BTreeMap<String, f64>|
     -> Result<(), ApiError> {
        let mut calculated_plan_indices = Vec::new();
        for group in groups {
            let items: Vec<SlotItemInput> = group
                .iter()
                .map(|&idx| SlotItemInput {
                    slot: candidates[idx].slot.clone(),
                    text: candidates[idx].text.clone(),
                })
                .collect();
            let mut plan = EquipmentPlan {
                candidate_ids: group
                    .iter()
                    .map(|&idx| candidates[idx].id.clone())
                    .collect(),
                items: items.clone(),
                stats: BTreeMap::new(),
                unsupported: Vec::new(),
                warnings: Vec::new(),
                error: None,
            };
            if let Some(failed) = group.iter().find_map(|&idx| initial[idx].error.clone()) {
                plan.error = Some(failed);
                plans.push(plan);
                continue;
            }
            if !group.is_empty() {
                let final_items = final_equipment(request, &items);
                let mut final_request = request.clone();
                final_request.items = Some(final_items.clone());
                let validation = (|| -> Result<(), String> {
                    for &idx in group {
                        let cand = &candidates[idx];
                        validate_replacement_with_lookup(
                            &final_request,
                            &cand.slot,
                            &cand.text,
                            catalog,
                            &lookup,
                        )
                        .map_err(|e| e.message)?;
                        let info = initial[idx].info.as_ref().unwrap();
                        let usage = AugmentUsage {
                            catalog: &runes,
                            items: &final_items,
                            slot: &cand.slot,
                        };
                        let limits = apply_equipped_augment_limits(info, Some(&usage));
                        if limits.exceeds(&info.runes) {
                            return Err("augment-limit".to_owned());
                        }
                        let known: BTreeSet<&str> = runes
                            .iter()
                            .chain(&info.options)
                            .flat_map(|e| {
                                std::iter::once(e.name.as_str())
                                    .chain(e.name_zh_cn.as_deref())
                                    .chain(e.name_zh_tw.as_deref())
                            })
                            .collect();
                        let has_unknown_rune = info
                            .runes
                            .iter()
                            .any(|name| !name.is_empty() && !known.contains(name.as_str()));
                        if limits.limit_warning.is_some()
                            || info.reason.as_deref() == Some("unknown_augments")
                            || has_unknown_rune
                        {
                            plan.warnings = vec!["unknown-equipped-augments".to_owned()];
                        }
                    }
                    if group.iter().any(|&idx| candidates[idx].slot == "weapon1")
                        && let Some(offhand) = final_items.iter().find(|i| i.slot == "weapon2")
                    {
                        validate_replacement_with_lookup(
                            &final_request,
                            &offhand.slot,
                            &offhand.text,
                            catalog,
                            &lookup,
                        )
                        .map_err(|e| e.message)?;
                    }
                    Ok(())
                })();
                if let Err(err) = validation {
                    plan.error = Some(err);
                }
            }
            let plan_idx = plans.len();
            let is_ok = plan.error.is_none();
            plans.push(plan);
            if is_ok {
                calculated_plan_indices.push(plan_idx);
            }
        }
        if calculated_plan_indices.is_empty() {
            return Ok(());
        }
        if *evaluated + calculated_plan_indices.len() > VARIANT_TOTAL_CAP {
            return Err(ApiError::bad_request("equipment-evaluation-limit"));
        }
        let variants: Vec<VariantInput> = calculated_plan_indices
            .iter()
            .map(|&idx| VariantInput {
                set_items: plans[idx].items.clone(),
                ..Default::default()
            })
            .collect();
        let prev_evaluated = *evaluated;
        let eval = evaluator.evaluate(request, &variants, &collect_stats)?;
        if prev_evaluated == 0 {
            if !all_stats_finite(&eval.baseline) {
                return Err(ApiError::from("non-finite-baseline".to_owned()));
            }
            *baseline = eval.baseline;
        }
        let rows: BTreeMap<usize, super::objective::VariantEvalRow> =
            eval.results.into_iter().map(|r| (r.index, r)).collect();
        for (variant_idx, &plan_idx) in calculated_plan_indices.iter().enumerate() {
            let plan = &mut plans[plan_idx];
            let Some(row) = rows.get(&variant_idx) else {
                plan.error = Some("missing-result".to_owned());
                continue;
            };
            if let Some(error) = &row.error {
                plan.error = Some(error.clone());
                continue;
            }
            if !all_stats_finite(&row.stats) {
                plan.error = Some("non-finite-stats".to_owned());
                continue;
            }
            plan.stats = row.stats.clone();
            plan.unsupported = row.unsupported.clone();
            if let Some(first_warning) = plan.warnings.first() {
                plan.error = Some(first_warning.clone());
            }
        }
        *evaluated += variants.len();
        Ok(())
    };

    let first_groups = initial_combinations(candidates, max_replacements);
    add_and_evaluate(&first_groups, &mut plans, &mut evaluated, &mut baseline)?;

    let mut limited = false;
    if max_replacements >= 3 {
        let remaining = VARIANT_TOTAL_CAP.saturating_sub(evaluated);
        let search_indices: Vec<usize> = (0..candidates.len())
            .filter(|&i| initial[i].error.is_none())
            .collect();
        let exhaustive =
            further_combinations(&search_indices, candidates, max_replacements, remaining);
        if exhaustive.len() <= remaining {
            add_and_evaluate(&exhaustive, &mut plans, &mut evaluated, &mut baseline)?;
        } else {
            limited = true;
            let default_obj = Objective::default();
            let obj = objective.unwrap_or(&default_obj);
            let by_id: BTreeMap<&str, usize> = candidates
                .iter()
                .enumerate()
                .map(|(idx, c)| (c.id.as_str(), idx))
                .collect();
            let reachable_max =
                maximum_compatible_size(&search_indices, candidates, max_replacements);
            let mut frontier: Vec<usize> = plans
                .iter()
                .enumerate()
                .filter(|(_, p)| {
                    p.candidate_ids.len() == 2
                        && p.candidate_ids.iter().all(|id| {
                            by_id
                                .get(id.as_str())
                                .is_some_and(|&i| initial[i].error.is_none())
                        })
                })
                .map(|(idx, _)| idx)
                .collect();
            let mut seen: BTreeSet<Vec<String>> =
                plans.iter().map(|p| p.candidate_ids.clone()).collect();

            for size in 3..=reachable_max {
                if evaluated >= VARIANT_TOTAL_CAP || frontier.is_empty() {
                    break;
                }
                let mut ordered = frontier.clone();
                ordered.sort_by(|&a, &b| {
                    let pa = &plans[a];
                    let pb = &plans[b];
                    let a_bad = pa.error.is_some() || !pa.unsupported.is_empty();
                    let b_bad = pb.error.is_some() || !pb.unsupported.is_empty();
                    a_bad
                        .cmp(&b_bad)
                        .then_with(|| compare_objective_stats(&pa.stats, &pb.stats, obj))
                        .then_with(|| pa.candidate_ids.cmp(&pb.candidate_ids))
                });
                let selected: Vec<usize> = if ordered.len() <= BEAM_WIDTH {
                    ordered
                } else {
                    let half = BEAM_WIDTH / 2;
                    let mut out = ordered[..half].to_vec();
                    let tail_len = ordered.len() - half;
                    for index in 0..half {
                        let pick = half + (index * tail_len) / half;
                        out.push(ordered[pick]);
                    }
                    out
                };
                let expansions: Vec<Vec<Vec<usize>>> = selected
                    .iter()
                    .map(|&plan_idx| {
                        let group: Vec<usize> = plans[plan_idx]
                            .candidate_ids
                            .iter()
                            .map(|id| by_id[id.as_str()])
                            .collect();
                        search_indices
                            .iter()
                            .copied()
                            .filter(|&cand_idx| candidate_compatible(&group, cand_idx, candidates))
                            .map(|cand_idx| {
                                let mut next = group.clone();
                                next.push(cand_idx);
                                next.sort_unstable();
                                next
                            })
                            .collect()
                    })
                    .collect();
                let mut next_batch: Vec<Vec<usize>> = Vec::new();
                let quota = (VARIANT_TOTAL_CAP.saturating_sub(evaluated)
                    / (reachable_max - size + 1))
                    .max(1);
                let mut round = 0usize;
                while next_batch.len() < quota && expansions.iter().any(|group| group.len() > round)
                {
                    for group in &expansions {
                        let Some(choice) = group.get(round) else {
                            continue;
                        };
                        let key: Vec<String> = choice
                            .iter()
                            .map(|&idx| candidates[idx].id.clone())
                            .collect();
                        if seen.insert(key) {
                            next_batch.push(choice.clone());
                            if next_batch.len() >= quota {
                                break;
                            }
                        }
                    }
                    round += 1;
                }
                if next_batch.is_empty() {
                    break;
                }
                let start = plans.len();
                add_and_evaluate(&next_batch, &mut plans, &mut evaluated, &mut baseline)?;
                frontier = (start..plans.len()).collect();
            }
        }
    }

    if let Some(noop) = plans.first_mut() {
        if let Some(err) = &noop.error {
            return Err(ApiError::from(err.clone()));
        }
        noop.stats = baseline.clone();
    }
    Ok(EquipmentPlanningResult {
        baseline,
        plans,
        evaluated,
        limited,
        max_replacements,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::planner::objective::{VariantEvalBatch, VariantEvalRow};

    #[test]
    fn clipboard_cn_and_fullwidth_requirements_parity() {
        let raw = "稀有度：稀有\n升级\n蓝玉戒指\n需求：等级 ６０，力量 １０\n物品等级：８１";
        let copied = read_copied_item(raw).unwrap();
        assert!(
            copied
                .normalized
                .contains("Requirements: Level: 60, Str: 10\nItem Level: 81")
        );
        assert_eq!(declared_required_levels(raw), vec![60]);
        assert_eq!(declared_required_levels("需求：等级 ８０"), vec![80]);
        assert_eq!(
            declared_required_levels("Requirements:\nLevel：８０"),
            vec![80]
        );
    }

    #[test]
    fn augment_limits_and_shared_groups_parity() {
        let opt = |name: &str, limit: Option<u32>, limit_id: Option<&str>| PlannerRuneEntry {
            name: name.into(),
            kind: Some("Rune".into()),
            required_level: Some(1),
            lines: vec!["Synthetic".into()],
            limit,
            limit_id: limit_id.map(str::to_owned),
            ..Default::default()
        };
        let mut vitality = opt("Rune of Vitality", Some(1), None);
        vitality.name_zh_cn = Some("活力符文".into());
        let serpent = opt("Ancient Serpent Idol", Some(1), Some("AncientAugment"));
        let fox = opt("Ancient Fox Idol", Some(1), Some("AncientAugment"));
        let damage = opt("Damage Rune", None, None);
        let catalog = vec![
            vitality.clone(),
            serpent.clone(),
            fox.clone(),
            damage.clone(),
        ];
        let candidate = PlannerAugmentInfo {
            sockets: 0,
            max_sockets: 2,
            runes: Vec::new(),
            editable: true,
            reason: None,
            options: catalog.clone(),
        };
        let usage_items = vec![SlotItemInput {
            slot: "helmet".into(),
            text: format!("Idol: {}", serpent.name),
        }];
        let usage = AugmentUsage {
            catalog: &catalog,
            items: &usage_items,
            slot: "weapon1",
        };
        let current = PlannerAugmentInfo {
            sockets: 1,
            max_sockets: 2,
            runes: vec![fox.name.clone()],
            editable: true,
            reason: None,
            options: catalog.clone(),
        };
        let plan = plan_replacement_augments(
            &candidate,
            Some(&current),
            72,
            &AugmentSelection::default(),
            Some(&usage),
        )
        .unwrap();
        assert!(plan.runes.is_empty());
        assert_eq!(plan.skipped, vec![fox.name]);

        // Localized alias in another item consumes the same limit.
        let cn_items = vec![SlotItemInput {
            slot: "helmet".into(),
            text: "Soul Core: 活力符文".into(),
        }];
        let cn_usage = AugmentUsage {
            catalog: &catalog,
            items: &cn_items,
            slot: "weapon1",
        };
        let adjusted = apply_equipped_augment_limits(&candidate, Some(&cn_usage));
        assert_eq!(
            adjusted
                .info
                .options
                .iter()
                .find(|o| o.name == vitality.name)
                .unwrap()
                .limit,
            Some(0)
        );
        assert!(adjusted.limit_warning.is_none());
    }

    #[test]
    fn equipment_planner_handles_synergy_pair_and_augment_limit_release() {
        let ring = TradeBase {
            name: "Sapphire Ring".into(),
            category: "accessory.ring".into(),
            level: 1,
            ..Default::default()
        };
        let catalog = TradeCatalog {
            bases: vec![ring.clone()],
            ..Default::default()
        };
        let limited_rune = PlannerRuneEntry {
            name: "Limited Rune".into(),
            limit: Some(1),
            ..Default::default()
        };
        struct MockSvc(PlannerRuneEntry);
        impl EquipmentServices for MockSvc {
            fn augment_info(&mut self, text: &str) -> Result<PlannerAugmentInfo, ApiError> {
                let has = text.contains("Rune: Limited Rune");
                Ok(PlannerAugmentInfo {
                    sockets: u32::from(has),
                    max_sockets: 2,
                    runes: if has {
                        vec!["Limited Rune".into()]
                    } else {
                        Vec::new()
                    },
                    editable: true,
                    reason: None,
                    options: vec![self.0.clone()],
                })
            }
            fn rune_catalog(&mut self) -> Result<Vec<PlannerRuneEntry>, ApiError> {
                Ok(vec![self.0.clone()])
            }
            fn reforge_runes(
                &mut self,
                text: &str,
                _: &[String],
                _: Option<u32>,
            ) -> Result<String, ApiError> {
                Ok(text.to_owned())
            }
            fn classify_lines(&mut self, _: &str) -> Vec<ClassifiedLineInput> {
                Vec::new()
            }
            fn base_aliases(&mut self, _: &[String]) -> BTreeMap<String, Vec<String>> {
                BTreeMap::new()
            }
            fn limb_bases(&mut self) -> Vec<LimbBaseInfo> {
                Vec::new()
            }
            fn calculate_build(
                &mut self,
                _: &CalculateBuildRequest,
            ) -> Result<PlannerBuildSnapshot, ApiError> {
                Err(ApiError::from("unused".to_owned()))
            }
        }
        struct PairEval;
        impl VariantEvaluator for PairEval {
            fn evaluate(
                &mut self,
                _: &CalculateBuildRequest,
                variants: &[VariantInput],
                _: &[&str],
            ) -> Result<VariantEvalBatch, ApiError> {
                let results = variants
                    .iter()
                    .enumerate()
                    .map(|(index, v)| {
                        let ids: Vec<&str> = v
                            .set_items
                            .iter()
                            .filter_map(|i| i.text.lines().nth(1))
                            .collect();
                        let gain = if ids.contains(&"a") && ids.contains(&"b") {
                            30.0
                        } else if ids.contains(&"a") {
                            -10.0
                        } else if ids.contains(&"b") {
                            -5.0
                        } else {
                            0.0
                        };
                        VariantEvalRow {
                            index,
                            label: None,
                            stats: BTreeMap::from([("TotalDPS".into(), 100.0 + gain)]),
                            error: None,
                            unsupported: Vec::new(),
                        }
                    })
                    .collect();
                Ok(VariantEvalBatch {
                    baseline: BTreeMap::from([("TotalDPS".into(), 100.0)]),
                    results,
                })
            }
        }
        let occupied = CalculateBuildRequest {
            character: Some(crate::api::request::CharacterOverride {
                level: Some(90),
                ..Default::default()
            }),
            items: Some(vec![
                SlotItemInput {
                    slot: "ring1".into(),
                    text: "Rarity: RARE\nOld Limited\nSapphire Ring\nRune: Limited Rune".into(),
                },
                SlotItemInput {
                    slot: "ring2".into(),
                    text: "Rarity: RARE\nOld Two\nSapphire Ring".into(),
                },
            ]),
            ..Default::default()
        };
        let candidates = vec![
            EquipmentCandidate {
                id: "a".into(),
                item_id: "a".into(),
                label: "a".into(),
                slot: "ring1".into(),
                text: "Rarity: RARE\na\nSapphire Ring".into(),
            },
            EquipmentCandidate {
                id: "b".into(),
                item_id: "other".into(),
                label: "b".into(),
                slot: "ring2".into(),
                text: "Rarity: RARE\nb\nSapphire Ring\nRune: Limited Rune".into(),
            },
        ];
        let mut svc = MockSvc(limited_rune);
        let mut eval = PairEval;
        let res = plan_equipment_upgrades(
            &occupied,
            &candidates,
            2,
            None,
            &catalog,
            &mut svc,
            &mut eval,
        )
        .unwrap();
        assert_eq!(
            res.plans
                .iter()
                .find(|p| p.candidate_ids == vec!["b"])
                .unwrap()
                .error
                .as_deref(),
            Some("augment-limit")
        );
        let pair = res
            .plans
            .iter()
            .find(|p| p.candidate_ids == vec!["a", "b"])
            .unwrap();
        assert!(pair.error.is_none());
        assert_eq!(pair.stats["TotalDPS"], 130.0);
        assert_eq!(res.evaluated, 3);
    }
}
