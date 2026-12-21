//! Joint jewel + passive tree upgrade planner.
//!
//! Mirrors `web/src/lib/jewelPassivePlanner.ts`: validates candidate jewels (including
//! socket reachability and `Limited to: N` unique limits), evaluates each candidate
//! against its own engine-derived `PassiveJewelState` topology, and re-verifies top
//! complete states with full build calculations.

use std::collections::{BTreeMap, BTreeSet};

use pobr_data::catalog::{PassiveNodeDef, PassiveNodeKind};
use serde::{Deserialize, Serialize};

use super::equipment::{
    EquipmentServices, ItemRarity, contains_cjk, item_rarity, read_copied_item,
    validate_replacement,
};
use super::objective::{
    Objective, PlannerBuildSnapshot, VariantEvaluator, all_stats_finite, collect_snapshot_stats,
    compare_objective_stats, feasible_of, objective_collect_stats,
};
use super::passive::{
    PASSIVE_POINT_LIMIT, PassivePlan, PassivePlanMode, allocation_paths, allocation_routes,
    connected_allocation, passive_planning_context, plan_key, refundable_branches,
};
use super::trade::{TradeBase, TradeCatalog};
use super::union_preserving_order;
use crate::api::ApiError;
use crate::api::analysis::VariantInput;
use crate::api::request::{CalculateBuildRequest, JewelInput};
use crate::jewel_tree::PassiveJewelState;

pub const JEWEL_PASSIVE_CANDIDATE_LIMIT: usize = 8;
pub const JEWEL_PASSIVE_PLAN_LIMIT: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JewelPassiveCandidate {
    pub id: String,
    pub label: String,
    pub jewel: JewelInput,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct JewelPassivePlan {
    pub allocate: Vec<u32>,
    pub deallocate: Vec<u32>,
    pub target: u32,
    pub candidate_id: Option<String>,
    pub candidate_label: String,
    pub jewels: Vec<JewelInput>,
    pub allocated_nodes: Vec<u32>,
    pub attribute_choices: BTreeMap<u32, String>,
    pub stats: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct JewelPassivePlannerResult {
    pub baseline: BTreeMap<String, f64>,
    pub plans: Vec<JewelPassivePlan>,
    pub evaluated: usize,
    pub limited: bool,
    pub unmodeled: usize,
    pub diagnostics: Vec<String>,
}

fn unique_jewel_name(text: &str) -> Option<String> {
    let lines: Vec<&str> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    let header = lines
        .iter()
        .position(|line| item_rarity(line) == Some(ItemRarity::Unique))?;
    lines
        .get(header + 1)
        .map(|line| line.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn parse_limited_to(text: &str) -> Option<&str> {
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw).trim();
        if line
            .get(..11)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("Limited to:"))
        {
            return Some(line[11..].trim());
        }
    }
    None
}

pub struct JewelPassivePlannerOptions<'a> {
    pub request: &'a CalculateBuildRequest,
    pub nodes: &'a [PassiveNodeDef],
    pub class_name: Option<&'a str>,
    pub ascendancy: Option<&'a str>,
    pub exclusive_nodes: &'a [u32],
    pub candidates: &'a [JewelPassiveCandidate],
    pub points: usize,
    pub mode: PassivePlanMode,
    pub objective: &'a Objective,
    pub catalog: &'a TradeCatalog,
    pub extra_jewel_bases: &'a [TradeBase],
}

