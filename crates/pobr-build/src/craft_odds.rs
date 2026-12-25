//! Pure-Rust PoE2 crafting inspection, conditional pool weight probability
//! (`craft odds`), and ilvl sweetspot sweep (`craft sweetspot`) over PoBR's
//! official `TradeCatalog` (`overlay/trade_catalog.json`) + `pobr_item::ItemDraft`.

use std::collections::{BTreeMap, BTreeSet};

use pobr_gamedata::GameData;
use pobr_item::{ItemDraft, LineBucket};
use serde::Serialize;

use crate::BuildData;
use crate::api::ApiError;
use crate::planner::load_trade_catalog;
use crate::planner::trade::{AffixKind, TradeAffix, TradeBase, TradeCatalog};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CraftLever {
    Normal,
    Greater,
    Perfect,
}

impl CraftLever {
    pub fn parse(raw: &str) -> Result<Self, ApiError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "normal" | "exalt" | "chaos" | "none" => Ok(Self::Normal),
            "greater" | "greater_exalt" | "greater_chaos" => Ok(Self::Greater),
            "perfect" | "perfect_exalt" | "perfect_chaos" => Ok(Self::Perfect),
            other => Err(ApiError::bad_request(format!(
                "unknown crafting lever {other:?}; expected normal, greater, or perfect"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Greater => "greater",
            Self::Perfect => "perfect",
        }
    }

    /// Default PoE2 1.0 tiered Exalted/Chaos Orb minimum mod-level floor.
    /// Overridable via explicit `--min-mod-level`.
    pub fn default_min_mod_level(self) -> u32 {
        match self {
            Self::Normal => 0,
            Self::Greater => 35,
            Self::Perfect => 50,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AffixSlotFilter {
    Any,
    Prefix,
    Suffix,
}

impl AffixSlotFilter {
    pub fn parse(raw: &str) -> Result<Self, ApiError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "any" | "all" => Ok(Self::Any),
            "prefix" | "prefixes" => Ok(Self::Prefix),
            "suffix" | "suffixes" => Ok(Self::Suffix),
            other => Err(ApiError::bad_request(format!(
                "unknown affix kind {other:?}; expected any, prefix, or suffix"
            ))),
        }
    }
}

/// Evaluates GGG's first-matching-tag spawn weight for a `TradeAffix` on a base.
/// A matched tag with weight `<= 0` explicitly forbids the mod from rolling.
pub fn affix_weight_for_tags(affix: &TradeAffix, base_tags: &[String]) -> i64 {
    let tag_set: BTreeSet<&str> = base_tags.iter().map(String::as_str).collect();
    for (tag, weight) in &affix.weights {
        if tag == "default" || tag_set.contains(tag.as_str()) {
            return *weight;
        }
    }
    0
}

fn resolve_trade_base<'a>(
    catalog: &'a TradeCatalog,
    base_name: &str,
) -> Result<&'a TradeBase, ApiError> {
    let needle = base_name.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return Err(ApiError::bad_request("base name must not be empty"));
    }
    if let Some(exact) = catalog
        .bases
        .iter()
        .find(|b| b.name.to_ascii_lowercase() == needle)
    {
        return Ok(exact);
    }
    catalog
        .bases
        .iter()
        .find(|b| b.name.to_ascii_lowercase().contains(&needle))
        .ok_or_else(|| ApiError::bad_request(format!("unknown base item {base_name:?}")))
}

fn mod_matches_query(affix: &TradeAffix, query: &str) -> bool {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return false;
    }
    affix.id.to_ascii_lowercase().contains(&q)
        || affix.group.to_ascii_lowercase().contains(&q)
        || affix
            .lines
            .iter()
            .any(|l| l.to_ascii_lowercase().contains(&q))
}

