//! High-value deterministic PoE2 solvers and passive-tree planning helpers:
//! - [`solve_fix_gaps`] — zero-buy multi-stage solver for elemental overcap
//!   (never equalizing), chaos floor (CI-aware), and attribute deficits via
//!   attribute travel swaps, overwriteable rune swaps, and shortest passive nodes.
//! - [`solve_spirit`] — weapon-set Spirit audit + persistent gem combination ranker.
//! - [`solve_runes`] — slot rune/soul-core/idol ranker enforcing build-wide
//!   `limit=1` / `limit_id="AncientAugment"`, `socket_bound` preservation, and
//!   Shaman-only `Bonded:` gating.
//! - [`solve_instill`] — real-engine amulet `Allocates <Notable>` ranking.
//! - [`tree_prune`], [`tree_steiner`], [`tree_radius_jewels`], [`tree_plan`] —
//!   passive-tree refund safety, Steiner routing, jewel radius scanner, and
//!   composite upgrade plan.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use pobr_data::build_config::CustomModifierBlock;
use pobr_data::catalog::{PassiveNodeDef, PassiveNodeKind};
use pobr_gamedata::GameData;
use pobr_item::{ItemDraft, LineBucket, ModLineDraft};
use serde::Serialize;

use super::passive::{
    PassiveGraph, allocation_routes, build_passive_graph, connected_allocation,
    passive_planning_context, refundable_branches,
};
use crate::api::ApiError;
use crate::api::request::{
    CalculateBuildRequest, SlotItemInput, apply_request_overrides_with,
    calculate_build_with_full_dps, import_build_from_request_with_classes,
    orchestrator_options_with,
};
use crate::item_edit::augments::{item_augment_info, reforge_runes};
use crate::{BuildData, extract_display_values};

// ---------------------------------------------------------------------------
// Shared evaluation & scoring helpers
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SolverObjective {
    Balanced,
    Dps,
    Ehp,
    Life,
    Spirit,
}

