//! Core-driven planner & CoW exploration operations.
//!
//! Strictly consumes ONLY `pobr-core`'s public `Session::eval` and `Session::eval_batch`.
//! Never ranks incomplete candidates (`!complete`) as complete.

mod rank;
pub mod tree;

use std::cmp::Ordering;

use pobr_core::{BuildPatch, CoverageGate, MetricId, Session, SupportSpec};
use serde::{Deserialize, Serialize};

pub use rank::{
    CandidatePlanReport, RankedCandidate, rank_base_items, rank_candidates, rank_passives,
};

pub type RankedSupport = RankedCandidate;
pub type SupportPlanReport = CandidatePlanReport;

/// Ranks candidate support gems in ONE `eval_batch` call.
/// Incomplete candidates (`!complete`) are segregated into `incomplete` rather than
/// being ranked as complete recommendations.
pub fn rank_supports(
    session: &Session,
    candidates: &[SupportSpec],
    metric: MetricId,
    top_k: usize,
) -> SupportPlanReport {
    let items: Vec<(String, Vec<BuildPatch>)> = candidates
        .iter()
        .map(|sup| {
            (
                sup.id.clone(),
                vec![BuildPatch::AddSupport {
                    support: sup.clone(),
                }],
            )
        })
        .collect();
    rank_candidates(session, &items, metric, top_k)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MetricDelta {
    pub metric: MetricId,
    pub before: f64,
    pub after: f64,
    pub delta: f64,
    pub pct_change: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WhatIfReport {
    pub complete: bool,
    pub coverage_gate: CoverageGate,
    pub deltas: Vec<MetricDelta>,
}

/// Zero-residue CoW simulation of a patch set against the current session.
pub fn what_if(session: &Session, patches: &[BuildPatch], metrics: &[MetricId]) -> WhatIfReport {
    let before = session.eval(metrics);
    let mut forked = session.clone();
    for p in patches {
        forked.apply_patch(p);
    }
    let after = forked.eval(metrics);
    let deltas = metrics
        .iter()
        .map(|&m| {
            let b = before.metrics.get(&m).copied().unwrap_or(0.0);
            let a = after.metrics.get(&m).copied().unwrap_or(0.0);
            let d = a - b;
            let pct = if b.abs() > 1e-12 {
                let v = (d / b) * 100.0;
                if v.is_finite() { v } else { 0.0 }
            } else {
                0.0
            };
            MetricDelta {
                metric: m,
                before: b,
                after: a,
                delta: d,
                pct_change: pct,
            }
        })
        .collect();
    let mut gate = before.coverage_gate;
    gate.merge(after.coverage_gate);
    WhatIfReport {
        complete: before.complete && after.complete,
        coverage_gate: gate,
        deltas,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExpectDirection {
    Up,
    Down,
    Same,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerifyReport {
    pub passed: bool,
    pub complete: bool,
    pub expect: ExpectDirection,
    pub delta: MetricDelta,
    pub coverage_gate: CoverageGate,
}

/// CoW hypothesis verifier (`pobr verify --expect up|down|same`).
/// Fails if coverage is incomplete or observed delta violates expectation.
pub fn verify_hypothesis(
    session: &Session,
    patches: &[BuildPatch],
    metric: MetricId,
    expect: ExpectDirection,
) -> VerifyReport {
    let report = what_if(session, patches, &[metric]);
    let delta = report.deltas.into_iter().next().unwrap_or(MetricDelta {
        metric,
        before: 0.0,
        after: 0.0,
        delta: 0.0,
        pct_change: 0.0,
    });
    let dir_ok = match expect {
        ExpectDirection::Up => delta.delta > 1e-9,
        ExpectDirection::Down => delta.delta < -1e-9,
        ExpectDirection::Same => delta.delta.abs() <= 1e-9,
    };
    VerifyReport {
        passed: report.complete && dir_ok,
        complete: report.complete,
        expect,
        delta,
        coverage_gate: report.coverage_gate,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AblationRow {
    pub kind: String,
    pub id: String,
    pub baseline: f64,
    pub without: f64,
    pub impact: f64,
    pub impact_pct: f64,
    pub complete: bool,
}

/// One-shot leave-one-out ablation across all equipped packets and supports via `eval_batch`.
pub fn ablate(session: &Session, metric: MetricId) -> Vec<AblationRow> {
    let base_rep = session.eval(&[metric]);
    let baseline = base_rep.metrics.get(&metric).copied().unwrap_or(0.0);
    let build = session.build();

    let mut targets: Vec<(String, String, Vec<BuildPatch>)> = Vec::new();
    for pkt in &build.packets {
        targets.push((
            "packet".into(),
            pkt.instance_id.0.clone(),
            vec![BuildPatch::RemovePacket {
                instance_id: pkt.instance_id.clone(),
            }],
        ));
    }
    for sup in &build.supports {
        targets.push((
            "support".into(),
            sup.id.clone(),
            vec![BuildPatch::RemoveSupport { id: sup.id.clone() }],
        ));
    }
    let patch_sets: Vec<Vec<BuildPatch>> = targets.iter().map(|(_, _, p)| p.clone()).collect();
    let batch = session
        .eval_batch(&patch_sets, &[metric])
        .unwrap_or(pobr_core::BatchEvalResult {
            metric_ids: vec![metric],
            values: Vec::new(),
            complete: Vec::new(),
            unsupported_counts: Vec::new(),
        });

    let mut rows: Vec<AblationRow> = targets
        .into_iter()
        .enumerate()
        .map(|(i, (kind, id, _))| {
            let without = batch.metric(i, 0);
            let impact = baseline - without;
            let impact_pct = if baseline.abs() > 1e-12 {
                impact * 100.0 / baseline
            } else {
                0.0
            };
            AblationRow {
                kind,
                id,
                baseline,
                without,
                impact,
                impact_pct,
                complete: base_rep.complete && batch.complete[i],
            }
        })
        .collect();
    rows.sort_by(|a, b| {
        b.impact
            .abs()
            .partial_cmp(&a.impact.abs())
            .unwrap_or(Ordering::Equal)
            .then_with(|| a.id.cmp(&b.id))
    });
    rows
}
