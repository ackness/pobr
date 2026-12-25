//! Multi-dimensional build ablation (`node`, `gem`, `item`, `affix`, `config`, `all`)
//! with optional pairwise super-additive synergy analysis (`--pairs K`).
//!
//! Purely in-memory copy-on-write evaluation: never mutates files or shared state.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde_json::Value;

use crate::BuildData;
use crate::api::ApiError;
use crate::api::request::{
    CalculateBuildRequest, apply_request_overrides_with, calculate_build_with_full_dps,
    import_build_from_request_with_classes, orchestrator_options_with,
};
use crate::planner::passive::{build_passive_graph, connected_allocation};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AblateKind {
    All,
    Node,
    Gem,
    Item,
    Affix,
    Config,
}

#[derive(Debug, Clone)]
pub struct AblateOptions {
    pub kind: AblateKind,
    /// Target metric (`dps`, `ehp`, `life`, or canonical display stat ID).
    pub metric: String,
    /// Optional equipment slot filter when `kind == Affix` (e.g. `weapon1`, `ring1`).
    pub equip_slot: Option<String>,
    /// Maximum ranked entries returned (0 = all).
    pub top: usize,
    /// Pairwise synergy pool size (0 = disabled; e.g. 5 tests top-5 choose 2 = 10 pairs).
    pub pairs: usize,
    /// Safety cap on single-candidate evaluations.
    pub max_singles: usize,
}

