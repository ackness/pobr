//! Connected passive-tree routing, refundable branch discovery, and passive upgrade planning.
//!
//! Mirrors `web/src/lib/passiveGraph.ts` and `web/src/lib/passivePlanner.ts` with
//! deterministic `BTreeMap`/`BTreeSet` iteration and tie-breaking.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use pobr_data::catalog::{PassiveNodeDef, PassiveNodeKind};
use serde::{Deserialize, Serialize};

use super::objective::{
    COLLECT_STATS, Objective, VariantEvalRow, VariantEvaluator, all_stats_finite,
    compare_objective_stats, feasible_of,
};
use crate::api::ApiError;
use crate::api::analysis::VariantInput;
use crate::api::request::CalculateBuildRequest;
use crate::jewel_tree::{AllocationGrant, PassiveJewelState};

pub const PASSIVE_PLAN_LIMIT: usize = 512;
pub const PASSIVE_POINT_LIMIT: usize = 8;
const PROBE_LIMIT: usize = 256;

/// Undirected adjacency list with sorted, deduplicated neighbour IDs.
pub type PassiveGraph = BTreeMap<u32, Vec<u32>>;

/// Class start skill IDs (including jewel-granted alternate roots) are implicit roots.
pub fn implicit_class_starts(effects: Option<&PassiveJewelState>) -> BTreeSet<u32> {
    let mut starts = BTreeSet::new();
    if let Some(effects) = effects {
        starts.extend(effects.class_starts.values().copied());
        for grant in &effects.allocation_grants {
            starts.extend(grant.roots.iter().copied());
        }
    }
    starts
}

/// Builds an undirected passive graph (only connecting nodes sharing the same `ascendancy_id`).
pub fn build_passive_graph<'a>(
    nodes: impl IntoIterator<Item = &'a PassiveNodeDef>,
) -> PassiveGraph {
    let by_id: BTreeMap<u32, &'a PassiveNodeDef> =
        nodes.into_iter().map(|node| (node.skill, node)).collect();
    let mut graph: PassiveGraph = by_id.keys().map(|&id| (id, Vec::new())).collect();
    for (&skill, node) in &by_id {
        for &other in &node.connections {
            let Some(target) = by_id.get(&other) else {
                continue;
            };
            if node.ascendancy_id != target.ascendancy_id {
                continue;
            }
            graph.entry(skill).or_default().push(other);
            graph.entry(other).or_default().push(skill);
        }
    }
    for neighbours in graph.values_mut() {
        neighbours.sort_unstable();
        neighbours.dedup();
    }
    graph
}

pub fn class_start_skill(
    effects: Option<&PassiveJewelState>,
    class_name: Option<&str>,
) -> Option<u32> {
    let key = class_name?.to_ascii_lowercase();
    effects?.class_starts.get(&key).copied()
}

#[derive(Debug, Clone, Default)]
pub struct AllocationAccess {
    pub connected: BTreeSet<u32>,
    pub free: BTreeSet<u32>,
    pub roots: BTreeSet<u32>,
}

