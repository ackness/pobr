//! Generic CoW candidate ranking shared across supports, passives, and base items.

use std::cmp::Ordering;

use pobr_core::{BuildPatch, MetricId, Session, SlotKind};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RankedCandidate {
    pub id: String,
    pub before: f64,
    pub after: f64,
    pub delta: f64,
    pub pct_change: f64,
    pub complete: bool,
    pub unsupported_count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CandidatePlanReport {
    pub metric: MetricId,
    pub baseline: f64,
    pub baseline_complete: bool,
    pub ranked: Vec<RankedCandidate>,
    pub incomplete: Vec<RankedCandidate>,
}

#[derive(Clone, Copy)]
pub(crate) struct Score {
    pub value: f64,
    pub complete: bool,
    pub unsupported: usize,
}

pub(crate) struct Scorer<'a> {
    session: &'a Session,
    metric: MetricId,
    pub base: Score,
}

impl<'a> Scorer<'a> {
    pub fn new(session: &'a Session, metric: MetricId) -> Self {
        let report = session.eval(&[metric]);
        Self {
            session,
            metric,
            base: Score {
                value: report.metrics[&metric],
                complete: report.complete,
                unsupported: report.coverage_gate.unsupported.len(),
            },
        }
    }

    pub fn batch(&self, patches: &[Vec<BuildPatch>]) -> Result<Vec<Score>, String> {
        let batch = self.session.eval_batch(patches, &[self.metric])?;
        Ok((0..patches.len())
            .map(|i| Score {
                value: batch.metric(i, 0),
                complete: self.base.complete && batch.complete[i],
                unsupported: batch.unsupported_counts[i],
            })
            .collect())
    }
}

/// Evaluates `(id, patch_set)` candidates in ONE `Session::eval_batch` call.
/// Incomplete candidates (`!complete`) are segregated into `incomplete`.
pub fn rank_candidates(
    session: &Session,
    candidates: &[(String, Vec<BuildPatch>)],
    metric: MetricId,
    top_k: usize,
) -> CandidatePlanReport {
    let scorer = Scorer::new(session, metric);
    let baseline = scorer.base.value;

    let patch_sets: Vec<Vec<BuildPatch>> = candidates.iter().map(|(_, p)| p.clone()).collect();
    let scores = scorer.batch(&patch_sets).unwrap_or_default();
    let mut ranked = Vec::new();
    let mut incomplete = Vec::new();
    for ((id, _), score) in candidates.iter().zip(scores) {
        let after = score.value;
        let delta = after - baseline;
        let pct_change = if baseline.abs() > 1e-12 {
            let pct = (delta / baseline) * 100.0;
            if pct.is_finite() { pct } else { 0.0 }
        } else {
            0.0
        };
        let row = RankedCandidate {
            id: id.clone(),
            before: baseline,
            after,
            delta,
            pct_change,
            complete: score.complete,
            unsupported_count: score.unsupported,
        };
        if row.complete {
            ranked.push(row);
        } else {
            incomplete.push(row);
        }
    }

    let cmp_desc = |a: &RankedCandidate, b: &RankedCandidate| {
        b.delta
            .partial_cmp(&a.delta)
            .unwrap_or(Ordering::Equal)
            .then_with(|| a.id.cmp(&b.id))
    };
    ranked.sort_by(cmp_desc);
    incomplete.sort_by(cmp_desc);
    if top_k > 0 {
        ranked.truncate(top_k);
    }

    CandidatePlanReport {
        metric,
        baseline,
        baseline_complete: scorer.base.complete,
        ranked,
        incomplete,
    }
}

/// Ranks candidate passive graph IDs (skipping already-allocated ones) in ONE `eval_batch`.
pub fn rank_passives(
    session: &Session,
    candidate_graph_ids: &[u32],
    metric: MetricId,
    top_k: usize,
) -> CandidatePlanReport {
    let allocated = &session.build().allocated_passives;
    let mut seen = std::collections::BTreeSet::new();
    let candidates: Vec<(String, Vec<BuildPatch>)> = candidate_graph_ids
        .iter()
        .copied()
        .filter(|id| !allocated.contains(id) && seen.insert(*id))
        .map(|graph_id| {
            (
                graph_id.to_string(),
                vec![BuildPatch::AllocatePassive { graph_id }],
            )
        })
        .collect();
    rank_candidates(session, &candidates, metric, top_k)
}

/// Ranks candidate base item IDs for a given equipment slot in ONE `eval_batch`.
pub fn rank_base_items(
    session: &Session,
    slot: SlotKind,
    candidate_base_ids: &[String],
    metric: MetricId,
    top_k: usize,
) -> CandidatePlanReport {
    let mut seen = std::collections::BTreeSet::new();
    let candidates: Vec<(String, Vec<BuildPatch>)> = candidate_base_ids
        .iter()
        .filter(|id| seen.insert((*id).as_str()))
        .map(|base_id| {
            (
                base_id.clone(),
                vec![BuildPatch::EquipBase {
                    slot,
                    base_id: base_id.clone(),
                }],
            )
        })
        .collect();
    rank_candidates(session, &candidates, metric, top_k)
}
