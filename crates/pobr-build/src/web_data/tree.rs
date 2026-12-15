//! Passive-tree connectivity and jewel-allocation reconciliation queries backed
//! by in-memory [`BuildData`] so mutation-affecting tree rules live in Rust.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use pobr_data::catalog::PassiveNodeDef;
use serde::{Deserialize, Serialize};

use super::WebDataError;
use crate::BuildData;

/// Radius/class-start allocation grant emitted by `calculateBuild`'s
/// `tree_effects.allocation_grants`.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct JewelAllocationGrant {
    pub source: u32,
    #[serde(default)]
    pub nodes: Vec<u32>,
    #[serde(default)]
    pub roots: Vec<u32>,
}

/// Request to reconcile retained passive allocations after changing jewels.
#[derive(Debug, Clone, Deserialize)]
pub struct ReconcileJewelAllocationRequest {
    #[serde(default)]
    pub tree_version: Option<String>,
    pub allocated: Vec<u32>,
    pub remaining: Vec<u32>,
    pub root: u32,
    #[serde(default)]
    pub before_grants: Vec<JewelAllocationGrant>,
    #[serde(default)]
    pub after_grants: Vec<JewelAllocationGrant>,
}

/// Retained node ids after revoking allocations whose jewel dependency vanished.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReconcileJewelAllocationResult {
    pub retained: Vec<u32>,
}

/// Request to check whether a build's shared + weapon-set passive allocations
/// contain any node disconnected from the class start.
#[derive(Debug, Clone, Deserialize)]
pub struct TreeConnectivityRequest {
    #[serde(default)]
    pub tree_version: Option<String>,
    pub allocated: Vec<u32>,
    #[serde(default)]
    pub exclusive_nodes: Option<[Vec<u32>; 2]>,
    pub root: Option<u32>,
    #[serde(default)]
    pub grants: Vec<JewelAllocationGrant>,
}

/// Result of checking passive-tree connectivity across active/inactive sets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TreeConnectivityResult {
    pub disconnected: bool,
    pub free_nodes: Vec<u32>,
}

fn build_adjacency<'a>(
    nodes: impl IntoIterator<Item = &'a PassiveNodeDef>,
) -> (
    BTreeMap<u32, &'a PassiveNodeDef>,
    BTreeMap<u32, BTreeSet<u32>>,
) {
    let by_id: BTreeMap<u32, &'a PassiveNodeDef> =
        nodes.into_iter().map(|node| (node.skill, node)).collect();
    let mut adj: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    for node in by_id.values() {
        adj.entry(node.skill).or_default();
        for &other in &node.connections {
            if let Some(target) = by_id.get(&other)
                && target.ascendancy_id == node.ascendancy_id
            {
                adj.entry(node.skill).or_default().insert(other);
                adj.entry(other).or_default().insert(node.skill);
            }
        }
    }
    (by_id, adj)
}

fn allocation_access(
    adj: &BTreeMap<u32, BTreeSet<u32>>,
    allocated: &BTreeSet<u32>,
    root: u32,
    grants: &[JewelAllocationGrant],
) -> (BTreeSet<u32>, BTreeSet<u32>) {
    let mut roots = BTreeSet::new();
    if adj.contains_key(&root) {
        roots.insert(root);
    }
    let mut connected = BTreeSet::new();
    loop {
        let before = roots.len();
        let mut queue: VecDeque<u32> = roots.iter().copied().collect();
        let mut seen = roots.clone();
        while let Some(id) = queue.pop_front() {
            if allocated.contains(&id) {
                connected.insert(id);
            }
            if let Some(neighbors) = adj.get(&id) {
                for &next in neighbors {
                    if allocated.contains(&next) && seen.insert(next) {
                        queue.push_back(next);
                    }
                }
            }
        }
        for grant in grants {
            if connected.contains(&grant.source) {
                for &start in &grant.roots {
                    if adj.contains_key(&start) {
                        roots.insert(start);
                    }
                }
            }
        }
        if roots.len() == before {
            break;
        }
    }
    let mut free = BTreeSet::new();
    for grant in grants {
        if connected.contains(&grant.source) {
            for &id in &grant.nodes {
                if adj.contains_key(&id) {
                    free.insert(id);
                }
            }
        }
    }
    (connected, free)
}