// ---------------------------------------------------------------------------
// 1. `pobr craft inspect`
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct CraftInspectMod {
    pub bucket: &'static str,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matched_group: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub affix_kind: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_ilvl: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CraftInspectReport {
    pub rarity: String,
    pub title: Option<String>,
    pub base_name: String,
    pub item_level: Option<u32>,
    pub quality: Option<u32>,
    pub corrupted: bool,
    pub mirrored: bool,
    pub sanctified: bool,
    pub craftable: bool,
    pub max_prefixes: usize,
    pub max_suffixes: usize,
    pub matched_prefixes: usize,
    pub matched_suffixes: usize,
    pub open_prefixes_est: usize,
    pub open_suffixes_est: usize,
    pub explicit_count: usize,
    pub blocked_groups: Vec<String>,
    pub warnings: Vec<String>,
    pub mods: Vec<CraftInspectMod>,
}

fn normalize_mod_for_match(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut in_num = false;
    for ch in line.chars() {
        if ch.is_ascii_digit() || (in_num && ch == '.') {
            if !in_num {
                out.push('#');
                in_num = true;
            }
        } else {
            in_num = false;
            out.push(ch.to_ascii_lowercase());
        }
    }
    out
}

pub fn craft_inspect(
    item_text: &str,
    data: &BuildData,
    game: &GameData,
) -> Result<CraftInspectReport, ApiError> {
    let draft = ItemDraft::parse(item_text)
        .map_err(|e| ApiError::bad_request(format!("parse item: {e}")))?;
    let catalog = load_trade_catalog(data, Some(game), None)?;
    let base = resolve_trade_base(&catalog, &draft.header.base_name).ok();
    let base_tags: Vec<String> = base.map(|b| b.tags.clone()).unwrap_or_default();
    let base_domain = base
        .and_then(|b| b.domain.as_deref())
        .unwrap_or("equipment");

    // Pre-index eligible mods on this base by normalized template text.
    let eligible_mods: Vec<(&TradeAffix, Vec<String>)> = catalog
        .mods
        .iter()
        .filter(|m| {
            m.domain.as_deref().unwrap_or("equipment") == base_domain
                && (base_tags.is_empty() || affix_weight_for_tags(m, &base_tags) > 0)
        })
        .map(|m| {
            let norm = m.lines.iter().map(|l| normalize_mod_for_match(l)).collect();
            (m, norm)
        })
        .collect();

    let (max_prefixes, max_suffixes) = match draft.header.rarity.to_ascii_uppercase().as_str() {
        "MAGIC" => (1, 1),
        "NORMAL" => (0, 0),
        "UNIQUE" | "RELIC" => (0, 0),
        _ => {
            if base.and_then(|b| b.affix_limit) == Some(4) {
                (2, 2)
            } else {
                (3, 3)
            }
        }
    };

    let mut matched_prefixes = 0usize;
    let mut matched_suffixes = 0usize;
    let mut explicit_count = 0usize;
    let mut blocked_groups = BTreeSet::new();
    let mut mods = Vec::new();

    for line in &draft.lines {
        let bucket_str = match line.bucket {
            LineBucket::Rune => "rune",
            LineBucket::Enchant => "enchant",
            LineBucket::ClassRequirement => "class_req",
            LineBucket::Implicit => "implicit",
            LineBucket::Explicit => "explicit",
        };
        let mut matched_group = None;
        let mut affix_kind = None;
        let mut min_ilvl = None;
        if line.bucket == LineBucket::Explicit {
            explicit_count += 1;
            let norm = normalize_mod_for_match(&line.text);
            if let Some((aff, _)) = eligible_mods
                .iter()
                .find(|(_, templates)| templates.iter().any(|t| t == &norm))
            {
                matched_group = Some(aff.group.clone());
                blocked_groups.insert(aff.group.clone());
                min_ilvl = Some(aff.level);
                match aff.kind {
                    AffixKind::Prefix => {
                        affix_kind = Some("prefix");
                        matched_prefixes += 1;
                    }
                    AffixKind::Suffix => {
                        affix_kind = Some("suffix");
                        matched_suffixes += 1;
                    }
                }
            }
        }
        mods.push(CraftInspectMod {
            bucket: bucket_str,
            text: line.text.clone(),
            matched_group,
            affix_kind,
            min_ilvl,
        });
    }

    let mut warnings = Vec::new();
    if draft.states.corrupted {
        warnings.push("Item is Corrupted — normal orb crafting is locked.".to_string());
    }
    if draft.states.mirrored {
        warnings.push("Item is Mirrored — cannot be modified.".to_string());
    }
    if draft.states.sanctified {
        warnings.push("Item is Sanctified — normal crafting is locked.".to_string());
    }
    if let Some(q) = draft.header.quality
        && q > 50
    {
        warnings.push(format!("Quality {q}% exceeds PoE2 normal 50% cap check."));
    }
    if draft.header.rarity.eq_ignore_ascii_case("UNIQUE") {
        warnings.push("Unique items cannot roll rare affix pools.".to_string());
    }
    let craftable = !draft.states.corrupted
        && !draft.states.mirrored
        && !draft.states.sanctified
        && !draft.header.rarity.eq_ignore_ascii_case("UNIQUE");

    Ok(CraftInspectReport {
        rarity: draft.header.rarity,
        title: draft.header.title,
        base_name: draft.header.base_name,
        item_level: draft.header.item_level,
        quality: draft.header.quality,
        corrupted: draft.states.corrupted,
        mirrored: draft.states.mirrored,
        sanctified: draft.states.sanctified,
        craftable,
        max_prefixes,
        max_suffixes,
        matched_prefixes,
        matched_suffixes,
        open_prefixes_est: max_prefixes.saturating_sub(matched_prefixes),
        open_suffixes_est: max_suffixes.saturating_sub(matched_suffixes),
        explicit_count,
        blocked_groups: blocked_groups.into_iter().collect(),
        warnings,
        mods,
    })
}

