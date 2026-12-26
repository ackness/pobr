//! Generic CoW candidate ranking shared across supports, passives, and base items.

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
    pub added_unsupported_count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CandidatePlanReport {
    pub metric: MetricId,
    pub baseline: f64,
    pub baseline_complete: bool,
    pub baseline_unsupported_count: usize,
    pub ranked: Vec<RankedCandidate>,
    pub incomplete: Vec<RankedCandidate>,
}

/// Evaluate borrowed patch sets without cloning the candidate list.
/// Incomplete candidates (`!complete`) are segregated into `incomplete`.
pub fn rank_candidates(
    session: &Session,
    candidates: &[(String, Vec<BuildPatch>)],
    metric: MetricId,
    top_k: usize,
) -> CandidatePlanReport {
    let base_rep = session.eval(&[metric]);
    let baseline = base_rep.metrics.get(&metric).copied().unwrap_or(0.0);

    let mut ranked = Vec::new();
    let mut incomplete = Vec::new();
    for (id, patches) in candidates {
        let report = session.eval_patched(patches, &[metric]);
        let after = report.metrics[&metric];
        let delta = after - baseline;
        let row = RankedCandidate {
            id: id.clone(),
            before: baseline,
            after,
            delta,
            pct_change: super::percent_change(delta, baseline),
            complete: report.complete,
            unsupported_count: report.coverage_gate.issue_count(),
            added_unsupported_count: report.coverage_gate.added_since(&base_rep.coverage_gate),
        };
        if base_rep.complete && row.complete {
            ranked.push(row);
        } else {
            incomplete.push(row);
        }
    }

    let cmp_desc = |a: &RankedCandidate, b: &RankedCandidate| {
        b.delta.total_cmp(&a.delta).then_with(|| a.id.cmp(&b.id))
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
        baseline_unsupported_count: base_rep.coverage_gate.issue_count(),
        ranked,
        incomplete,
    }
}

/// Ranks candidate passive graph IDs (skipping already-allocated ones) against a shared baseline.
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

/// Ranks candidate base item IDs for a given equipment slot against a shared baseline.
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
