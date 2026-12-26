//! Connected passive paths, refund scans and budgeted routes over the session's pack.
mod graph;

use std::collections::{BTreeMap, BTreeSet};

use pobr_core::{BuildPatch, MetricId, Session};
use serde::{Deserialize, Serialize};

use self::graph::{Graph, Nodes};
use crate::rank::{Score, Scorer};

/// Start markers live in the UI catalog. Edges and stats always come from GamePack.
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct TreeScope {
    pub class_starts: Nodes,
    pub start_node: Option<u32>,
    pub ascendancy_start: Option<u32>,
    pub weapon_sets: [Nodes; 3],
    pub protected_ids: Nodes,
}

#[derive(Deserialize)]
pub struct TreeRequest {
    pub scope: TreeScope,
    #[serde(flatten)]
    pub action: TreeAction,
}

#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum TreeAction {
    Paths,
    Power {
        metric: MetricId,
        include_small: bool,
    },
    Refund {
        metric: MetricId,
    },
    Route {
        metric: MetricId,
        budget: usize,
        reallocate: bool,
    },
}

#[derive(Serialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum TreeResult {
    Paths {
        paths: BTreeMap<u32, Vec<u32>>,
        bridges: Nodes,
    },
    Power {
        rows: Vec<TreeRow>,
    },
    Refund {
        rows: Vec<TreeRow>,
    },
    Route(Route),
}

#[derive(Clone, Serialize)]
pub struct TreeRow {
    pub ids: Vec<u32>,
    pub delta: f64,
    pub per_point: f64,
    pub pct_change: f64,
    pub complete: bool,
    /// Net increase relative to the original build, independent of completeness.
    pub added_unsupported: usize,
}

#[derive(Clone, Serialize)]
pub struct Route {
    pub added: Vec<u32>,
    pub removed: Vec<u32>,
    pub refund_delta: f64,
    pub after: f64,
    pub delta: f64,
    pub pct_change: f64,
    pub complete: bool,
    pub steps: Vec<TreeRow>,
}

const EPSILON: f64 = 1e-6;
const WIDTH: usize = 2;

fn percent(delta: f64, before: f64) -> f64 {
    if before.abs() > EPSILON {
        delta / before.abs() * 100.0
    } else {
        0.0
    }
}

impl TreeRow {
    fn new(ids: Vec<u32>, before: Score, after: Score) -> Self {
        let delta = after.value - before.value;
        Self {
            per_point: delta / ids.len() as f64,
            pct_change: percent(delta, before.value),
            delta,
            ids,
            complete: before.complete && after.complete,
            added_unsupported: after.unsupported.saturating_sub(before.unsupported),
        }
    }
}

fn patches(removed: &[u32], added: &[u32]) -> Vec<BuildPatch> {
    removed
        .iter()
        .map(|&graph_id| BuildPatch::DeallocatePassive { graph_id })
        .chain(
            added
                .iter()
                .map(|&graph_id| BuildPatch::AllocatePassive { graph_id }),
        )
        .collect()
}

pub fn plan_tree(session: &Session, request: TreeRequest) -> Result<TreeResult, String> {
    let graph = Graph::new(session, request.scope)?;
    match request.action {
        TreeAction::Paths => Ok(TreeResult::Paths {
            paths: graph.paths(&[], &[], 36),
            bridges: graph.bridges(),
        }),
        TreeAction::Power {
            metric,
            include_small,
        } => {
            let scorer = Scorer::new(session, metric);
            let paths = graph.candidates(&[], &[], 14, if include_small { 3 } else { 0 }, 180);
            let scores =
                scorer.batch(&paths.iter().map(|p| patches(&[], p)).collect::<Vec<_>>())?;
            let mut rows: Vec<_> = paths
                .into_iter()
                .zip(scores)
                .map(|(ids, score)| TreeRow::new(ids, scorer.base, score))
                .collect();
            rows.sort_by(|a, b| {
                (b.delta > EPSILON)
                    .cmp(&(a.delta > EPSILON))
                    .then_with(|| b.complete.cmp(&a.complete))
                    .then_with(|| (a.added_unsupported > 0).cmp(&(b.added_unsupported > 0)))
                    .then_with(|| b.per_point.total_cmp(&a.per_point))
                    .then_with(|| b.delta.total_cmp(&a.delta))
                    .then_with(|| a.ids.len().cmp(&b.ids.len()))
            });
            Ok(TreeResult::Power { rows })
        }
        TreeAction::Refund { metric } => Ok(TreeResult::Refund {
            rows: refunds(&graph, &Scorer::new(session, metric), &[], usize::MAX)?,
        }),
        TreeAction::Route {
            metric,
            budget,
            reallocate,
        } => route(
            &graph,
            &Scorer::new(session, metric),
            budget.clamp(1, 35),
            reallocate,
        )
        .map(TreeResult::Route),
    }
}

