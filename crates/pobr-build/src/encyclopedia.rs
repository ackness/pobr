//! Cross-catalog PoE2 encyclopedia, 1–40 skill progression tables, forward/reverse
//! support compatibility, and multi-skill ranking — 100% offline over PoBR's
//! official loaded game snapshot (`BuildData` + `GameData`).

use std::collections::{BTreeMap, BTreeSet, HashSet};

use pobr_data::catalog::{GrantedEffectDef, PassiveNodeKind};
use pobr_gamedata::GameData;
use pobr_rules::ingest::skill_source::{ActiveSkillJudgeInput, SupportJudgeInput, can_support};
use serde::Serialize;

use crate::BuildData;
use crate::api::ApiError;
use crate::planner::load_trade_catalog;

// ---------------------------------------------------------------------------
// 1. Cross-catalog mechanism search (`pobr lookup mechanism`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LookupScope {
    All,
    Passives,
    Uniques,
    Skills,
    Affixes,
    Runes,
    Catalysts,
}

impl LookupScope {
    pub fn parse(raw: &str) -> Result<Self, ApiError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "all" => Ok(Self::All),
            "passive" | "passives" | "tree" => Ok(Self::Passives),
            "unique" | "uniques" => Ok(Self::Uniques),
            "skill" | "skills" | "gem" | "gems" => Ok(Self::Skills),
            "affix" | "affixes" | "mod" | "mods" => Ok(Self::Affixes),
            "rune" | "runes" | "augment" | "augments" => Ok(Self::Runes),
            "catalyst" | "catalysts" => Ok(Self::Catalysts),
            other => Err(ApiError::bad_request(format!(
                "unknown lookup scope {other:?}; expected all, passives, uniques, skills, affixes, runes, or catalysts"
            ))),
        }
    }
}

#[derive(Debug, Clone)]
pub struct MechanismSearchOptions {
    pub query: String,
    pub scope: LookupScope,
    pub limit: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct MechanismHit {
    pub domain: &'static str,
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    pub matched_lines: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scaling_pattern: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MechanismSearchReport {
    pub query: String,
    pub expanded_terms: Vec<String>,
    pub total_hits: usize,
    pub counts_by_domain: BTreeMap<String, usize>,
    pub hits: Vec<MechanismHit>,
}

const SYNONYM_GROUPS: &[&[&str]] = &[
    &["life", "maximum life", "生命", "最大生命"],
    &["es", "energy shield", "能量护盾", "护盾"],
    &["mana", "魔力", "法力"],
    &["spirit", "精魂"],
    &["crit", "critical", "暴击", "爆击"],
    &["leech", "偷取"],
    &["recoup", "补偿", "回复"],
    &["regen", "regeneration", "回复速率", "每秒回复"],
    &["bleed", "bleeding", "流血"],
    &["ignite", "ignited", "点燃"],
    &["shock", "shocked", "感电"],
    &["freeze", "frozen", "冰冻"],
    &["chill", "chilled", "冰缓"],
    &["poison", "中毒"],
    &["block", "格挡"],
    &["deflect", "deflection", "偏斜"],
    &["armour", "armor", "护甲"],
    &["evasion", "闪避"],
    &["exposure", "曝露", "暴露"],
    &["penetration", "penetrates", "穿透"],
    &["curse", "诅咒"],
    &["wither", "withered", "凋零"],
    &["minion", "召唤物"],
    &["projectile", "投射物"],
    &["frenzy", "狂怒球", "狂怒"],
    &["power charge", "暴击球"],
    &["endurance", "耐力球", "耐力"],
    &["rage", "盛怒"],
    &["banner", "战旗"],
    &["bonded", "羁绊", "连结"],
    &["conversion", "converted to", "转化"],
    &["extra", "as extra", "额外"],
    &["stun", "晕眩", "眩晕"],
    &["electrocute", "触电"],
    &["pin", "定身"],
    &["impale", "穿刺"],
    &["thorns", "荆棘"],
    &["totem", "图腾"],
    &["warcry", "战吼"],
    &["shapeshift", "变形"],
    &["companion", "伙伴"],
    &["presence", "存在范围", "光环范围"],
];

/// Expands a query with bilingual EN/ZH PoE2 mechanic synonyms so Chinese or
/// abbreviated queries match official English catalog lines without misses.
pub fn expand_mechanism_terms(query: &str) -> Vec<String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let lower = trimmed.to_ascii_lowercase();
    let mut terms = BTreeSet::new();
    terms.insert(lower.clone());
    for group in SYNONYM_GROUPS {
        if group
            .iter()
            .any(|g| lower == *g || lower.contains(*g) || g.contains(lower.as_str()))
        {
            for &g in *group {
                // Only add ASCII/English or matching CJK aliases relevant to search
                if g.is_ascii() || g == lower {
                    terms.insert(g.to_string());
                }
            }
        }
    }
    terms.into_iter().collect()
}

fn detect_scaling_pattern(lines: &[String]) -> Option<&'static str> {
    let joined = lines.join(" ").to_ascii_lowercase();
    if joined.contains("converted to") {
        Some("conversion")
    } else if joined.contains("as extra") {
        Some("gain_as_extra")
    } else if joined.contains(" per ") {
        Some("stacking_per")
    } else if joined.contains("equal to") {
        Some("stat_scaling")
    } else if joined.contains(" more ") {
        Some("more_multiplier")
    } else {
        None
    }
}