/// Reach class starts first; radius-only allocations never provide onward paths.
pub fn allocation_access(
    graph: &PassiveGraph,
    allocated: &BTreeSet<u32>,
    root: Option<u32>,
    grants: &[AllocationGrant],
) -> AllocationAccess {
    let mut roots = BTreeSet::new();
    if let Some(r) = root {
        roots.insert(r);
    }
    let mut connected = BTreeSet::new();
    loop {
        let mut queue: VecDeque<u32> = roots.iter().copied().collect();
        let mut seen = roots.clone();
        while let Some(id) = queue.pop_front() {
            if allocated.contains(&id) {
                connected.insert(id);
            }
            if let Some(neighbours) = graph.get(&id) {
                for &next in neighbours {
                    if allocated.contains(&next) && seen.insert(next) {
                        queue.push_back(next);
                    }
                }
            }
        }
        let mut changed = false;
        for grant in grants {
            if !connected.contains(&grant.source) {
                continue;
            }
            for &start in &grant.roots {
                if graph.contains_key(&start) && roots.insert(start) {
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    let mut free = BTreeSet::new();
    for grant in grants {
        if connected.contains(&grant.source) {
            for &id in &grant.nodes {
                if graph.contains_key(&id) {
                    free.insert(id);
                }
            }
        }
    }
    AllocationAccess {
        connected,
        free,
        roots,
    }
}

/// Shortest physical routes (0-1 BFS with deterministic ascending node-ID tie-breaking)
/// plus independent one-point radius allocations within `budget`.
pub fn allocation_routes(
    graph: &PassiveGraph,
    allocated: &BTreeSet<u32>,
    root: Option<u32>,
    grants: &[AllocationGrant],
    budget: usize,
) -> BTreeMap<u32, Vec<u32>> {
    let access = allocation_access(graph, allocated, root, grants);
    let mut sources: BTreeSet<u32> = BTreeSet::new();
    for id in access.connected.iter().chain(&access.roots) {
        if graph.contains_key(id) {
            sources.insert(*id);
        }
    }
    let mut paths: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    let mut settled: BTreeSet<u32> = BTreeSet::new();
    let mut buckets: Vec<Vec<u32>> = vec![Vec::new()];
    for id in sources {
        paths.insert(id, Vec::new());
        buckets[0].push(id);
    }
    let mut d = 0;
    while d < buckets.len() {
        while !buckets[d].is_empty() {
            let mut bucket = std::mem::take(&mut buckets[d]);
            bucket.sort_unstable();
            for current in bucket {
                if !settled.insert(current) {
                    continue;
                }
                let path = paths[&current].clone();
                if let Some(neighbours) = graph.get(&current) {
                    for &next in neighbours {
                        if settled.contains(&next) {
                            continue;
                        }
                        let next_dist = d + usize::from(!allocated.contains(&next));
                        if next_dist > budget {
                            continue;
                        }
                        if paths.get(&next).is_some_and(|p| p.len() <= next_dist) {
                            continue;
                        }
                        let mut next_path = path.clone();
                        if !allocated.contains(&next) {
                            next_path.push(next);
                        }
                        paths.insert(next, next_path);
                        while buckets.len() <= next_dist {
                            buckets.push(Vec::new());
                        }
                        buckets[next_dist].push(next);
                    }
                }
            }
        }
        d += 1;
    }
    for id in access.free {
        if !allocated.contains(&id) && budget >= 1 && paths.get(&id).is_none_or(|p| p.len() > 1) {
            paths.insert(id, vec![id]);
        }
    }
    paths
}

pub fn shortest_allocation_path(
    graph: &PassiveGraph,
    allocated: &BTreeSet<u32>,
    root: Option<u32>,
    target: u32,
    grants: &[AllocationGrant],
) -> Vec<u32> {
    if allocated.contains(&target) {
        return Vec::new();
    }
    allocation_routes(graph, allocated, root, grants, usize::MAX)
        .remove(&target)
        .unwrap_or_else(|| {
            if grants.is_empty() {
                vec![target]
            } else {
                Vec::new()
            }
        })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShortestPathResult {
    pub added: Vec<u32>,
    pub path: Vec<u32>,
}

/// Shortest physical or radius path to an unallocated target preserving the full anchor path.
pub fn shortest_path_to_target(
    graph: &PassiveGraph,
    allocated: &BTreeSet<u32>,
    root: Option<u32>,
    target: u32,
    grants: &[AllocationGrant],
    can_traverse: impl Fn(u32) -> bool,
) -> Option<ShortestPathResult> {
    if allocated.contains(&target) || !graph.contains_key(&target) || !can_traverse(target) {
        return None;
    }
    let access = allocation_access(graph, allocated, root, grants);
    if access.free.contains(&target) {
        return Some(ShortestPathResult {
            added: vec![target],
            path: vec![target],
        });
    }
    let mut dist: BTreeMap<u32, usize> = BTreeMap::new();
    let mut parent: BTreeMap<u32, Option<u32>> = BTreeMap::new();
    let mut settled: BTreeSet<u32> = BTreeSet::new();
    let mut buckets: Vec<Vec<u32>> = vec![Vec::new()];
    let mut sources: BTreeSet<u32> = BTreeSet::new();
    for id in access.connected.iter().chain(&access.roots) {
        if graph.contains_key(id) {
            sources.insert(*id);
        }
    }
    for id in sources {
        dist.insert(id, 0);
        parent.insert(id, None);
        buckets[0].push(id);
    }
    let mut d = 0;
    while d < buckets.len() {
        while !buckets[d].is_empty() {
            let mut bucket = std::mem::take(&mut buckets[d]);
            bucket.sort_unstable();
            for current in bucket {
                if !settled.insert(current) {
                    continue;
                }
                if current == target {
                    let mut path = Vec::new();
                    let mut cursor = Some(target);
                    while let Some(node) = cursor {
                        path.push(node);
                        cursor = parent.get(&node).copied().flatten();
                    }
                    path.reverse();
                    let added = path
                        .iter()
                        .copied()
                        .filter(|id| !allocated.contains(id) && !access.roots.contains(id))
                        .collect();
                    return Some(ShortestPathResult { added, path });
                }
                if let Some(neighbours) = graph.get(&current) {
                    for &next in neighbours {
                        if settled.contains(&next) || !can_traverse(next) {
                            continue;
                        }
                        let next_dist = d + usize::from(!allocated.contains(&next));
                        if dist.get(&next).is_some_and(|&prev| next_dist >= prev) {
                            continue;
                        }
                        dist.insert(next, next_dist);
                        parent.insert(next, Some(current));
                        while buckets.len() <= next_dist {
                            buckets.push(Vec::new());
                        }
                        buckets[next_dist].push(next);
                    }
                }
            }
        }
        d += 1;
    }
    None
}

/// Connected allocated nodes from `root` plus allocated radius-free nodes.
pub fn connected_allocation(
    graph: &PassiveGraph,
    allocated: &BTreeSet<u32>,
    root: Option<u32>,
    grants: &[AllocationGrant],
) -> BTreeSet<u32> {
    let Some(r) = root else {
        return allocated.clone();
    };
    if !graph.contains_key(&r) {
        return allocated.clone();
    }
    let access = allocation_access(graph, allocated, Some(r), grants);
    let mut result = access.connected;
    for id in access.free {
        if allocated.contains(&id) {
            result.insert(id);
        }
    }
    result
}

/// Revokes only allocations whose known jewel dependency was removed or changed.
pub fn reconcile_jewel_allocation<'a>(
    nodes: impl IntoIterator<Item = &'a PassiveNodeDef>,
    allocated: &[u32],
    class_name: &str,
    before: Option<&PassiveJewelState>,
    after: Option<&PassiveJewelState>,
    remaining: &[u32],
) -> Vec<u32> {
    let (Some(before), Some(after)) = (before, after) else {
        return remaining.to_vec();
    };
    if before.allocation_grants.is_empty() {
        return remaining.to_vec();
    }
    let Some(root) = class_start_skill(Some(before), Some(class_name)) else {
        return remaining.to_vec();
    };
    let graph = build_passive_graph(nodes);
    let alloc_set: BTreeSet<u32> = allocated.iter().copied().collect();
    let rem_set: BTreeSet<u32> = remaining.iter().copied().collect();
    let previous = connected_allocation(&graph, &alloc_set, Some(root), &before.allocation_grants);
    let reachable = connected_allocation(&graph, &rem_set, Some(root), &after.allocation_grants);
    remaining
        .iter()
        .copied()
        .filter(|id| !previous.contains(id) || reachable.contains(id))
        .collect()
}

// ---------------------------------------------------------------------------
// Passive planner (ports web/src/lib/passivePlanner.ts)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PassivePlanMode {
    #[default]
    Allocate,
    Reallocate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassivePlan {
    pub allocate: Vec<u32>,
    pub deallocate: Vec<u32>,
    pub target: u32,
}

#[derive(Debug, Clone)]
pub struct PassivePlanningContext<'a> {
    pub graph: PassiveGraph,
    pub by_id: BTreeMap<u32, &'a PassiveNodeDef>,
    pub allocated: BTreeSet<u32>,
    pub root: Option<u32>,
    pub grants: Vec<AllocationGrant>,
    pub roots: BTreeSet<u32>,
    pub can_refund: bool,
    pub protected_nodes: BTreeSet<u32>,
}

/// Builds the main-tree passive planning context (ascendancy points have a separate budget).
pub fn passive_planning_context<'a>(
    nodes: impl IntoIterator<Item = &'a PassiveNodeDef>,
    allocated: &[u32],
    class_name: Option<&str>,
    exclusive_nodes: &[u32],
    filled_sockets: &[u32],
    ascendancy: Option<&str>,
    tree_effects: Option<&PassiveJewelState>,
) -> PassivePlanningContext<'a> {
    let all_nodes_vec: Vec<&'a PassiveNodeDef> = nodes.into_iter().collect();
    let root = class_start_skill(tree_effects, class_name);
    let grants = tree_effects
        .map(|e| e.allocation_grants.clone())
        .unwrap_or_default();
    let class_starts = implicit_class_starts(tree_effects);
    let mut roots = BTreeSet::new();
    if let Some(r) = root {
        roots.insert(r);
    }
    for grant in &grants {
        roots.extend(grant.roots.iter().copied());
    }
    let exclusive: BTreeSet<u32> = exclusive_nodes.iter().copied().collect();
    let all_allocated: BTreeSet<u32> = allocated.iter().copied().collect();

    let eligible: Vec<&'a PassiveNodeDef> = all_nodes_vec
        .iter()
        .copied()
        .filter(|node| {
            node.ascendancy_id.is_none()
                && node.kind != PassiveNodeKind::Mastery
                && !exclusive.contains(&node.skill)
                && (!class_starts.contains(&node.skill) || roots.contains(&node.skill))
                && node.unlock_constraint.as_ref().is_none_or(|constraint| {
                    constraint
                        .ascendancy
                        .as_deref()
                        .is_none_or(|asc| Some(asc) == ascendancy)
                        && constraint
                            .nodes
                            .iter()
                            .all(|id| all_allocated.contains(id) && !exclusive.contains(id))
                })
        })
        .collect();

    let all_nodes: BTreeMap<u32, &'a PassiveNodeDef> =
        all_nodes_vec.iter().map(|n| (n.skill, *n)).collect();
    let by_id: BTreeMap<u32, &'a PassiveNodeDef> = eligible.iter().map(|n| (n.skill, *n)).collect();
    let graph = build_passive_graph(eligible);
    let current: BTreeSet<u32> = allocated
        .iter()
        .copied()
        .filter(|id| by_id.contains_key(id))
        .collect();
    let rooted = root.is_some()
        && connected_allocation(&graph, &current, root, &grants).len() == current.len();
    let omitted_main_nodes = allocated.iter().any(|id| {
        !by_id.contains_key(id) && all_nodes.get(id).is_none_or(|n| n.ascendancy_id.is_none())
    });
    let ascendancy_points: BTreeSet<u32> = allocated
        .iter()
        .copied()
        .filter(|id| all_nodes.get(id).is_some_and(|n| n.ascendancy_id.is_some()))
        .collect();
    let ascendancy_nodes: Vec<&'a PassiveNodeDef> = all_nodes_vec
        .iter()
        .copied()
        .filter(|n| n.ascendancy_id.is_some() && n.ascendancy_id.as_deref() == ascendancy)
        .collect();
    let ascendancy_root = ascendancy_nodes
        .iter()
        .find(|n| n.kind == PassiveNodeKind::AscendancyStart)
        .map(|n| n.skill);
    let ascendancy_connected = ascendancy_points.is_empty()
        || ascendancy_root.is_some_and(|asc_root| {
            connected_allocation(
                &build_passive_graph(ascendancy_nodes),
                &ascendancy_points,
                Some(asc_root),
                &[],
            )
            .len()
                == ascendancy_points.len()
        });

    let mut protected_nodes = roots.clone();
    protected_nodes.extend(filled_sockets.iter().copied());
    if let Some(effects) = tree_effects {
        protected_nodes.extend(effects.unresolved.iter().copied());
    }
    for node in &all_nodes_vec {
        if all_allocated.contains(&node.skill)
            && let Some(constraint) = &node.unlock_constraint
        {
            protected_nodes.extend(constraint.nodes.iter().copied());
        }
    }

    PassivePlanningContext {
        graph,
        by_id,
        allocated: current,
        root,
        grants,
        roots,
        can_refund: rooted && ascendancy_connected && exclusive.is_empty() && !omitted_main_nodes,
        protected_nodes,
    }
}

/// Prefills only unallocated `Attribute` travel nodes; already-allocated nodes keep their choice.
pub fn with_travel_attributes<'a>(
    request: &CalculateBuildRequest,
    nodes: impl IntoIterator<Item = &'a PassiveNodeDef>,
    choice: &str,
) -> CalculateBuildRequest {
    let allocated: BTreeSet<u32> = request
        .allocated_nodes
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .copied()
        .collect();
    let mut choices = request.attribute_choices.clone().unwrap_or_default();
    for node in nodes {
        if !allocated.contains(&node.skill) && node.name.as_deref() == Some("Attribute") {
            choices.insert(node.skill, choice.to_owned());
        }
    }
    let mut next = request.clone();
    next.attribute_choices = Some(choices);
    next
}