fn refunds(
    graph: &Graph,
    scorer: &Scorer,
    previous: &[u32],
    limit: usize,
) -> Result<Vec<TreeRow>, String> {
    let cuts = graph.cuts(previous, limit);
    let scores = scorer.batch(&cuts.iter().map(|c| patches(c, &[])).collect::<Vec<_>>())?;
    let mut rows: Vec<_> = cuts
        .into_iter()
        .zip(scores)
        .map(|(ids, score)| TreeRow::new(ids, scorer.base, score))
        .collect();
    rows.sort_by(|a, b| {
        b.per_point
            .total_cmp(&a.per_point)
            .then_with(|| b.delta.total_cmp(&a.delta))
            .then_with(|| a.ids.cmp(&b.ids))
    });
    Ok(rows)
}

// Compare whole branches with cumulative smaller cuts. Recheck connectivity after each cut.
fn seeds(graph: &Graph, scorer: &Scorer, budget: usize) -> Result<Vec<TreeRow>, String> {
    let mut seen = BTreeSet::new();
    let mut seeds = Vec::new();
    let mut previous = Vec::new();
    while previous.len() < budget {
        let mut rows = refunds(graph, scorer, &previous, budget - previous.len())?;
        rows.retain(|r| r.added_unsupported == 0);
        let Some(first) = rows.first() else { break };
        previous.clone_from(&first.ids);
        for row in rows
            .into_iter()
            .filter(|r| r.ids.len() == budget)
            .take(WIDTH)
        {
            if seen.insert(row.ids.iter().copied().collect::<Nodes>()) {
                seeds.push(row);
            }
        }
    }
    seeds.sort_by(|a, b| b.delta.total_cmp(&a.delta));
    seeds.truncate(WIDTH);
    Ok(seeds)
}

fn route(graph: &Graph, scorer: &Scorer, budget: usize, swap: bool) -> Result<Route, String> {
    let base = scorer.base;
    let mut best = Route {
        added: vec![],
        removed: vec![],
        refund_delta: 0.0,
        after: base.value,
        delta: 0.0,
        pct_change: 0.0,
        complete: base.complete,
        steps: vec![],
    };
    let mut beam = if swap {
        seeds(graph, scorer, budget)?
            .into_iter()
            .map(|seed| Route {
                removed: seed.ids,
                refund_delta: seed.delta,
                after: base.value + seed.delta,
                complete: seed.complete,
                ..best.clone()
            })
            .collect()
    } else {
        vec![best.clone()]
    };
    for _ in 0..budget {
        let mut jobs = Vec::new();
        let mut batch = Vec::new();
        for branch in &beam {
            let left = budget - branch.added.len();
            if left == 0 {
                continue;
            }
            for path in graph.candidates(&branch.added, &branch.removed, left, 2, 60) {
                let mut added = branch.added.clone();
                added.extend(&path);
                batch.push(patches(&branch.removed, &added));
                jobs.push((branch, path, added));
            }
        }
        if jobs.is_empty() {
            break;
        }
        let mut next = Vec::new();
        for ((parent, path, added), score) in jobs.into_iter().zip(scorer.batch(&batch)?) {
            let before = Score {
                value: parent.after,
                complete: parent.complete,
                ..base
            };
            let step = TreeRow::new(path, before, score);
            if !swap && step.delta <= EPSILON {
                continue;
            }
            let delta = score.value - base.value;
            // Blend cumulative and marginal efficiency so shared travel can pay off later.
            let priority = 0.55 * delta / added.len() as f64 + 0.45 * step.per_point;
            let mut branch = Route {
                added,
                after: score.value,
                delta,
                pct_change: percent(delta, base.value),
                complete: parent.complete && score.complete,
                ..parent.clone()
            };
            let worse = score.unsupported > base.unsupported;
            branch.steps.push(step);
            if !worse && (!swap || branch.added.len() == budget) && branch.after > best.after {
                best = branch.clone();
            }
            next.push((worse, priority, branch));
        }
        next.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| b.1.total_cmp(&a.1))
                .then_with(|| b.2.after.total_cmp(&a.2.after))
        });
        let mut seen = BTreeSet::new();
        beam = next
            .into_iter()
            .map(|(_, _, branch)| branch)
            .filter(|b| {
                let added: Nodes = b.added.iter().copied().collect();
                let removed: Nodes = b.removed.iter().copied().collect();
                seen.insert((added, removed))
            })
            .take(WIDTH)
            .collect();
    }
    Ok(best)
}