// ---------------------------------------------------------------------------
// 2. `pobr craft odds`
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct CraftOddsOptions {
    pub base_name: String,
    pub ilvl: u32,
    pub want: String,
    pub exclude: Vec<String>,
    pub blocked_groups: Vec<String>,
    pub kind: AffixSlotFilter,
    pub lever: CraftLever,
    pub min_mod_level_override: Option<u32>,
    pub include_desecrated: bool,
    pub min_want_level: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct CraftTierRow {
    pub id: String,
    pub group: String,
    pub kind: &'static str,
    pub level: u32,
    pub weight: i64,
    pub probability_pct: f64,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CraftOddsReport {
    pub base_name: String,
    pub category: String,
    pub base_tags: Vec<String>,
    pub ilvl: u32,
    pub lever: String,
    pub lever_min_mod_level: u32,
    pub want: String,
    pub eligible_affix_count: usize,
    pub matching_affix_count: usize,
    pub total_weight: i64,
    pub matching_weight: i64,
    pub hit_probability_pct: f64,
    pub expected_tries: Option<f64>,
    pub blocked_groups: Vec<String>,
    pub matching_tiers: Vec<CraftTierRow>,
}

pub fn compute_craft_odds(
    catalog: &TradeCatalog,
    opts: &CraftOddsOptions,
) -> Result<CraftOddsReport, ApiError> {
    let base = resolve_trade_base(catalog, &opts.base_name)?;
    let base_domain = base.domain.as_deref().unwrap_or("equipment");
    let min_mod_level = opts
        .min_mod_level_override
        .unwrap_or_else(|| opts.lever.default_min_mod_level());

    let mut blocked: BTreeSet<String> = opts
        .blocked_groups
        .iter()
        .map(|g| g.to_ascii_lowercase())
        .collect();
    for ex in &opts.exclude {
        let ex_low = ex.trim().to_ascii_lowercase();
        if ex_low.is_empty() {
            continue;
        }
        blocked.insert(ex_low.clone());
        // Also block any affix group whose lines match the exclude query.
        for m in &catalog.mods {
            if mod_matches_query(m, &ex_low) {
                blocked.insert(m.group.to_ascii_lowercase());
            }
        }
    }

    let mut total_weight = 0i64;
    let mut matching_weight = 0i64;
    let mut eligible_count = 0usize;
    let mut matched: Vec<(&TradeAffix, i64)> = Vec::new();

    for m in &catalog.mods {
        if m.domain.as_deref().unwrap_or("equipment") != base_domain {
            continue;
        }
        if !opts.include_desecrated && m.desecrated == Some(true) {
            continue;
        }
        match (opts.kind, m.kind) {
            (AffixSlotFilter::Prefix, AffixKind::Suffix)
            | (AffixSlotFilter::Suffix, AffixKind::Prefix) => continue,
            _ => {}
        }
        if m.level > opts.ilvl || m.level < min_mod_level {
            continue;
        }
        if blocked.contains(&m.group.to_ascii_lowercase()) {
            continue;
        }
        let weight = affix_weight_for_tags(m, &base.tags);
        if weight <= 0 {
            continue;
        }
        eligible_count += 1;
        total_weight += weight;
        if m.level >= opts.min_want_level && mod_matches_query(m, &opts.want) {
            matching_weight += weight;
            matched.push((m, weight));
        }
    }

    let hit_prob = if total_weight > 0 {
        (matching_weight as f64) / (total_weight as f64)
    } else {
        0.0
    };
    let expected_tries = if hit_prob > 0.0 {
        Some((1.0 / hit_prob * 100.0).round() / 100.0)
    } else {
        None
    };

    matched.sort_by(|a, b| b.0.level.cmp(&a.0.level).then_with(|| a.0.id.cmp(&b.0.id)));
    let matching_tiers: Vec<CraftTierRow> = matched
        .into_iter()
        .map(|(m, w)| CraftTierRow {
            id: m.id.clone(),
            group: m.group.clone(),
            kind: match m.kind {
                AffixKind::Prefix => "prefix",
                AffixKind::Suffix => "suffix",
            },
            level: m.level,
            weight: w,
            probability_pct: if total_weight > 0 {
                ((w as f64) / (total_weight as f64) * 10000.0).round() / 100.0
            } else {
                0.0
            },
            lines: m.lines.clone(),
        })
        .collect();

    Ok(CraftOddsReport {
        base_name: base.name.clone(),
        category: base.category.clone(),
        base_tags: base.tags.clone(),
        ilvl: opts.ilvl,
        lever: opts.lever.as_str().to_string(),
        lever_min_mod_level: min_mod_level,
        want: opts.want.clone(),
        eligible_affix_count: eligible_count,
        matching_affix_count: matching_tiers.len(),
        total_weight,
        matching_weight,
        hit_probability_pct: (hit_prob * 10000.0).round() / 100.0,
        expected_tries,
        blocked_groups: blocked.into_iter().collect(),
        matching_tiers,
    })
}

// ---------------------------------------------------------------------------
// 3. `pobr craft sweetspot`
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct SweetspotPoint {
    pub ilvl: u32,
    pub hit_probability_pct: f64,
    pub expected_tries: Option<f64>,
    pub total_weight: i64,
    pub matching_weight: i64,
    pub matching_tiers: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct CraftSweetspotReport {
    pub base_name: String,
    pub want: String,
    pub lever: String,
    pub min_ilvl: u32,
    pub max_ilvl: u32,
    pub best_ilvl: Option<u32>,
    pub best_hit_probability_pct: f64,
    pub best_expected_tries: Option<f64>,
    pub breakpoints: Vec<SweetspotPoint>,
}

pub fn compute_craft_sweetspot(
    catalog: &TradeCatalog,
    base_opts: &CraftOddsOptions,
    min_ilvl: u32,
    max_ilvl: u32,
) -> Result<CraftSweetspotReport, ApiError> {
    if min_ilvl > max_ilvl {
        return Err(ApiError::bad_request(
            "min_ilvl must be less than or equal to max_ilvl",
        ));
    }
    let mut breakpoints = Vec::new();
    let mut last_sig: Option<(i64, i64)> = None;
    let mut best: Option<(u32, f64, Option<f64>)> = None;

    for ilvl in min_ilvl..=max_ilvl {
        let mut step_opts = base_opts.clone();
        step_opts.ilvl = ilvl;
        let res = compute_craft_odds(catalog, &step_opts)?;
        let sig = (res.total_weight, res.matching_weight);
        if last_sig != Some(sig) || ilvl == max_ilvl {
            last_sig = Some(sig);
            breakpoints.push(SweetspotPoint {
                ilvl,
                hit_probability_pct: res.hit_probability_pct,
                expected_tries: res.expected_tries,
                total_weight: res.total_weight,
                matching_weight: res.matching_weight,
                matching_tiers: res.matching_affix_count,
            });
        }
        if res.matching_weight > 0
            && best
                .as_ref()
                .is_none_or(|b| res.hit_probability_pct > b.1 + 1e-6)
        {
            best = Some((ilvl, res.hit_probability_pct, res.expected_tries));
        }
    }

    let base = resolve_trade_base(catalog, &base_opts.base_name)?;
    Ok(CraftSweetspotReport {
        base_name: base.name.clone(),
        want: base_opts.want.clone(),
        lever: base_opts.lever.as_str().to_string(),
        min_ilvl,
        max_ilvl,
        best_ilvl: best.map(|b| b.0),
        best_hit_probability_pct: best.map(|b| b.1).unwrap_or(0.0),
        best_expected_tries: best.and_then(|b| b.2),
        breakpoints,
    })
}

/// Summary map of open/blocked groups from an inspected item for piping into `craft odds`.
pub fn craft_odds_from_item_and_catalog(
    item_text: &str,
    data: &BuildData,
    game: &GameData,
    mut opts: CraftOddsOptions,
) -> Result<(CraftInspectReport, CraftOddsReport), ApiError> {
    let inspect = craft_inspect(item_text, data, game)?;
    if opts.base_name.is_empty() {
        opts.base_name = inspect.base_name.clone();
    }
    if opts.ilvl == 0 {
        opts.ilvl = inspect.item_level.unwrap_or(82);
    }
    opts.blocked_groups.extend(inspect.blocked_groups.clone());
    let catalog = load_trade_catalog(data, Some(game), None)?;
    let odds = compute_craft_odds(&catalog, &opts)?;
    Ok((inspect, odds))
}

/// Helper map of tag frequencies on a base for tests and diagnostics.
pub fn summarize_pool_by_group(
    catalog: &TradeCatalog,
    base_name: &str,
    ilvl: u32,
) -> Result<BTreeMap<String, i64>, ApiError> {
    let base = resolve_trade_base(catalog, base_name)?;
    let base_domain = base.domain.as_deref().unwrap_or("equipment");
    let mut out = BTreeMap::new();
    for m in &catalog.mods {
        if m.domain.as_deref().unwrap_or("equipment") != base_domain || m.level > ilvl {
            continue;
        }
        let w = affix_weight_for_tags(m, &base.tags);
        if w > 0 {
            *out.entry(m.group.clone()).or_insert(0) += w;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_catalog() -> TradeCatalog {
        TradeCatalog {
            bases: vec![TradeBase {
                name: "Expert Dualstring Bow".to_string(),
                category: "weapon.bow".to_string(),
                tags: vec!["bow".to_string(), "weapon".to_string()],
                level: 78,
                requirement_known: Some(true),
                implicits: vec![],
                domain: Some("equipment".to_string()),
                affix_limit: None,
                radius: None,
            }],
            mods: vec![
                TradeAffix {
                    id: "PhysPctT3".to_string(),
                    group: "LocalPhysicalDamagePercent".to_string(),
                    kind: AffixKind::Prefix,
                    level: 20,
                    lines: vec!["60% increased Physical Damage".to_string()],
                    roll_lines: None,
                    native_midpoint: None,
                    roll_steps: None,
                    desecrated: None,
                    weights: vec![("bow".to_string(), 1000)],
                    stats: vec![],
                    domain: Some("equipment".to_string()),
                },
                TradeAffix {
                    id: "PhysPctT1".to_string(),
                    group: "LocalPhysicalDamagePercent".to_string(),
                    kind: AffixKind::Prefix,
                    level: 65,
                    lines: vec!["160% increased Physical Damage".to_string()],
                    roll_lines: None,
                    native_midpoint: None,
                    roll_steps: None,
                    desecrated: None,
                    weights: vec![("bow".to_string(), 200)],
                    stats: vec![],
                    domain: Some("equipment".to_string()),
                },
                TradeAffix {
                    id: "AddedFireT1".to_string(),
                    group: "FireDamage".to_string(),
                    kind: AffixKind::Prefix,
                    level: 72,
                    lines: vec!["Adds 40 to 80 Fire Damage".to_string()],
                    roll_lines: None,
                    native_midpoint: None,
                    roll_steps: None,
                    desecrated: None,
                    weights: vec![("bow".to_string(), 1000)],
                    stats: vec![],
                    domain: Some("equipment".to_string()),
                },
                TradeAffix {
                    id: "ZeroWeightMod".to_string(),
                    group: "Forbidden".to_string(),
                    kind: AffixKind::Prefix,
                    level: 10,
                    lines: vec!["Adds 100 to 200 Physical Damage".to_string()],
                    roll_lines: None,
                    native_midpoint: None,
                    roll_steps: None,
                    desecrated: None,
                    weights: vec![("bow".to_string(), 0), ("default".to_string(), 1000)],
                    stats: vec![],
                    domain: Some("equipment".to_string()),
                },
            ],
            search_mods: None,
            gems: None,
        }
    }

    #[test]
    fn craft_odds_honors_zero_tag_weight_and_perfect_lever_floor() {
        let cat = sample_catalog();
        // Normal lever at ilvl 82: PhysPctT3 (1000) + PhysPctT1 (200) + AddedFireT1 (1000) = 2200
        // ZeroWeightMod has weight 0 on "bow" so it MUST be excluded despite default=1000.
        let normal = compute_craft_odds(
            &cat,
            &CraftOddsOptions {
                base_name: "Expert Dualstring Bow".to_string(),
                ilvl: 82,
                want: "Physical Damage".to_string(),
                exclude: vec![],
                blocked_groups: vec![],
                kind: AffixSlotFilter::Prefix,
                lever: CraftLever::Normal,
                min_mod_level_override: None,
                include_desecrated: false,
                min_want_level: 65,
            },
        )
        .unwrap();
        assert_eq!(normal.total_weight, 2200);
        assert_eq!(normal.matching_weight, 200);

        // Perfect lever (min_mod_level=50) eliminates PhysPctT3 (level 20) -> total_weight=1200!
        let perfect = compute_craft_odds(
            &cat,
            &CraftOddsOptions {
                base_name: "Expert Dualstring Bow".to_string(),
                ilvl: 82,
                want: "Physical Damage".to_string(),
                exclude: vec![],
                blocked_groups: vec![],
                kind: AffixSlotFilter::Prefix,
                lever: CraftLever::Perfect,
                min_mod_level_override: None,
                include_desecrated: false,
                min_want_level: 65,
            },
        )
        .unwrap();
        assert_eq!(perfect.total_weight, 1200);
        assert_eq!(perfect.matching_weight, 200);
        assert!(perfect.hit_probability_pct > normal.hit_probability_pct);
    }

    #[test]
    fn craft_sweetspot_finds_peak_before_higher_ilvl_dilution() {
        let cat = sample_catalog();
        let report = compute_craft_sweetspot(
            &cat,
            &CraftOddsOptions {
                base_name: "Expert Dualstring Bow".to_string(),
                ilvl: 82,
                want: "Physical Damage".to_string(),
                exclude: vec![],
                blocked_groups: vec![],
                kind: AffixSlotFilter::Prefix,
                lever: CraftLever::Normal,
                min_mod_level_override: None,
                include_desecrated: false,
                min_want_level: 65,
            },
            60,
            82,
        )
        .unwrap();
        // At ilvl 65..71, AddedFireT1 (ilvl 72) is NOT in pool yet -> best ilvl is 65!
        assert_eq!(report.best_ilvl, Some(65));
    }
}