fn matches_any_term(text: &str, terms: &[String]) -> bool {
    let low = text.to_ascii_lowercase();
    terms.iter().any(|t| low.contains(t.as_str()))
}

pub fn search_mechanism(
    data: &BuildData,
    game: &GameData,
    opts: &MechanismSearchOptions,
) -> Result<MechanismSearchReport, ApiError> {
    let terms = expand_mechanism_terms(&opts.query);
    if terms.is_empty() {
        return Err(ApiError::bad_request("lookup query must not be empty"));
    }
    let want = |s: LookupScope| opts.scope == LookupScope::All || opts.scope == s;
    let mut hits = Vec::new();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let per_domain_cap = if opts.scope == LookupScope::All {
        opts.limit.clamp(5, 25)
    } else {
        opts.limit.max(1)
    };

    // 1. Passive tree (Notables, Keystones, Ascendancy nodes)
    if want(LookupScope::Passives) {
        let mut nodes: Vec<_> = data
            .passive_nodes
            .values()
            .filter(|n| {
                matches!(n.kind, PassiveNodeKind::Notable | PassiveNodeKind::Keystone)
                    || n.ascendancy_id.is_some()
            })
            .collect();
        nodes.sort_unstable_by_key(|n| n.skill);
        let mut dom_count = 0usize;
        for node in nodes {
            let name = node.name.as_deref().unwrap_or("");
            let name_hit = matches_any_term(name, &terms);
            let matched: Vec<String> = node
                .stats
                .iter()
                .filter(|l| name_hit || matches_any_term(l, &terms))
                .cloned()
                .collect();
            if name_hit || !matched.is_empty() {
                dom_count += 1;
                if dom_count <= per_domain_cap {
                    let cat = if let Some(asc) = node.ascendancy_id.as_deref() {
                        format!("Ascendancy:{asc}")
                    } else {
                        format!("{:?}", node.kind)
                    };
                    let shown = if matched.is_empty() {
                        node.stats.clone()
                    } else {
                        matched
                    };
                    hits.push(MechanismHit {
                        domain: "passive",
                        id: node.skill.to_string(),
                        name: name.to_string(),
                        category: Some(cat),
                        scaling_pattern: detect_scaling_pattern(&shown),
                        matched_lines: shown,
                    });
                }
            }
        }
        if dom_count > 0 {
            counts.insert("passive".to_string(), dom_count);
        }
    }

    // 2. Uniques
    if want(LookupScope::Uniques)
        && let Ok(Some(uniques)) = game.uniques()
    {
        let mut dom_count = 0usize;
        for u in &uniques.uniques {
            let name_hit = matches_any_term(&u.name, &terms) || matches_any_term(&u.base, &terms);
            let lines: Vec<String> = u
                .raw
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .filter(|l| matches_any_term(l, &terms))
                .map(ToOwned::to_owned)
                .collect();
            if name_hit || !lines.is_empty() {
                dom_count += 1;
                if dom_count <= per_domain_cap {
                    hits.push(MechanismHit {
                        domain: "unique",
                        id: u.name.clone(),
                        name: u.name.clone(),
                        category: Some(format!("{} ({})", u.base, u.item_type)),
                        scaling_pattern: detect_scaling_pattern(&lines),
                        matched_lines: lines.into_iter().take(6).collect(),
                    });
                }
            }
        }
        if dom_count > 0 {
            counts.insert("unique".to_string(), dom_count);
        }
    }

    // 3. Skills & Supports (with gem_descriptions if present)
    if want(LookupScope::Skills) {
        let desc_map: BTreeMap<String, String> = game
            .gem_descriptions_raw()
            .ok()
            .flatten()
            .and_then(|v| v.as_object().cloned())
            .map(|obj| {
                obj.into_iter()
                    .filter_map(|(k, v)| v.as_str().map(|s| (k, s.to_string())))
                    .collect()
            })
            .unwrap_or_default();
        let mut effects: Vec<&GrantedEffectDef> = data.granted_effects.values().collect();
        effects.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        let mut dom_count = 0usize;
        for eff in effects {
            let disp = eff.displayed_name.as_deref().unwrap_or(&eff.id);
            let desc = desc_map.get(&eff.id).map(String::as_str).unwrap_or("");
            let types_str = eff.skill_types.join(", ");
            if matches_any_term(&eff.id, &terms)
                || matches_any_term(disp, &terms)
                || matches_any_term(desc, &terms)
                || matches_any_term(&types_str, &terms)
            {
                dom_count += 1;
                if dom_count <= per_domain_cap {
                    let mut lines = Vec::new();
                    if !desc.is_empty() {
                        lines.push(desc.to_string());
                    }
                    if !types_str.is_empty() {
                        lines.push(format!("Types: {types_str}"));
                    }
                    hits.push(MechanismHit {
                        domain: "skill",
                        id: eff.id.clone(),
                        name: disp.to_string(),
                        category: Some(
                            if eff.is_support { "Support" } else { "Active" }.to_string(),
                        ),
                        scaling_pattern: detect_scaling_pattern(&lines),
                        matched_lines: lines,
                    });
                }
            }
        }
        if dom_count > 0 {
            counts.insert("skill".to_string(), dom_count);
        }
    }

    // 4. Trade catalog affixes
    if want(LookupScope::Affixes)
        && let Ok(catalog) = load_trade_catalog(data, Some(game), None)
    {
        let mut dom_count = 0usize;
        let mut seen_groups: BTreeSet<(String, String)> = BTreeSet::new();
        for m in &catalog.mods {
            let matched: Vec<String> = m
                .lines
                .iter()
                .filter(|l| matches_any_term(l, &terms))
                .cloned()
                .collect();
            if !matched.is_empty() || matches_any_term(&m.group, &terms) {
                // Deduplicate tiers within the same (group, domain) to keep output crisp.
                let dedup_key = (m.group.clone(), m.domain.clone().unwrap_or_default());
                if !seen_groups.insert(dedup_key) {
                    continue;
                }
                dom_count += 1;
                if dom_count <= per_domain_cap {
                    let kind_str = match m.kind {
                        crate::planner::trade::AffixKind::Prefix => "prefix",
                        crate::planner::trade::AffixKind::Suffix => "suffix",
                    };
                    let shown = if matched.is_empty() {
                        m.lines.clone()
                    } else {
                        matched
                    };
                    hits.push(MechanismHit {
                        domain: "affix",
                        id: m.id.clone(),
                        name: m.group.clone(),
                        category: Some(format!(
                            "{kind_str} ilvl>={}{}",
                            m.level,
                            if m.desecrated == Some(true) {
                                " [desecrated]"
                            } else {
                                ""
                            }
                        )),
                        scaling_pattern: detect_scaling_pattern(&shown),
                        matched_lines: shown,
                    });
                }
            }
        }
        if dom_count > 0 {
            counts.insert("affix".to_string(), dom_count);
        }
    }

    // 5. Runes / Soul Cores / Idols
    if want(LookupScope::Runes)
        && let Ok(Some(runes)) = game.runes()
    {
        let mut dom_count = 0usize;
        for rune in &runes.runes {
            let name_hit = matches_any_term(&rune.name, &terms);
            let mut matched = Vec::new();
            for (slot_key, sdef) in &rune.slots {
                for line in &sdef.lines {
                    if name_hit || matches_any_term(line, &terms) {
                        matched.push(format!("[{slot_key}] {line}"));
                    }
                }
            }
            if name_hit || !matched.is_empty() {
                dom_count += 1;
                if dom_count <= per_domain_cap {
                    hits.push(MechanismHit {
                        domain: "rune",
                        id: rune.name.clone(),
                        name: rune.name.clone(),
                        category: rune.slots.values().next().map(|s| s.kind.clone()),
                        scaling_pattern: detect_scaling_pattern(&matched),
                        matched_lines: matched.into_iter().take(6).collect(),
                    });
                }
            }
        }
        if dom_count > 0 {
            counts.insert("rune".to_string(), dom_count);
        }
    }

    // 6. Catalysts
    if want(LookupScope::Catalysts)
        && let Ok(Some(cats)) = game.catalysts()
    {
        let mut dom_count = 0usize;
        for c in &cats.catalysts {
            let tags_joined = c.tags.join(", ");
            if matches_any_term(&c.name, &terms)
                || matches_any_term(&c.descriptor, &terms)
                || matches_any_term(&tags_joined, &terms)
            {
                dom_count += 1;
                if dom_count <= per_domain_cap {
                    hits.push(MechanismHit {
                        domain: "catalyst",
                        id: c.id.to_string(),
                        name: format!("{} Catalyst", c.name),
                        category: Some(c.descriptor.clone()),
                        scaling_pattern: None,
                        matched_lines: vec![format!("Scales mod tags: {tags_joined}")],
                    });
                }
            }
        }
        if dom_count > 0 {
            counts.insert("catalyst".to_string(), dom_count);
        }
    }

    let total_hits: usize = counts.values().sum();
    if opts.limit > 0 && hits.len() > opts.limit {
        hits.truncate(opts.limit);
    }

    Ok(MechanismSearchReport {
        query: opts.query.clone(),
        expanded_terms: terms,
        total_hits,
        counts_by_domain: counts,
        hits,
    })
}