impl SolverObjective {
    pub fn parse(raw: &str) -> Result<Self, ApiError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "balanced" | "bal" => Ok(Self::Balanced),
            "dps" | "totaldps" | "fulldps" | "damage" => Ok(Self::Dps),
            "ehp" | "totalehp" | "defense" | "defence" => Ok(Self::Ehp),
            "life" | "maxlife" => Ok(Self::Life),
            "spirit" | "spiritunreserved" => Ok(Self::Spirit),
            other => Err(ApiError::bad_request(format!(
                "unknown objective {other:?}; expected balanced, dps, ehp, life, or spirit"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Balanced => "balanced",
            Self::Dps => "dps",
            Self::Ehp => "ehp",
            Self::Life => "life",
            Self::Spirit => "spirit",
        }
    }
}

fn eval_stats(
    req: &CalculateBuildRequest,
    data: &BuildData,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<BTreeMap<String, f64>, ApiError> {
    let (mut build, _) = import_build_from_request_with_classes(req, &data.passive_classes)?;
    let _ = apply_request_overrides_with(&mut build, req, data, localize)?;
    let opts = orchestrator_options_with(req, localize)?;
    let calc = calculate_build_with_full_dps(
        &build,
        data,
        &opts,
        req.full_dps,
        req.socket_groups.as_deref(),
        None,
    )
    .map_err(|e| ApiError::from(format!("solver calculate: {e}")))?;
    let mut map: BTreeMap<String, f64> = extract_display_values(calc.session.output())
        .into_iter()
        .filter(|s| s.value.is_finite())
        .map(|s| (s.id.as_str().to_string(), s.value))
        .collect();
    if let Some(full) = calc.session.output().full_dps.as_ref()
        && full.dps.is_finite()
    {
        map.insert("FullDPS".to_string(), full.dps);
    }
    Ok(map)
}

fn stat_or(map: &BTreeMap<String, f64>, key: &str, default: f64) -> f64 {
    map.get(key).copied().unwrap_or(default)
}

fn primary_dps(map: &BTreeMap<String, f64>) -> f64 {
    let full = stat_or(map, "FullDPS", 0.0);
    if full > 0.0 {
        return full;
    }
    let comb = stat_or(map, "CombinedDPS", 0.0);
    if comb > 0.0 {
        return comb;
    }
    stat_or(map, "TotalDPS", 0.0)
}

fn pct_delta(before: f64, after: f64) -> f64 {
    if before.abs() > 1e-9 {
        ((after - before) / before) * 100.0
    } else if after.abs() > 1e-9 {
        100.0
    } else {
        0.0
    }
}

fn objective_score(
    before: &BTreeMap<String, f64>,
    after: &BTreeMap<String, f64>,
    obj: SolverObjective,
) -> f64 {
    let dps_pct = pct_delta(primary_dps(before), primary_dps(after));
    let ehp_pct = pct_delta(
        stat_or(before, "TotalEHP", 0.0),
        stat_or(after, "TotalEHP", 0.0),
    );
    let life_pct = pct_delta(stat_or(before, "Life", 0.0), stat_or(after, "Life", 0.0));
    let spirit_diff =
        stat_or(after, "SpiritUnreserved", 0.0) - stat_or(before, "SpiritUnreserved", 0.0);
    match obj {
        SolverObjective::Balanced => dps_pct + 0.65 * ehp_pct + 0.15 * life_pct,
        SolverObjective::Dps => dps_pct,
        SolverObjective::Ehp => ehp_pct + 0.25 * life_pct,
        SolverObjective::Life => life_pct,
        SolverObjective::Spirit => spirit_diff * 10.0 + dps_pct * 0.2,
    }
}

fn build_is_shaman(req: &CalculateBuildRequest, data: &BuildData) -> bool {
    if req
        .character
        .as_ref()
        .and_then(|c| c.ascendancy_name.as_deref())
        .is_some_and(|a| a.eq_ignore_ascii_case("Shaman"))
    {
        return true;
    }
    // Also detect passive nodes explicitly enabling Bonded modifiers or Fox Idol in body armour.
    if let Some(alloc) = req.allocated_nodes.as_ref() {
        for &id in alloc {
            if let Some(node) = data.passive_nodes.get(&id)
                && node
                    .stats
                    .iter()
                    .any(|s| s.to_ascii_lowercase().contains("bonded"))
            {
                return true;
            }
        }
    }
    false
}

fn slot_item_bonded_override(req: &CalculateBuildRequest, slot: &str) -> bool {
    if !slot.eq_ignore_ascii_case("Body Armour") {
        return false;
    }
    req.items
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .find(|i| i.slot.eq_ignore_ascii_case("Body Armour"))
        .is_some_and(|i| i.text.to_ascii_lowercase().contains("fox idol"))
}

// ---------------------------------------------------------------------------
// 1. `pobr solve fix-gaps`
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct FixGapsOptions {
    pub overcap: f64,
    pub chaos_floor: f64,
    pub max_points: usize,
}

impl Default for FixGapsOptions {
    fn default() -> Self {
        Self {
            overcap: 15.0,
            chaos_floor: 0.0,
            max_points: 3,
        }
    }
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct BuildDeficits {
    pub fire_res_deficit: f64,
    pub cold_res_deficit: f64,
    pub lightning_res_deficit: f64,
    pub chaos_res_deficit: f64,
    pub str_deficit: f64,
    pub dex_deficit: f64,
    pub int_deficit: f64,
    pub spirit_deficit: f64,
    pub chaos_immune: bool,
}

impl BuildDeficits {
    fn from_stats(stats: &BTreeMap<String, f64>, overcap: f64, chaos_floor: f64) -> Self {
        let life = stat_or(stats, "Life", 100.0);
        let chaos_immune = life <= 1.5;
        let fire_target = stat_or(stats, "FireResistMax", 75.0) + overcap;
        let cold_target = stat_or(stats, "ColdResistMax", 75.0) + overcap;
        let light_target = stat_or(stats, "LightningResistMax", 75.0) + overcap;
        let fire_actual =
            stat_or(stats, "FireResist", 0.0) + stat_or(stats, "FireResistOverCap", 0.0);
        let cold_actual =
            stat_or(stats, "ColdResist", 0.0) + stat_or(stats, "ColdResistOverCap", 0.0);
        let light_actual =
            stat_or(stats, "LightningResist", 0.0) + stat_or(stats, "LightningResistOverCap", 0.0);
        let chaos_actual = stat_or(stats, "ChaosResist", 0.0);
        let str_def = (stat_or(stats, "ReqStr", 0.0) - stat_or(stats, "Str", 0.0)).max(0.0);
        let dex_def = (stat_or(stats, "ReqDex", 0.0) - stat_or(stats, "Dex", 0.0)).max(0.0);
        let int_def = (stat_or(stats, "ReqInt", 0.0) - stat_or(stats, "Int", 0.0)).max(0.0);
        let spirit_def = (-stat_or(stats, "SpiritUnreserved", 0.0)).max(0.0);
        Self {
            fire_res_deficit: (fire_target - fire_actual).max(0.0),
            cold_res_deficit: (cold_target - cold_actual).max(0.0),
            lightning_res_deficit: (light_target - light_actual).max(0.0),
            chaos_res_deficit: if chaos_immune {
                0.0
            } else {
                (chaos_floor - chaos_actual).max(0.0)
            },
            str_deficit: str_def,
            dex_deficit: dex_def,
            int_deficit: int_def,
            spirit_deficit: spirit_def,
            chaos_immune,
        }
    }

    pub fn total_severity(&self) -> f64 {
        self.fire_res_deficit * 1.5
            + self.cold_res_deficit * 1.5
            + self.lightning_res_deficit * 1.5
            + self.chaos_res_deficit
            + self.str_deficit * 2.0
            + self.dex_deficit * 2.0
            + self.int_deficit * 2.0
            + self.spirit_deficit * 3.0
    }

    pub fn is_clean(&self) -> bool {
        self.total_severity() <= 1e-6
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FixGapStep {
    pub stage: &'static str,
    pub action: String,
    pub target: String,
    pub detail: String,
    pub points_spent: usize,
    pub dps_delta_pct: f64,
    pub ehp_delta_pct: f64,
    pub severity_before: f64,
    pub severity_after: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct FixGapsReport {
    pub overcap_target: f64,
    pub chaos_floor_target: f64,
    pub max_points: usize,
    pub baseline_deficits: BuildDeficits,
    pub remaining_deficits: BuildDeficits,
    pub fully_resolved: bool,
    pub points_used: usize,
    pub dps_delta_pct: f64,
    pub ehp_delta_pct: f64,
    pub steps: Vec<FixGapStep>,
    #[serde(skip)]
    pub patched_request: CalculateBuildRequest,
}

pub fn solve_fix_gaps(
    req: &CalculateBuildRequest,
    data: &BuildData,
    game: Option<&GameData>,
    opts: &FixGapsOptions,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<FixGapsReport, ApiError> {
    let base_stats = eval_stats(req, data, localize)?;
    let baseline_deficits = BuildDeficits::from_stats(&base_stats, opts.overcap, opts.chaos_floor);
    let mut current_req = req.clone();
    let mut current_stats = base_stats.clone();
    let mut current_deficits = baseline_deficits.clone();
    let mut steps = Vec::new();
    let mut points_used = 0usize;

    // Stage 1: Zero-cost Attribute travel-node swaps for Str/Dex/Int deficits.
    if current_deficits.str_deficit > 0.0
        || current_deficits.dex_deficit > 0.0
        || current_deficits.int_deficit > 0.0
    {
        let alloc: Vec<u32> = current_req
            .allocated_nodes
            .clone()
            .unwrap_or_default()
            .into_iter()
            .filter(|id| {
                data.passive_nodes
                    .get(id)
                    .and_then(|n| n.name.as_deref())
                    .is_some_and(|nm| nm == "Attribute")
            })
            .collect();
        for node_id in alloc {
            if current_deficits.str_deficit <= 0.0
                && current_deficits.dex_deficit <= 0.0
                && current_deficits.int_deficit <= 0.0
            {
                break;
            }
            let existing = current_req
                .attribute_choices
                .as_ref()
                .and_then(|m| m.get(&node_id))
                .cloned()
                .unwrap_or_default();
            let mut best: Option<(
                &str,
                CalculateBuildRequest,
                BTreeMap<String, f64>,
                BuildDeficits,
            )> = None;
            for choice in ["str", "dex", "int"] {
                if existing.eq_ignore_ascii_case(choice) {
                    continue;
                }
                let mut cand = current_req.clone();
                cand.attribute_choices
                    .get_or_insert_with(BTreeMap::new)
                    .insert(node_id, choice.to_string());
                let Ok(st) = eval_stats(&cand, data, localize) else {
                    continue;
                };
                let def = BuildDeficits::from_stats(&st, opts.overcap, opts.chaos_floor);
                if def.total_severity() + 1e-6 < current_deficits.total_severity()
                    && best
                        .as_ref()
                        .is_none_or(|b| def.total_severity() < b.3.total_severity())
                {
                    best = Some((choice, cand, st, def));
                }
            }
            if let Some((choice, cand, st, def)) = best {
                steps.push(FixGapStep {
                    stage: "attribute_travel",
                    action: "set_attr".to_string(),
                    target: format!("node:{node_id}"),
                    detail: format!(
                        "switch Attribute node #{node_id} from {} to {choice}",
                        if existing.is_empty() {
                            "default"
                        } else {
                            &existing
                        }
                    ),
                    points_spent: 0,
                    dps_delta_pct: pct_delta(primary_dps(&current_stats), primary_dps(&st)),
                    ehp_delta_pct: pct_delta(
                        stat_or(&current_stats, "TotalEHP", 0.0),
                        stat_or(&st, "TotalEHP", 0.0),
                    ),
                    severity_before: current_deficits.total_severity(),
                    severity_after: def.total_severity(),
                });
                current_req = cand;
                current_stats = st;
                current_deficits = def;
            }
        }
    }

    // Stage 2: Zero-buy overwriteable rune swaps across equipped items (respecting limit & socket_bound).
    if !current_deficits.is_clean()
        && let Some(game) = game
    {
        let slots: Vec<String> = current_req
            .items
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .map(|i| i.slot.clone())
            .collect();
        struct BestRuneSwap {
            slot: String,
            idx: usize,
            rune_name: String,
            req: CalculateBuildRequest,
            stats: BTreeMap<String, f64>,
            deficits: BuildDeficits,
        }
        for _pass in 0..4 {
            if current_deficits.is_clean() {
                break;
            }
            let mut best_swap: Option<BestRuneSwap> = None;
            for slot in &slots {
                let Some(item_text) = current_req
                    .items
                    .as_deref()
                    .unwrap_or(&[])
                    .iter()
                    .find(|i| i.slot == *slot)
                    .map(|i| i.text.clone())
                else {
                    continue;
                };
                let Ok(info) = item_augment_info(&item_text, localize, data, game) else {
                    continue;
                };
                if !info.editable || info.sockets == 0 {
                    continue;
                }
                // Identify which sockets are overwriteable (not socket_bound).
                let bound_names: BTreeSet<String> = info
                    .options
                    .iter()
                    .filter(|o| o.socket_bound)
                    .map(|o| o.name.to_ascii_lowercase())
                    .collect();
                let mut current_runes = info.runes.clone();
                while current_runes.len() < info.sockets as usize {
                    current_runes.push("None".to_string());
                }
                let Some(socket_idx) = current_runes
                    .iter()
                    .position(|r| !bound_names.contains(&r.to_ascii_lowercase()))
                else {
                    continue;
                };
                // Filter ordinary non-limited runes relevant to current deficits.
                let relevant_options: Vec<&str> = info
                    .options
                    .iter()
                    .filter(|o| o.limit.is_none() && !o.socket_bound)
                    .filter(|o| rune_matches_deficit(&o.lines, &current_deficits))
                    .map(|o| o.name.as_str())
                    .take(12)
                    .collect();
                for rune_name in relevant_options {
                    if current_runes
                        .get(socket_idx)
                        .is_some_and(|r| r.eq_ignore_ascii_case(rune_name))
                    {
                        continue;
                    }
                    let mut next_runes = current_runes.clone();
                    next_runes[socket_idx] = rune_name.to_string();
                    let Ok(draft) = reforge_runes(
                        &item_text,
                        &next_runes,
                        Some(info.sockets),
                        localize,
                        data,
                        game,
                    ) else {
                        continue;
                    };
                    let mut cand = current_req.clone();
                    if let Some(items) = cand.items.as_mut()
                        && let Some(slot_item) = items.iter_mut().find(|i| i.slot == *slot)
                    {
                        slot_item.text = draft.build_raw();
                    }
                    let Ok(st) = eval_stats(&cand, data, localize) else {
                        continue;
                    };
                    let def = BuildDeficits::from_stats(&st, opts.overcap, opts.chaos_floor);
                    if def.total_severity() + 1e-6 < current_deficits.total_severity() {
                        let better = best_swap.as_ref().is_none_or(|b| {
                            def.total_severity() + 1e-6 < b.deficits.total_severity()
                                || ((def.total_severity() - b.deficits.total_severity()).abs()
                                    <= 1e-6
                                    && primary_dps(&st) > primary_dps(&b.stats))
                        });
                        if better {
                            best_swap = Some(BestRuneSwap {
                                slot: slot.clone(),
                                idx: socket_idx,
                                rune_name: rune_name.to_string(),
                                req: cand,
                                stats: st,
                                deficits: def,
                            });
                        }
                    }
                }
            }
            if let Some(BestRuneSwap {
                slot,
                idx,
                rune_name,
                req: cand,
                stats: st,
                deficits: def,
            }) = best_swap
            {
                steps.push(FixGapStep {
                    stage: "rune_swap",
                    action: "reforge_rune".to_string(),
                    target: format!("{slot}#socket{}", idx + 1),
                    detail: format!("socket `{rune_name}` into {slot} socket #{}", idx + 1),
                    points_spent: 0,
                    dps_delta_pct: pct_delta(primary_dps(&current_stats), primary_dps(&st)),
                    ehp_delta_pct: pct_delta(
                        stat_or(&current_stats, "TotalEHP", 0.0),
                        stat_or(&st, "TotalEHP", 0.0),
                    ),
                    severity_before: current_deficits.total_severity(),
                    severity_after: def.total_severity(),
                });
                current_req = cand;
                current_stats = st;
                current_deficits = def;
            } else {
                break;
            }
        }
    }

    // Stage 3: Shortest passive-tree nodes within `max_points` remaining budget.
    while !current_deficits.is_clean() && points_used < opts.max_points {
        let remaining_budget = opts.max_points - points_used;
        let (build, _) =
            import_build_from_request_with_classes(&current_req, &data.passive_classes)?;
        let effects = crate::calc_orchestrator::passive_jewel_state(&build, data);
        let allocated: Vec<u32> = current_req.allocated_nodes.clone().unwrap_or_default();
        let filled_sockets: Vec<u32> = current_req
            .jewels
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .map(|j| j.socket_node)
            .collect();
        let ctx = passive_planning_context(
            data.passive_nodes.values(),
            &allocated,
            current_req
                .character
                .as_ref()
                .and_then(|c| c.class_name.as_deref()),
            &[],
            &filled_sockets,
            current_req
                .character
                .as_ref()
                .and_then(|c| c.ascendancy_name.as_deref()),
            Some(&effects),
        );
        let routes = allocation_routes(
            &ctx.graph,
            &ctx.allocated,
            ctx.root,
            &ctx.grants,
            remaining_budget,
        );
        let mut candidate_paths: Vec<(u32, Vec<u32>)> = routes
            .into_iter()
            .filter(|(target, path)| {
                !path.is_empty()
                    && path.len() <= remaining_budget
                    && data
                        .passive_nodes
                        .get(target)
                        .is_some_and(|n| node_matches_deficit(n, &current_deficits))
            })
            .collect();
        candidate_paths.sort_by_key(|(id, p)| (p.len(), *id));
        candidate_paths.truncate(24);

        struct BestNodePath {
            target: u32,
            path: Vec<u32>,
            req: CalculateBuildRequest,
            stats: BTreeMap<String, f64>,
            deficits: BuildDeficits,
        }
        let mut best_node: Option<BestNodePath> = None;
        for (target, path) in candidate_paths {
            let mut cand = current_req.clone();
            let list = cand.allocated_nodes.get_or_insert_with(Vec::new);
            for &id in &path {
                if !list.contains(&id) {
                    list.push(id);
                }
            }
            let Ok(st) = eval_stats(&cand, data, localize) else {
                continue;
            };
            let def = BuildDeficits::from_stats(&st, opts.overcap, opts.chaos_floor);
            if def.total_severity() + 1e-6 < current_deficits.total_severity() {
                let reduction_per_pt = (current_deficits.total_severity() - def.total_severity())
                    / (path.len() as f64);
                let better = best_node.as_ref().is_none_or(|b| {
                    let prev_rpp = (current_deficits.total_severity()
                        - b.deficits.total_severity())
                        / (b.path.len() as f64);
                    reduction_per_pt > prev_rpp + 1e-6
                });
                if better {
                    best_node = Some(BestNodePath {
                        target,
                        path,
                        req: cand,
                        stats: st,
                        deficits: def,
                    });
                }
            }
        }
        if let Some(BestNodePath {
            target,
            path,
            req: cand,
            stats: st,
            deficits: def,
        }) = best_node
        {
            let name = data
                .passive_nodes
                .get(&target)
                .and_then(|n| n.name.as_deref())
                .unwrap_or("<unnamed>");
            points_used += path.len();
            steps.push(FixGapStep {
                stage: "passive_tree",
                action: "allocate_path".to_string(),
                target: format!("node:{target}"),
                detail: format!(
                    "allocate {} node(s) to {name} (#{target}): {:?}",
                    path.len(),
                    path
                ),
                points_spent: path.len(),
                dps_delta_pct: pct_delta(primary_dps(&current_stats), primary_dps(&st)),
                ehp_delta_pct: pct_delta(
                    stat_or(&current_stats, "TotalEHP", 0.0),
                    stat_or(&st, "TotalEHP", 0.0),
                ),
                severity_before: current_deficits.total_severity(),
                severity_after: def.total_severity(),
            });
            current_req = cand;
            current_stats = st;
            current_deficits = def;
        } else {
            break;
        }
    }

    Ok(FixGapsReport {
        overcap_target: opts.overcap,
        chaos_floor_target: opts.chaos_floor,
        max_points: opts.max_points,
        baseline_deficits,
        fully_resolved: current_deficits.is_clean(),
        remaining_deficits: current_deficits,
        points_used,
        dps_delta_pct: pct_delta(primary_dps(&base_stats), primary_dps(&current_stats)),
        ehp_delta_pct: pct_delta(
            stat_or(&base_stats, "TotalEHP", 0.0),
            stat_or(&current_stats, "TotalEHP", 0.0),
        ),
        steps,
        patched_request: current_req,
    })
}

fn rune_matches_deficit(lines: &[String], def: &BuildDeficits) -> bool {
    let joined = lines
        .iter()
        .filter(|l| !l.trim_start().starts_with("Bonded:"))
        .map(|l| l.to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    (def.fire_res_deficit > 0.0
        && (joined.contains("fire resistance") || joined.contains("all elemental resistances")))
        || (def.cold_res_deficit > 0.0
            && (joined.contains("cold resistance") || joined.contains("all elemental resistances")))
        || (def.lightning_res_deficit > 0.0
            && (joined.contains("lightning resistance")
                || joined.contains("all elemental resistances")))
        || (def.chaos_res_deficit > 0.0 && joined.contains("chaos resistance"))
        || (def.str_deficit > 0.0
            && (joined.contains("to strength") || joined.contains("all attributes")))
        || (def.dex_deficit > 0.0
            && (joined.contains("to dexterity") || joined.contains("all attributes")))
        || (def.int_deficit > 0.0
            && (joined.contains("to intelligence") || joined.contains("all attributes")))
        || (def.spirit_deficit > 0.0 && joined.contains("to spirit"))
}

fn node_matches_deficit(node: &PassiveNodeDef, def: &BuildDeficits) -> bool {
    let joined = node
        .stats
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    (def.fire_res_deficit > 0.0
        && (joined.contains("fire resistance") || joined.contains("elemental resistances")))
        || (def.cold_res_deficit > 0.0
            && (joined.contains("cold resistance") || joined.contains("elemental resistances")))
        || (def.lightning_res_deficit > 0.0
            && (joined.contains("lightning resistance")
                || joined.contains("elemental resistances")))
        || (def.chaos_res_deficit > 0.0 && joined.contains("chaos resistance"))
        || (def.str_deficit > 0.0
            && (joined.contains("to strength") || joined.contains("all attributes")))
        || (def.dex_deficit > 0.0
            && (joined.contains("to dexterity") || joined.contains("all attributes")))
        || (def.int_deficit > 0.0
            && (joined.contains("to intelligence") || joined.contains("all attributes")))
        || (def.spirit_deficit > 0.0 && joined.contains("to spirit"))
}

// ---------------------------------------------------------------------------
// 2. `pobr solve spirit`
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct SpiritSolveOptions {
    pub extra_spirit: f64,
    pub objective: SolverObjective,
    pub limit: usize,
}

impl Default for SpiritSolveOptions {
    fn default() -> Self {
        Self {
            extra_spirit: 0.0,
            objective: SolverObjective::Balanced,
            limit: 10,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SpiritGemGroupInfo {
    pub group_index: usize,
    pub skill_id: String,
    pub name: String,
    pub enabled: bool,
    pub base_spirit_reservation: f64,
    pub support_cost_multiplier_pct: f64,
    pub estimated_spirit_cost: f64,
    pub active_on_weapon_sets: Vec<u8>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SpiritComboEntry {
    pub rank: usize,
    pub enabled_groups: Vec<String>,
    pub disabled_groups: Vec<String>,
    pub spirit_total: f64,
    pub spirit_reserved: f64,
    pub spirit_unreserved: f64,
    pub dps_delta_pct: f64,
    pub ehp_delta_pct: f64,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SpiritAuditReport {
    pub objective: String,
    pub extra_spirit: f64,
    pub spirit_total: f64,
    pub spirit_reserved: f64,
    pub spirit_unreserved: f64,
    pub overflow: bool,
    pub duplicate_reservations: Vec<String>,
    pub persistent_groups: Vec<SpiritGemGroupInfo>,
    pub recommendations: Vec<SpiritComboEntry>,
}

pub fn solve_spirit(
    req: &CalculateBuildRequest,
    data: &BuildData,
    opts: &SpiritSolveOptions,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<SpiritAuditReport, ApiError> {
    let mut base_req = req.clone();
    if opts.extra_spirit.abs() > 1e-6 {
        let blocks = base_req.custom_modifier_blocks.get_or_insert_with(Vec::new);
        blocks.push(CustomModifierBlock {
            title: "[solve spirit extra]".to_string(),
            enabled: true,
            text: format!("+{} to Spirit", opts.extra_spirit.round() as i64),
        });
    }
    let base_stats = eval_stats(&base_req, data, localize)?;
    let spirit_total = stat_or(&base_stats, "Spirit", 0.0);
    let spirit_reserved = stat_or(&base_stats, "SpiritReserved", 0.0);
    let spirit_unreserved = stat_or(&base_stats, "SpiritUnreserved", 0.0);

    let groups = base_req.socket_groups.as_deref().unwrap_or(&[]);
    let mut persistent_groups = Vec::new();
    let mut seen_enabled: BTreeMap<String, usize> = BTreeMap::new();
    let mut duplicate_reservations = Vec::new();

    for (gi, g) in groups.iter().enumerate() {
        let Some(active) = g.gems.iter().find(|gem| {
            !gem.skill_id.is_empty()
                && data
                    .granted_effects
                    .get(&gem.skill_id)
                    .is_some_and(|e| !e.is_support)
        }) else {
            continue;
        };
        let base_res = data
            .granted_effect_levels
            .get(&active.skill_id)
            .and_then(|lvls| {
                lvls.iter()
                    .find(|l| l.level == active.level)
                    .or_else(|| lvls.last())
            })
            .and_then(|l| l.spirit_reservation_flat)
            .unwrap_or(0.0);
        let is_persistent_type = data.granted_effects.get(&active.skill_id).is_some_and(|e| {
            e.skill_types.iter().any(|t| {
                matches!(
                    t.as_str(),
                    "Buff" | "Aura" | "Herald" | "OngoingSkill" | "ReservationBecomesCost" | "Meta"
                )
            })
        });
        if base_res <= 0.0 && !is_persistent_type {
            continue;
        }
        let mut mult = 1.0f64;
        for sup in &g.gems {
            if !sup.enabled || sup.skill_id == active.skill_id {
                continue;
            }
            if let Some(rm) = data
                .granted_effect_levels
                .get(&sup.skill_id)
                .and_then(|lvls| {
                    lvls.iter()
                        .find(|l| l.level == sup.level)
                        .or_else(|| lvls.last())
                })
                .and_then(|l| l.reservation_multiplier)
            {
                mult *= 1.0 + rm / 100.0;
            }
        }
        let name = active
            .name_spec
            .as_deref()
            .filter(|s| !s.is_empty())
            .or_else(|| {
                data.granted_effects
                    .get(&active.skill_id)
                    .and_then(|e| e.displayed_name.as_deref())
            })
            .unwrap_or(&active.skill_id)
            .to_string();
        if g.enabled && base_res > 0.0 {
            let count = seen_enabled.entry(active.skill_id.clone()).or_insert(0);
            *count += 1;
            if *count == 2 {
                duplicate_reservations.push(format!("{name} ({})", active.skill_id));
            }
        }
        let active_sets = vec![1, 2];
        persistent_groups.push(SpiritGemGroupInfo {
            group_index: gi,
            skill_id: active.skill_id.clone(),
            name,
            enabled: g.enabled,
            base_spirit_reservation: base_res,
            support_cost_multiplier_pct: (mult - 1.0) * 100.0,
            estimated_spirit_cost: (base_res * mult).round(),
            active_on_weapon_sets: active_sets,
        });
    }

    // Evaluate subsets (full enumeration up to 6 persistent groups; otherwise single-toggle neighbors).
    let mut candidates: Vec<Vec<bool>> = Vec::new();
    let n = persistent_groups.len();
    if n > 0 && n <= 6 {
        for mask in 0usize..(1usize << n) {
            let flags: Vec<bool> = (0..n).map(|i| (mask & (1 << i)) != 0).collect();
            candidates.push(flags);
        }
    } else if n > 6 {
        let base_flags: Vec<bool> = persistent_groups.iter().map(|p| p.enabled).collect();
        candidates.push(base_flags.clone());
        for i in 0..n {
            let mut flipped = base_flags.clone();
            flipped[i] = !flipped[i];
            candidates.push(flipped);
        }
    }

    let mut recs = Vec::new();
    for flags in candidates {
        let mut cand = base_req.clone();
        let mut enabled_names = Vec::new();
        let mut disabled_names = Vec::new();
        if let Some(sgs) = cand.socket_groups.as_mut() {
            for (pg, &on) in persistent_groups.iter().zip(flags.iter()) {
                if let Some(sg) = sgs.get_mut(pg.group_index) {
                    sg.enabled = on;
                }
                if on {
                    enabled_names.push(format!("G{}:{}", pg.group_index, pg.name));
                } else {
                    disabled_names.push(format!("G{}:{}", pg.group_index, pg.name));
                }
            }
        }
        let Ok(st) = eval_stats(&cand, data, localize) else {
            continue;
        };
        let unres = stat_or(&st, "SpiritUnreserved", 0.0);
        if unres < -1e-6 {
            continue;
        }
        recs.push(SpiritComboEntry {
            rank: 0,
            enabled_groups: enabled_names,
            disabled_groups: disabled_names,
            spirit_total: stat_or(&st, "Spirit", 0.0),
            spirit_reserved: stat_or(&st, "SpiritReserved", 0.0),
            spirit_unreserved: unres,
            dps_delta_pct: pct_delta(primary_dps(&base_stats), primary_dps(&st)),
            ehp_delta_pct: pct_delta(
                stat_or(&base_stats, "TotalEHP", 0.0),
                stat_or(&st, "TotalEHP", 0.0),
            ),
            score: objective_score(&base_stats, &st, opts.objective),
        });
    }
    recs.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| b.spirit_unreserved.total_cmp(&a.spirit_unreserved))
    });
    recs.truncate(opts.limit.max(1));
    for (i, r) in recs.iter_mut().enumerate() {
        r.rank = i + 1;
    }

    Ok(SpiritAuditReport {
        objective: opts.objective.as_str().to_string(),
        extra_spirit: opts.extra_spirit,
        spirit_total,
        spirit_reserved,
        spirit_unreserved,
        overflow: spirit_unreserved < -1e-6,
        duplicate_reservations,
        persistent_groups,
        recommendations: recs,
    })
}

// ---------------------------------------------------------------------------
// 3. `pobr solve runes`
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct RuneSolveOptions {
    pub slot: String,
    pub objective: SolverObjective,
    pub limit: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct RuneCandidateRow {
    pub rank: usize,
    pub rune_name: String,
    pub kind: Option<String>,
    pub limit: Option<u32>,
    pub limit_id: Option<String>,
    pub active_lines: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bonded_lines: Vec<String>,
    pub bonded_active: bool,
    pub dps_delta_pct: f64,
    pub ehp_delta_pct: f64,
    pub life_delta: f64,
    pub spirit_delta: f64,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct RuneSolveReport {
    pub slot: String,
    pub objective: String,
    pub sockets: u32,
    pub current_runes: Vec<String>,
    pub bound_sockets: Vec<usize>,
    pub shaman_bonded_active: bool,
    pub excluded_by_limit: Vec<String>,
    pub candidates: Vec<RuneCandidateRow>,
}

pub fn solve_runes(
    req: &CalculateBuildRequest,
    data: &BuildData,
    game: &GameData,
    opts: &RuneSolveOptions,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<RuneSolveReport, ApiError> {
    let items = req.items.as_deref().unwrap_or(&[]);
    let target_item = items
        .iter()
        .find(|i| i.slot.eq_ignore_ascii_case(&opts.slot))
        .ok_or_else(|| {
            ApiError::bad_request(format!("no equipped item in slot {:?}", opts.slot))
        })?;
    let info = item_augment_info(&target_item.text, localize, data, game)
        .map_err(|e| ApiError::bad_request(format!("augment info: {e}")))?;
    if !info.editable || info.sockets == 0 {
        return Err(ApiError::bad_request(format!(
            "slot {:?} is not rune-editable (sockets={}, reason={:?})",
            target_item.slot, info.sockets, info.reason
        )));
    }

    // Collect build-wide `limit` and `limit_id` usage across OTHER equipped slots.
    let mut other_rune_counts: BTreeMap<String, u32> = BTreeMap::new();
    let mut other_limit_id_counts: BTreeMap<String, u32> = BTreeMap::new();
    for other in items {
        if other.slot.eq_ignore_ascii_case(&target_item.slot) {
            continue;
        }
        let Ok(other_info) = item_augment_info(&other.text, localize, data, game) else {
            continue;
        };
        for r in &other_info.runes {
            if r.eq_ignore_ascii_case("none") || r.is_empty() {
                continue;
            }
            *other_rune_counts.entry(r.to_ascii_lowercase()).or_insert(0) += 1;
            if let Some(entry) = other_info
                .options
                .iter()
                .find(|o| o.name.eq_ignore_ascii_case(r))
                && let Some(lid) = entry.limit_id.as_deref()
            {
                *other_limit_id_counts.entry(lid.to_string()).or_insert(0) += 1;
            }
        }
    }

    let bound_names: BTreeSet<String> = info
        .options
        .iter()
        .filter(|o| o.socket_bound)
        .map(|o| o.name.to_ascii_lowercase())
        .collect();
    let mut current_runes = info.runes.clone();
    while current_runes.len() < info.sockets as usize {
        current_runes.push("None".to_string());
    }
    let bound_sockets: Vec<usize> = current_runes
        .iter()
        .enumerate()
        .filter_map(|(idx, r)| bound_names.contains(&r.to_ascii_lowercase()).then_some(idx))
        .collect();
    let editable_indices: Vec<usize> = (0..info.sockets as usize)
        .filter(|idx| !bound_sockets.contains(idx))
        .collect();
    if editable_indices.is_empty() {
        return Err(ApiError::bad_request(format!(
            "all {} sockets in {:?} hold socket-bound runes and cannot be overwritten",
            info.sockets, target_item.slot
        )));
    }

    let shaman_bonded_active =
        build_is_shaman(req, data) || slot_item_bonded_override(req, &target_item.slot);
    let base_stats = eval_stats(req, data, localize)?;
    let mut excluded_by_limit = Vec::new();
    let mut rows = Vec::new();

    for opt in &info.options {
        if opt.socket_bound {
            continue;
        }
        let key_lower = opt.name.to_ascii_lowercase();
        if let Some(lim) = opt.limit {
            let used_elsewhere = other_rune_counts.get(&key_lower).copied().unwrap_or(0);
            let group_used = opt
                .limit_id
                .as_deref()
                .and_then(|lid| other_limit_id_counts.get(lid).copied())
                .unwrap_or(0);
            if used_elsewhere >= lim || group_used >= lim {
                excluded_by_limit.push(format!(
                    "{} (limit={}{})",
                    opt.name,
                    lim,
                    opt.limit_id
                        .as_deref()
                        .map(|id| format!(", group={id}"))
                        .unwrap_or_default()
                ));
                continue;
            }
        }
        let (bonded_lines, active_lines): (Vec<String>, Vec<String>) = opt
            .lines
            .iter()
            .cloned()
            .partition(|l| l.trim_start().starts_with("Bonded:"));
        // Skip destructive/transformation-only runes with no direct combat stats.
        if active_lines.iter().any(|l| {
            let low = l.to_ascii_lowercase();
            low.contains("destroys the item") || low.contains("destroys all augment sockets")
        }) {
            continue;
        }
        // Build candidate socket list: for limit=1 runes replace first editable socket only;
        // for unlimited ordinary runes fill all editable sockets to compare full-slot impact cleanly.
        let mut next_runes = current_runes.clone();
        if opt.limit.is_some() {
            next_runes[editable_indices[0]] = opt.name.clone();
        } else {
            for &idx in &editable_indices {
                next_runes[idx] = opt.name.clone();
            }
        }
        let Ok(draft) = reforge_runes(
            &target_item.text,
            &next_runes,
            Some(info.sockets),
            localize,
            data,
            game,
        ) else {
            continue;
        };
        let mut cand = req.clone();
        if let Some(list) = cand.items.as_mut()
            && let Some(item) = list
                .iter_mut()
                .find(|i| i.slot.eq_ignore_ascii_case(&target_item.slot))
        {
            item.text = draft.build_raw();
        }
        let Ok(st) = eval_stats(&cand, data, localize) else {
            continue;
        };
        let dps_delta_pct = pct_delta(primary_dps(&base_stats), primary_dps(&st));
        let ehp_delta_pct = pct_delta(
            stat_or(&base_stats, "TotalEHP", 0.0),
            stat_or(&st, "TotalEHP", 0.0),
        );
        let life_delta = stat_or(&st, "Life", 0.0) - stat_or(&base_stats, "Life", 0.0);
        let spirit_delta =
            stat_or(&st, "SpiritUnreserved", 0.0) - stat_or(&base_stats, "SpiritUnreserved", 0.0);
        let score = objective_score(&base_stats, &st, opts.objective);
        rows.push(RuneCandidateRow {
            rank: 0,
            rune_name: opt.name.clone(),
            kind: opt.kind.clone(),
            limit: opt.limit,
            limit_id: opt.limit_id.clone(),
            active_lines,
            bonded_lines,
            bonded_active: shaman_bonded_active,
            dps_delta_pct,
            ehp_delta_pct,
            life_delta,
            spirit_delta,
            score,
        });
    }

    rows.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.rune_name.cmp(&b.rune_name))
    });
    rows.truncate(opts.limit.max(1));
    for (idx, r) in rows.iter_mut().enumerate() {
        r.rank = idx + 1;
    }

    Ok(RuneSolveReport {
        slot: target_item.slot.clone(),
        objective: opts.objective.as_str().to_string(),
        sockets: info.sockets,
        current_runes,
        bound_sockets,
        shaman_bonded_active,
        excluded_by_limit,
        candidates: rows,
    })
}

// ---------------------------------------------------------------------------
// 4. `pobr solve instill` (Amulet `Allocates <Notable>` ranking)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct InstillSolveOptions {
    pub objective: SolverObjective,
    pub limit: usize,
    /// Maximum notable candidates evaluated via full engine (`0` = all unallocated notables).
    pub pool: usize,
}

impl Default for InstillSolveOptions {
    fn default() -> Self {
        Self {
            objective: SolverObjective::Balanced,
            limit: 15,
            pool: 90,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct InstillCandidateRow {
    pub rank: usize,
    pub node_id: u32,
    pub notable: String,
    pub stats: Vec<String>,
    pub dps_delta_pct: f64,
    pub ehp_delta_pct: f64,
    pub life_delta: f64,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstillSolveReport {
    pub objective: String,
    pub current_anoint: Option<String>,
    pub synthetic_amulet: bool,
    pub total_unallocated_notables: usize,
    pub evaluated_notables: usize,
    pub candidates: Vec<InstillCandidateRow>,
}

fn replace_amulet_anoint(text: &str, notable_name: &str) -> Result<String, ApiError> {
    let mut draft =
        ItemDraft::parse(text).map_err(|e| ApiError::bad_request(format!("amulet: {e}")))?;
    draft.lines.retain(|l| {
        !(l.bucket == LineBucket::Enchant
            && l.text
                .trim()
                .get(..10)
                .is_some_and(|p| p.eq_ignore_ascii_case("Allocates ")))
    });
    draft.lines.insert(
        0,
        ModLineDraft {
            text: format!("Allocates {notable_name}"),
            annotations: Default::default(),
            bucket: LineBucket::Enchant,
        },
    );
    Ok(draft.build_raw())
}

fn extract_current_anoint(text: &str) -> Option<String> {
    let draft = ItemDraft::parse(text).ok()?;
    draft.lines.iter().find_map(|l| {
        if l.bucket == LineBucket::Enchant {
            l.text
                .trim()
                .strip_prefix("Allocates ")
                .map(|s| s.trim().to_string())
        } else {
            None
        }
    })
}

fn notable_prefilter_score(node: &PassiveNodeDef, objective: SolverObjective) -> u32 {
    let text = node.stats.join(" ").to_ascii_lowercase();
    let mut score = 1u32;
    let offensive = [
        "damage",
        "attack speed",
        "cast speed",
        "critical",
        "penetration",
        "extra",
        "more",
        "projectile",
        "skill speed",
        "gain ",
        "magnitude",
        "minion",
        "exposure",
    ];
    let defensive = [
        "maximum life",
        "energy shield",
        "evasion",
        "armour",
        "resistance",
        "block",
        "deflect",
        "leech",
        "regeneration",
        "recoup",
        "spirit",
    ];
    for kw in offensive {
        if text.contains(kw) {
            score += match objective {
                SolverObjective::Dps => 4,
                SolverObjective::Balanced => 3,
                _ => 1,
            };
        }
    }
    for kw in defensive {
        if text.contains(kw) {
            score += match objective {
                SolverObjective::Ehp | SolverObjective::Life => 4,
                SolverObjective::Balanced => 3,
                SolverObjective::Spirit if kw == "spirit" => 8,
                _ => 1,
            };
        }
    }
    score
}

pub fn solve_instill(
    req: &CalculateBuildRequest,
    data: &BuildData,
    opts: &InstillSolveOptions,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<InstillSolveReport, ApiError> {
    let base_stats = eval_stats(req, data, localize)?;
    let allocated: BTreeSet<u32> = req
        .allocated_nodes
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .copied()
        .collect();

    let (base_amulet_text, synthetic_amulet) = match req
        .items
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .find(|i| i.slot.eq_ignore_ascii_case("Amulet"))
    {
        Some(item) => (item.text.clone(), false),
        None => (
            "Rarity: NORMAL\nGold Amulet\nImplicits: 0".to_string(),
            true,
        ),
    };
    let current_anoint = extract_current_anoint(&base_amulet_text);

    let mut notables: Vec<&PassiveNodeDef> = data
        .passive_nodes
        .values()
        .filter(|n| {
            n.kind == PassiveNodeKind::Notable
                && n.ascendancy_id.is_none()
                && !allocated.contains(&n.skill)
                && n.name.as_deref().is_some_and(|s| !s.is_empty())
                && !n.stats.is_empty()
        })
        .collect();
    let total_unallocated_notables = notables.len();
    notables.sort_by(|a, b| {
        notable_prefilter_score(b, opts.objective)
            .cmp(&notable_prefilter_score(a, opts.objective))
            .then_with(|| a.skill.cmp(&b.skill))
    });
    if opts.pool > 0 && notables.len() > opts.pool {
        notables.truncate(opts.pool);
    }

    let mut rows = Vec::new();
    for node in &notables {
        let Some(name) = node.name.as_deref() else {
            continue;
        };
        let Ok(next_amulet) = replace_amulet_anoint(&base_amulet_text, name) else {
            continue;
        };
        let mut cand = req.clone();
        let items = cand.items.get_or_insert_with(Vec::new);
        if let Some(existing) = items
            .iter_mut()
            .find(|i| i.slot.eq_ignore_ascii_case("Amulet"))
        {
            existing.text = next_amulet;
        } else {
            items.push(SlotItemInput {
                slot: "Amulet".to_string(),
                text: next_amulet,
            });
        }
        let Ok(st) = eval_stats(&cand, data, localize) else {
            continue;
        };
        let dps_delta_pct = pct_delta(primary_dps(&base_stats), primary_dps(&st));
        let ehp_delta_pct = pct_delta(
            stat_or(&base_stats, "TotalEHP", 0.0),
            stat_or(&st, "TotalEHP", 0.0),
        );
        let life_delta = stat_or(&st, "Life", 0.0) - stat_or(&base_stats, "Life", 0.0);
        let score = objective_score(&base_stats, &st, opts.objective);
        rows.push(InstillCandidateRow {
            rank: 0,
            node_id: node.skill,
            notable: name.to_string(),
            stats: node.stats.clone(),
            dps_delta_pct,
            ehp_delta_pct,
            life_delta,
            score,
        });
    }

    rows.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.node_id.cmp(&b.node_id))
    });
    rows.truncate(opts.limit.max(1));
    for (idx, r) in rows.iter_mut().enumerate() {
        r.rank = idx + 1;
    }

    Ok(InstillSolveReport {
        objective: opts.objective.as_str().to_string(),
        current_anoint,
        synthetic_amulet,
        total_unallocated_notables,
        evaluated_notables: notables.len(),
        candidates: rows,
    })
}

// ---------------------------------------------------------------------------
// 5. Passive Tree Upgrades: `prune`, `steiner`, `radius-jewels`, `plan`
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct TreePruneOptions {
    pub objective: SolverObjective,
    pub max_cluster: usize,
    pub protect: BTreeSet<u32>,
    pub limit: usize,
    pub overcap: f64,
}

impl Default for TreePruneOptions {
    fn default() -> Self {
        Self {
            objective: SolverObjective::Balanced,
            max_cluster: 12,
            protect: BTreeSet::new(),
            limit: 10,
            overcap: 0.0,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PruneBranchRow {
    pub rank: usize,
    pub root_node: u32,
    pub root_name: String,
    pub removed_nodes: Vec<u32>,
    pub points_freed: usize,
    pub dps_delta_pct: f64,
    pub ehp_delta_pct: f64,
    pub life_delta: f64,
    pub loss_per_point: f64,
    pub safe: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub protection_reasons: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TreePruneReport {
    pub objective: String,
    pub max_cluster: usize,
    pub can_refund: bool,
    pub branches_evaluated: usize,
    pub candidates: Vec<PruneBranchRow>,
}

pub fn tree_prune(
    req: &CalculateBuildRequest,
    data: &BuildData,
    opts: &TreePruneOptions,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<TreePruneReport, ApiError> {
    let base_stats = eval_stats(req, data, localize)?;
    let base_deficits = BuildDeficits::from_stats(&base_stats, opts.overcap, 0.0);
    let (build, _) = import_build_from_request_with_classes(req, &data.passive_classes)?;
    let effects = crate::calc_orchestrator::passive_jewel_state(&build, data);
    let allocated = req.allocated_nodes.as_deref().unwrap_or(&[]);
    let filled_sockets: Vec<u32> = req
        .jewels
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(|j| j.socket_node)
        .collect();
    let mut ctx = passive_planning_context(
        data.passive_nodes.values(),
        allocated,
        req.character.as_ref().and_then(|c| c.class_name.as_deref()),
        &[],
        &filled_sockets,
        req.character
            .as_ref()
            .and_then(|c| c.ascendancy_name.as_deref()),
        Some(&effects),
    );
    ctx.protected_nodes.extend(opts.protect.iter().copied());

    let branches = refundable_branches(&ctx, opts.max_cluster.max(1));
    let mut rows = Vec::new();
    for branch in &branches {
        let drop_set: BTreeSet<u32> = branch.deallocate.iter().copied().collect();
        let mut cand = req.clone();
        cand.allocated_nodes = Some(
            allocated
                .iter()
                .copied()
                .filter(|id| !drop_set.contains(id))
                .collect(),
        );
        let Ok(st) = eval_stats(&cand, data, localize) else {
            continue;
        };
        let def = BuildDeficits::from_stats(&st, opts.overcap, 0.0);
        let mut reasons = Vec::new();
        if def.fire_res_deficit > base_deficits.fire_res_deficit + 0.1 {
            reasons.push("breaks_fire_res".to_string());
        }
        if def.cold_res_deficit > base_deficits.cold_res_deficit + 0.1 {
            reasons.push("breaks_cold_res".to_string());
        }
        if def.lightning_res_deficit > base_deficits.lightning_res_deficit + 0.1 {
            reasons.push("breaks_lightning_res".to_string());
        }
        if def.str_deficit > base_deficits.str_deficit + 0.1
            || def.dex_deficit > base_deficits.dex_deficit + 0.1
            || def.int_deficit > base_deficits.int_deficit + 0.1
        {
            reasons.push("breaks_attributes".to_string());
        }
        if def.spirit_deficit > base_deficits.spirit_deficit + 0.1 {
            reasons.push("breaks_spirit".to_string());
        }
        let dps_delta_pct = pct_delta(primary_dps(&base_stats), primary_dps(&st));
        let ehp_delta_pct = pct_delta(
            stat_or(&base_stats, "TotalEHP", 0.0),
            stat_or(&st, "TotalEHP", 0.0),
        );
        let life_delta = stat_or(&st, "Life", 0.0) - stat_or(&base_stats, "Life", 0.0);
        // Loss is positive when removing the branch lowers the objective score.
        let score_change = objective_score(&base_stats, &st, opts.objective);
        let loss_per_point = (-score_change) / (branch.deallocate.len().max(1) as f64);
        let root_name = data
            .passive_nodes
            .get(&branch.target)
            .and_then(|n| n.name.as_deref())
            .unwrap_or("<unnamed>")
            .to_string();
        rows.push(PruneBranchRow {
            rank: 0,
            root_node: branch.target,
            root_name,
            removed_nodes: branch.deallocate.clone(),
            points_freed: branch.deallocate.len(),
            dps_delta_pct,
            ehp_delta_pct,
            life_delta,
            loss_per_point,
            safe: reasons.is_empty(),
            protection_reasons: reasons,
        });
    }

    // Rank safe branches first by lowest loss_per_point (most points freed on ties).
    rows.sort_by(|a, b| {
        b.safe
            .cmp(&a.safe)
            .then_with(|| a.loss_per_point.total_cmp(&b.loss_per_point))
            .then_with(|| b.points_freed.cmp(&a.points_freed))
            .then_with(|| a.root_node.cmp(&b.root_node))
    });
    rows.truncate(opts.limit.max(1));
    for (idx, r) in rows.iter_mut().enumerate() {
        r.rank = idx + 1;
    }

    Ok(TreePruneReport {
        objective: opts.objective.as_str().to_string(),
        max_cluster: opts.max_cluster,
        can_refund: ctx.can_refund,
        branches_evaluated: branches.len(),
        candidates: rows,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct SteinerStep {
    pub target: u32,
    pub target_name: String,
    pub added_nodes: Vec<u32>,
    pub incremental_cost: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct TreeSteinerReport {
    pub seed_count: usize,
    pub targets: Vec<u32>,
    pub total_added_points: usize,
    pub allocation_order: Vec<u32>,
    pub unreachable_targets: Vec<u32>,
    pub steps: Vec<SteinerStep>,
}

fn shortest_unweighted_path(
    graph: &PassiveGraph,
    sources: &BTreeSet<u32>,
    target: u32,
) -> Option<Vec<u32>> {
    if sources.contains(&target) {
        return Some(Vec::new());
    }
    let mut parent: BTreeMap<u32, Option<u32>> = BTreeMap::new();
    let mut queue = VecDeque::new();
    for &s in sources {
        if graph.contains_key(&s) {
            parent.insert(s, None);
            queue.push_back(s);
        }
    }
    while let Some(curr) = queue.pop_front() {
        if let Some(nbrs) = graph.get(&curr) {
            for &next in nbrs {
                if parent.contains_key(&next) {
                    continue;
                }
                parent.insert(next, Some(curr));
                if next == target {
                    let mut path = Vec::new();
                    let mut cursor = Some(target);
                    while let Some(node) = cursor {
                        if sources.contains(&node) {
                            break;
                        }
                        path.push(node);
                        cursor = parent.get(&node).copied().flatten();
                    }
                    path.reverse();
                    return Some(path);
                }
                queue.push_back(next);
            }
        }
    }
    None
}

/// Shortest connected Steiner-tree approximation from `seeds` (current allocated
/// tree or explicit `--from` nodes) covering all `targets`.
pub fn tree_steiner(
    data: &BuildData,
    seeds: &BTreeSet<u32>,
    targets: &[u32],
) -> Result<TreeSteinerReport, ApiError> {
    if targets.is_empty() {
        return Err(ApiError::bad_request(
            "tree steiner requires at least one target node ID",
        ));
    }
    let eligible: Vec<&PassiveNodeDef> = data
        .passive_nodes
        .values()
        .filter(|n| n.ascendancy_id.is_none() && n.kind != PassiveNodeKind::Mastery)
        .collect();
    let graph = build_passive_graph(eligible);
    let mut tree: BTreeSet<u32> = seeds
        .iter()
        .copied()
        .filter(|id| graph.contains_key(id))
        .collect();
    if tree.is_empty() {
        return Err(ApiError::bad_request(
            "no valid main-tree seed nodes found for Steiner routing",
        ));
    }
    let mut remaining: Vec<u32> = targets.to_vec();
    remaining.sort_unstable();
    remaining.dedup();
    let mut allocation_order = Vec::new();
    let mut steps = Vec::new();
    let mut unreachable = Vec::new();

    while !remaining.is_empty() {
        let mut best: Option<(usize, u32, Vec<u32>)> = None;
        for (idx, &t) in remaining.iter().enumerate() {
            if let Some(path) = shortest_unweighted_path(&graph, &tree, t)
                && best
                    .as_ref()
                    .is_none_or(|b| path.len() < b.2.len() || (path.len() == b.2.len() && t < b.1))
            {
                best = Some((idx, t, path));
            }
        }
        let Some((idx, target, path)) = best else {
            unreachable.append(&mut remaining);
            break;
        };
        remaining.remove(idx);
        let cost = path.len();
        for &n in &path {
            if tree.insert(n) {
                allocation_order.push(n);
            }
        }
        let target_name = data
            .passive_nodes
            .get(&target)
            .and_then(|n| n.name.as_deref())
            .unwrap_or("<unnamed>")
            .to_string();
        steps.push(SteinerStep {
            target,
            target_name,
            added_nodes: path,
            incremental_cost: cost,
        });
    }

    // Sanity check: confirm every newly added node stays connected to the initial seeds.
    let target_set: BTreeSet<u32> = targets.iter().copied().collect();
    if let Some(&first_seed) = seeds.iter().find(|s| graph.contains_key(s)) {
        let connected = connected_allocation(&graph, &tree, Some(first_seed), &[]);
        allocation_order.retain(|id| connected.contains(id) || target_set.contains(id));
    }

    Ok(TreeSteinerReport {
        seed_count: seeds.len(),
        targets: targets.to_vec(),
        total_added_points: allocation_order.len(),
        allocation_order,
        unreachable_targets: unreachable,
        steps,
    })
}

#[derive(Debug, Clone)]
pub struct RadiusJewelsOptions {
    pub radius: String,
    pub stat_filter: Option<String>,
    pub limit: usize,
}

impl Default for RadiusJewelsOptions {
    fn default() -> Self {
        Self {
            radius: "large".to_string(),
            stat_filter: None,
            limit: 10,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct RadiusSocketRow {
    pub rank: usize,
    pub socket_node: u32,
    pub allocated: bool,
    pub travel_points: Option<usize>,
    pub roi_tier: &'static str,
    pub notables_in_radius: usize,
    pub allocated_notables: usize,
    pub unallocated_notables: usize,
    pub matching_notables: usize,
    pub keystones_in_radius: usize,
    pub notable_names: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TreeRadiusJewelsReport {
    pub radius_label: String,
    pub inner_units: f64,
    pub outer_units: f64,
    pub stat_filter: Option<String>,
    pub sockets_scanned: usize,
    pub sockets: Vec<RadiusSocketRow>,
}

pub fn tree_radius_jewels(
    req: &CalculateBuildRequest,
    data: &BuildData,
    opts: &RadiusJewelsOptions,
) -> Result<TreeRadiusJewelsReport, ApiError> {
    let want = opts.radius.trim().to_ascii_lowercase().replace('-', " ");
    let bands = data
        .jewel_radii
        .tree_versions
        .values()
        .next_back()
        .ok_or_else(|| ApiError::from("jewel_radii table has no tree versions".to_string()))?;
    let band = bands
        .iter()
        .find(|b| b.label.to_ascii_lowercase() == want)
        .ok_or_else(|| {
            ApiError::bad_request(format!(
                "unknown jewel radius {:?}; expected small, medium, large, or very-large",
                opts.radius
            ))
        })?;
    let mult = data.jewel_radii.distance_multiplier;
    let inner = f64::from(band.inner) * mult;
    let outer = f64::from(band.outer) * mult;
    let inner_sq = inner * inner;
    let outer_sq = outer * outer;

    let effects = import_build_from_request_with_classes(req, &data.passive_classes)
        .ok()
        .map(|(build, _)| crate::calc_orchestrator::passive_jewel_state(&build, data));
    let allocated_slice = req.allocated_nodes.as_deref().unwrap_or(&[]);
    let allocated: BTreeSet<u32> = allocated_slice.iter().copied().collect();
    let ctx = passive_planning_context(
        data.passive_nodes.values(),
        allocated_slice,
        req.character.as_ref().and_then(|c| c.class_name.as_deref()),
        &[],
        &[],
        req.character
            .as_ref()
            .and_then(|c| c.ascendancy_name.as_deref()),
        effects.as_ref(),
    );
    let routes = allocation_routes(&ctx.graph, &ctx.allocated, ctx.root, &ctx.grants, 30);

    let filter_lower = opts
        .stat_filter
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let main_nodes: Vec<&PassiveNodeDef> = data
        .passive_nodes
        .values()
        .filter(|n| n.ascendancy_id.is_none() && n.x.is_some() && n.y.is_some())
        .collect();
    let mut rows = Vec::new();
    for socket in main_nodes
        .iter()
        .copied()
        .filter(|n| n.kind == PassiveNodeKind::JewelSocket)
    {
        let (sx, sy) = (socket.x.unwrap_or(0.0), socket.y.unwrap_or(0.0));
        let mut notables_in = 0usize;
        let mut alloc_notables = 0usize;
        let mut matching = 0usize;
        let mut keystones = 0usize;
        let mut names = Vec::new();
        for node in &main_nodes {
            if node.skill == socket.skill {
                continue;
            }
            let dx = node.x.unwrap_or(0.0) - sx;
            let dy = node.y.unwrap_or(0.0) - sy;
            let dist_sq = dx * dx + dy * dy;
            if dist_sq < inner_sq || dist_sq > outer_sq {
                continue;
            }
            match node.kind {
                PassiveNodeKind::Notable => {
                    notables_in += 1;
                    if allocated.contains(&node.skill) {
                        alloc_notables += 1;
                    }
                    let stat_hit = filter_lower.as_deref().is_none_or(|needle| {
                        node.stats
                            .iter()
                            .any(|s| s.to_ascii_lowercase().contains(needle))
                            || node
                                .name
                                .as_deref()
                                .is_some_and(|nm| nm.to_ascii_lowercase().contains(needle))
                    });
                    if stat_hit {
                        matching += 1;
                        if let Some(nm) = node.name.as_deref() {
                            names.push(nm.to_string());
                        }
                    }
                }
                PassiveNodeKind::Keystone => keystones += 1,
                _ => {}
            }
        }
        names.sort();
        let is_alloc = allocated.contains(&socket.skill);
        let travel = if is_alloc {
            Some(0)
        } else {
            routes.get(&socket.skill).map(|p| p.len())
        };
        let roi_tier = match (travel, matching) {
            (Some(t), m) if t <= 2 && m >= 4 => "green",
            (Some(t), m) if t <= 5 && m >= 2 => "yellow",
            _ => "red",
        };
        rows.push(RadiusSocketRow {
            rank: 0,
            socket_node: socket.skill,
            allocated: is_alloc,
            travel_points: travel,
            roi_tier,
            notables_in_radius: notables_in,
            allocated_notables: alloc_notables,
            unallocated_notables: notables_in.saturating_sub(alloc_notables),
            matching_notables: matching,
            keystones_in_radius: keystones,
            notable_names: names,
        });
    }

    let sockets_scanned = rows.len();
    rows.sort_by(|a, b| {
        let a_score = (a.matching_notables as f64 * 2.0 + a.allocated_notables as f64)
            / (a.travel_points.unwrap_or(30) as f64 + 1.0);
        let b_score = (b.matching_notables as f64 * 2.0 + b.allocated_notables as f64)
            / (b.travel_points.unwrap_or(30) as f64 + 1.0);
        b_score
            .total_cmp(&a_score)
            .then_with(|| b.matching_notables.cmp(&a.matching_notables))
            .then_with(|| a.socket_node.cmp(&b.socket_node))
    });
    rows.truncate(opts.limit.max(1));
    for (idx, r) in rows.iter_mut().enumerate() {
        r.rank = idx + 1;
    }

    Ok(TreeRadiusJewelsReport {
        radius_label: band.label.clone(),
        inner_units: inner,
        outer_units: outer,
        stat_filter: opts.stat_filter.clone(),
        sockets_scanned,
        sockets: rows,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct TreeUpgradeRow {
    pub rank: usize,
    pub tier: &'static str,
    pub target_node: u32,
    pub target_name: String,
    pub points_cost: usize,
    pub path: Vec<u32>,
    pub dps_delta_pct: f64,
    pub ehp_delta_pct: f64,
    pub score_per_point: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TreePlanReport {
    pub objective: String,
    pub point_budget: usize,
    pub safe_prune_candidates: Vec<PruneBranchRow>,
    pub upgrade_notables: Vec<TreeUpgradeRow>,
    pub top_jewel_sockets: Vec<RadiusSocketRow>,
}

pub fn tree_plan(
    req: &CalculateBuildRequest,
    data: &BuildData,
    objective: SolverObjective,
    point_budget: usize,
    limit: usize,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<TreePlanReport, ApiError> {
    let base_stats = eval_stats(req, data, localize)?;
    let prune = tree_prune(
        req,
        data,
        &TreePruneOptions {
            objective,
            max_cluster: 8,
            protect: BTreeSet::new(),
            limit: limit.min(8),
            overcap: 0.0,
        },
        localize,
    )?;
    let safe_prune_candidates: Vec<PruneBranchRow> = prune
        .candidates
        .into_iter()
        .filter(|c| c.safe)
        .take(limit.min(6))
        .collect();

    let (build, _) = import_build_from_request_with_classes(req, &data.passive_classes)?;
    let effects = crate::calc_orchestrator::passive_jewel_state(&build, data);
    let allocated = req.allocated_nodes.as_deref().unwrap_or(&[]);
    let ctx = passive_planning_context(
        data.passive_nodes.values(),
        allocated,
        req.character.as_ref().and_then(|c| c.class_name.as_deref()),
        &[],
        &[],
        req.character
            .as_ref()
            .and_then(|c| c.ascendancy_name.as_deref()),
        Some(&effects),
    );
    let budget = point_budget.clamp(1, 10);
    let routes = allocation_routes(&ctx.graph, &ctx.allocated, ctx.root, &ctx.grants, budget);
    let mut notable_targets: Vec<(u32, Vec<u32>)> = routes
        .into_iter()
        .filter(|(id, p)| {
            !p.is_empty()
                && data
                    .passive_nodes
                    .get(id)
                    .is_some_and(|n| n.kind == PassiveNodeKind::Notable)
        })
        .collect();
    notable_targets.sort_by(|a, b| {
        let sa = data
            .passive_nodes
            .get(&a.0)
            .map(|n| notable_prefilter_score(n, objective))
            .unwrap_or(0);
        let sb = data
            .passive_nodes
            .get(&b.0)
            .map(|n| notable_prefilter_score(n, objective))
            .unwrap_or(0);
        a.1.len()
            .cmp(&b.1.len())
            .then_with(|| sb.cmp(&sa))
            .then_with(|| a.0.cmp(&b.0))
    });
    notable_targets.truncate(36);

    let mut upgrades = Vec::new();
    for (target, path) in notable_targets {
        let mut cand = req.clone();
        let list = cand.allocated_nodes.get_or_insert_with(Vec::new);
        for &id in &path {
            if !list.contains(&id) {
                list.push(id);
            }
        }
        let Ok(st) = eval_stats(&cand, data, localize) else {
            continue;
        };
        let score = objective_score(&base_stats, &st, objective);
        if score <= 0.0 {
            continue;
        }
        let tier = match path.len() {
            1..=2 => "near",
            3..=5 => "mid",
            _ => "far",
        };
        let target_name = data
            .passive_nodes
            .get(&target)
            .and_then(|n| n.name.as_deref())
            .unwrap_or("<unnamed>")
            .to_string();
        upgrades.push(TreeUpgradeRow {
            rank: 0,
            tier,
            target_node: target,
            target_name,
            points_cost: path.len(),
            score_per_point: score / (path.len() as f64),
            path,
            dps_delta_pct: pct_delta(primary_dps(&base_stats), primary_dps(&st)),
            ehp_delta_pct: pct_delta(
                stat_or(&base_stats, "TotalEHP", 0.0),
                stat_or(&st, "TotalEHP", 0.0),
            ),
        });
    }
    upgrades.sort_by(|a, b| {
        b.score_per_point
            .total_cmp(&a.score_per_point)
            .then_with(|| a.points_cost.cmp(&b.points_cost))
            .then_with(|| a.target_node.cmp(&b.target_node))
    });
    upgrades.truncate(limit.max(1));
    for (idx, u) in upgrades.iter_mut().enumerate() {
        u.rank = idx + 1;
    }

    let jewels = tree_radius_jewels(
        req,
        data,
        &RadiusJewelsOptions {
            radius: "large".to_string(),
            stat_filter: None,
            limit: 5,
        },
    )?;

    Ok(TreePlanReport {
        objective: objective.as_str().to_string(),
        point_budget: budget,
        safe_prune_candidates,
        upgrade_notables: upgrades,
        top_jewel_sockets: jewels.sockets,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_node(
        skill: u32,
        name: &str,
        kind: &str,
        x: f64,
        y: f64,
        conns: &[u32],
        stats: &[&str],
    ) -> PassiveNodeDef {
        serde_json::from_value(serde_json::json!({
            "skill": skill,
            "id": format!("n_{skill}"),
            "name": name,
            "kind": kind,
            "x": x,
            "y": y,
            "connections": conns,
            "stats": stats,
        }))
        .unwrap()
    }

    #[test]
    fn steiner_connects_multiple_targets_along_shortest_shared_path() {
        let mut data = BuildData::empty();
        // Chain: 1 -- 2 -- 3 -- 4 (target A)
        //                  \-- 5 (target B)
        data.passive_nodes
            .insert(1, synthetic_node(1, "Start", "normal", 0.0, 0.0, &[2], &[]));
        data.passive_nodes.insert(
            2,
            synthetic_node(2, "Travel", "normal", 10.0, 0.0, &[1, 3], &[]),
        );
        data.passive_nodes.insert(
            3,
            synthetic_node(3, "Hub", "normal", 20.0, 0.0, &[2, 4, 5], &[]),
        );
        data.passive_nodes.insert(
            4,
            synthetic_node(
                4,
                "Notable A",
                "notable",
                30.0,
                0.0,
                &[3],
                &["+20 to maximum Life"],
            ),
        );
        data.passive_nodes.insert(
            5,
            synthetic_node(
                5,
                "Notable B",
                "notable",
                20.0,
                10.0,
                &[3],
                &["+15% to Fire Resistance"],
            ),
        );

        let seeds = BTreeSet::from([1u32]);
        let report = tree_steiner(&data, &seeds, &[4, 5]).unwrap();
        assert_eq!(report.total_added_points, 4); // 2, 3, 4, 5 (shares 2 and 3!)
        assert!(report.unreachable_targets.is_empty());
        assert_eq!(report.allocation_order.len(), 4);
    }

    #[test]
    fn radius_jewels_scans_notables_inside_scaled_radius() {
        let mut data = BuildData::empty();
        data.passive_nodes.insert(
            10,
            synthetic_node(10, "Socket", "jewel_socket", 0.0, 0.0, &[11], &[]),
        );
        data.passive_nodes.insert(
            11,
            synthetic_node(
                11,
                "Close Notable",
                "notable",
                500.0,
                0.0,
                &[10],
                &["+30 to maximum Life"],
            ),
        );
        data.passive_nodes.insert(
            12,
            synthetic_node(
                12,
                "Far Notable",
                "notable",
                5000.0,
                0.0,
                &[],
                &["+30 to maximum Life"],
            ),
        );

        let req = CalculateBuildRequest::default();
        let report = tree_radius_jewels(
            &req,
            &data,
            &RadiusJewelsOptions {
                radius: "large".to_string(),
                stat_filter: Some("life".to_string()),
                limit: 5,
            },
        )
        .unwrap();
        assert_eq!(report.sockets_scanned, 1);
        assert_eq!(report.sockets[0].socket_node, 10);
        assert_eq!(report.sockets[0].notables_in_radius, 1);
        assert_eq!(report.sockets[0].matching_notables, 1);
        assert_eq!(
            report.sockets[0].notable_names,
            vec!["Close Notable".to_string()]
        );
    }
}
