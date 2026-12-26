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

/// Evaluates `(id, patch_set)` candidates in ONE `Session::eval_batch` call.
/// Incomplete candidates (`!complete`) are segregated into `incomplete`.
pub fn rank_candidates(
    session: &Session,
    candidates: &[(String, Vec<BuildPatch>)],
    metric: MetricId,
    top_k: usize,
) -> CandidatePlanReport {
    let base_rep = session.eval(&[metric]);
    let baseline = base_rep.metrics.get(&metric).copied().unwrap_or(0.0);

    let patch_sets: Vec<Vec<BuildPatch>> = candidates.iter().map(|(_, p)| p.clone()).collect();
    let Ok(batch) = session.eval_batch(&patch_sets, &[metric]) else {
        return CandidatePlanReport {
            metric,
            baseline,
            baseline_complete: base_rep.complete,
            ranked: Vec::new(),
            incomplete: Vec::new(),
        };
    };

    let mut ranked = Vec::new();
    let mut incomplete = Vec::new();
    for (i, (id, _)) in candidates.iter().enumerate() {
        let after = batch.metric(i, 0);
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
            complete: batch.complete[i],
            unsupported_count: batch.unsupported_counts[i],
        };
        if base_rep.complete && row.complete {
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
        baseline_complete: base_rep.complete,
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
