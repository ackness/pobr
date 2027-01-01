//! Connected passive paths, refund scans and budgeted routes over the session's pack.
mod graph;

use std::collections::{BTreeMap, BTreeSet};

use pobr_core::{BuildPatch, MetricId, Session};
use serde::{Deserialize, Serialize};

use self::graph::{Graph, Nodes};
use crate::rank::{Score, Scorer};

/// Start markers live in the UI catalog. Edges and stats always come from GamePack.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct TreeScope {
    pub class_starts: Nodes,
    pub start_node: Option<u32>,
    pub ascendancy_start: Option<u32>,
    pub weapon_sets: [Nodes; 3],
    pub protected_ids: Nodes,
}

impl TreeScope {
    /// Infer tree class starts, character start, and allocated ascendancy start from `GamePack`.
    pub fn infer_from_session(
        session: &Session,
        weapon_sets: Option<&[Vec<u32>; 3]>,
    ) -> Result<Self, String> {
        let pack = session.pack().ok_or("tree planning requires a game pack")?;
        let mut class_starts = Nodes::new();
        for class in pack.classes.values() {
            if let Some(gid) = class.start_node {
                class_starts.insert(gid);
            }
        }
        let mut by_marker = BTreeMap::<&str, u32>::new();
        for node in &pack.passives {
            if pobr_core::is_class_start_passive(node) {
                class_starts.insert(node.graph_id);
                by_marker.insert(node.name.as_str(), node.graph_id);
            }
        }
        let build = session.build();
        let class_key = build.class_name.trim();
        let start_node = pack
            .classes
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(class_key))
            .and_then(|(_, class)| class.start_node)
            .or_else(|| {
                let marker = match class_key.to_ascii_lowercase().as_str() {
                    "marauder" | "warrior" => Some("MARAUDER"),
                    "witch" | "sorceress" => Some("WITCH"),
                    "ranger" | "huntress" => Some("RANGER"),
                    "duelist" | "mercenary" => Some("DUELIST"),
                    "shadow" | "monk" => Some("SIX"),
                    "templar" | "druid" => Some("TEMPLAR"),
                    _ => None,
                };
                marker.and_then(|key| by_marker.get(key).copied())
            });

        let positioned = pack.passives.iter().any(|n| n.pos.is_some());
        let is_valid_asc_node = |n: &pobr_core::PassiveNodeRecord| {
            (!positioned || n.pos.is_some())
                && !n.name.trim().is_empty()
                && !n.name.starts_with("[DNT")
        };

        let allocated_asc = build
            .allocated_passives
            .iter()
            .filter_map(|&id| pack.passive(id))
            .find_map(|node| node.ascendancy.as_deref());
        let ascendancy_start = allocated_asc.and_then(|asc| {
            pack.passives
                .iter()
                .find(|n| {
                    n.ascendancy.as_deref() == Some(asc)
                        && n.id.ends_with("Start")
                        && is_valid_asc_node(n)
                })
                .or_else(|| {
                    pack.passives.iter().find(|n| {
                        n.ascendancy.as_deref() == Some(asc)
                            && is_valid_asc_node(n)
                            && n.stats.is_empty()
                            && !n.is_notable
                            && !n.is_keystone
                            && !n.is_jewel_socket
                    })
                })
                .map(|n| n.graph_id)
        });

        let sets = weapon_sets.map_or_else(Default::default, |raw| {
            std::array::from_fn(|i| raw[i].iter().copied().collect())
        });

        Ok(Self {
            class_starts,
            start_node,
            ascendancy_start,
            weapon_sets: sets,
            protected_ids: Nodes::new(),
        })
    }

    /// Fill only missing tree roots/sets from `GamePack`, always preserving caller-supplied
    /// `protected_ids` and any explicit start/weapon-set constraints.
    pub fn fill_missing_from_session(
        &mut self,
        session: &Session,
        weapon_sets: Option<&[Vec<u32>; 3]>,
    ) -> Result<(), String> {
        let weapon_sets_empty = self.weapon_sets.iter().all(BTreeSet::is_empty);
        let needs_weapon_sets = weapon_sets_empty
            && weapon_sets.is_some_and(|raw| raw.iter().any(|set| !set.is_empty()));
        if !self.class_starts.is_empty()
            && self.start_node.is_some()
            && self.ascendancy_start.is_some()
            && !needs_weapon_sets
        {
            return Ok(());
        }
        let inferred = Self::infer_from_session(session, weapon_sets)?;
        if self.class_starts.is_empty() {
            self.class_starts = inferred.class_starts;
        }
        if self.start_node.is_none() {
            self.start_node = inferred.start_node;
        }
        if self.ascendancy_start.is_none() {
            self.ascendancy_start = inferred.ascendancy_start;
        }
        if weapon_sets_empty {
            self.weapon_sets = inferred.weapon_sets;
        }
        Ok(())
    }
}