// ---------------------------------------------------------------------------
// 2. Skill 1–40 progression & forward/reverse support compatibility
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct SkillLevelRow {
    pub level: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub required_player_level: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub required_str: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub required_dex: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub required_int: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub damage_multiplier_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crit_chance_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attack_speed_mult_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cooldown_ms: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_primary: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spirit_reservation: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mana_multiplier_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reservation_multiplier_pct: Option<f64>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub key_stats: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CompatibleSkillEntry {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SkillDetailReport {
    pub effect_id: String,
    pub name: String,
    pub is_support: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cast_time_ms: Option<u32>,
    pub skill_types: Vec<String>,
    pub gem_tags: Vec<String>,
    pub weapon_restrictions: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub quality_stats: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub constant_stats: Vec<(String, f64)>,
    pub levels: Vec<SkillLevelRow>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub compatible_gems: Vec<CompatibleSkillEntry>,
    pub compatible_relation: &'static str,
}

fn resolve_effect<'a>(data: &'a BuildData, query: &str) -> Result<&'a GrantedEffectDef, ApiError> {
    let q = query.trim();
    if q.is_empty() {
        return Err(ApiError::bad_request("skill query must not be empty"));
    }
    if let Some(exact) = data.granted_effects.get(q) {
        return Ok(exact);
    }
    let low = q.to_ascii_lowercase();
    let mut effects: Vec<&GrantedEffectDef> = data.granted_effects.values().collect();
    effects.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    if let Some(hit) = effects.iter().copied().find(|e| {
        e.id.to_ascii_lowercase() == low
            || e.displayed_name
                .as_deref()
                .is_some_and(|n| n.to_ascii_lowercase() == low)
    }) {
        return Ok(hit);
    }
    // Prefer player gems over monster/internal skills on substring match.
    if let Some(hit) = effects.iter().copied().find(|e| {
        (e.displayed_name.is_some() || e.id.ends_with("Player") || e.is_support)
            && (e.id.to_ascii_lowercase().contains(&low)
                || e.displayed_name
                    .as_deref()
                    .is_some_and(|n| n.to_ascii_lowercase().contains(&low)))
    }) {
        return Ok(hit);
    }
    effects
        .into_iter()
        .find(|e| e.id.to_ascii_lowercase().contains(&low))
        .ok_or_else(|| ApiError::bad_request(format!("no skill or support matches {query:?}")))
}

