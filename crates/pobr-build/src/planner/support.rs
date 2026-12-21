//! Support gem beam-search optimizer, inline support comparison, and skill-selection preservation.
//!
//! Mirrors `web/src/lib/supportOptimizer.ts`, `web/src/lib/supportComparison.ts`,
//! and `web/src/lib/skillSelection.ts`.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::objective::{
    Objective, VariantEvalRow, VariantEvaluator, all_stats_finite, compare_objective_stats,
    feasible_of, objective_collect_stats, score_of,
};
use crate::BuildData;
use crate::api::ApiError;
use crate::api::analysis::VariantInput;
use crate::api::catalog::{GemCatalogEntry, gem_catalog_entries};
use crate::api::request::{
    CalculateBuildRequest, GemInput, SocketGroupInput, is_full_dps_stat, socket_group_from_input,
};

pub const DEFAULT_VISIBLE_COMPARE_COUNT: usize = 16;
pub const VISIBLE_COMPARE_CAP: usize = 24;
const DELTA_EPSILON: f64 = 1e-6;
const REFINEMENT_BUDGET: usize = 768;

/// Gem metadata from `overlay/trade_catalog.json` (`gems[]`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeGem {
    pub skill_id: String,
    pub name: String,
    #[serde(default)]
    pub family: String,
    #[serde(default)]
    pub is_support: bool,
    #[serde(default = "default_max_level")]
    pub max_level: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level_requirements: Option<Vec<u32>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_lineage: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_types: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub require_skill_types: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exclude_skill_types: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub add_skill_types: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub support_gems_only: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cannot_be_supported: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compatibility_known: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub families: Option<Vec<String>>,
}

fn default_max_level() -> u32 {
    1
}

/// Merged gem + support metadata used by the support optimizer and gem market planner.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupportMetadata {
    pub skill_id: String,
    pub name: String,
    #[serde(default)]
    pub family: String,
    #[serde(default)]
    pub is_support: bool,
    #[serde(default)]
    pub is_lineage: bool,
    #[serde(default = "default_max_level")]
    pub max_level: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level_requirements: Option<Vec<u32>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_types: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub require_skill_types: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exclude_skill_types: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub add_skill_types: Option<Vec<String>>,
    #[serde(default)]
    pub support_gems_only: bool,
    #[serde(default)]
    pub cannot_be_supported: bool,
    #[serde(default)]
    pub compatibility_known: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub families: Option<Vec<String>>,
    #[serde(default)]
    pub active_effect_ids: Vec<String>,
}

impl SupportMetadata {
    pub fn from_trade_gem(gem: &TradeGem, active_effect_ids: Vec<String>) -> Self {
        Self {
            skill_id: gem.skill_id.clone(),
            name: gem.name.clone(),
            family: gem.family.clone(),
            is_support: gem.is_support,
            is_lineage: gem.is_lineage.unwrap_or(false),
            max_level: gem.max_level,
            level_requirements: gem.level_requirements.clone(),
            skill_types: gem.skill_types.clone(),
            require_skill_types: gem.require_skill_types.clone(),
            exclude_skill_types: gem.exclude_skill_types.clone(),
            add_skill_types: gem.add_skill_types.clone(),
            support_gems_only: gem.support_gems_only.unwrap_or(false),
            cannot_be_supported: gem.cannot_be_supported.unwrap_or(false),
            compatibility_known: gem.compatibility_known.unwrap_or(false),
            families: gem.families.clone(),
            active_effect_ids,
        }
    }
}

/// Merges `GemCatalogEntry` rows with `TradeGem` rows, matching `supportOptimizer.ts::skillSupportCatalog`.
pub fn skill_support_catalog(
    entries: &[GemCatalogEntry],
    trade: &[TradeGem],
) -> Vec<SupportMetadata> {
    let trade_by_id: BTreeMap<&str, &TradeGem> =
        trade.iter().map(|g| (g.skill_id.as_str(), g)).collect();
    entries
        .iter()
        .map(|entry| {
            let legacy = trade_by_id
                .get(entry.skill_id.as_str())
                .copied()
                .filter(|old| old.is_support == entry.is_support);
            let minimum = entry.support_level_requirement;
            let level_requirements = match legacy.and_then(|l| l.level_requirements.as_ref()) {
                Some(reqs) if !reqs.is_empty() => Some(
                    reqs.iter()
                        .map(|&level| minimum.map_or(level, |m| m.max(level)))
                        .collect(),
                ),
                _ => minimum.map(|m| vec![m]),
            };
            let compatibility_known = if entry.is_support {
                !entry.is_unique_only
                    && (minimum.is_some()
                        || legacy.and_then(|l| l.compatibility_known) == Some(true))
            } else {
                legacy
                    .and_then(|l| l.compatibility_known)
                    .unwrap_or_else(|| entry.active_effect_ids.contains(&entry.skill_id))
            };
            let skill_types = legacy.and_then(|l| l.skill_types.clone()).or_else(|| {
                if entry.is_support {
                    None
                } else {
                    Some(entry.tags.clone())
                }
            });
            SupportMetadata {
                skill_id: entry.skill_id.clone(),
                name: entry.name.clone(),
                family: legacy.map_or_else(String::new, |l| l.family.clone()),
                is_support: entry.is_support,
                is_lineage: entry.is_lineage || legacy.and_then(|l| l.is_lineage).unwrap_or(false),
                max_level: legacy.map_or(1, |l| l.max_level),
                level_requirements,
                skill_types,
                require_skill_types: legacy.and_then(|l| l.require_skill_types.clone()),
                exclude_skill_types: legacy.and_then(|l| l.exclude_skill_types.clone()),
                add_skill_types: legacy.and_then(|l| l.add_skill_types.clone()),
                support_gems_only: legacy.and_then(|l| l.support_gems_only).unwrap_or(false),
                cannot_be_supported: legacy.and_then(|l| l.cannot_be_supported).unwrap_or(false),
                compatibility_known,
                families: legacy.and_then(|l| l.families.clone()),
                active_effect_ids: entry.active_effect_ids.clone(),
            }
        })
        .collect()
}

/// Builds a [`SupportMetadata`] catalog from [`BuildData`] and optional `trade_gems`.
/// When `trade_gems` is empty (no `GameData` trade catalog available), derives
/// skill-type rules directly from `BuildData::granted_effects`.
pub fn build_support_catalog(data: &BuildData, trade_gems: &[TradeGem]) -> Vec<SupportMetadata> {
    let entries = gem_catalog_entries(data, &BTreeMap::new(), &BTreeMap::new());
    if !trade_gems.is_empty() {
        return skill_support_catalog(&entries, trade_gems);
    }
    entries
        .iter()
        .map(|entry| {
            let effect = data.granted_effects.get(&entry.skill_id);
            let family = strip_roman_tier(&entry.name).to_owned();
            let compatibility_known = if entry.is_support {
                !entry.is_unique_only
                    && entry.support_level_requirement.is_some()
                    && effect.is_some()
            } else {
                entry.active_effect_ids.contains(&entry.skill_id)
            };
            SupportMetadata {
                skill_id: entry.skill_id.clone(),
                name: entry.name.clone(),
                family: if entry.is_support {
                    family
                } else {
                    String::new()
                },
                is_support: entry.is_support,
                is_lineage: entry.is_lineage,
                max_level: if entry.is_support { 1 } else { 20 },
                level_requirements: entry.support_level_requirement.map(|m| vec![m]),
                skill_types: effect.map(|e| e.skill_types.clone()),
                require_skill_types: effect.map(|e| e.require_skill_types.clone()),
                exclude_skill_types: effect.map(|e| e.exclude_skill_types.clone()),
                add_skill_types: effect.map(|e| e.add_skill_types.clone()),
                support_gems_only: effect.is_some_and(|e| e.support_gems_only),
                cannot_be_supported: effect.is_some_and(|e| e.cannot_be_supported),
                compatibility_known,
                families: None,
                active_effect_ids: entry.active_effect_ids.clone(),
            }
        })
        .collect()
}

fn strip_roman_tier(name: &str) -> &str {
    for suffix in [" V", " IV", " III", " II", " I"] {
        if let Some(base) = name.strip_suffix(suffix) {
            return base;
        }
    }
    name
}