/// All shortest legal allocation paths within `budget`, sorted by
/// `(cost asc, notable first, target id asc)`.
pub fn allocation_paths(
    context: &PassivePlanningContext<'_>,
    allocated: &BTreeSet<u32>,
    budget: usize,
) -> Vec<PassivePlan> {
    if context.root.is_none() {
        return Vec::new();
    }
    let eligible = |id: u32| -> bool {
        context
            .by_id
            .get(&id)
            .and_then(|node| node.unlock_constraint.as_ref())
            .is_none_or(|constraint| {
                !constraint
                    .nodes
                    .iter()
                    .any(|req| context.allocated.contains(req) && !allocated.contains(req))
            })
    };
    let graph: PassiveGraph = context
        .graph
        .iter()
        .filter(|&(&id, _)| eligible(id))
        .map(|(&id, neighbours)| {
            (
                id,
                neighbours
                    .iter()
                    .copied()
                    .filter(|&n| eligible(n))
                    .collect(),
            )
        })
        .collect();
    let routes = allocation_routes(&graph, allocated, context.root, &context.grants, budget);
    let mut out = Vec::new();
    for (target, allocate) in routes {
        if allocate.is_empty() || allocated.contains(&target) || context.roots.contains(&target) {
            continue;
        }
        let Some(node) = context.by_id.get(&target) else {
            continue;
        };
        if node.kind != PassiveNodeKind::JewelSocket || context.protected_nodes.contains(&target) {
            out.push(PassivePlan {
                allocate,
                deallocate: Vec::new(),
                target,
            });
        }
    }
    out.sort_by(|a, b| {
        a.allocate
            .len()
            .cmp(&b.allocate.len())
            .then_with(|| {
                let b_notable = context
                    .by_id
                    .get(&b.target)
                    .is_some_and(|n| n.kind == PassiveNodeKind::Notable);
                let a_notable = context
                    .by_id
                    .get(&a.target)
                    .is_some_and(|n| n.kind == PassiveNodeKind::Notable);
                b_notable.cmp(&a_notable)
            })
            .then_with(|| a.target.cmp(&b.target))
    });
    out
}