pub fn lookup_skill_detail(
    data: &BuildData,
    game: &GameData,
    query: &str,
    requested_levels: Option<&[u32]>,
    all_levels: bool,
    include_compatible: bool,
) -> Result<SkillDetailReport, ApiError> {
    let eff = resolve_effect(data, query)?;
    let gem_def = data
        .skill_gems
        .values()
        .find(|g| g.granted_effect_id.as_deref() == Some(eff.id.as_str()));

    let description = game.gem_descriptions_raw().ok().flatten().and_then(|v| {
        v.get(&eff.id)
            .and_then(|s| s.as_str())
            .map(ToOwned::to_owned)
    });

    let lvl_defs = data
        .granted_effect_levels
        .get(&eff.id)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let primary_set = data
        .skill_stat_sets
        .get(&eff.id)
        .and_then(|s| s.sets.first());

    let default_levels: [u32; 9] = [1, 5, 10, 15, 20, 25, 30, 35, 40];
    let target_levels: Vec<u32> = if all_levels {
        let mut s: BTreeSet<u32> = lvl_defs.iter().map(|l| l.level).collect();
        if let Some(ps) = primary_set {
            s.extend(ps.levels.iter().map(|l| l.gem_level));
        }
        s.into_iter().collect()
    } else if let Some(req) = requested_levels
        && !req.is_empty()
    {
        req.to_vec()
    } else {
        let max_avail = lvl_defs.iter().map(|l| l.level).max().unwrap_or(20);
        let mut v: Vec<u32> = default_levels
            .into_iter()
            .filter(|&l| l <= max_avail)
            .collect();
        if v.is_empty() && !lvl_defs.is_empty() {
            v.push(lvl_defs[0].level);
        }
        v
    };

    let mut rows = Vec::new();
    for lvl in target_levels {
        let ldef = lvl_defs.iter().find(|l| l.level == lvl);
        let sdef = primary_set.and_then(|ps| ps.levels.iter().find(|l| l.gem_level == lvl));
        if ldef.is_none() && sdef.is_none() {
            continue;
        }
        let dmg_mult = sdef
            .map(|s| s.damage_multiplier)
            .filter(|m| (*m - 1.0).abs() > 1e-6)
            .or_else(|| ldef.and_then(|l| l.base_multiplier))
            .map(|m| (m * 100.0 * 10.0).round() / 10.0);
        let mut key_stats = BTreeMap::new();
        if let Some(sd) = sdef {
            for st in sd.stats.iter().take(10) {
                key_stats.insert(st.stat.clone(), st.value);
            }
        }
        let attr_reqs = gem_def.and_then(|g| g.attribute_requirements(lvl));
        rows.push(SkillLevelRow {
            level: lvl,
            required_player_level: gem_def.and_then(|g| g.level_requirement(lvl)),
            required_str: attr_reqs.map(|a| a[0]).filter(|&v| v > 0),
            required_dex: attr_reqs.map(|a| a[1]).filter(|&v| v > 0),
            required_int: attr_reqs.map(|a| a[2]).filter(|&v| v > 0),
            damage_multiplier_pct: dmg_mult,
            crit_chance_pct: ldef.and_then(|l| l.crit_chance),
            attack_speed_mult_pct: ldef.and_then(|l| l.attack_speed_multiplier),
            cooldown_ms: ldef.and_then(|l| l.cooldown_ms),
            cost_primary: ldef.and_then(|l| l.cost_amounts.first().copied()),
            spirit_reservation: ldef.and_then(|l| l.spirit_reservation_flat),
            mana_multiplier_pct: ldef.and_then(|l| l.mana_multiplier),
            reservation_multiplier_pct: ldef.and_then(|l| l.reservation_multiplier),
            key_stats,
        });
    }

    let quality_stats: Vec<String> = data
        .gem_quality_stats
        .get(&eff.id)
        .map(|qs| {
            qs.iter()
                .map(|q| {
                    format!(
                        "{}: {:+.3}/quality{}",
                        q.stat,
                        q.per_quality_rate,
                        if q.alt { " (alt)" } else { "" }
                    )
                })
                .collect()
        })
        .unwrap_or_default();

    let constant_stats: Vec<(String, f64)> = primary_set
        .map(|ps| {
            ps.constant_stats
                .iter()
                .map(|s| (s.stat.clone(), s.value))
                .collect()
        })
        .unwrap_or_default();

    let (compatible_relation, compatible_gems) = if include_compatible {
        let mut out = Vec::new();
        let mut all_effects: Vec<&GrantedEffectDef> = data.granted_effects.values().collect();
        all_effects.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        if eff.is_support {
            // Reverse lookup: which player active skills can this support gem support?
            let sup_in = SupportJudgeInput {
                support_gems_only: eff.support_gems_only,
                exclude_skill_types: &eff.exclude_skill_types,
                require_skill_types: &eff.require_skill_types,
                support_weapon_restrictions: &eff.support_weapon_restrictions,
                proxy_or_host_support: false,
            };
            for act in all_effects {
                if act.is_support || act.displayed_name.is_none() {
                    continue;
                }
                let types: HashSet<String> = act.skill_types.iter().cloned().collect();
                let act_in = ActiveSkillJudgeInput {
                    cannot_be_supported: act.cannot_be_supported,
                    from_gem: true,
                    skill_types: &types,
                    weapon_restrictions: &act.weapon_restrictions,
                    equipped_weapon_classes: None,
                };
                if can_support(&sup_in, &act_in) {
                    out.push(CompatibleSkillEntry {
                        id: act.id.clone(),
                        name: act.displayed_name.clone().unwrap_or_else(|| act.id.clone()),
                    });
                }
            }
            ("supports_active_skills", out)
        } else {
            // Forward lookup: which support gems can support this active skill?
            let types: HashSet<String> = eff.skill_types.iter().cloned().collect();
            let act_in = ActiveSkillJudgeInput {
                cannot_be_supported: eff.cannot_be_supported,
                from_gem: true,
                skill_types: &types,
                weapon_restrictions: &eff.weapon_restrictions,
                equipped_weapon_classes: None,
            };
            for sup in all_effects {
                if !sup.is_support {
                    continue;
                }
                let sup_in = SupportJudgeInput {
                    support_gems_only: sup.support_gems_only,
                    exclude_skill_types: &sup.exclude_skill_types,
                    require_skill_types: &sup.require_skill_types,
                    support_weapon_restrictions: &sup.support_weapon_restrictions,
                    proxy_or_host_support: false,
                };
                if can_support(&sup_in, &act_in) {
                    let name = data
                        .skill_gems
                        .values()
                        .find(|g| g.granted_effect_id.as_deref() == Some(sup.id.as_str()))
                        .and_then(|g| g.gem_effect_id.clone())
                        .unwrap_or_else(|| sup.id.clone());
                    out.push(CompatibleSkillEntry {
                        id: sup.id.clone(),
                        name,
                    });
                }
            }
            ("supported_by", out)
        }
    } else {
        ("omitted", Vec::new())
    };

    Ok(SkillDetailReport {
        effect_id: eff.id.clone(),
        name: eff.displayed_name.clone().unwrap_or_else(|| eff.id.clone()),
        is_support: eff.is_support,
        description,
        cast_time_ms: eff.cast_time,
        skill_types: eff.skill_types.clone(),
        gem_tags: gem_def.map(|g| g.gem_tags.clone()).unwrap_or_default(),
        weapon_restrictions: if eff.is_support {
            eff.support_weapon_restrictions.clone()
        } else {
            eff.weapon_restrictions.clone()
        },
        quality_stats,
        constant_stats,
        levels: rows,
        compatible_gems,
        compatible_relation,
    })
}