/// Active effect entries `(skill_id, gem_index)` counted by 1-based `main_active_skill`.
pub fn active_skill_effects(
    group: &SocketGroupInput,
    catalog: &BTreeMap<String, SupportMetadata>,
) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    for (gem_index, gem) in group.gems.iter().enumerate() {
        if gem.skill_id.is_empty() || !gem.enabled {
            continue;
        }
        if let Some(entry) = catalog.get(&gem.skill_id) {
            for id in &entry.active_effect_ids {
                out.push((id.clone(), gem_index));
            }
        } else {
            out.push((gem.skill_id.clone(), gem_index));
        }
    }
    out
}

/// Preserves the exact selected active effect across support reordering or replacement.
/// `origin_indices` optionally maps each gem index in `next.gems` back to its original
/// index in `group.gems` (preserving JS object-identity semantics for duplicate active gems).
pub fn preserve_skill_selection_with_origins(
    group: &SocketGroupInput,
    next: &SocketGroupInput,
    catalog: &BTreeMap<String, SupportMetadata>,
    origin_indices: Option<&[Option<usize>]>,
) -> Option<SocketGroupInput> {
    let effects = active_skill_effects(group, catalog);
    let selected_index = group.main_active_skill.unwrap_or(1).checked_sub(1)?;
    let (selected_skill_id, selected_gem_index) = effects.get(selected_index)?;
    let selected_gem = group.gems.get(*selected_gem_index)?;

    let gem_index = origin_indices
        .and_then(|origins| {
            origins
                .iter()
                .position(|orig| *orig == Some(*selected_gem_index))
        })
        .or_else(|| {
            next.gems
                .get(*selected_gem_index)
                .filter(|g| g.skill_id == selected_gem.skill_id)
                .map(|_| *selected_gem_index)
        })
        .or_else(|| {
            next.gems
                .iter()
                .position(|g| g.skill_id == selected_gem.skill_id)
        })?;

    let next_effects = active_skill_effects(next, catalog);
    let effect_offset = effects[..selected_index]
        .iter()
        .filter(|(_, idx)| idx == selected_gem_index)
        .count();
    let first_effect = next_effects.iter().position(|(_, idx)| *idx == gem_index)?;
    let next_index = first_effect + effect_offset;
    let (next_skill_id, next_gem_idx) = next_effects.get(next_index)?;
    if *next_gem_idx != gem_index || next_skill_id != selected_skill_id {
        return None;
    }
    let mut updated = next.clone();
    updated.main_active_skill = if next_index == selected_index {
        group.main_active_skill
    } else {
        Some(next_index + 1)
    };
    Some(updated)
}

pub fn preserve_skill_selection(
    group: &SocketGroupInput,
    next: &SocketGroupInput,
    catalog: &BTreeMap<String, SupportMetadata>,
) -> Option<SocketGroupInput> {
    preserve_skill_selection_with_origins(group, next, catalog, None)
}

/// Highest usable 1-based support level at `character_level` (0 if none usable).
pub fn usable_support_level(gem: &SupportMetadata, character_level: u32) -> u32 {
    gem.level_requirements
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .enumerate()
        .fold(0u32, |best, (index, &required)| {
            if required <= character_level && (index as u32) < gem.max_level {
                (index + 1) as u32
            } else {
                best
            }
        })
}

pub fn same_support_family(a: &SupportMetadata, b: &SupportMetadata) -> bool {
    if a.skill_id == b.skill_id {
        return true;
    }
    let a_families: &[String] = a
        .families
        .as_deref()
        .filter(|f| !f.is_empty())
        .unwrap_or(std::slice::from_ref(&a.family));
    let b_families: &[String] = b
        .families
        .as_deref()
        .filter(|f| !f.is_empty())
        .unwrap_or(std::slice::from_ref(&b.family));
    a_families.iter().any(|f| b_families.contains(f))
}

fn has_support_family(gem: &SupportMetadata) -> bool {
    !gem.family.is_empty() || gem.families.as_ref().is_some_and(|f| !f.is_empty())
}

/// Local candidate policy only; the engine owns skill-type compatibility.
pub fn support_set_allowed(gems: &[GemInput], by_id: &BTreeMap<String, SupportMetadata>) -> bool {
    let mut entries = Vec::with_capacity(gems.len());
    for input in gems {
        let Some(gem) = by_id.get(&input.skill_id) else {
            return false;
        };
        if !gem.compatibility_known || !gem.is_support {
            return false;
        }
        entries.push(gem);
    }
    if entries.len() < 2 {
        return true;
    }
    for (index, gem) in entries.iter().enumerate() {
        if !has_support_family(gem) {
            return false;
        }
        if entries[..index]
            .iter()
            .any(|other| same_support_family(gem, other))
        {
            return false;
        }
    }
    true
}

fn group_with_supports(
    group: &SocketGroupInput,
    supports: &[GemInput],
    catalog: &BTreeMap<String, SupportMetadata>,
) -> Option<SocketGroupInput> {
    let mut gems = Vec::with_capacity(group.gems.len() + supports.len());
    let mut origins: Vec<Option<usize>> = Vec::with_capacity(group.gems.len() + supports.len());
    for (idx, gem) in group.gems.iter().enumerate() {
        if !catalog.get(&gem.skill_id).is_some_and(|m| m.is_support) {
            gems.push(gem.clone());
            origins.push(Some(idx));
        }
    }
    for sup in supports {
        gems.push(sup.clone());
        origins.push(None);
    }
    let next = SocketGroupInput {
        gems,
        ..group.clone()
    };
    preserve_skill_selection_with_origins(group, &next, catalog, Some(&origins))
}

/// Lineage support copy limit across all groups (including disabled/inactive weapon sets).
pub fn lineage_available(
    gem: &SupportMetadata,
    groups: &[SocketGroupInput],
    group_index: usize,
    max_copies: usize,
) -> bool {
    if !gem.is_lineage {
        return true;
    }
    let elsewhere: usize = groups
        .iter()
        .enumerate()
        .filter(|&(idx, _)| idx != group_index)
        .map(|(_, g)| {
            g.gems
                .iter()
                .filter(|input| input.skill_id == gem.skill_id)
                .count()
        })
        .sum();
    elsewhere < max_copies
}

/// Evaluates a postfix boolean skill-type expression over base types and optionally-added types.
/// Returns `(can_be_false, can_be_true)`.
fn possible_expression(
    expression: &[String],
    base: &BTreeSet<String>,
    added: &BTreeSet<String>,
) -> (bool, bool) {
    let mut stack: Vec<(bool, bool)> = Vec::new();
    for token in expression {
        match token.as_str() {
            "NOT" => {
                let Some((f, t)) = stack.pop() else {
                    return (true, false);
                };
                stack.push((t, f));
            }
            "AND" | "OR" => {
                let (Some((rf, rt)), Some((lf, lt))) = (stack.pop(), stack.pop()) else {
                    return (true, false);
                };
                let mut can_false = false;
                let mut can_true = false;
                for (a, a_ok) in [(false, lf), (true, lt)] {
                    if !a_ok {
                        continue;
                    }
                    for (b, b_ok) in [(false, rf), (true, rt)] {
                        if !b_ok {
                            continue;
                        }
                        let res = if token == "AND" { a && b } else { a || b };
                        if res {
                            can_true = true;
                        } else {
                            can_false = true;
                        }
                    }
                }
                stack.push((can_false, can_true));
            }
            _ => {
                if base.contains(token) {
                    stack.push((false, true));
                } else if added.contains(token) {
                    stack.push((true, true));
                } else {
                    stack.push((true, false));
                }
            }
        }
    }
    if stack.is_empty() {
        return (true, false);
    }
    let can_false = stack.iter().all(|&(f, _)| f);
    let can_true = stack.iter().any(|&(_, t)| t);
    (can_false, can_true)
}

#[derive(Debug, Clone, Default)]
pub struct SupportPool {
    pub gems: Vec<SupportMetadata>,
    pub unknown: usize,
    pub level_blocked: usize,
    pub incompatible: usize,
}

struct MinionSupportTarget {
    summon_types: std::collections::HashSet<String>,
    sub_skill_types: Vec<BTreeSet<String>>,
}

struct DataSupportTargets {
    from_gem: bool,
    direct: Vec<BTreeSet<String>>,
    minions: Vec<MinionSupportTarget>,
    group_added_types: BTreeSet<String>,
}