fn connected_allocation(
    adj: &BTreeMap<u32, BTreeSet<u32>>,
    allocated: &BTreeSet<u32>,
    root: u32,
    grants: &[JewelAllocationGrant],
) -> BTreeSet<u32> {
    if !adj.contains_key(&root) {
        return allocated.clone();
    }
    let (mut connected, free) = allocation_access(adj, allocated, root, grants);
    for id in free {
        if allocated.contains(&id) {
            connected.insert(id);
        }
    }
    connected
}

/// Revokes only allocations whose known jewel dependency was removed or changed,
/// preserving unexplained imported islands and ascendancy allocations.
pub fn reconcile_jewel_allocation(
    build: &BuildData,
    req: &ReconcileJewelAllocationRequest,
) -> Result<ReconcileJewelAllocationResult, WebDataError> {
    if let Some(v) = &req.tree_version
        && !pobr_gamedata::supported_build_tree(v)
    {
        return Err(WebDataError::TreeUnavailable(v.clone()));
    }
    if req.before_grants.is_empty() {
        return Ok(ReconcileJewelAllocationResult {
            retained: req.remaining.clone(),
        });
    }
    let nodes = &build.passive_nodes;
    let (_, adj) = build_adjacency(nodes.values());
    let before_set: BTreeSet<u32> = req.allocated.iter().copied().collect();
    let after_set: BTreeSet<u32> = req.remaining.iter().copied().collect();
    let previous = connected_allocation(&adj, &before_set, req.root, &req.before_grants);
    let reachable = connected_allocation(&adj, &after_set, req.root, &req.after_grants);
    let retained = req
        .remaining
        .iter()
        .copied()
        .filter(|id| !previous.contains(id) || reachable.contains(id))
        .collect();
    Ok(ReconcileJewelAllocationResult { retained })
}

/// Checks each complete weapon set independently for disconnected main-tree
/// nodes and computes radius-free nodes accessible from connected jewel sockets.
pub fn check_tree_connectivity(
    build: &BuildData,
    req: &TreeConnectivityRequest,
) -> Result<TreeConnectivityResult, WebDataError> {
    if let Some(v) = &req.tree_version
        && !pobr_gamedata::supported_build_tree(v)
    {
        return Err(WebDataError::TreeUnavailable(v.clone()));
    }
    let nodes = &build.passive_nodes;
    let Some(root) = req.root else {
        return Ok(TreeConnectivityResult {
            disconnected: false,
            free_nodes: Vec::new(),
        });
    };
    if nodes.is_empty() {
        return Ok(TreeConnectivityResult {
            disconnected: false,
            free_nodes: Vec::new(),
        });
    }
    let (by_id, adj) = build_adjacency(nodes.values());
    let allocated_set: BTreeSet<u32> = req.allocated.iter().copied().collect();
    let (_, free) = allocation_access(&adj, &allocated_set, root, &req.grants);

    let sets: Vec<Vec<u32>> = match &req.exclusive_nodes {
        Some(exclusive) => {
            let owned: BTreeSet<u32> = exclusive.iter().flatten().copied().collect();
            let shared: Vec<u32> = req
                .allocated
                .iter()
                .copied()
                .filter(|id| !owned.contains(id))
                .collect();
            exclusive
                .iter()
                .map(|ids| shared.iter().chain(ids.iter()).copied().collect())
                .collect()
        }
        None => vec![req.allocated.clone()],
    };

    let disconnected = sets.iter().any(|ids| {
        let main: BTreeSet<u32> = ids
            .iter()
            .copied()
            .filter(|id| by_id.get(id).is_none_or(|n| n.ascendancy_id.is_none()))
            .collect();
        let connected = connected_allocation(&adj, &main, root, &req.grants);
        main.iter().any(|id| !connected.contains(id))
    });

    Ok(TreeConnectivityResult {
        disconnected,
        free_nodes: free.into_iter().collect(),
    })
}