impl Default for AblateOptions {
    fn default() -> Self {
        Self {
            kind: AblateKind::All,
            metric: "dps".to_string(),
            equip_slot: None,
            top: 15,
            pairs: 0,
            max_singles: 60,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct AblateEntry {
    pub kind: &'static str,
    pub id: String,
    pub label: String,
    pub baseline: f64,
    pub after: f64,
    /// Positive = removing this element hurts the metric; negative = removing helps.
    pub loss: f64,
    pub loss_pct: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orphaned_nodes: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AblatePairEntry {
    pub a_id: String,
    pub a_label: String,
    pub b_id: String,
    pub b_label: String,
    pub loss_a: f64,
    pub loss_b: f64,
    pub pair_loss: f64,
    /// `pair_loss - (loss_a + loss_b)`: positive = super-additive synergy; negative = redundant/overlap.
    pub interaction: f64,
    pub interaction_pct: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct AblateReport {
    pub metric: String,
    pub baseline: f64,
    pub total_candidates: usize,
    pub evaluated_singles: usize,
    pub skipped_candidates: usize,
    pub complete: bool,
    pub entries: Vec<AblateEntry>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pairs: Vec<AblatePairEntry>,
}

#[derive(Clone)]
enum AblateMutation {
    RemoveNode { dropped_nodes: Vec<u32> },
    DisableGem { group_idx: usize, gem_idx: usize },
    UnequipSlot { slot: String },
    RemoveAffixLine { slot: String, line_idx: usize },
    ClearConfig { key: String },
}

struct AblateCandidate {
    kind: &'static str,
    id: String,
    label: String,
    orphaned_nodes: Option<usize>,
    mutation: AblateMutation,
}

fn eval_metric(
    req: &CalculateBuildRequest,
    data: &BuildData,
    metric_key: &str,
    want_full_dps: bool,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<f64, ApiError> {
    let (mut build, _) = import_build_from_request_with_classes(req, &data.passive_classes)?;
    let _ = apply_request_overrides_with(&mut build, req, data, localize)?;
    let opts = orchestrator_options_with(req, localize)?;
    let calc = calculate_build_with_full_dps(
        &build,
        data,
        &opts,
        want_full_dps,
        req.socket_groups.as_deref(),
        None,
    )
    .map_err(|e| format!("ablate calculate: {e}"))?;
    let stats = crate::extract_display_values(calc.session.output());
    let map: BTreeMap<&str, f64> = stats
        .iter()
        .filter_map(|s| s.value.is_finite().then_some((s.id.as_str(), s.value)))
        .collect();
    if metric_key == "FullDPS"
        && let Some(full) = calc.session.output().full_dps.as_ref()
    {
        return Ok(full.dps);
    }
    Ok(map.get(metric_key).copied().unwrap_or(0.0))
}

fn resolve_metric_key(
    raw: &str,
    baseline_req: &CalculateBuildRequest,
    data: &BuildData,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<(String, bool, f64), ApiError> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    match lower.as_str() {
        "" | "dps" => {
            if baseline_req.full_dps {
                let v = eval_metric(baseline_req, data, "FullDPS", true, localize)?;
                if v > 0.0 {
                    return Ok(("FullDPS".to_string(), true, v));
                }
            }
            for cand in ["CombinedDPS", "TotalDPS", "TotalDotDPS"] {
                let v = eval_metric(baseline_req, data, cand, false, localize)?;
                if v > 0.0 {
                    return Ok((cand.to_string(), false, v));
                }
            }
            Ok(("CombinedDPS".to_string(), false, 0.0))
        }
        "ehp" => {
            let v = eval_metric(baseline_req, data, "TotalEHP", false, localize)?;
            Ok(("TotalEHP".to_string(), false, v))
        }
        "life" => {
            let v = eval_metric(baseline_req, data, "Life", false, localize)?;
            Ok(("Life".to_string(), false, v))
        }
        "es" | "energyshield" => {
            let v = eval_metric(baseline_req, data, "EnergyShield", false, localize)?;
            Ok(("EnergyShield".to_string(), false, v))
        }
        _ => {
            let want_full = trimmed == "FullDPS" || baseline_req.full_dps;
            let v = eval_metric(baseline_req, data, trimmed, want_full, localize)?;
            Ok((trimmed.to_string(), want_full, v))
        }
    }
}

fn apply_mutation(req: &mut CalculateBuildRequest, m: &AblateMutation) {
    match m {
        AblateMutation::RemoveNode { dropped_nodes, .. } => {
            let drop_set: BTreeSet<u32> = dropped_nodes.iter().copied().collect();
            if let Some(nodes) = req.allocated_nodes.as_mut() {
                nodes.retain(|id| !drop_set.contains(id));
            }
        }
        AblateMutation::DisableGem { group_idx, gem_idx } => {
            if let Some(groups) = req.socket_groups.as_mut()
                && let Some(group) = groups.get_mut(*group_idx)
                && let Some(gem) = group.gems.get_mut(*gem_idx)
            {
                gem.enabled = false;
            }
        }
        AblateMutation::UnequipSlot { slot } => {
            if let Some(items) = req.items.as_mut() {
                items.retain(|it| !it.slot.eq_ignore_ascii_case(slot));
            }
        }
        AblateMutation::RemoveAffixLine { slot, line_idx } => {
            if let Some(items) = req.items.as_mut()
                && let Some(item) = items
                    .iter_mut()
                    .find(|it| it.slot.eq_ignore_ascii_case(slot))
            {
                let lines: Vec<&str> = item.text.lines().collect();
                if *line_idx < lines.len() {
                    let rebuilt: Vec<&str> = lines
                        .into_iter()
                        .enumerate()
                        .filter_map(|(idx, l)| (idx != *line_idx).then_some(l))
                        .collect();
                    item.text = rebuilt.join("\n");
                }
            }
        }
        AblateMutation::ClearConfig { key } => {
            req.config_inputs.insert(key.clone(), Value::Bool(false));
        }
    }
}

fn is_header_or_meta_item_line(line: &str) -> bool {
    let t = line.trim();
    t.is_empty()
        || t.starts_with("Rarity:")
        || t.starts_with("Item Class:")
        || t.starts_with("--------")
        || t.starts_with("Item Level:")
        || t.starts_with("Quality:")
        || t.starts_with("Sockets:")
        || t.starts_with("Implicits:")
        || t.starts_with("LevelReq:")
        || t.starts_with("Unique ID:")
        || t.starts_with("Armour")
        || t.starts_with("Evasion")
        || t.starts_with("Energy Shield")
        || t.starts_with("Physical Damage:")
        || t.starts_with("Elemental Damage:")
        || t.starts_with("Critical Strike")
        || t.starts_with("Attacks per Second:")
        || t.starts_with("Prefix:")
        || t.starts_with("Suffix:")
        || t.starts_with("Crafted:")
        || t.starts_with("Variant:")
        || t.starts_with("Selected Variant:")
        || t.starts_with("Rune:")
        || t == "Corrupted"
        || t == "Mirrored"
}

fn collect_candidates(
    req: &CalculateBuildRequest,
    data: &BuildData,
    opts: &AblateOptions,
) -> Vec<AblateCandidate> {
    let mut out = Vec::new();
    let include = |k: AblateKind| opts.kind == AblateKind::All || opts.kind == k;

    // 1. Items
    if include(AblateKind::Item)
        && let Some(items) = req.items.as_ref()
    {
        for item in items {
            let label = item
                .text
                .lines()
                .map(str::trim)
                .filter(|l| {
                    !l.is_empty() && !l.starts_with("Rarity:") && !l.starts_with("Item Class:")
                })
                .take(2)
                .collect::<Vec<_>>()
                .join(" — ");
            out.push(AblateCandidate {
                kind: "item",
                id: format!("item:{}", item.slot),
                label: if label.is_empty() {
                    item.slot.clone()
                } else {
                    format!("{}: {label}", item.slot)
                },
                orphaned_nodes: None,
                mutation: AblateMutation::UnequipSlot {
                    slot: item.slot.clone(),
                },
            });
        }
    }

    // 2. Gems (main socket group, or all enabled groups)
    if include(AblateKind::Gem)
        && let Some(groups) = req.socket_groups.as_ref()
    {
        let main_idx = req.main_socket_group.unwrap_or(0);
        for (gi, group) in groups.iter().enumerate() {
            if !group.enabled {
                continue;
            }
            if opts.kind == AblateKind::All && gi != main_idx && !group.include_in_full_dps {
                continue;
            }
            for (gemi, gem) in group.gems.iter().enumerate() {
                if !gem.enabled || gem.skill_id.is_empty() {
                    continue;
                }
                let is_support = data
                    .granted_effects
                    .get(&gem.skill_id)
                    .is_some_and(|e| e.is_support);
                // Avoid disabling the primary active skill when ablating main group unless explicitly gem-only.
                if gi == main_idx && gemi == 0 && !is_support && opts.kind == AblateKind::All {
                    continue;
                }
                let name = gem
                    .name_spec
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .or_else(|| {
                        data.granted_effects
                            .get(&gem.skill_id)
                            .and_then(|e| e.displayed_name.as_deref())
                    })
                    .unwrap_or(&gem.skill_id);
                out.push(AblateCandidate {
                    kind: "gem",
                    id: format!("gem:{gi}:{gemi}"),
                    label: format!("G{gi}[{gemi}] {name} ({}/{})", gem.level, gem.quality),
                    orphaned_nodes: None,
                    mutation: AblateMutation::DisableGem {
                        group_idx: gi,
                        gem_idx: gemi,
                    },
                });
            }
        }
    }

    // 3. Notable / Keystone passive nodes (with connectivity orphan tracking)
    if include(AblateKind::Node)
        && let Some(alloc) = req.allocated_nodes.as_ref()
        && !alloc.is_empty()
    {
        let graph = build_passive_graph(data.passive_nodes.values());
        let allocated_set: BTreeSet<u32> = alloc.iter().copied().collect();
        let class_name = req.character.as_ref().and_then(|c| c.class_name.as_deref());
        let class_start_ids: BTreeSet<u32> = data
            .passive_nodes
            .values()
            .filter(|n| {
                n.stats.is_empty()
                    && n.name.as_deref().is_some_and(|nm| {
                        data.passive_classes
                            .iter()
                            .any(|c| c.name.eq_ignore_ascii_case(nm))
                    })
            })
            .map(|n| n.skill)
            .collect();
        let root = class_name.and_then(|cls| {
            data.passive_nodes
                .values()
                .find(|n| {
                    n.stats.is_empty()
                        && n.name
                            .as_deref()
                            .is_some_and(|nm| nm.eq_ignore_ascii_case(cls))
                })
                .map(|n| n.skill)
        });
        for &node_id in alloc {
            let Some(node) = data.passive_nodes.get(&node_id) else {
                continue;
            };
            if class_start_ids.contains(&node_id)
                || node.kind == pobr_data::catalog::PassiveNodeKind::AscendancyStart
            {
                continue;
            }
            // In `All` mode focus on Notables & Keystones; in `Node` mode include notable/keystone/jewel first.
            let is_high_signal = matches!(
                node.kind,
                pobr_data::catalog::PassiveNodeKind::Notable
                    | pobr_data::catalog::PassiveNodeKind::Keystone
                    | pobr_data::catalog::PassiveNodeKind::JewelSocket
            );
            if opts.kind == AblateKind::All && !is_high_signal {
                continue;
            }
            let mut rem = allocated_set.clone();
            rem.remove(&node_id);
            let dropped: Vec<u32> = if let Some(r) = root {
                let kept = connected_allocation(&graph, &rem, Some(r), &[]);
                allocated_set
                    .iter()
                    .copied()
                    .filter(|id| !kept.contains(id))
                    .collect()
            } else {
                vec![node_id]
            };
            let orphaned = dropped.len().saturating_sub(1);
            let name = node.name.as_deref().unwrap_or("<unnamed>");
            out.push(AblateCandidate {
                kind: "node",
                id: format!("node:{node_id}"),
                label: format!("{name} (#{node_id})"),
                orphaned_nodes: Some(orphaned),
                mutation: AblateMutation::RemoveNode {
                    dropped_nodes: if dropped.is_empty() {
                        vec![node_id]
                    } else {
                        dropped
                    },
                },
            });
        }
    }

    // 4. Individual item affix lines
    if opts.kind == AblateKind::Affix
        && let Some(items) = req.items.as_ref()
    {
        for item in items {
            if let Some(filter) = opts.equip_slot.as_deref()
                && !item.slot.eq_ignore_ascii_case(filter)
            {
                continue;
            }
            let mut seen_header_lines = 0usize;
            for (idx, line) in item.text.lines().enumerate() {
                if is_header_or_meta_item_line(line) {
                    continue;
                }
                seen_header_lines += 1;
                // Skip item name & base name (typically first 1-2 non-meta lines before Implicits/----)
                if seen_header_lines <= 2
                    && !line
                        .chars()
                        .any(|c| c.is_ascii_digit() || c == '+' || c == '%')
                {
                    continue;
                }
                out.push(AblateCandidate {
                    kind: "affix",
                    id: format!("affix:{}:{idx}", item.slot),
                    label: format!("[{}] {}", item.slot, line.trim()),
                    orphaned_nodes: None,
                    mutation: AblateMutation::RemoveAffixLine {
                        slot: item.slot.clone(),
                        line_idx: idx,
                    },
                });
            }
        }
    }

    // 5. Active boolean/numeric config toggles
    if include(AblateKind::Config) {
        for (key, val) in &req.config_inputs {
            let active = match val {
                Value::Bool(true) => true,
                Value::Number(n) => n.as_f64().is_some_and(|v| v > 0.0),
                _ => false,
            };
            if !active {
                continue;
            }
            out.push(AblateCandidate {
                kind: "config",
                id: format!("config:{key}"),
                label: format!("{key}={val}"),
                orphaned_nodes: None,
                mutation: AblateMutation::ClearConfig { key: key.clone() },
            });
        }
    }

    out
}

/// Evaluates marginal removal loss for every candidate and optional pairwise synergies.
pub fn ablate_build(
    req: &CalculateBuildRequest,
    data: &BuildData,
    opts: &AblateOptions,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<AblateReport, ApiError> {
    let (metric_key, want_full_dps, baseline) =
        resolve_metric_key(&opts.metric, req, data, localize)?;
    let mut candidates = collect_candidates(req, data, opts);
    let total_candidates = candidates.len();
    let max_singles = if opts.max_singles == 0 {
        total_candidates
    } else {
        opts.max_singles
    };
    let truncated = candidates.len() > max_singles;
    if truncated {
        candidates.truncate(max_singles);
    }

    let mut evaluated: Vec<(AblateEntry, AblateMutation)> = Vec::with_capacity(candidates.len());
    let mut skipped = total_candidates.saturating_sub(candidates.len());

    for cand in candidates {
        let mut trial = req.clone();
        apply_mutation(&mut trial, &cand.mutation);
        match eval_metric(&trial, data, &metric_key, want_full_dps, localize) {
            Ok(after) => {
                let loss = baseline - after;
                let loss_pct = if baseline.abs() > 1e-9 {
                    (loss / baseline) * 100.0
                } else {
                    0.0
                };
                evaluated.push((
                    AblateEntry {
                        kind: cand.kind,
                        id: cand.id,
                        label: cand.label,
                        baseline,
                        after,
                        loss,
                        loss_pct,
                        orphaned_nodes: cand.orphaned_nodes,
                    },
                    cand.mutation,
                ));
            }
            Err(_) => {
                skipped += 1;
            }
        }
    }

    evaluated.sort_by(|a, b| {
        b.0.loss
            .total_cmp(&a.0.loss)
            .then_with(|| a.0.id.cmp(&b.0.id))
    });

    // Optional pairwise synergy analysis on top-K single contributors
    let mut pairs = Vec::new();
    let pair_pool = opts.pairs.min(evaluated.len()).min(10);
    if pair_pool >= 2 {
        for i in 0..pair_pool {
            for j in (i + 1)..pair_pool {
                let mut trial = req.clone();
                apply_mutation(&mut trial, &evaluated[i].1);
                apply_mutation(&mut trial, &evaluated[j].1);
                if let Ok(after_both) =
                    eval_metric(&trial, data, &metric_key, want_full_dps, localize)
                {
                    let pair_loss = baseline - after_both;
                    let loss_a = evaluated[i].0.loss;
                    let loss_b = evaluated[j].0.loss;
                    let interaction = pair_loss - (loss_a + loss_b);
                    let interaction_pct = if baseline.abs() > 1e-9 {
                        (interaction / baseline) * 100.0
                    } else {
                        0.0
                    };
                    pairs.push(AblatePairEntry {
                        a_id: evaluated[i].0.id.clone(),
                        a_label: evaluated[i].0.label.clone(),
                        b_id: evaluated[j].0.id.clone(),
                        b_label: evaluated[j].0.label.clone(),
                        loss_a,
                        loss_b,
                        pair_loss,
                        interaction,
                        interaction_pct,
                    });
                }
            }
        }
        pairs.sort_by(|a, b| {
            b.interaction
                .abs()
                .total_cmp(&a.interaction.abs())
                .then_with(|| a.a_id.cmp(&b.a_id))
        });
    }

    let evaluated_singles = evaluated.len();
    let mut entries: Vec<AblateEntry> = evaluated.into_iter().map(|(e, _)| e).collect();
    if opts.top > 0 && entries.len() > opts.top {
        entries.truncate(opts.top);
    }

    Ok(AblateReport {
        metric: metric_key,
        baseline,
        total_candidates,
        evaluated_singles,
        skipped_candidates: skipped,
        complete: skipped == 0,
        entries,
        pairs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::request::{CharacterOverride, SlotItemInput};

    #[test]
    fn ablate_items_and_affixes_measures_life_loss() {
        let data = crate::synthetic_build_data();
        let req = CalculateBuildRequest {
            character: Some(CharacterOverride {
                level: Some(80),
                class_name: Some("Ranger".to_string()),
                ascendancy_name: None,
            }),
            items: Some(vec![SlotItemInput {
                slot: "ring1".to_string(),
                text: "Rarity: RARE\nTest Band\nIron Ring\nImplicits: 0\n+80 to maximum Life\n+30% to Fire Resistance".to_string(),
            }]),
            ..Default::default()
        };
        let report = ablate_build(
            &req,
            &data,
            &AblateOptions {
                kind: AblateKind::Item,
                metric: "life".to_string(),
                ..Default::default()
            },
            |s| s.to_string(),
        )
        .unwrap();
        assert!(report.complete);
        assert_eq!(report.entries.len(), 1);
        assert!(
            report.entries[0].loss >= 79.0,
            "removing +80 life ring must lose ~80 life, got {}",
            report.entries[0].loss
        );
    }
}