fn data_support_targets(group: &SocketGroupInput, data: &BuildData) -> DataSupportTargets {
    let resolved = socket_group_from_input(group, data);
    let gems: Vec<_> = resolved
        .gem_inputs()
        .into_iter()
        .zip(&resolved.gem_skills)
        .filter_map(|(gem, slot)| slot.enabled.then_some(gem))
        .collect();
    let enabled = resolved.enabled_group(&gems);
    let mut group_added_types = BTreeSet::new();
    for gem in &gems {
        for id in std::iter::once(gem.skill_id.as_str()).chain(
            data.gem_effects
                .get(&gem.skill_id)
                .into_iter()
                .flat_map(|link| {
                    link.additional_granted_effect_ids
                        .iter()
                        .map(String::as_str)
                }),
        ) {
            if let Some(effect) = data.granted_effects.get(id).filter(|e| e.is_support) {
                group_added_types.extend(effect.add_skill_types.iter().cloned());
            }
        }
    }
    let mut direct = Vec::new();
    let mut minions = Vec::new();
    for effect in pobr_rules::skill_env::support_targets(&enabled, data) {
        let Some(def) = data
            .granted_effects
            .get(effect.skill_id)
            .filter(|e| !e.cannot_be_supported)
        else {
            continue;
        };
        direct.push(def.skill_types.iter().cloned().collect());
        if !def.skill_types.iter().any(|t| t == "CreatesMinion") {
            continue;
        }
        let summon_types: std::collections::HashSet<String> =
            def.skill_types.iter().cloned().collect();
        let chosen = gems.get(effect.gem_index).and_then(|g| g.minion.as_deref());
        let mut sub_skill_types = Vec::new();
        for minion in pobr_rules::skill_env::summoned_minions(data, effect.skill_id, chosen) {
            let Some(mdef) = data.minions.get(minion) else {
                continue;
            };
            for sub_id in &mdef.skill_list {
                let Some(sub) = data
                    .granted_effects
                    .get(sub_id)
                    .filter(|e| !e.cannot_be_supported)
                else {
                    continue;
                };
                let mut types: BTreeSet<String> = sub.skill_types.iter().cloned().collect();
                types.insert("CreatesMinion".into());
                sub_skill_types.push(types);
            }
        }
        if !sub_skill_types.is_empty() {
            minions.push(MinionSupportTarget {
                summon_types,
                sub_skill_types,
            });
        }
    }
    DataSupportTargets {
        from_gem: resolved.from_gem(),
        direct,
        minions,
        group_added_types,
    }
}

fn support_effects_for_gem<'a>(
    gem: &SupportMetadata,
    data: &'a BuildData,
) -> Vec<&'a pobr_data::catalog::GrantedEffectDef> {
    std::iter::once(gem.skill_id.as_str())
        .chain(
            data.gem_effects
                .get(&gem.skill_id)
                .into_iter()
                .flat_map(|link| {
                    link.additional_granted_effect_ids
                        .iter()
                        .map(String::as_str)
                }),
        )
        .filter_map(|id| data.granted_effects.get(id).filter(|e| e.is_support))
        .collect()
}

/// Permissive type-closure pool; each actual combination is verified by the engine before scoring.
pub fn eligible_supports(
    group: &SocketGroupInput,
    catalog: &[SupportMetadata],
    character_level: u32,
    include_lineage: bool,
) -> SupportPool {
    eligible_supports_inner(group, catalog, None, character_level, include_lineage)
}

/// [`eligible_supports`] with [`BuildData`] so direct active targets, secondary effects,
/// and minion-summoning sub-skills (`minion_list -> skill_list`) all use the engine's own
/// `granted_effects` skill-type rules.
pub fn eligible_supports_with_data(
    group: &SocketGroupInput,
    catalog: &[SupportMetadata],
    data: &BuildData,
    character_level: u32,
    include_lineage: bool,
) -> SupportPool {
    eligible_supports_inner(group, catalog, Some(data), character_level, include_lineage)
}

fn eligible_supports_inner(
    group: &SocketGroupInput,
    catalog: &[SupportMetadata],
    data: Option<&BuildData>,
    character_level: u32,
    include_lineage: bool,
) -> SupportPool {
    let by_id: BTreeMap<&str, &SupportMetadata> =
        catalog.iter().map(|g| (g.skill_id.as_str(), g)).collect();
    let all: Vec<&SupportMetadata> = catalog
        .iter()
        .filter(|gem| gem.is_support && (include_lineage || !gem.is_lineage))
        .collect();
    let unknown = all.iter().filter(|gem| !gem.compatibility_known).count();
    let with_data: Vec<&SupportMetadata> = all
        .into_iter()
        .filter(|gem| gem.compatibility_known)
        .collect();
    let usable: Vec<&SupportMetadata> = with_data
        .iter()
        .copied()
        .filter(|gem| usable_support_level(gem, character_level) > 0)
        .collect();

    let matches_exprs =
        |req: &[String], excl: &[String], types: &BTreeSet<String>, added: &BTreeSet<String>| {
            let req_ok = req.is_empty() || possible_expression(req, types, added).1;
            let excl_ok = excl.is_empty() || possible_expression(excl, types, added).0;
            req_ok && excl_ok
        };

    let possible: Vec<SupportMetadata> = if let Some(d) = data {
        let targets = data_support_targets(group, d);
        let mut added: BTreeSet<String> = usable
            .iter()
            .flat_map(|gem| {
                let effects = support_effects_for_gem(gem, d);
                if effects.is_empty() {
                    gem.add_skill_types
                        .iter()
                        .flatten()
                        .cloned()
                        .collect::<Vec<_>>()
                } else {
                    effects
                        .into_iter()
                        .flat_map(|e| e.add_skill_types.iter().cloned())
                        .collect()
                }
            })
            .collect();
        added.extend(targets.group_added_types);
        usable
            .iter()
            .copied()
            .filter(|gem| {
                let effects = support_effects_for_gem(gem, d);
                if effects.is_empty() {
                    return false;
                }
                effects.iter().any(|effect| {
                    let direct = !(effect.support_gems_only && !targets.from_gem)
                        && targets.direct.iter().any(|types| {
                            matches_exprs(
                                &effect.require_skill_types,
                                &effect.exclude_skill_types,
                                types,
                                &added,
                            )
                        });
                    if direct {
                        return true;
                    }
                    if targets.minions.is_empty()
                        || effect.support_gems_only
                        || effect.ignore_minion_types
                    {
                        return false;
                    }
                    targets.minions.iter().any(|target| {
                        !pobr_rules::rules::skill_type_expr::matches(
                            &effect.exclude_skill_types,
                            &target.summon_types,
                        ) && target.sub_skill_types.iter().any(|types| {
                            matches_exprs(
                                &effect.require_skill_types,
                                &effect.exclude_skill_types,
                                types,
                                &added,
                            )
                        })
                    })
                })
            })
            .cloned()
            .collect()
    } else {
        let active: Vec<&SupportMetadata> = group
            .gems
            .iter()
            .filter_map(|input| by_id.get(input.skill_id.as_str()).copied())
            .filter(|gem| gem.compatibility_known && !gem.is_support)
            .collect();
        let added: BTreeSet<String> = usable
            .iter()
            .flat_map(|gem| gem.add_skill_types.iter().flatten().cloned())
            .collect();
        usable
            .iter()
            .copied()
            .filter(|gem| {
                active.iter().any(|skill| {
                    if skill.cannot_be_supported
                        || (gem.support_gems_only && group.source.is_some())
                    {
                        return false;
                    }
                    let types: BTreeSet<String> =
                        skill.skill_types.iter().flatten().cloned().collect();
                    matches_exprs(
                        gem.require_skill_types.as_deref().unwrap_or(&[]),
                        gem.exclude_skill_types.as_deref().unwrap_or(&[]),
                        &types,
                        &added,
                    )
                })
            })
            .cloned()
            .collect()
    };
    SupportPool {
        level_blocked: with_data.len() - usable.len(),
        incompatible: usable.len() - possible.len(),
        gems: possible,
        unknown,
    }
}