/// Searches each jewel candidate against its own engine-derived topology, then
/// re-verifies top complete states via full build calculation.
pub fn plan_jewel_passive_upgrades(
    options: &JewelPassivePlannerOptions<'_>,
    services: &mut impl EquipmentServices,
    evaluator: &mut impl VariantEvaluator,
) -> Result<JewelPassivePlannerResult, ApiError> {
    let mut result = JewelPassivePlannerResult {
        baseline: BTreeMap::new(),
        plans: Vec::new(),
        evaluated: 0,
        limited: false,
        unmodeled: 0,
        diagnostics: Vec::new(),
    };
    let unique_ids: BTreeSet<&str> = options.candidates.iter().map(|c| c.id.as_str()).collect();
    if unique_ids.len() != options.candidates.len() {
        return Err(ApiError::bad_request("Candidate IDs must be unique"));
    }
    if !options.exclusive_nodes.is_empty() {
        return Err(ApiError::bad_request(
            "Weapon-exclusive passives are not supported by joint planning",
        ));
    }
    if options.points < 1 || options.points > PASSIVE_POINT_LIMIT {
        return Err(ApiError::bad_request(
            "Passive point budget must be between 1 and 8",
        ));
    }
    let budget = options.points;

    let mut merged_catalog = options.catalog.clone();
    for base in options.extra_jewel_bases {
        if !merged_catalog
            .bases
            .iter()
            .any(|existing| existing.name == base.name)
        {
            merged_catalog.bases.push(base.clone());
        }
    }

    let collect_stats = objective_collect_stats(options.objective);
    let want_full_dps = crate::api::request::requests_full_dps(collect_stats.iter().copied());
    let mut baseline_req = options.request.clone();
    baseline_req.full_dps |= want_full_dps;
    let before = services.calculate_build(&baseline_req)?;
    result.evaluated += 1;
    result.baseline = collect_snapshot_stats(&before, &collect_stats);
    if !all_stats_finite(&result.baseline) {
        return Err(ApiError::from(
            "Current build calculation contains non-finite stats".to_owned(),
        ));
    }
    if before.tree_effects.class_starts.is_empty() {
        return Err(ApiError::bad_request(
            "Jewel topology is unavailable for this tree version",
        ));
    }
    if !before.item_errors.is_empty() {
        return Err(ApiError::bad_request(
            "Current build contains item calculation errors",
        ));
    }
    let baseline_effects = before.tree_effects.clone();
    result
        .diagnostics
        .extend(before.unsupported_modifiers.iter().cloned());
    result
        .diagnostics
        .extend(baseline_effects.warnings.iter().cloned());

    let original_vec = options
        .request
        .allocated_nodes
        .as_deref()
        .unwrap_or(&[])
        .to_vec();
    let original: BTreeSet<u32> = original_vec.iter().copied().collect();
    let current_jewels = options.request.jewels.as_deref().unwrap_or(&[]).to_vec();
    let baseline_unsupported: BTreeSet<String> =
        before.unsupported_modifiers.iter().cloned().collect();
    let baseline_warnings: BTreeSet<String> = baseline_effects.warnings.iter().cloned().collect();
    let filled: Vec<u32> = current_jewels.iter().map(|j| j.socket_node).collect();

    let make_context = |allocated: &[u32], jewels: &[JewelInput], effects: &PassiveJewelState| {
        let filtered_nodes: Vec<&PassiveNodeDef> = options
            .nodes
            .iter()
            .filter(|n| !effects.unresolved.contains(&n.skill) || original.contains(&n.skill))
            .collect();
        let socket_ids: Vec<u32> = jewels.iter().map(|j| j.socket_node).collect();
        passive_planning_context(
            filtered_nodes,
            allocated,
            options.class_name,
            &[],
            &socket_ids,
            options.ascendancy,
            Some(effects),
        )
    };

    let original_context = make_context(&original_vec, &current_jewels, &baseline_effects);
    if original_context.root.is_none() {
        return Err(ApiError::bad_request(
            "Class root is unavailable for this tree version",
        ));
    }
    if options.mode == PassivePlanMode::Reallocate && !original_context.can_refund {
        return Err(ApiError::bad_request(
            "Current passive allocation cannot be safely refunded",
        ));
    }
    let previously_connected = connected_allocation(
        &original_context.graph,
        &original_context.allocated,
        original_context.root,
        &baseline_effects.allocation_grants,
    );
    let protected_original = original_context.protected_nodes.clone();

    let mut choices: Vec<Option<&JewelPassiveCandidate>> = vec![None];
    for c in options
        .candidates
        .iter()
        .take(JEWEL_PASSIVE_CANDIDATE_LIMIT)
    {
        choices.push(Some(c));
    }
    result.limited = options.candidates.len() > JEWEL_PASSIVE_CANDIDATE_LIMIT;

    let base_names: Vec<String> = merged_catalog
        .bases
        .iter()
        .map(|b| b.name.clone())
        .collect();
    let mut cached_aliases: Option<BTreeMap<String, Vec<String>>> = None;

    let acceptable = |snapshot: &PlannerBuildSnapshot,
                      label: &str,
                      result: &mut JewelPassivePlannerResult|
     -> bool {
        let unsupported: Vec<String> = snapshot
            .unsupported_modifiers
            .iter()
            .filter(|line| !baseline_unsupported.contains(line.as_str()))
            .cloned()
            .collect();
        let warnings: Vec<String> = snapshot
            .tree_effects
            .warnings
            .iter()
            .filter(|line| !baseline_warnings.contains(line.as_str()))
            .cloned()
            .collect();
        if !unsupported.is_empty() || !warnings.is_empty() {
            result.unmodeled += 1;
            for line in unsupported.into_iter().chain(warnings) {
                result.diagnostics.push(format!("{label}: {line}"));
            }
            return false;
        }
        if !snapshot.item_errors.is_empty() || snapshot.tree_effects.class_starts.is_empty() {
            let msg = if !snapshot.item_errors.is_empty() {
                "Item calculation failed"
            } else {
                "Jewel topology unavailable"
            };
            result.diagnostics.push(format!("{label}: {msg}"));
            return false;
        }
        true
    };

    for choice in choices {
        let label = choice.map_or("Current jewels", |c| c.label.as_str());
        let socket = choice.map(|c| c.jewel.socket_node);
        let mut path: Vec<u32> = Vec::new();
        let mut jewels = current_jewels.clone();

        if let Some(cand) = choice {
            let sock = cand.jewel.socket_node;
            let is_socket = options
                .nodes
                .iter()
                .find(|n| n.skill == sock)
                .is_some_and(|n| n.kind == PassiveNodeKind::JewelSocket);
            if !is_socket || !original_context.by_id.contains_key(&sock) {
                result
                    .diagnostics
                    .push(format!("{label}: Invalid main-tree jewel socket"));
                continue;
            }
            let routes = allocation_routes(
                &original_context.graph,
                &original_context.allocated,
                original_context.root,
                &original_context.grants,
                budget,
            );
            let Some(route) = routes.get(&sock) else {
                result
                    .diagnostics
                    .push(format!("{label}: Socket is outside the point budget"));
                continue;
            };
            path = route.clone();
            let copied = match read_copied_item(&cand.jewel.text) {
                Ok(c) => c,
                Err(err) => {
                    result.diagnostics.push(format!("{label}: {}", err.message));
                    continue;
                }
            };
            let aliases = if contains_cjk(&copied.normalized) {
                cached_aliases.get_or_insert_with(|| services.base_aliases(&base_names))
            } else {
                static EMPTY: BTreeMap<String, Vec<String>> = BTreeMap::new();
                &EMPTY
            };
            let mut val_req = options.request.clone();
            val_req.allocated_nodes = Some(union_preserving_order(&original_vec, &path));
            if let Err(err) = validate_replacement(
                &val_req,
                &format!("Jewel@{sock}"),
                &copied.normalized,
                &merged_catalog,
                aliases,
            ) {
                result.diagnostics.push(format!("{label}: {}", err.message));
                continue;
            }
            jewels.retain(|j| j.socket_node != sock);
            jewels.push(JewelInput {
                socket_node: sock,
                text: copied.source.clone(),
                timeless_choices: cand.jewel.timeless_choices.clone(),
            });
            if let Some(limit_str) = parse_limited_to(&copied.normalized) {
                let parsed_limit = (!limit_str.is_empty()
                    && limit_str.bytes().all(|b| b.is_ascii_digit()))
                .then(|| limit_str.parse::<usize>().ok())
                .flatten();
                let u_name = unique_jewel_name(&copied.normalized);
                let (Some(limit), Some(name)) = (parsed_limit, u_name) else {
                    result
                        .diagnostics
                        .push(format!("{label}: Jewel limit cannot be verified"));
                    continue;
                };
                let count = jewels
                    .iter()
                    .filter(|j| unique_jewel_name(&j.text).as_deref() == Some(name.as_str()))
                    .count();
                if count > limit {
                    result
                        .diagnostics
                        .push(format!("{label}: Jewel limit exceeded"));
                    continue;
                }
            }
        }

        let mut seed_request = options.request.clone();
        seed_request.jewels = Some(jewels.clone());
        seed_request.allocated_nodes = Some(union_preserving_order(&original_vec, &path));
        let mut seed_response = if choice.is_some() {
            match services.calculate_build(&seed_request) {
                Ok(resp) => {
                    result.evaluated += 1;
                    resp
                }
                Err(err) => {
                    result.diagnostics.push(format!("{label}: {}", err.message));
                    continue;
                }
            }
        } else {
            before.clone()
        };
        if !acceptable(&seed_response, label, &mut result) {
            continue;
        }
        let mut context = make_context(
            seed_request.allocated_nodes.as_deref().unwrap_or(&[]),
            &jewels,
            &seed_response.tree_effects,
        );
        let reachable = connected_allocation(
            &context.graph,
            &context.allocated,
            context.root,
            &context.grants,
        );
        let forced: Vec<u32> = original
            .iter()
            .copied()
            .filter(|id| previously_connected.contains(id) && !reachable.contains(id))
            .collect();
        if !forced.is_empty() && options.mode == PassivePlanMode::Allocate {
            result.diagnostics.push(format!(
                "{label}: Replacement would disconnect existing passive allocations"
            ));
            continue;
        }
        if forced.len() > budget
            || forced
                .iter()
                .any(|id| protected_original.contains(id) || context.protected_nodes.contains(id))
        {
            result.diagnostics.push(format!(
                "{label}: Dependent refunds exceed the budget or include protected nodes"
            ));
            continue;
        }
        if !forced.is_empty() {
            let forced_set: BTreeSet<u32> = forced.iter().copied().collect();
            let trimmed: Vec<u32> = seed_request
                .allocated_nodes
                .as_deref()
                .unwrap_or(&[])
                .iter()
                .copied()
                .filter(|id| !forced_set.contains(id))
                .collect();
            seed_request.allocated_nodes = Some(trimmed);
            seed_response = match services.calculate_build(&seed_request) {
                Ok(resp) => {
                    result.evaluated += 1;
                    resp
                }
                Err(err) => {
                    result.diagnostics.push(format!("{label}: {}", err.message));
                    continue;
                }
            };
            if !acceptable(&seed_response, label, &mut result) {
                continue;
            }
            context = make_context(
                seed_request.allocated_nodes.as_deref().unwrap_or(&[]),
                &jewels,
                &seed_response.tree_effects,
            );
        }

        let is_valid = |plan: &PassivePlan, effects: &PassiveJewelState| -> bool {
            let added: BTreeSet<u32> = plan.allocate.iter().copied().collect();
            let removed: BTreeSet<u32> = plan.deallocate.iter().copied().collect();
            if added.len() != plan.allocate.len()
                || removed.len() != plan.deallocate.len()
                || added
                    .iter()
                    .any(|id| original.contains(id) || removed.contains(id))
                || removed
                    .iter()
                    .any(|id| !original.contains(id) || protected_original.contains(id))
            {
                return false;
            }
            let budget_ok = match options.mode {
                PassivePlanMode::Allocate => removed.is_empty() && added.len() <= budget,
                PassivePlanMode::Reallocate => {
                    removed.len() <= budget && added.len() <= removed.len()
                }
            };
            if !budget_ok {
                return false;
            }
            let mut final_nodes: Vec<u32> = original_vec
                .iter()
                .copied()
                .filter(|id| !removed.contains(id))
                .collect();
            final_nodes.extend(plan.allocate.iter().copied());
            let final_set: BTreeSet<u32> = final_nodes.iter().copied().collect();
            if let Some(sock) = socket
                && !final_set.contains(&sock)
            {
                return false;
            }
            if filled
                .iter()
                .any(|id| original.contains(id) && !final_set.contains(id))
            {
                return false;
            }
            let final_context = make_context(&final_nodes, &jewels, effects);
            if final_context.root.is_none()
                || added.iter().any(|id| {
                    !final_context.by_id.contains_key(id)
                        || final_context.roots.contains(id)
                        || effects.unresolved.contains(id)
                        || baseline_effects.unresolved.contains(id)
                })
            {
                return false;
            }
            if final_nodes.iter().any(|id| {
                final_context
                    .by_id
                    .get(id)
                    .and_then(|n| n.unlock_constraint.as_ref())
                    .is_some_and(|c| c.nodes.iter().any(|req| !final_set.contains(req)))
            }) {
                return false;
            }
            let connected = connected_allocation(
                &final_context.graph,
                &final_context.allocated,
                final_context.root,
                &final_context.grants,
            );
            final_nodes.iter().all(|id| {
                (!previously_connected.contains(id) && !added.contains(id))
                    || connected.contains(id)
            })
        };

        let seed = PassivePlan {
            allocate: path.clone(),
            deallocate: forced.clone(),
            target: socket.or(context.root).unwrap_or(0),
        };
        let mut probe_keys: BTreeSet<(Vec<u32>, Vec<u32>)> = BTreeSet::new();
        let mut probes: Vec<PassivePlan> = Vec::new();
        let mut add_probe = |plan: PassivePlan| {
            if is_valid(&plan, &seed_response.tree_effects) && probe_keys.insert(plan_key(&plan)) {
                probes.push(plan);
            }
        };
        add_probe(seed.clone());

        let path_set: BTreeSet<u32> = path.iter().copied().collect();
        let refund_branches: Vec<PassivePlan> = if options.mode == PassivePlanMode::Reallocate {
            refundable_branches(&context, budget.saturating_sub(forced.len()))
                .into_iter()
                .filter(|plan| {
                    !plan
                        .deallocate
                        .iter()
                        .any(|id| path_set.contains(id) || protected_original.contains(id))
                })
                .collect()
        } else {
            Vec::new()
        };
        if refund_branches.len() > 12 {
            result.limited = true;
        }
        let mut refund_seeds: Vec<Vec<u32>> = vec![Vec::new()];
        for branch in refund_branches.iter().take(12) {
            refund_seeds.push(branch.deallocate.clone());
        }

        let seed_alloc_slice = seed_request.allocated_nodes.as_deref().unwrap_or(&[]);
        for refund in &refund_seeds {
            let removed = union_preserving_order(&forced, refund);
            let total_avail = match options.mode {
                PassivePlanMode::Allocate => budget,
                PassivePlanMode::Reallocate => removed.len(),
            };
            if total_avail < path.len() {
                continue;
            }
            let remaining_budget = total_avail - path.len();
            let refund_set: BTreeSet<u32> = refund.iter().copied().collect();
            let remaining: BTreeSet<u32> = seed_alloc_slice
                .iter()
                .copied()
                .filter(|id| !refund_set.contains(id))
                .collect();
            add_probe(PassivePlan {
                deallocate: removed.clone(),
                ..seed.clone()
            });
            let removed_set: BTreeSet<u32> = removed.iter().copied().collect();
            let paths: Vec<PassivePlan> = allocation_paths(&context, &remaining, remaining_budget)
                .into_iter()
                .filter(|plan| {
                    !plan.allocate.iter().any(|id| {
                        removed_set.contains(id) || baseline_effects.unresolved.contains(id)
                    })
                })
                .collect();
            let cap = if refund_seeds.len() > 1 { 18 } else { 254 };
            if paths.len() > cap {
                result.limited = true;
            }
            for plan in paths.into_iter().take(cap) {
                add_probe(PassivePlan {
                    allocate: union_preserving_order(&path, &plan.allocate),
                    deallocate: removed.clone(),
                    target: plan.target,
                });
            }
        }

        if probes.len() > 256 {
            result.limited = true;
        }
        let first_plans: Vec<PassivePlan> = probes.into_iter().take(256).collect();
        if first_plans.is_empty() {
            result.diagnostics.push(format!(
                "{label}: No legal allocation within the point budget"
            ));
            continue;
        }

        type EvaluatedPassiveBatch = Vec<(PassivePlan, BTreeMap<String, f64>)>;
        let forced_set: BTreeSet<u32> = forced.iter().copied().collect();
        let mut run_batch = |plans: &[PassivePlan],
                             result: &mut JewelPassivePlannerResult|
         -> Result<EvaluatedPassiveBatch, ApiError> {
            let variants: Vec<VariantInput> = plans
                .iter()
                .map(|plan| VariantInput {
                    allocate_nodes: plan
                        .allocate
                        .iter()
                        .copied()
                        .filter(|id| !path_set.contains(id))
                        .collect(),
                    deallocate_nodes: plan
                        .deallocate
                        .iter()
                        .copied()
                        .filter(|id| !forced_set.contains(id))
                        .collect(),
                    ..Default::default()
                })
                .collect();
            let response = evaluator.evaluate(&seed_request, &variants, &collect_stats)?;
            result.evaluated += response.results.len();
            let mut rows = Vec::new();
            for row in response.results {
                if let Some(err) = row.error {
                    result.diagnostics.push(format!("{label}: {err}"));
                    continue;
                }
                let unsup: Vec<String> = row
                    .unsupported
                    .into_iter()
                    .filter(|line| !baseline_unsupported.contains(line.as_str()))
                    .collect();
                if !unsup.is_empty() {
                    result.unmodeled += 1;
                    for line in unsup {
                        result.diagnostics.push(format!("{label}: {line}"));
                    }
                    continue;
                }
                if !all_stats_finite(&row.stats) {
                    result.diagnostics.push(format!(
                        "{label}: Candidate calculation contains non-finite stats"
                    ));
                    continue;
                }
                rows.push((plans[row.index].clone(), row.stats));
            }
            rows.sort_unstable_by(|(pa, sa), (pb, sb)| {
                compare_objective_stats(sa, sb, options.objective)
                    .then_with(|| plan_key(pa).cmp(&plan_key(pb)))
            });
            Ok(rows)
        };

        let first_rows = match run_batch(&first_plans, &mut result) {
            Ok(rows) => rows,
            Err(err) => {
                result.diagnostics.push(format!("{label}: {}", err.message));
                continue;
            }
        };

        if first_rows.len() > 32 {
            result.limited = true;
        }
        let beam = &first_rows[..first_rows.len().min(32)];
        let mut union_keys = probe_keys.clone();
        let mut unions = Vec::new();
        for i in 0..beam.len() {
            for j in (i + 1)..beam.len() {
                if beam[i].0.deallocate != beam[j].0.deallocate {
                    continue;
                }
                let plan = PassivePlan {
                    allocate: union_preserving_order(&beam[i].0.allocate, &beam[j].0.allocate),
                    deallocate: beam[i].0.deallocate.clone(),
                    target: beam[i].0.target,
                };
                let key = plan_key(&plan);
                if !union_keys.contains(&key) && is_valid(&plan, &seed_response.tree_effects) {
                    union_keys.insert(key);
                    unions.push(plan);
                }
            }
        }
        let second_cap = JEWEL_PASSIVE_PLAN_LIMIT.saturating_sub(first_plans.len());
        if unions.len() > second_cap {
            result.limited = true;
        }
        let second_plans: Vec<PassivePlan> = unions.into_iter().take(second_cap).collect();
        let second_rows = if second_plans.is_empty() {
            Vec::new()
        } else {
            match run_batch(&second_plans, &mut result) {
                Ok(rows) => rows,
                Err(err) => {
                    result.diagnostics.push(format!("{label}: {}", err.message));
                    continue;
                }
            }
        };

        let mut ranked: Vec<(PassivePlan, BTreeMap<String, f64>)> = first_rows
            .into_iter()
            .chain(second_rows)
            .filter(|(_, stats)| {
                feasible_of(stats, options.objective)
                    && compare_objective_stats(stats, &result.baseline, options.objective).is_lt()
            })
            .collect();
        ranked.sort_unstable_by(|(pa, sa), (pb, sb)| {
            compare_objective_stats(sa, sb, options.objective)
                .then_with(|| plan_key(pa).cmp(&plan_key(pb)))
        });
        if ranked.len() > 20 {
            result.limited = true;
        }

        for (plan, _) in ranked.into_iter().take(20) {
            let dealloc_set: BTreeSet<u32> = plan.deallocate.iter().copied().collect();
            let mut allocated_nodes: Vec<u32> = original_vec
                .iter()
                .copied()
                .filter(|id| !dealloc_set.contains(id))
                .collect();
            allocated_nodes.extend(plan.allocate.iter().copied());
            let alloc_set: BTreeSet<u32> = allocated_nodes.iter().copied().collect();
            let attribute_choices: BTreeMap<u32, String> = options
                .request
                .attribute_choices
                .as_ref()
                .map(|choices| {
                    choices
                        .iter()
                        .filter(|&(id, _)| alloc_set.contains(id))
                        .map(|(&id, v)| (id, v.clone()))
                        .collect()
                })
                .unwrap_or_default();
            let mut verify_req = options.request.clone();
            verify_req.full_dps |= want_full_dps;
            verify_req.jewels = Some(jewels.clone());
            verify_req.allocated_nodes = Some(allocated_nodes.clone());
            if options.request.attribute_choices.is_some() {
                verify_req.attribute_choices = Some(attribute_choices.clone());
            }
            let final_snap = match services.calculate_build(&verify_req) {
                Ok(mut snap) => {
                    snap.stats = collect_snapshot_stats(&snap, &collect_stats);
                    result.evaluated += 1;
                    snap
                }
                Err(err) => {
                    result.diagnostics.push(format!("{label}: {}", err.message));
                    continue;
                }
            };
            if !acceptable(&final_snap, label, &mut result) {
                continue;
            }
            if !is_valid(&plan, &final_snap.tree_effects) {
                result.diagnostics.push(format!(
                    "{label}: Final jewel topology does not support this allocation"
                ));
                continue;
            }
            if !all_stats_finite(&final_snap.stats) {
                result.diagnostics.push(format!(
                    "{label}: Final calculation contains non-finite stats"
                ));
                continue;
            }
            if feasible_of(&final_snap.stats, options.objective)
                && compare_objective_stats(&final_snap.stats, &result.baseline, options.objective)
                    .is_lt()
            {
                result.plans.push(JewelPassivePlan {
                    allocate: plan.allocate,
                    deallocate: plan.deallocate,
                    target: plan.target,
                    candidate_id: choice.map(|c| c.id.clone()),
                    candidate_label: label.to_owned(),
                    jewels: jewels.clone(),
                    allocated_nodes,
                    attribute_choices,
                    stats: final_snap.stats,
                });
            }
        }
    }

    result.plans.sort_by(|a, b| {
        compare_objective_stats(&a.stats, &b.stats, options.objective)
            .then_with(|| {
                (a.allocate.len() + a.deallocate.len())
                    .cmp(&(b.allocate.len() + b.deallocate.len()))
            })
            .then_with(|| a.candidate_id.cmp(&b.candidate_id))
            .then_with(|| a.allocate.cmp(&b.allocate))
    });
    result.plans.truncate(20);
    let mut diag_seen = BTreeSet::new();
    result.diagnostics.retain(|d| diag_seen.insert(d.clone()));
    Ok(result)
}
