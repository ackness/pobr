//! Generic CoW candidate ranking shared across supports, passives, and base items.

use pobr_core::{BuildPatch, MetricId, Session, SlotKind, SpiritStatus};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RankedCandidate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spirit_status: Option<SpiritStatus>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_spirit_status: Option<SpiritStatus>,
    pub metric: MetricId,
    pub baseline: f64,
    pub baseline_complete: bool,
    pub baseline_unsupported_count: usize,
    pub ranked: Vec<RankedCandidate>,
    pub incomplete: Vec<RankedCandidate>,
}

#[derive(Clone, Copy)]
pub(crate) struct Score {
    pub value: f64,
    pub complete: bool,
    pub unsupported: usize,
    pub added: usize,
    pub blocked: bool,
    pub impossible_path: bool,
    pub spirit_status: Option<SpiritStatus>,
}

pub(crate) struct Scorer<'a> {
    session: &'a Session,
    metric: MetricId,
    pub base: Score,
    gate: pobr_core::CoverageGate,
}

impl Score {
    fn from_report(report: &pobr_core::EvalReport, metric: MetricId) -> Self {
        let spirit_status = report.spirit_budget.as_ref().map(|b| b.status);
        let invalid_budget = spirit_status.is_some_and(|s| s != SpiritStatus::WithinBudget);
        let impossible_path = report
            .coverage_gate
            .unsupported
            .iter()
            .any(|entry| entry.reason == "impossible_projectile_path");
        Self {
            value: report.metrics[&metric],
            complete: report.complete,
            impossible_path,
            unsupported: report.coverage_gate.issue_count(),
            added: 0,
            blocked: invalid_budget || impossible_path,
            spirit_status,
        }
    }
}

impl<'a> Scorer<'a> {
    pub fn new(session: &'a Session, metric: MetricId) -> Self {
        let report = session.eval(&[metric]);
        Self {
            session,
            metric,
            base: Score::from_report(&report, metric),
            gate: report.coverage_gate,
        }
    }

    pub fn score(&self, patches: &[BuildPatch]) -> Score {
        let report = self.session.eval_patched(patches, &[self.metric]);
        let mut score = Score::from_report(&report, self.metric);
        // A legal upgrade can repair a shortfall. Incomplete calculations
        // and unreachable projectile paths still invalidate the comparison.
        score.blocked |= self.base.impossible_path;
        score.complete &= self.base.complete && !score.blocked;
        score.added = report.coverage_gate.added_since(&self.gate);
        score
    }
}

/// Evaluate borrowed patch sets without cloning the candidate list.
/// Incomplete candidates (`!complete`) are segregated into `incomplete`.
pub fn rank_candidates(
    session: &Session,
    candidates: &[(String, Vec<BuildPatch>)],
    metric: MetricId,
    top_k: usize,
) -> CandidatePlanReport {
    let scorer = Scorer::new(session, metric);
    let baseline = scorer.base.value;

    let mut ranked = Vec::new();
    let mut incomplete = Vec::new();
    for (id, patches) in candidates {
        let score = scorer.score(patches);
        let after = score.value;
        let delta = after - baseline;
        let row = RankedCandidate {
            spirit_status: score.spirit_status,
            id: id.clone(),
            before: baseline,
            after,
            delta,
            pct_change: super::percent_change(delta, baseline),
            complete: score.complete,
            unsupported_count: score.unsupported,
            added_unsupported_count: score.added,
        };
        if row.complete {
            ranked.push(row);
        } else {
            incomplete.push(row);
        }
    }

    let cmp_desc = |a: &RankedCandidate, b: &RankedCandidate| {
        b.delta.total_cmp(&a.delta).then_with(|| a.id.cmp(&b.id))
    };
    ranked.sort_by(cmp_desc);
    incomplete.sort_by(|a, b| {
        (a.added_unsupported_count > 0)
            .cmp(&(b.added_unsupported_count > 0))
            .then_with(|| cmp_desc(a, b))
    });
    if top_k > 0 {
        ranked.truncate(top_k);
    }

    CandidatePlanReport {
        metric,
        baseline,
        baseline_complete: scorer.base.complete,
        baseline_spirit_status: scorer.base.spirit_status,
        baseline_unsupported_count: scorer.base.unsupported,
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
    let build = session.build();
    let allocated: std::collections::BTreeSet<u32> =
        build.allocated_passives.iter().copied().collect();
    let pack = session.pack();
    let active_asc = pack.and_then(|p| crate::active_ascendancy(p, build));
    let mut seen = std::collections::BTreeSet::new();
    let candidates: Vec<(String, Vec<BuildPatch>)> = candidate_graph_ids
        .iter()
        .copied()
        .filter(|id| {
            !allocated.contains(id)
                && seen.insert(*id)
                && pack.is_none_or(|p| {
                    p.passive(*id).is_none_or(|node| {
                        crate::unlock_constraint_satisfied(node, active_asc, &allocated)
                            && !crate::multiple_choice_conflict(p, node, &allocated)
                    })
                })
        })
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