/// Checks support-group compatibility directly against [`BuildData`] (stripping unresolved
/// empty `skill_id` gems just like `supportOptimizer.ts:82`).
pub fn engine_judge_groups(data: &BuildData, groups: &[SocketGroupInput]) -> Vec<bool> {
    groups
        .iter()
        .map(|group| {
            let mut filtered = group.clone();
            filtered.gems.retain(|g| !g.skill_id.is_empty());
            let resolved = socket_group_from_input(&filtered, data);
            crate::support::support_group_compatible(&resolved, data)
        })
        .collect()
}

fn support_sets_compatible_with_index(
    group: &SocketGroupInput,
    sets: &[Vec<GemInput>],
    by_id: &BTreeMap<String, SupportMetadata>,
    mut judge: impl FnMut(&[SocketGroupInput]) -> Vec<bool>,
) -> Vec<bool> {
    let mut result = vec![false; sets.len()];
    let mut eligible_candidates = Vec::new();
    let mut eligible_indices = Vec::new();
    for (index, gems) in sets.iter().enumerate() {
        if !support_set_allowed(gems, by_id) {
            continue;
        }
        if let Some(candidate) = group_with_supports(group, gems, by_id) {
            eligible_candidates.push(candidate);
            eligible_indices.push(index);
        }
    }
    if eligible_candidates.is_empty() {
        return result;
    }
    let filtered_groups: Vec<SocketGroupInput> = eligible_candidates
        .into_iter()
        .map(|mut g| {
            g.gems.retain(|gem| !gem.skill_id.is_empty());
            g
        })
        .collect();
    let judged = judge(&filtered_groups);
    for (pos, &orig_index) in eligible_indices.iter().enumerate() {
        if let Some(&ok) = judged.get(pos) {
            result[orig_index] = ok;
        }
    }
    result
}

/// Batch authoritative group judgement preserving candidate order.
pub fn support_sets_compatible_with_judge(
    group: &SocketGroupInput,
    sets: &[Vec<GemInput>],
    catalog: &[SupportMetadata],
    judge: impl FnMut(&[SocketGroupInput]) -> Vec<bool>,
) -> Vec<bool> {
    let by_id: BTreeMap<String, SupportMetadata> = catalog
        .iter()
        .map(|g| (g.skill_id.clone(), g.clone()))
        .collect();
    support_sets_compatible_with_index(group, sets, &by_id, judge)
}

pub fn support_sets_compatible(
    data: &BuildData,
    group: &SocketGroupInput,
    sets: &[Vec<GemInput>],
    catalog: &[SupportMetadata],
) -> Vec<bool> {
    support_sets_compatible_with_judge(group, sets, catalog, |groups| {
        engine_judge_groups(data, groups)
    })
}