/// Whole terminal branches refundable within `budget` while preserving connectivity for
/// all remaining allocated nodes and never refunding protected nodes.
pub fn refundable_branches(
    context: &PassivePlanningContext<'_>,
    budget: usize,
) -> Vec<PassivePlan> {
    if !context.can_refund {
        return Vec::new();
    }
    let mut out: BTreeMap<Vec<u32>, PassivePlan> = BTreeMap::new();
    for &id in &context.allocated {
        if context.protected_nodes.contains(&id) {
            continue;
        }
        let mut remaining = context.allocated.clone();
        remaining.remove(&id);
        let connected =
            connected_allocation(&context.graph, &remaining, context.root, &context.grants);
        let removed: Vec<u32> = context
            .allocated
            .iter()
            .copied()
            .filter(|node| !connected.contains(node))
            .collect();
        if removed.is_empty()
            || removed.len() > budget
            || removed
                .iter()
                .any(|node| context.protected_nodes.contains(node))
        {
            continue;
        }
        out.insert(
            removed.clone(),
            PassivePlan {
                allocate: Vec::new(),
                deallocate: removed,
                target: id,
            },
        );
    }
    let mut plans: Vec<PassivePlan> = out.into_values().collect();
    plans.sort_by(|a, b| {
        a.deallocate
            .len()
            .cmp(&b.deallocate.len())
            .then_with(|| a.target.cmp(&b.target))
    });
    plans
}

pub(crate) fn plan_key_slices(allocate: &[u32], deallocate: &[u32]) -> (Vec<u32>, Vec<u32>) {
    let mut alloc = allocate.to_vec();
    alloc.sort_unstable();
    let mut dealloc = deallocate.to_vec();
    dealloc.sort_unstable();
    (alloc, dealloc)
}

pub(crate) fn plan_key(plan: &PassivePlan) -> (Vec<u32>, Vec<u32>) {
    plan_key_slices(&plan.allocate, &plan.deallocate)
}