// ---------------------------------------------------------------------------
// 3. Skill ranking (`pobr lookup rank-skills`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillRankSort {
    Multiplier,
    Crit,
    Cost,
    Speed,
    Spirit,
}

impl SkillRankSort {
    pub fn parse(raw: &str) -> Result<Self, ApiError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "multiplier" | "mult" | "damage" => Ok(Self::Multiplier),
            "crit" | "crit_chance" => Ok(Self::Crit),
            "cost" | "mana" => Ok(Self::Cost),
            "speed" | "cast_time" | "attack_speed" => Ok(Self::Speed),
            "spirit" | "reservation" => Ok(Self::Spirit),
            other => Err(ApiError::bad_request(format!(
                "unknown sort {other:?}; expected multiplier, crit, cost, speed, or spirit"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Multiplier => "multiplier",
            Self::Crit => "crit",
            Self::Cost => "cost",
            Self::Speed => "speed",
            Self::Spirit => "spirit",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct RankedSkillRow {
    pub rank: usize,
    pub effect_id: String,
    pub name: String,
    pub level: u32,
    pub damage_multiplier_pct: f64,
    pub crit_chance_pct: f64,
    pub cost_primary: u32,
    pub cast_time_ms: u32,
    pub spirit_reservation: f64,
    pub skill_types: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SkillRankReport {
    pub level: u32,
    pub sort_by: String,
    pub tag_filter: Option<String>,
    pub total_matched: usize,
    pub skills: Vec<RankedSkillRow>,
}

pub fn rank_skills(
    data: &BuildData,
    level: u32,
    sort_by: SkillRankSort,
    tag_filter: Option<&str>,
    limit: usize,
) -> SkillRankReport {
    let filter_low = tag_filter
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let mut rows = Vec::new();
    for eff in data.granted_effects.values() {
        if eff.is_support || eff.displayed_name.is_none() {
            continue;
        }
        // Focus on player-accessible active gems/skills.
        let is_player_gem = data
            .skill_gems
            .values()
            .any(|g| g.granted_effect_id.as_deref() == Some(eff.id.as_str()))
            || eff.id.ends_with("Player");
        if !is_player_gem {
            continue;
        }
        if let Some(tag) = filter_low.as_deref()
            && !eff
                .skill_types
                .iter()
                .any(|t| t.to_ascii_lowercase().contains(tag))
        {
            continue;
        }
        let ldef = data.granted_effect_levels.get(&eff.id).and_then(|lvls| {
            lvls.iter()
                .find(|l| l.level == level)
                .or_else(|| lvls.iter().rev().find(|l| l.level <= level))
        });
        let sdef = data
            .skill_stat_sets
            .get(&eff.id)
            .and_then(|s| s.sets.first())
            .and_then(|ps| {
                ps.levels
                    .iter()
                    .find(|l| l.gem_level == level)
                    .or_else(|| ps.levels.iter().rev().find(|l| l.gem_level <= level))
            });
        let mult = sdef
            .map(|s| s.damage_multiplier)
            .filter(|m| (*m - 1.0).abs() > 1e-6)
            .or_else(|| ldef.and_then(|l| l.base_multiplier))
            .unwrap_or(1.0)
            * 100.0;
        let crit = ldef.and_then(|l| l.crit_chance).unwrap_or(0.0);
        let cost = ldef
            .and_then(|l| l.cost_amounts.first().copied())
            .unwrap_or(0);
        let cast_ms = eff.cast_time.unwrap_or(0);
        let spirit = ldef.and_then(|l| l.spirit_reservation_flat).unwrap_or(0.0);

        rows.push(RankedSkillRow {
            rank: 0,
            effect_id: eff.id.clone(),
            name: eff.displayed_name.clone().unwrap_or_else(|| eff.id.clone()),
            level,
            damage_multiplier_pct: (mult * 10.0).round() / 10.0,
            crit_chance_pct: crit,
            cost_primary: cost,
            cast_time_ms: cast_ms,
            spirit_reservation: spirit,
            skill_types: eff.skill_types.clone(),
        });
    }

    rows.sort_by(|a, b| match sort_by {
        SkillRankSort::Multiplier => b
            .damage_multiplier_pct
            .total_cmp(&a.damage_multiplier_pct)
            .then_with(|| a.effect_id.cmp(&b.effect_id)),
        SkillRankSort::Crit => b
            .crit_chance_pct
            .total_cmp(&a.crit_chance_pct)
            .then_with(|| a.effect_id.cmp(&b.effect_id)),
        SkillRankSort::Cost => b
            .cost_primary
            .cmp(&a.cost_primary)
            .then_with(|| a.effect_id.cmp(&b.effect_id)),
        SkillRankSort::Speed => a
            .cast_time_ms
            .cmp(&b.cast_time_ms)
            .then_with(|| b.damage_multiplier_pct.total_cmp(&a.damage_multiplier_pct)),
        SkillRankSort::Spirit => b
            .spirit_reservation
            .total_cmp(&a.spirit_reservation)
            .then_with(|| a.effect_id.cmp(&b.effect_id)),
    });
    let total_matched = rows.len();
    if limit > 0 && rows.len() > limit {
        rows.truncate(limit);
    }
    for (idx, r) in rows.iter_mut().enumerate() {
        r.rank = idx + 1;
    }

    SkillRankReport {
        level,
        sort_by: sort_by.as_str().to_string(),
        tag_filter: tag_filter.map(ToOwned::to_owned),
        total_matched,
        skills: rows,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bilingual_synonym_expansion_maps_chinese_to_english_terms() {
        let terms = expand_mechanism_terms("精魂");
        assert!(terms.contains(&"spirit".to_string()));
        let es_terms = expand_mechanism_terms("能量护盾");
        assert!(es_terms.contains(&"energy shield".to_string()));
    }
}