/// Compatible single-support additions for the manual support picker.
pub fn compatible_support_adds_with_judge(
    groups: &[SocketGroupInput],
    group_index: usize,
    by_id: &BTreeMap<String, SupportMetadata>,
    character_level: u32,
    mut judge: impl FnMut(&[SocketGroupInput]) -> Vec<bool>,
) -> BTreeMap<String, GemInput> {
    let Some(group) = groups.get(group_index) else {
        return BTreeMap::new();
    };
    let equipped: Vec<GemInput> = group
        .gems
        .iter()
        .filter(|gem| by_id.get(&gem.skill_id).is_some_and(|m| m.is_support))
        .cloned()
        .collect();
    let selected_idx = group.main_active_skill.unwrap_or(1).saturating_sub(1);
    if equipped.len() >= 5
        || active_skill_effects(group, by_id)
            .get(selected_idx)
            .is_none()
    {
        return BTreeMap::new();
    }
    let has_known_active = group.gems.iter().any(|gem| {
        gem.enabled
            && by_id
                .get(&gem.skill_id)
                .is_some_and(|e| e.compatibility_known && !e.is_support)
    });
    if !has_known_active {
        return BTreeMap::new();
    }
    let mut candidates = Vec::new();
    for gem in by_id.values() {
        if !gem.is_support
            || !gem.compatibility_known
            || !lineage_available(gem, groups, group_index, 1)
        {
            continue;
        }
        let level = usable_support_level(gem, character_level);
        if level == 0 {
            continue;
        }
        let candidate = GemInput {
            skill_id: gem.skill_id.clone(),
            level,
            quality: 0,
            ..Default::default()
        };
        let mut combined = equipped.clone();
        combined.push(candidate.clone());
        if support_set_allowed(&combined, by_id) {
            candidates.push(candidate);
        }
    }
    let probe_groups: Vec<SocketGroupInput> = candidates
        .iter()
        .map(|gem| {
            let mut next = group.clone();
            next.gems.push(gem.clone());
            next.gems.retain(|g| !g.skill_id.is_empty());
            next
        })
        .collect();
    let compatible = judge(&probe_groups);
    candidates
        .into_iter()
        .zip(compatible)
        .filter_map(|(gem, ok)| ok.then(|| (gem.skill_id.clone(), gem)))
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SupportPickerStatus {
    Loading,
    Error,
    Full,
    Unknown,
    Empty,
    Ready,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupportPickerSummary {
    pub status: SupportPickerStatus,
    pub remaining: usize,
    pub partial: bool,
}

pub fn support_picker_status(
    group: &SocketGroupInput,
    catalog: &[SupportMetadata],
    candidates: Option<usize>,
    failed: bool,
) -> SupportPickerSummary {
    let by_id: BTreeMap<&str, &SupportMetadata> =
        catalog.iter().map(|g| (g.skill_id.as_str(), g)).collect();
    let occupied = group
        .gems
        .iter()
        .filter(|gem| {
            by_id
                .get(gem.skill_id.as_str())
                .is_some_and(|e| e.is_support)
        })
        .count();
    let remaining = 5usize.saturating_sub(occupied);
    let partial = group.gems.iter().any(|gem| {
        gem.enabled
            && !by_id
                .get(gem.skill_id.as_str())
                .is_some_and(|e| e.compatibility_known)
    });
    let active = group.gems.iter().any(|gem| {
        gem.enabled
            && by_id
                .get(gem.skill_id.as_str())
                .is_some_and(|e| e.compatibility_known && !e.is_support)
    });
    let status = if remaining == 0 {
        SupportPickerStatus::Full
    } else if failed {
        SupportPickerStatus::Error
    } else if let Some(count) = candidates {
        if !active {
            SupportPickerStatus::Unknown
        } else if count > 0 {
            SupportPickerStatus::Ready
        } else if partial {
            SupportPickerStatus::Unknown
        } else {
            SupportPickerStatus::Empty
        }
    } else {
        SupportPickerStatus::Loading
    };
    SupportPickerSummary {
        status,
        remaining,
        partial,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SupportPlan {
    pub supports: Vec<GemInput>,
    pub variant: VariantInput,
    pub stats: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SupportExclusion {
    pub supports: Vec<GemInput>,
    pub variant: VariantInput,
    pub unsupported: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invalid_stats: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SupportOptimizationResult {
    pub baseline: BTreeMap<String, f64>,
    pub baseline_unsupported: Vec<String>,
    pub plans: Vec<SupportPlan>,
    pub excluded: Vec<SupportExclusion>,
    pub candidates: usize,
    pub evaluated: usize,
    pub unmodeled: usize,
}

fn support_variant_with_index(
    request: &CalculateBuildRequest,
    group_index: usize,
    supports: &[GemInput],
    by_id: &BTreeMap<String, SupportMetadata>,
) -> Result<VariantInput, ApiError> {
    let groups = request.socket_groups.as_deref().unwrap_or(&[]);
    let source = groups.get(group_index);
    let candidate = source
        .and_then(|s| group_with_supports(s, supports, by_id))
        .ok_or_else(|| {
            ApiError::bad_request(
                "The support plan removes the inspected active effect. Select another skill before optimizing.",
            )
        })?;
    let next_groups: Vec<SocketGroupInput> = groups
        .iter()
        .enumerate()
        .map(|(i, g)| {
            if i == group_index {
                candidate.clone()
            } else {
                g.clone()
            }
        })
        .collect();
    Ok(VariantInput {
        socket_groups: Some(next_groups),
        ..Default::default()
    })
}

/// Builds a variant replacing supports in `group_index` while preserving the active effect.
pub fn support_variant(
    request: &CalculateBuildRequest,
    group_index: usize,
    supports: &[GemInput],
    catalog: &[SupportMetadata],
) -> Result<VariantInput, ApiError> {
    let by_id: BTreeMap<String, SupportMetadata> = catalog
        .iter()
        .map(|g| (g.skill_id.clone(), g.clone()))
        .collect();
    support_variant_with_index(request, group_index, supports, &by_id)
}

/// Applies an evaluated support plan onto `groups`, preserving inactive weapon-group metadata.
pub fn apply_support_plan(
    groups: &[SocketGroupInput],
    group_index: usize,
    variant: &VariantInput,
) -> Vec<SocketGroupInput> {
    let Some(candidate) = variant
        .socket_groups
        .as_ref()
        .and_then(|g| g.get(group_index))
    else {
        return groups.to_vec();
    };
    groups
        .iter()
        .enumerate()
        .map(|(idx, group)| {
            if idx == group_index {
                let mut next = group.clone();
                next.gems = candidate.gems.clone();
                next.main_active_skill = candidate.main_active_skill;
                next
            } else {
                group.clone()
            }
        })
        .collect()
}

fn support_set_key(supports: &[GemInput]) -> String {
    let mut parts: Vec<String> = supports
        .iter()
        .map(|gem| {
            let per_effect = if gem.stat_set_indexes.is_empty() {
                String::new()
            } else {
                let entries: Vec<String> = gem
                    .stat_set_indexes
                    .iter()
                    .map(|(effect, idx)| format!("{effect}={idx}"))
                    .collect();
                format!(":{}", entries.join(","))
            };
            format!(
                "{}:{}:{}:{}{per_effect}",
                gem.skill_id,
                gem.level,
                gem.quality,
                gem.stat_set_index.unwrap_or(1)
            )
        })
        .collect();
    parts.sort_unstable();
    parts.join("|")
}

/// Beam-search support optimizer matching `web/src/lib/supportOptimizer.ts::optimizeSupports`.
#[allow(clippy::too_many_arguments)]
pub fn optimize_supports_with_hooks(
    request: &CalculateBuildRequest,
    group_index: usize,
    catalog: &[SupportMetadata],
    capacity: usize,
    objective: &Objective,
    include_lineage: bool,
    excluded_skill_ids: &[String],
    evaluator: &mut impl VariantEvaluator,
    judge: impl FnMut(&[SocketGroupInput]) -> Vec<bool>,
) -> Result<SupportOptimizationResult, ApiError> {
    optimize_supports_inner(
        request,
        group_index,
        catalog,
        None,
        capacity,
        objective,
        include_lineage,
        excluded_skill_ids,
        evaluator,
        judge,
    )
}

/// [`optimize_supports_with_hooks`] with [`BuildData`] so minion-summoning groups
/// include supports targeting their spawned minions' sub-skills.
#[allow(clippy::too_many_arguments)]
pub fn optimize_supports_with_data(
    request: &CalculateBuildRequest,
    group_index: usize,
    catalog: &[SupportMetadata],
    data: &BuildData,
    capacity: usize,
    objective: &Objective,
    include_lineage: bool,
    excluded_skill_ids: &[String],
    evaluator: &mut impl VariantEvaluator,
    judge: impl FnMut(&[SocketGroupInput]) -> Vec<bool>,
) -> Result<SupportOptimizationResult, ApiError> {
    optimize_supports_inner(
        request,
        group_index,
        catalog,
        Some(data),
        capacity,
        objective,
        include_lineage,
        excluded_skill_ids,
        evaluator,
        judge,
    )
}

#[allow(clippy::too_many_arguments)]
fn optimize_supports_inner(
    request: &CalculateBuildRequest,
    group_index: usize,
    catalog: &[SupportMetadata],
    data: Option<&BuildData>,
    capacity: usize,
    objective: &Objective,
    include_lineage: bool,
    excluded_skill_ids: &[String],
    evaluator: &mut impl VariantEvaluator,
    mut judge: impl FnMut(&[SocketGroupInput]) -> Vec<bool>,
) -> Result<SupportOptimizationResult, ApiError> {
    let groups = request.socket_groups.as_deref().unwrap_or(&[]);
    let Some(group) = groups.get(group_index) else {
        return Err(ApiError::bad_request(
            "Select an enabled skill before optimizing supports.",
        ));
    };
    let full_target = is_full_dps_stat(&objective.stat);
    let enabled = if full_target {
        group.full_dps_enabled.unwrap_or(group.enabled)
    } else {
        group.enabled
    };
    if !enabled {
        return Err(ApiError::bad_request(
            "Select an enabled skill before optimizing supports.",
        ));
    }
    let active_weapon_set = request
        .weapon_swap
        .as_ref()
        .map_or(1u8, |swap| swap.active.clamp(1, 3));
    let active_in_set = if let Some(ws) = group.weapon_set {
        ws == active_weapon_set
    } else if let Some(mask) = group.weapon_set_mask {
        mask[usize::from(active_weapon_set - 1)]
    } else {
        true
    };
    if !active_in_set && !(full_target && group.include_in_full_dps) {
        return Err(ApiError::bad_request(format!(
            "Target skill group {group_index} is inactive in weapon set {active_weapon_set}."
        )));
    }
    let capacity = capacity.min(5);
    let level = request
        .character
        .as_ref()
        .and_then(|c| c.level)
        .unwrap_or(1);
    let excluded_ids: BTreeSet<&str> = excluded_skill_ids.iter().map(String::as_str).collect();
    let pool: Vec<SupportMetadata> =
        eligible_supports_inner(group, catalog, data, level, include_lineage)
            .gems
            .into_iter()
            .filter(|gem| {
                !excluded_ids.contains(gem.skill_id.as_str())
                    && lineage_available(gem, groups, group_index, 1)
            })
            .collect();
    let by_id: BTreeMap<String, SupportMetadata> = catalog
        .iter()
        .map(|g| (g.skill_id.clone(), g.clone()))
        .collect();
    let equipped: Vec<GemInput> = group
        .gems
        .iter()
        .filter(|gem| by_id.get(&gem.skill_id).is_some_and(|e| e.is_support))
        .cloned()
        .collect();
    let allowed_ids: BTreeSet<&str> = pool.iter().map(|g| g.skill_id.as_str()).collect();
    let current: Vec<GemInput> = equipped
        .iter()
        .filter(|gem| allowed_ids.contains(gem.skill_id.as_str()))
        .cloned()
        .collect();
    let to_input = |gem: &SupportMetadata| -> GemInput {
        equipped
            .iter()
            .find(|input| input.skill_id == gem.skill_id)
            .cloned()
            .unwrap_or_else(|| GemInput {
                skill_id: gem.skill_id.clone(),
                level: usable_support_level(gem, level),
                quality: 0,
                ..Default::default()
            })
    };

    let collect_stats = objective_collect_stats(objective);
    let identity = evaluator.evaluate(request, &[VariantInput::default()], &collect_stats)?;
    if let Some(err) = identity.results.first().and_then(|r| r.error.as_ref()) {
        return Err(ApiError::from(err.clone()));
    }
    let baseline = identity.baseline;
    if !all_stats_finite(&baseline) {
        return Err(ApiError::from(
            "Support baseline calculation contains non-finite stats".to_owned(),
        ));
    }
    let baseline_unsupported = identity
        .results
        .first()
        .map(|r| r.unsupported.clone())
        .unwrap_or_default();
    let baseline_unsupported_set: BTreeSet<&str> =
        baseline_unsupported.iter().map(String::as_str).collect();

    let mut seen: BTreeSet<String> = BTreeSet::from([support_set_key(&equipped)]);
    let mut rows: Vec<SupportPlan> = Vec::new();
    let mut excluded: Vec<SupportExclusion> = Vec::new();
    let mut evaluated = 0usize;
    let mut unmodeled = 0usize;

    let mut run = |sets: Vec<Vec<GemInput>>,
                   limit: usize,
                   seen: &mut BTreeSet<String>,
                   rows: &mut Vec<SupportPlan>,
                   excluded: &mut Vec<SupportExclusion>,
                   evaluated: &mut usize,
                   unmodeled: &mut usize|
     -> Result<Vec<SupportPlan>, ApiError> {
        let mut proposed = Vec::new();
        for supports in sets {
            let key = support_set_key(&supports);
            if supports.len() > capacity
                || seen.contains(&key)
                || supports
                    .iter()
                    .any(|g| !allowed_ids.contains(g.skill_id.as_str()))
                || supports.iter().any(|input| {
                    by_id
                        .get(&input.skill_id)
                        .is_none_or(|meta| !lineage_available(meta, groups, group_index, 1))
                })
            {
                continue;
            }
            seen.insert(key);
            proposed.push(supports);
        }
        let compatible = support_sets_compatible_with_index(group, &proposed, &by_id, &mut judge);
        let candidates: Vec<Vec<GemInput>> = proposed
            .into_iter()
            .zip(compatible)
            .filter_map(|(s, ok)| ok.then_some(s))
            .take(limit)
            .collect();
        let mut accepted = Vec::new();
        for chunk in candidates.chunks(512) {
            let variants: Vec<VariantInput> = chunk
                .iter()
                .map(|supports| support_variant_with_index(request, group_index, supports, &by_id))
                .collect::<Result<_, _>>()?;
            let batch = evaluator.evaluate(request, &variants, &collect_stats)?;
            *evaluated += chunk.len();
            for row in batch.results {
                let unsupported: Vec<String> = row
                    .unsupported
                    .into_iter()
                    .filter(|line| !baseline_unsupported_set.contains(line.as_str()))
                    .collect();
                let invalid_stats = !all_stats_finite(&row.stats);
                let invalid = row.error.is_some() || invalid_stats;
                if invalid || !unsupported.is_empty() {
                    excluded.push(SupportExclusion {
                        supports: chunk[row.index].clone(),
                        variant: variants[row.index].clone(),
                        unsupported,
                        error: row.error,
                        invalid_stats: invalid_stats.then_some(true),
                    });
                    if !invalid {
                        *unmodeled += 1;
                    }
                    continue;
                }
                let plan = SupportPlan {
                    supports: chunk[row.index].clone(),
                    variant: variants[row.index].clone(),
                    stats: row.stats,
                };
                accepted.push(plan.clone());
                rows.push(plan);
            }
        }
        Ok(accepted)
    };

    run(
        vec![current.clone()],
        usize::MAX,
        &mut seen,
        &mut rows,
        &mut excluded,
        &mut evaluated,
        &mut unmodeled,
    )?;

    let removal_sets: Vec<Vec<GemInput>> = (0..current.len())
        .map(|idx| {
            current
                .iter()
                .enumerate()
                .filter(|&(i, _)| i != idx)
                .map(|(_, g)| g.clone())
                .collect()
        })
        .collect();
    let mut removals = run(
        removal_sets,
        usize::MAX,
        &mut seen,
        &mut rows,
        &mut excluded,
        &mut evaluated,
        &mut unmodeled,
    )?;
    removals.sort_unstable_by(|a, b| {
        compare_objective_stats(&a.stats, &b.stats, objective)
            .then_with(|| support_set_key(&a.supports).cmp(&support_set_key(&b.supports)))
    });
    let weakest_removed = removals
        .first()
        .map(|p| p.supports.clone())
        .unwrap_or_else(|| current[..current.len().min(capacity.saturating_sub(1))].to_vec());

    let replace = |state: &[GemInput], candidate: &SupportMetadata, fallback: &[GemInput]| {
        let without_family: Vec<GemInput> = state
            .iter()
            .filter(|input| {
                by_id
                    .get(&input.skill_id)
                    .is_none_or(|meta| !same_support_family(meta, candidate))
            })
            .cloned()
            .collect();
        let mut retained = if without_family.len() < capacity {
            without_family
        } else {
            fallback.to_vec()
        };
        retained.push(to_input(candidate));
        retained
    };

    let mut initial_sets = Vec::with_capacity(pool.len() * 2);
    for gem in &pool {
        initial_sets.push(vec![to_input(gem)]);
        initial_sets.push(replace(&current, gem, &weakest_removed));
    }
    let mut singles = run(
        initial_sets,
        usize::MAX,
        &mut seen,
        &mut rows,
        &mut excluded,
        &mut evaluated,
        &mut unmodeled,
    )?;
    singles.sort_unstable_by(|a, b| {
        compare_objective_stats(&a.stats, &b.stats, objective)
            .then_with(|| support_set_key(&a.supports).cmp(&support_set_key(&b.supports)))
    });

    let mut shortlist_ids: BTreeSet<String> = singles
        .iter()
        .take(24)
        .flat_map(|plan| plan.supports.iter().map(|g| g.skill_id.clone()))
        .collect();
    for gem in pool
        .iter()
        .filter(|g| g.add_skill_types.as_ref().is_some_and(|t| !t.is_empty()))
        .take(12)
    {
        shortlist_ids.insert(gem.skill_id.clone());
    }
    for gem in &pool {
        if shortlist_ids.len() < 32 {
            shortlist_ids.insert(gem.skill_id.clone());
        }
    }
    let shortlist: Vec<&SupportMetadata> = pool
        .iter()
        .filter(|g| shortlist_ids.contains(&g.skill_id))
        .collect();

    let mut beam: Vec<SupportPlan> = vec![SupportPlan {
        supports: Vec::new(),
        variant: VariantInput::default(),
        stats: baseline.clone(),
    }];
    let mut remaining = REFINEMENT_BUDGET;
    for depth in 1..=capacity {
        if remaining == 0 {
            break;
        }
        let mut proposals = Vec::new();
        for state in &beam {
            for &gem in &shortlist {
                let conflict = state.supports.iter().any(|input| {
                    by_id
                        .get(&input.skill_id)
                        .is_some_and(|meta| same_support_family(meta, gem))
                });
                if !conflict {
                    let mut next = state.supports.clone();
                    next.push(to_input(gem));
                    proposals.push(next);
                }
            }
        }
        let before = evaluated;
        let round = run(
            proposals,
            remaining,
            &mut seen,
            &mut rows,
            &mut excluded,
            &mut evaluated,
            &mut unmodeled,
        )?;
        remaining = remaining.saturating_sub(evaluated - before);
        let mut depth_rows: Vec<SupportPlan> = rows
            .iter()
            .filter(|plan| plan.supports.len() == depth)
            .cloned()
            .collect();
        depth_rows.sort_unstable_by(|a, b| {
            compare_objective_stats(&a.stats, &b.stats, objective)
                .then_with(|| support_set_key(&a.supports).cmp(&support_set_key(&b.supports)))
        });
        depth_rows.truncate(6);
        beam = depth_rows;
        if beam.is_empty() && round.is_empty() {
            break;
        }
    }

    rows.sort_unstable_by(|a, b| {
        compare_objective_stats(&a.stats, &b.stats, objective)
            .then_with(|| support_set_key(&a.supports).cmp(&support_set_key(&b.supports)))
    });
    let mut unique_keys = BTreeSet::new();
    let mut plans = Vec::new();
    for plan in rows {
        if !feasible_of(&plan.stats, objective)
            || !compare_objective_stats(&plan.stats, &baseline, objective).is_lt()
        {
            continue;
        }
        if score_of(&plan.stats, objective) == 0.0 {
            continue;
        }
        if unique_keys.insert(support_set_key(&plan.supports)) {
            plans.push(plan);
            if plans.len() >= 8 {
                break;
            }
        }
    }

    Ok(SupportOptimizationResult {
        baseline,
        baseline_unsupported,
        plans,
        excluded,
        candidates: pool.len(),
        evaluated,
        unmodeled,
    })
}

// ---------------------------------------------------------------------------
// Inline support candidate comparison (ports web/src/lib/supportComparison.ts)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SupportComparisonStatus {
    Gain,
    Flat,
    NoMetric,
    Unmodeled,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SupportCandidateComparison {
    pub skill_id: String,
    pub status: SupportComparisonStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ehp_before: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ehp_after: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ehp_percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mana_before: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mana_after: Option<f64>,
    pub new_unsupported: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SupportComparisonBaseline {
    pub stats: BTreeMap<String, f64>,
    pub unsupported: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CompareSupportsResult {
    pub baseline: SupportComparisonBaseline,
    pub results: BTreeMap<String, SupportCandidateComparison>,
}

pub fn append_support_gem(group: &SocketGroupInput, gem: &GemInput) -> SocketGroupInput {
    let mut next = group.clone();
    next.gems.push(gem.clone());
    next
}

pub fn append_support_variant(
    request: &CalculateBuildRequest,
    group_index: usize,
    gem: &GemInput,
) -> Result<VariantInput, ApiError> {
    let groups = request.socket_groups.as_deref().unwrap_or(&[]);
    if group_index >= groups.len() {
        return Err(ApiError::bad_request("Target skill group not found."));
    }
    Ok(VariantInput {
        socket_groups: Some(
            groups
                .iter()
                .enumerate()
                .map(|(i, g)| {
                    if i == group_index {
                        append_support_gem(g, gem)
                    } else {
                        g.clone()
                    }
                })
                .collect(),
        ),
        ..Default::default()
    })
}

fn finite_opt(val: Option<f64>) -> Option<f64> {
    val.filter(|v| v.is_finite())
}

/// Classifies one candidate comparison row against baseline stats and unsupported lines.
pub fn classify_support_row(
    skill_id: &str,
    baseline: &BTreeMap<String, f64>,
    baseline_unsupported: &BTreeSet<&str>,
    row: Option<&VariantEvalRow>,
    damage_stat: &str,
) -> SupportCandidateComparison {
    let Some(row) = row else {
        return SupportCandidateComparison {
            skill_id: skill_id.to_owned(),
            status: SupportComparisonStatus::Error,
            before: None,
            after: None,
            delta: None,
            percent: None,
            ehp_before: None,
            ehp_after: None,
            ehp_percent: None,
            mana_before: None,
            mana_after: None,
            new_unsupported: Vec::new(),
            error: Some("Missing evaluation result".to_owned()),
        };
    };
    let new_unsupported: Vec<String> = row
        .unsupported
        .iter()
        .filter(|line| !baseline_unsupported.contains(line.as_str()))
        .cloned()
        .collect();
    let raw_before = baseline.get(damage_stat).copied();
    let raw_after = row.stats.get(damage_stat).copied();
    let ehp_before = finite_opt(baseline.get("TotalEHP").copied());
    let ehp_after = finite_opt(row.stats.get("TotalEHP").copied());
    let ehp_percent = match (ehp_before, ehp_after) {
        (Some(b), Some(a)) if b > 0.0 => Some(((a - b) / b) * 100.0),
        _ => None,
    };
    let mana_before = finite_opt(baseline.get("ManaCost").copied());
    let mana_after = finite_opt(row.stats.get("ManaCost").copied());

    if let Some(error) = &row.error {
        return SupportCandidateComparison {
            skill_id: skill_id.to_owned(),
            status: SupportComparisonStatus::Error,
            before: None,
            after: None,
            delta: None,
            percent: None,
            ehp_before,
            ehp_after,
            ehp_percent,
            mana_before,
            mana_after,
            new_unsupported,
            error: Some(error.clone()),
        };
    }
    if raw_before.is_some_and(|v| !v.is_finite()) || raw_after.is_some_and(|v| !v.is_finite()) {
        return SupportCandidateComparison {
            skill_id: skill_id.to_owned(),
            status: SupportComparisonStatus::Error,
            before: None,
            after: None,
            delta: None,
            percent: None,
            ehp_before,
            ehp_after,
            ehp_percent,
            mana_before,
            mana_after,
            new_unsupported,
            error: None,
        };
    }
    let (Some(before), Some(after)) = (raw_before, raw_after) else {
        return SupportCandidateComparison {
            skill_id: skill_id.to_owned(),
            status: if !new_unsupported.is_empty() {
                SupportComparisonStatus::Unmodeled
            } else {
                SupportComparisonStatus::NoMetric
            },
            before: raw_before,
            after: raw_after,
            delta: None,
            percent: None,
            ehp_before,
            ehp_after,
            ehp_percent,
            mana_before,
            mana_after,
            new_unsupported,
            error: None,
        };
    };
    if before <= 0.0 && after <= 0.0 {
        return SupportCandidateComparison {
            skill_id: skill_id.to_owned(),
            status: if !new_unsupported.is_empty() {
                SupportComparisonStatus::Unmodeled
            } else {
                SupportComparisonStatus::NoMetric
            },
            before: Some(before),
            after: Some(after),
            delta: None,
            percent: None,
            ehp_before,
            ehp_after,
            ehp_percent,
            mana_before,
            mana_after,
            new_unsupported,
            error: None,
        };
    }
    let delta = after - before;
    let percent = (before > 0.0).then_some((delta / before) * 100.0);
    if delta.abs() <= DELTA_EPSILON {
        return SupportCandidateComparison {
            skill_id: skill_id.to_owned(),
            status: if !new_unsupported.is_empty() {
                SupportComparisonStatus::Unmodeled
            } else {
                SupportComparisonStatus::Flat
            },
            before: Some(before),
            after: Some(after),
            delta: Some(0.0),
            percent: (before > 0.0).then_some(0.0),
            ehp_before,
            ehp_after,
            ehp_percent,
            mana_before,
            mana_after,
            new_unsupported,
            error: None,
        };
    }
    SupportCandidateComparison {
        skill_id: skill_id.to_owned(),
        status: SupportComparisonStatus::Gain,
        before: Some(before),
        after: Some(after),
        delta: Some(delta),
        percent,
        ehp_before,
        ehp_after,
        ehp_percent,
        mana_before,
        mana_after,
        new_unsupported,
        error: None,
    }
}

/// Evaluates up to `VISIBLE_COMPARE_CAP` support candidates by appending each at the end
/// of `group_index`, separating baseline diagnostics via an identity probe when needed.
pub fn compare_support_candidates(
    request: &CalculateBuildRequest,
    group_index: usize,
    skill_ids: &[String],
    candidate_gems: &BTreeMap<String, GemInput>,
    damage_stat: &str,
    baseline: Option<SupportComparisonBaseline>,
    evaluator: &mut impl VariantEvaluator,
) -> Result<CompareSupportsResult, ApiError> {
    let mut seen = BTreeSet::new();
    let mut candidates = Vec::new();
    for id in skill_ids {
        if seen.insert(id.as_str())
            && let Some(gem) = candidate_gems.get(id)
        {
            candidates.push(gem.clone());
            if candidates.len() >= VISIBLE_COMPARE_CAP {
                break;
            }
        }
    }
    let baseline =
        baseline.filter(|b| !is_full_dps_stat(damage_stat) || b.stats.contains_key(damage_stat));
    let needs_identity = baseline.is_none();
    let mut variants = Vec::with_capacity(candidates.len() + usize::from(needs_identity));
    if needs_identity {
        variants.push(VariantInput::default());
    }
    for gem in &candidates {
        variants.push(append_support_variant(request, group_index, gem)?);
    }
    if variants.is_empty() {
        return Ok(CompareSupportsResult {
            baseline: baseline.unwrap_or_default(),
            results: BTreeMap::new(),
        });
    }
    let mut stat_list = vec![damage_stat];
    if damage_stat != "TotalEHP" {
        stat_list.push("TotalEHP");
    }
    if damage_stat != "ManaCost" {
        stat_list.push("ManaCost");
    }
    let response = evaluator.evaluate(request, &variants, &stat_list)?;
    let resolved_baseline = if let Some(b) = baseline {
        b
    } else {
        let identity_row = response.results.iter().find(|r| r.index == 0);
        if let Some(err) = identity_row.and_then(|r| r.error.as_ref()) {
            return Err(ApiError::from(err.clone()));
        }
        SupportComparisonBaseline {
            stats: response.baseline,
            unsupported: identity_row
                .map(|r| r.unsupported.clone())
                .unwrap_or_default(),
        }
    };
    let baseline_unsup_set: BTreeSet<&str> = resolved_baseline
        .unsupported
        .iter()
        .map(String::as_str)
        .collect();
    let offset = usize::from(needs_identity);
    let rows_by_index: BTreeMap<usize, &VariantEvalRow> =
        response.results.iter().map(|r| (r.index, r)).collect();
    let mut results = BTreeMap::new();
    for (idx, gem) in candidates.iter().enumerate() {
        let row = rows_by_index.get(&(idx + offset)).copied();
        results.insert(
            gem.skill_id.clone(),
            classify_support_row(
                &gem.skill_id,
                &resolved_baseline.stats,
                &baseline_unsup_set,
                row,
                damage_stat,
            ),
        );
    }
    Ok(CompareSupportsResult {
        baseline: resolved_baseline,
        results,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::planner::objective::VariantEvalBatch;

    fn sup(id: &str) -> SupportMetadata {
        SupportMetadata {
            skill_id: id.into(),
            name: id.into(),
            family: id.into(),
            is_support: true,
            is_lineage: false,
            max_level: 1,
            level_requirements: Some(vec![0]),
            skill_types: None,
            require_skill_types: Some(vec!["Spell".into()]),
            exclude_skill_types: Some(Vec::new()),
            add_skill_types: Some(Vec::new()),
            support_gems_only: false,
            cannot_be_supported: false,
            compatibility_known: true,
            families: None,
            active_effect_ids: Vec::new(),
        }
    }

    fn active(id: &str) -> SupportMetadata {
        SupportMetadata {
            skill_id: id.into(),
            name: id.into(),
            family: id.into(),
            is_support: false,
            max_level: 20,
            skill_types: Some(vec!["Spell".into(), "Projectile".into()]),
            compatibility_known: true,
            active_effect_ids: vec![id.into()],
            ..Default::default()
        }
    }

    fn gem_in(id: &str) -> GemInput {
        GemInput {
            skill_id: id.into(),
            level: 1,
            quality: 0,
            ..Default::default()
        }
    }

    fn group(ids: &[&str]) -> SocketGroupInput {
        let mut gems = vec![gem_in("Fireball")];
        gems.extend(ids.iter().map(|id| gem_in(id)));
        SocketGroupInput {
            enabled: true,
            gems,
            ..Default::default()
        }
    }

    struct SynEval<F> {
        score: F,
        unsupported_id: Option<&'static str>,
    }

    impl<F: Fn(&[String]) -> f64> VariantEvaluator for SynEval<F> {
        fn evaluate(
            &mut self,
            request: &CalculateBuildRequest,
            variants: &[VariantInput],
            _stats: &[&str],
        ) -> Result<VariantEvalBatch, ApiError> {
            let measure = |groups: Option<&[SocketGroupInput]>| {
                let ids: Vec<String> = groups
                    .and_then(|g| g.first())
                    .map(|g| g.gems.iter().skip(1).map(|x| x.skill_id.clone()).collect())
                    .unwrap_or_default();
                let ehp = if ids.iter().any(|id| id == "Fragile") {
                    50.0
                } else {
                    1000.0
                };
                BTreeMap::from([
                    ("TotalDPS".into(), (self.score)(&ids)),
                    ("TotalEHP".into(), ehp),
                ])
            };
            let baseline = measure(request.socket_groups.as_deref());
            let results = variants
                .iter()
                .enumerate()
                .map(|(index, variant)| {
                    let groups = variant
                        .socket_groups
                        .as_deref()
                        .or(request.socket_groups.as_deref());
                    let mut unsupported = vec!["Existing unmodeled Guard".to_owned()];
                    if let Some(u) = self.unsupported_id
                        && groups
                            .and_then(|g| g.first())
                            .is_some_and(|g| g.gems.iter().any(|x| x.skill_id == u))
                    {
                        unsupported.push("Unmodeled candidate effect".to_owned());
                    }
                    VariantEvalRow {
                        index,
                        label: None,
                        stats: measure(groups),
                        error: None,
                        unsupported,
                    }
                })
                .collect();
            Ok(VariantEvalBatch { baseline, results })
        }
    }

    #[test]
    fn support_optimizer_finds_synergy_pair_and_preserves_active_selection() {
        let catalog = vec![
            active("Fireball"),
            sup("A"),
            sup("B"),
            sup("Greedy"),
            sup("Weak"),
        ];
        let request = CalculateBuildRequest {
            character: Some(crate::api::request::CharacterOverride {
                level: Some(80),
                ..Default::default()
            }),
            socket_groups: Some(vec![group(&[])]),
            ..Default::default()
        };
        let mut eval = SynEval {
            score: |ids: &[String]| {
                100.0
                    + if ids.iter().any(|x| x == "A") && ids.iter().any(|x| x == "B") {
                        200.0
                    } else {
                        0.0
                    }
                    + if ids.iter().any(|x| x == "Greedy") {
                        80.0
                    } else {
                        0.0
                    }
            },
            unsupported_id: None,
        };
        let res = optimize_supports_with_hooks(
            &request,
            0,
            &catalog,
            2,
            &Objective::default(),
            true,
            &[],
            &mut eval,
            |gs| vec![true; gs.len()],
        )
        .unwrap();
        let mut best_ids: Vec<String> = res.plans[0]
            .supports
            .iter()
            .map(|g| g.skill_id.clone())
            .collect();
        best_ids.sort();
        assert_eq!(best_ids, vec!["A", "B"]);
        assert_eq!(res.plans[0].stats["TotalDPS"], 300.0);

        // Preserve active effect across reordering (supportOptimizer.test.ts:120-135)
        let mut hex = sup("Hex");
        hex.active_effect_ids = vec!["DoomBlast".into()];
        let sel_catalog = vec![active("Fireball"), hex, sup("New")];
        let original = SocketGroupInput {
            enabled: true,
            weapon_set: Some(2),
            main_active_skill: Some(2),
            gems: vec![gem_in("Fireball"), gem_in("Hex"), gem_in("Fireball")],
            ..Default::default()
        };
        let req2 = CalculateBuildRequest {
            socket_groups: Some(vec![original.clone()]),
            ..Default::default()
        };
        let var = support_variant(&req2, 0, &[gem_in("New"), gem_in("Hex")], &sel_catalog).unwrap();
        assert_eq!(
            var.socket_groups.as_ref().unwrap()[0].main_active_skill,
            Some(3)
        );
        assert!(support_variant(&req2, 0, &[gem_in("New")], &sel_catalog).is_err());

        let mut dup = original;
        dup.main_active_skill = Some(3);
        let dup_var = support_variant(
            &CalculateBuildRequest {
                socket_groups: Some(vec![dup]),
                ..Default::default()
            },
            0,
            &[gem_in("New")],
            &sel_catalog,
        )
        .unwrap();
        assert_eq!(
            dup_var.socket_groups.as_ref().unwrap()[0].main_active_skill,
            Some(2)
        );
    }

    #[test]
    fn lineage_and_family_exclusions_and_unmodeled_filtering() {
        let mut lineage = sup("Lineage");
        lineage.is_lineage = true;
        let groups = vec![
            group(&[]),
            SocketGroupInput {
                enabled: false,
                weapon_set: Some(2),
                ..group(&["Lineage"])
            },
        ];
        assert!(!lineage_available(&lineage, &groups, 0, 1));
        assert!(lineage_available(&lineage, &groups, 1, 1));
        assert!(lineage_available(&lineage, &groups, 0, 2));

        let catalog = vec![
            active("Fireball"),
            sup("Old"),
            sup("New"),
            sup("Unmodeled"),
            sup("Fragile"),
        ];
        let request = CalculateBuildRequest {
            character: Some(crate::api::request::CharacterOverride {
                level: Some(50),
                ..Default::default()
            }),
            socket_groups: Some(vec![group(&["Old"])]),
            ..Default::default()
        };
        let obj = Objective {
            stat: "TotalDPS".into(),
            constraints: vec![crate::planner::objective::StatConstraint {
                stat: "TotalEHP".into(),
                min: Some(1000.0),
                max: None,
            }],
            ..Default::default()
        };
        let mut eval = SynEval {
            score: |ids: &[String]| {
                if ids.iter().any(|x| x == "Unmodeled") {
                    1000.0
                } else if ids.iter().any(|x| x == "Fragile") {
                    900.0
                } else if ids.iter().any(|x| x == "New") {
                    200.0
                } else {
                    100.0
                }
            },
            unsupported_id: Some("Unmodeled"),
        };
        let res = optimize_supports_with_hooks(
            &request,
            0,
            &catalog,
            1,
            &obj,
            true,
            &[],
            &mut eval,
            |gs| vec![true; gs.len()],
        )
        .unwrap();
        assert_eq!(res.plans[0].supports[0].skill_id, "New");
        assert!(res.unmodeled > 0);
        assert!(res.plans.iter().all(|p| {
            p.supports
                .iter()
                .all(|g| g.skill_id != "Unmodeled" && g.skill_id != "Fragile")
        }));
    }
}