/// Deduplicates plans with identical `(allocate, deallocate)` node sets, keeping the first.
pub fn unique_passive_plans<T>(plans: Vec<T>, slices: impl Fn(&T) -> (&[u32], &[u32])) -> Vec<T> {
    let mut seen = BTreeSet::new();
    plans
        .into_iter()
        .filter(|entry| {
            let (alloc, dealloc) = slices(entry);
            seen.insert(plan_key_slices(alloc, dealloc))
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PassivePlanResult {
    pub allocate: Vec<u32>,
    pub deallocate: Vec<u32>,
    pub target: u32,
    pub stats: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PassiveExcludedPlan {
    pub plan: PassivePlan,
    pub unsupported: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PassivePlannerResult {
    pub baseline: BTreeMap<String, f64>,
    pub baseline_unsupported: Vec<String>,
    pub excluded: Vec<PassiveExcludedPlan>,
    pub plans: Vec<PassivePlanResult>,
    pub evaluated: usize,
    pub limited: bool,
    pub unmodeled: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppliedPassiveAllocation {
    pub allocated_nodes: Vec<u32>,
    pub attribute_choices: BTreeMap<u32, String>,
}

/// Atomically validates a passive plan before applying it to `request`.
pub fn passive_plan_allocation(
    request: &CalculateBuildRequest,
    context: &PassivePlanningContext<'_>,
    plan: &PassivePlan,
    points: usize,
    mode: PassivePlanMode,
) -> Option<AppliedPassiveAllocation> {
    let current_vec = request.allocated_nodes.as_deref().unwrap_or(&[]);
    let current: BTreeSet<u32> = current_vec.iter().copied().collect();
    let removed: BTreeSet<u32> = plan.deallocate.iter().copied().collect();
    let added: BTreeSet<u32> = plan.allocate.iter().copied().collect();
    let budget = points.min(PASSIVE_POINT_LIMIT);
    if budget < 1
        || context.root.is_none()
        || removed.len() != plan.deallocate.len()
        || added.len() != plan.allocate.len()
        || current
            .iter()
            .filter(|id| context.by_id.contains_key(id))
            .any(|id| !context.allocated.contains(id))
        || context.allocated.iter().any(|id| !current.contains(id))
        || removed
            .iter()
            .any(|id| !context.allocated.contains(id) || context.protected_nodes.contains(id))
        || added.iter().any(|id| {
            current.contains(id)
                || removed.contains(id)
                || !context.by_id.contains_key(id)
                || context.roots.contains(id)
        })
    {
        return None;
    }
    let legal_budget = match mode {
        PassivePlanMode::Allocate => removed.is_empty() && added.len() <= budget,
        PassivePlanMode::Reallocate => {
            context.can_refund
                && !removed.is_empty()
                && removed.len() <= budget
                && added.len() <= removed.len()
        }
    };
    if !legal_budget {
        return None;
    }
    let mut allocated_nodes: Vec<u32> = current_vec
        .iter()
        .copied()
        .filter(|id| !removed.contains(id))
        .collect();
    // Preserve deduplicated original order like JS `[...current]`.
    let mut seen_order = BTreeSet::new();
    allocated_nodes.retain(|id| seen_order.insert(*id));
    for &id in &plan.allocate {
        if seen_order.insert(id) {
            allocated_nodes.push(id);
        }
    }
    let final_set: BTreeSet<u32> = allocated_nodes.iter().copied().collect();
    if added.iter().any(|id| {
        context
            .by_id
            .get(id)
            .and_then(|n| n.unlock_constraint.as_ref())
            .is_some_and(|c| c.nodes.iter().any(|req| !final_set.contains(req)))
    }) {
        return None;
    }
    let main: BTreeSet<u32> = allocated_nodes
        .iter()
        .copied()
        .filter(|id| context.by_id.contains_key(id))
        .collect();
    if mode == PassivePlanMode::Reallocate
        && connected_allocation(&context.graph, &main, context.root, &context.grants).len()
            != main.len()
    {
        return None;
    }
    let retained: BTreeSet<u32> = context
        .allocated
        .iter()
        .copied()
        .filter(|id| !removed.contains(id))
        .collect();
    let permitted = |id: u32| main.contains(&id) || context.roots.contains(&id);
    let final_graph: PassiveGraph = context
        .graph
        .iter()
        .filter(|&(&id, _)| permitted(id))
        .map(|(&id, neighbours)| {
            (
                id,
                neighbours
                    .iter()
                    .copied()
                    .filter(|&n| permitted(n))
                    .collect(),
            )
        })
        .collect();
    let reachable = allocation_routes(
        &final_graph,
        &retained,
        context.root,
        &context.grants,
        added.len(),
    );
    if added.iter().any(|id| !reachable.contains_key(id)) {
        return None;
    }
    let attribute_choices = request
        .attribute_choices
        .as_ref()
        .map(|choices| {
            choices
                .iter()
                .filter(|&(id, _)| final_set.contains(id))
                .map(|(&id, v)| (id, v.clone()))
                .collect()
        })
        .unwrap_or_default();
    Some(AppliedPassiveAllocation {
        allocated_nodes,
        attribute_choices,
    })
}

fn variant_of(plan: &PassivePlan) -> VariantInput {
    VariantInput {
        allocate_nodes: plan.allocate.clone(),
        deallocate_nodes: plan.deallocate.clone(),
        ..Default::default()
    }
}

fn union_preserving_order(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(a.len() + b.len());
    for &id in a.iter().chain(b) {
        if seen.insert(id) {
            out.push(id);
        }
    }
    out
}

/// Bounded full-build passive upgrade search (connected paths, then interacting unions
/// or legal branch swaps). Mirrors `web/src/lib/passivePlanner.ts::planPassiveUpgrades`.
pub fn plan_passive_upgrades(
    request: &CalculateBuildRequest,
    context: &PassivePlanningContext<'_>,
    points: usize,
    mode: PassivePlanMode,
    objective: &Objective,
    evaluator: &mut impl VariantEvaluator,
) -> Result<PassivePlannerResult, ApiError> {
    let budget = points.clamp(1, PASSIVE_POINT_LIMIT);
    let paths = allocation_paths(context, &context.allocated, budget);
    let refunds = match mode {
        PassivePlanMode::Reallocate => refundable_branches(context, budget),
        PassivePlanMode::Allocate => Vec::new(),
    };
    if mode == PassivePlanMode::Reallocate && refunds.is_empty() {
        return Ok(PassivePlannerResult {
            baseline: BTreeMap::new(),
            baseline_unsupported: Vec::new(),
            excluded: Vec::new(),
            plans: Vec::new(),
            evaluated: 0,
            limited: false,
            unmodeled: 0,
        });
    }
    let path_cap = match mode {
        PassivePlanMode::Reallocate => PROBE_LIMIT - 65,
        PassivePlanMode::Allocate => PROBE_LIMIT - 1,
    };
    let mut probes = vec![PassivePlan {
        allocate: Vec::new(),
        deallocate: Vec::new(),
        target: context.root.unwrap_or(0),
    }];
    probes.extend(paths.iter().take(path_cap).cloned());
    probes.extend(refunds.iter().take(64).cloned());
    if probes.len() == 1 {
        return Ok(PassivePlannerResult {
            baseline: BTreeMap::new(),
            baseline_unsupported: Vec::new(),
            excluded: Vec::new(),
            plans: Vec::new(),
            evaluated: 0,
            limited: false,
            unmodeled: 0,
        });
    }

    let mut limited = paths.len() > path_cap || refunds.len() > 64;
    let first_variants: Vec<VariantInput> = probes.iter().map(variant_of).collect();
    let first = evaluator.evaluate(request, &first_variants, COLLECT_STATS)?;
    let mut count = first.results.len();

    let identity = first.results.iter().find(|row| row.index == 0);
    let Some(identity) = identity else {
        return Err(ApiError::from(
            "Passive baseline calculation is unavailable".to_owned(),
        ));
    };
    if let Some(error) = &identity.error {
        return Err(ApiError::from(error.clone()));
    }
    let baseline_unsupported = identity.unsupported.clone();
    let baseline_limits: BTreeSet<&str> = baseline_unsupported.iter().map(String::as_str).collect();
    let has_new_unsupported = |row: &VariantEvalRow| {
        row.unsupported
            .iter()
            .any(|line| !baseline_limits.contains(line.as_str()))
    };

    let mut excluded = Vec::new();
    let collect_excluded = |rows: &[VariantEvalRow],
                            batch: &[PassivePlan],
                            excluded: &mut Vec<PassiveExcludedPlan>| {
        for row in rows {
            let plan = &batch[row.index];
            if plan.allocate.is_empty() && plan.deallocate.is_empty() {
                continue;
            }
            let unsupported: Vec<String> = row
                .unsupported
                .iter()
                .filter(|line| !baseline_limits.contains(line.as_str()))
                .cloned()
                .collect();
            if row.error.is_some() || !unsupported.is_empty() || !all_stats_finite(&row.stats) {
                excluded.push(PassiveExcludedPlan {
                    plan: plan.clone(),
                    unsupported,
                    error: row.error.clone(),
                });
            }
        }
    };
    collect_excluded(&first.results, &probes, &mut excluded);

    let is_good = |row: &VariantEvalRow| {
        row.error.is_none() && !has_new_unsupported(row) && all_stats_finite(&row.stats)
    };
    let mut sorted: Vec<&VariantEvalRow> = first.results.iter().filter(|r| is_good(r)).collect();
    sorted.sort_by(|a, b| {
        compare_objective_stats(&a.stats, &b.stats, objective).then_with(|| a.index.cmp(&b.index))
    });
    let ranked_paths: Vec<&VariantEvalRow> = sorted
        .iter()
        .copied()
        .filter(|row| !probes[row.index].allocate.is_empty())
        .collect();

    let mut seen: BTreeSet<(Vec<u32>, Vec<u32>)> = probes.iter().map(plan_key).collect();
    let mut next_order: Vec<PassivePlan> = Vec::new();
    let push_unique = |seen: &mut BTreeSet<(Vec<u32>, Vec<u32>)>,
                       out: &mut Vec<PassivePlan>,
                       plan: PassivePlan| {
        let key = plan_key(&plan);
        if seen.insert(key) {
            out.push(plan);
        }
    };

    match mode {
        PassivePlanMode::Allocate => {
            let beam: Vec<&PassivePlan> = ranked_paths
                .iter()
                .take(24)
                .map(|row| &probes[row.index])
                .collect();
            for i in 0..beam.len() {
                for j in (i + 1)..beam.len() {
                    let allocate = union_preserving_order(&beam[i].allocate, &beam[j].allocate);
                    if allocate.len() <= budget {
                        push_unique(
                            &mut seen,
                            &mut next_order,
                            PassivePlan {
                                allocate,
                                deallocate: Vec::new(),
                                target: beam[i].target,
                            },
                        );
                    }
                }
            }
            let seed_unions: Vec<PassivePlan> = next_order.iter().take(32).cloned().collect();
            for item in beam.iter().take(8) {
                for union in &seed_unions {
                    let allocate = union_preserving_order(&item.allocate, &union.allocate);
                    if allocate.len() <= budget {
                        push_unique(
                            &mut seen,
                            &mut next_order,
                            PassivePlan {
                                allocate,
                                deallocate: Vec::new(),
                                target: item.target,
                            },
                        );
                    }
                }
            }
        }
        PassivePlanMode::Reallocate => {
            let mut path_rank: BTreeMap<u32, usize> = BTreeMap::new();
            for (rank, row) in ranked_paths.iter().enumerate() {
                path_rank.entry(probes[row.index].target).or_insert(rank);
            }
            let ranked_refunds: Vec<&VariantEvalRow> = sorted
                .iter()
                .copied()
                .filter(|row| !probes[row.index].deallocate.is_empty())
                .take(12)
                .collect();
            for row in ranked_refunds {
                let removed = &probes[row.index].deallocate;
                let removed_set: BTreeSet<u32> = removed.iter().copied().collect();
                let remaining: BTreeSet<u32> = context
                    .allocated
                    .iter()
                    .copied()
                    .filter(|id| !removed_set.contains(id))
                    .collect();
                let mut replacements: Vec<PassivePlan> =
                    allocation_paths(context, &remaining, removed.len())
                        .into_iter()
                        .filter(|plan| !plan.allocate.iter().any(|id| removed_set.contains(id)))
                        .collect();
                replacements.sort_by(|a, b| {
                    path_rank
                        .get(&a.target)
                        .copied()
                        .unwrap_or(usize::MAX)
                        .cmp(&path_rank.get(&b.target).copied().unwrap_or(usize::MAX))
                        .then_with(|| a.allocate.len().cmp(&b.allocate.len()))
                        .then_with(|| a.target.cmp(&b.target))
                });
                for plan in replacements.into_iter().take(32) {
                    push_unique(
                        &mut seen,
                        &mut next_order,
                        PassivePlan {
                            allocate: plan.allocate,
                            deallocate: removed.clone(),
                            target: plan.target,
                        },
                    );
                }
            }
        }
    }

    let remaining_capacity = PASSIVE_PLAN_LIMIT.saturating_sub(count);
    if next_order.len() > remaining_capacity {
        limited = true;
    }
    let combinations: Vec<PassivePlan> = next_order.into_iter().take(remaining_capacity).collect();
    let second = if combinations.is_empty() {
        None
    } else {
        let variants: Vec<VariantInput> = combinations.iter().map(variant_of).collect();
        let batch = evaluator.evaluate(request, &variants, COLLECT_STATS)?;
        count += batch.results.len();
        collect_excluded(&batch.results, &combinations, &mut excluded);
        Some(batch)
    };

    let mut candidates: Vec<PassivePlanResult> = Vec::new();
    if mode == PassivePlanMode::Allocate {
        for row in first.results.iter().filter(|r| is_good(r)) {
            let plan = &probes[row.index];
            candidates.push(PassivePlanResult {
                allocate: plan.allocate.clone(),
                deallocate: plan.deallocate.clone(),
                target: plan.target,
                stats: row.stats.clone(),
            });
        }
    }
    if let Some(second_batch) = &second {
        for row in second_batch.results.iter().filter(|r| is_good(r)) {
            let plan = &combinations[row.index];
            candidates.push(PassivePlanResult {
                allocate: plan.allocate.clone(),
                deallocate: plan.deallocate.clone(),
                target: plan.target,
                stats: row.stats.clone(),
            });
        }
    }

    let mut improving: Vec<PassivePlanResult> = candidates
        .into_iter()
        .filter(|plan| {
            feasible_of(&plan.stats, objective)
                && compare_objective_stats(&plan.stats, &first.baseline, objective).is_lt()
        })
        .collect();
    improving.sort_by(|a, b| {
        compare_objective_stats(&a.stats, &b.stats, objective)
            .then_with(|| {
                let net_a = a.allocate.len() as isize - a.deallocate.len() as isize;
                let net_b = b.allocate.len() as isize - b.deallocate.len() as isize;
                net_a.cmp(&net_b)
            })
            .then_with(|| a.target.cmp(&b.target))
            .then_with(|| a.allocate.cmp(&b.allocate))
            .then_with(|| a.deallocate.cmp(&b.deallocate))
    });
    let mut plans = unique_passive_plans(improving, |r| (&r.allocate, &r.deallocate));
    plans.truncate(10);
    let unmodeled = first
        .results
        .iter()
        .chain(second.iter().flat_map(|s| s.results.iter()))
        .filter(|row| has_new_unsupported(row))
        .count();
    Ok(PassivePlannerResult {
        baseline: first.baseline,
        baseline_unsupported,
        excluded,
        plans,
        evaluated: count,
        limited,
        unmodeled,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::planner::objective::{VariantEvalBatch, score_of};
    use pobr_data::catalog::PassiveUnlockConstraint;

    fn node(skill: u32, connections: &[u32]) -> PassiveNodeDef {
        PassiveNodeDef {
            skill,
            id: skill.to_string(),
            name: Some(if skill == 1 {
                "WITCH".to_owned()
            } else {
                format!("Node {skill}")
            }),
            kind: PassiveNodeKind::Normal,
            stats: Vec::new(),
            native_stats: None,
            group: None,
            orbit: None,
            orbit_index: None,
            x: None,
            y: None,
            connections: connections.to_vec(),
            ascendancy_id: None,
            unlock_constraint: None,
            variants: Vec::new(),
            variant_effects: Vec::new(),
            icon: None,
            apply_to_armour: false,
        }
    }

    fn effects_witch() -> PassiveJewelState {
        PassiveJewelState {
            class_starts: BTreeMap::from([("sorceress".into(), 1), ("witch".into(), 1)]),
            ..Default::default()
        }
    }

    struct FnEval<F> {
        base: Vec<u32>,
        calc: F,
        count: usize,
    }

    impl<F> VariantEvaluator for FnEval<F>
    where
        F: FnMut(&BTreeSet<u32>) -> BTreeMap<String, f64>,
    {
        fn evaluate(
            &mut self,
            _request: &CalculateBuildRequest,
            variants: &[VariantInput],
            _stats: &[&str],
        ) -> Result<VariantEvalBatch, ApiError> {
            self.count += variants.len();
            let base_set: BTreeSet<u32> = self.base.iter().copied().collect();
            let baseline = (self.calc)(&base_set);
            let results = variants
                .iter()
                .enumerate()
                .map(|(index, variant)| {
                    let mut set = base_set.clone();
                    for id in &variant.deallocate_nodes {
                        set.remove(id);
                    }
                    for &id in &variant.allocate_nodes {
                        set.insert(id);
                    }
                    VariantEvalRow {
                        index,
                        label: variant.label.clone(),
                        stats: (self.calc)(&set),
                        error: None,
                        unsupported: Vec::new(),
                    }
                })
                .collect();
            Ok(VariantEvalBatch { baseline, results })
        }
    }

    #[test]
    fn allocation_routes_matches_0_1_bfs_diamond_islands_and_radius_grants() {
        let nodes = vec![
            node(1, &[20, 10]),
            node(10, &[30]),
            node(20, &[30]),
            node(30, &[40, 50]),
            node(40, &[41]),
            node(41, &[42]),
            node(42, &[]),
            node(50, &[60]),
            node(60, &[]),
        ];
        let graph = build_passive_graph(nodes.iter());
        let allocated = BTreeSet::from([1, 41]);
        let grants = vec![AllocationGrant {
            source: 1,
            nodes: vec![60],
            roots: Vec::new(),
        }];
        let routes = allocation_routes(&graph, &allocated, Some(1), &grants, 4);
        assert_eq!(routes.get(&1).unwrap(), &Vec::<u32>::new());
        assert_eq!(routes.get(&30).unwrap(), &vec![10, 30]);
        assert_eq!(routes.get(&40).unwrap(), &vec![10, 30, 40]);
        assert_eq!(routes.get(&41).unwrap(), &vec![10, 30, 40]);
        assert_eq!(routes.get(&42).unwrap(), &vec![10, 30, 40, 42]);
        assert_eq!(routes.get(&60).unwrap(), &vec![60]);
        for target in [10, 20, 30, 40, 42, 50, 60] {
            assert_eq!(
                routes.get(&target).unwrap(),
                &shortest_path_to_target(&graph, &allocated, Some(1), target, &grants, |_| true)
                    .unwrap()
                    .added
            );
        }
    }

    #[test]
    fn passive_planner_finds_interacting_paths_and_reallocates_within_budget() {
        let nodes = [node(1, &[2]), node(2, &[3, 4]), node(3, &[]), node(4, &[])];
        let effects = effects_witch();
        let ctx = passive_planning_context(
            nodes.iter(),
            &[],
            Some("Sorceress"),
            &[],
            &[],
            None,
            Some(&effects),
        );
        let obj = Objective {
            stat: "TotalDPS".into(),
            secondary_stat: Some("TotalEHP".into()),
            ..Default::default()
        };
        let mut eval = FnEval {
            base: Vec::new(),
            calc: |ids: &BTreeSet<u32>| {
                let dps = if ids.contains(&3) && ids.contains(&4) {
                    200.0
                } else {
                    100.0
                };
                BTreeMap::from([("TotalDPS".into(), dps), ("TotalEHP".into(), 100.0)])
            },
            count: 0,
        };
        let res = plan_passive_upgrades(
            &CalculateBuildRequest::default(),
            &ctx,
            3,
            PassivePlanMode::Allocate,
            &obj,
            &mut eval,
        )
        .unwrap();
        assert_eq!(res.plans[0].allocate, vec![2, 3, 4]);
        assert!(score_of(&res.plans[0].stats, &obj) > score_of(&res.baseline, &obj));

        // Reallocation branch swap
        let swap_nodes = [
            node(1, &[2, 4]),
            node(2, &[3, 6]),
            node(3, &[]),
            node(4, &[5]),
            node(5, &[]),
            node(6, &[]),
        ];
        let swap_ctx = passive_planning_context(
            swap_nodes.iter(),
            &[2, 3],
            Some("Sorceress"),
            &[],
            &[],
            None,
            Some(&effects),
        );
        let mut swap_eval = FnEval {
            base: vec![2, 3],
            calc: |ids: &BTreeSet<u32>| {
                let dps = 100.0
                    + if ids.contains(&3) { 5.0 } else { 0.0 }
                    + if ids.contains(&5) { 30.0 } else { 0.0 }
                    + if ids.contains(&6) { 10.0 } else { 0.0 };
                BTreeMap::from([("TotalDPS".into(), dps), ("TotalEHP".into(), 100.0)])
            },
            count: 0,
        };
        let swap_res = plan_passive_upgrades(
            &CalculateBuildRequest::default(),
            &swap_ctx,
            2,
            PassivePlanMode::Reallocate,
            &obj,
            &mut swap_eval,
        )
        .unwrap();
        assert_eq!(swap_res.plans[0].deallocate, vec![2, 3]);
        assert_eq!(swap_res.plans[0].allocate, vec![4, 5]);
    }

    #[test]
    fn unlock_constraints_and_protected_jewels_are_enforced() {
        let mut gated = node(4, &[]);
        gated.unlock_constraint = Some(PassiveUnlockConstraint {
            ascendancy: Some("Druid1".into()),
            nodes: vec![2, 3],
        });
        let nodes = [node(1, &[2, 4]), node(2, &[3]), node(3, &[]), gated];
        let effects = effects_witch();
        let wrong_asc = passive_planning_context(
            nodes.iter(),
            &[2, 3],
            Some("Sorceress"),
            &[],
            &[],
            Some("Witch1"),
            Some(&effects),
        );
        assert!(
            !allocation_paths(&wrong_asc, &wrong_asc.allocated, 3)
                .iter()
                .any(|p| p.target == 4)
        );
        let unlocked = passive_planning_context(
            nodes.iter(),
            &[2, 3],
            Some("Sorceress"),
            &[],
            &[],
            Some("Druid1"),
            Some(&effects),
        );
        assert!(
            allocation_paths(&unlocked, &unlocked.allocated, 1)
                .iter()
                .any(|p| p.target == 4)
        );
        let allocated = passive_planning_context(
            nodes.iter(),
            &[2, 3, 4],
            Some("Sorceress"),
            &[],
            &[],
            Some("Druid1"),
            Some(&effects),
        );
        assert!(
            !refundable_branches(&allocated, 3)
                .iter()
                .any(|p| p.deallocate.contains(&2) || p.deallocate.contains(&3))
        );
    }
}