#[derive(Deserialize)]
pub struct TreeRequest {
    #[serde(default)]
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TreeRow {
    pub ids: Vec<u32>,
    pub delta: f64,
    pub per_point: f64,
    pub pct_change: f64,
    pub complete: bool,
    /// New diagnostic occurrences relative to the original build, independent of completeness.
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

impl TreeRow {
    fn by_coverage(&self, other: &Self) -> std::cmp::Ordering {
        (!self.complete, self.added_unsupported > 0)
            .cmp(&(!other.complete, other.added_unsupported > 0))
    }

    fn new(ids: Vec<u32>, before: Score, after: Score) -> Self {
        let delta = after.value - before.value;
        Self {
            per_point: delta / ids.len() as f64,
            pct_change: crate::percent_change(delta, before.value),
            delta,
            ids,
            complete: before.complete && after.complete,
            added_unsupported: after.added,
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
            // The farthest nodes can take over 40 steps from a class start.
            paths: graph.paths(&[], &[], 64),
            bridges: graph.bridges(),
        }),
        TreeAction::Power {
            metric,
            include_small,
        } => {
            let scorer = Scorer::new(session, metric);
            let paths = graph.candidates(&[], &[], 14, if include_small { 3 } else { 0 }, 180);
            let mut rows: Vec<_> = paths
                .into_iter()
                .filter_map(|ids| {
                    let score = scorer.score(&patches(&[], &ids));
                    (!score.impossible_path).then(|| TreeRow::new(ids, scorer.base, score))
                })
                .collect();
            rows.sort_by(|a, b| {
                a.by_coverage(b)
                    .then_with(|| (b.delta > EPSILON).cmp(&(a.delta > EPSILON)))
                    .then_with(|| b.per_point.total_cmp(&a.per_point))
                    .then_with(|| b.delta.total_cmp(&a.delta))
                    .then_with(|| a.ids.len().cmp(&b.ids.len()))
            });
            Ok(TreeResult::Power { rows })
        }
        TreeAction::Refund { metric } => Ok(TreeResult::Refund {
            rows: refunds(&graph, &Scorer::new(session, metric), &[], usize::MAX),
        }),
        TreeAction::Route {
            metric,
            budget,
            reallocate,
        } => Ok(TreeResult::Route(route(
            &graph,
            &Scorer::new(session, metric),
            budget.clamp(1, 35),
            reallocate,
        ))),
    }
}

fn refunds(graph: &Graph, scorer: &Scorer, previous: &[u32], limit: usize) -> Vec<TreeRow> {
    let mut rows: Vec<_> = graph
        .cuts(previous, limit)
        .into_iter()
        .filter_map(|ids| {
            let score = scorer.score(&patches(&ids, &[]));
            (!score.impossible_path).then(|| TreeRow::new(ids, scorer.base, score))
        })
        .collect();
    rows.sort_by(|a, b| {
        a.by_coverage(b)
            .then_with(|| b.per_point.total_cmp(&a.per_point))
            .then_with(|| b.delta.total_cmp(&a.delta))
            .then_with(|| a.ids.cmp(&b.ids))
    });
    rows
}

// Compare whole branches with cumulative smaller cuts. Recheck connectivity after each cut.
fn seeds(graph: &Graph, scorer: &Scorer, budget: usize) -> Vec<TreeRow> {
    let mut seen = BTreeSet::new();
    let mut seeds = Vec::new();
    let mut previous = Vec::new();
    while previous.len() < budget {
        let mut rows = refunds(graph, scorer, &previous, budget - previous.len());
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
    seeds
}

fn route(graph: &Graph, scorer: &Scorer, budget: usize, swap: bool) -> Route {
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
        seeds(graph, scorer, budget)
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
        let mut next = Vec::new();
        for parent in &beam {
            let left = budget - parent.added.len();
            if left == 0 {
                continue;
            }
            for path in graph.candidates(&parent.added, &parent.removed, left, 2, 60) {
                let mut added = parent.added.clone();
                added.extend(&path);
                let score = scorer.score(&patches(&parent.removed, &added));
                if score.impossible_path {
                    continue;
                }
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
                    pct_change: crate::percent_change(delta, base.value),
                    complete: parent.complete && score.complete,
                    ..parent.clone()
                };
                let worse = score.added > 0;
                branch.steps.push(step);
                if !worse && (!swap || branch.added.len() == budget) && branch.after > best.after {
                    best = branch.clone();
                }
                next.push((worse, priority, branch));
            }
        }
        if next.is_empty() {
            break;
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
    best
}
