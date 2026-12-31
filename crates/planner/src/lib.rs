//! Core-driven planner & CoW exploration operations.
//!
//! Uses the same public session evaluator for baselines, candidate patches and batches.
//! Never ranks incomplete candidates (`!complete`) as complete.

pub mod catalog;
pub mod dossier;
mod rank;
pub mod tree;

use pobr_core::{BuildPatch, CoverageGate, MetricId, Session, SupportSpec};
use serde::{Deserialize, Serialize};

pub use catalog::{
    CatalogItem, CatalogItemDetail, CatalogKind, CatalogPage, CatalogQuery, SkillDetailReport,
    SkillLevelSummary, search_catalog, skill_detail,
};
pub use dossier::{
    ApplyPatchesReport, BuildDiffReport, DiagnoseReport, DiagnosticFinding, InspectReport,
    Severity, TargetRef, apply_patches, diagnose_build, diff_builds, inspect_build,
};
pub use rank::{
    CandidatePlanReport, RankedCandidate, rank_base_items, rank_candidates, rank_passives,
};

pub type RankedSupport = RankedCandidate;
pub type SupportPlanReport = CandidatePlanReport;

/// Native gem links and explicit stat packets share the same ranking path.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum SupportCandidate {
    Packet(SupportSpec),
    Gem {
        gem: String,
        #[serde(default)]
        buffs: Vec<String>,
    },
}

impl From<SupportSpec> for SupportCandidate {
    fn from(value: SupportSpec) -> Self {
        Self::Packet(value)
    }
}

pub fn rank_supports(
    session: &Session,
    candidates: &[impl Clone + Into<SupportCandidate>],
    metric: MetricId,
    top_k: usize,
) -> SupportPlanReport {
    let items: Vec<_> = candidates
        .iter()
        .cloned()
        .map(|candidate| match candidate.into() {
            SupportCandidate::Packet(support) => {
                (support.id.clone(), vec![BuildPatch::AddSupport { support }])
            }
            SupportCandidate::Gem { gem, buffs } => (
                gem.clone(),
                vec![BuildPatch::LinkSupport { id: gem, buffs }],
            ),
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

fn percent_change(delta: f64, baseline: f64) -> f64 {
    let pct = delta / baseline * 100.0;
    if baseline.abs() > 1e-12 && pct.is_finite() {
        pct
    } else {
        0.0
    }
}

/// Zero-residue CoW simulation of a patch set against the current session.
pub fn what_if(session: &Session, patches: &[BuildPatch], metrics: &[MetricId]) -> WhatIfReport {
    let before = session.eval(metrics);
    let after = session.eval_patched(patches, metrics);
    let deltas = metrics
        .iter()
        .map(|&m| {
            let b = before.metrics.get(&m).copied().unwrap_or(0.0);
            let a = after.metrics.get(&m).copied().unwrap_or(0.0);
            let d = a - b;
            MetricDelta {
                metric: m,
                before: b,
                after: a,
                delta: d,
                pct_change: percent_change(d, b),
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
    let delta = report
        .deltas
        .into_iter()
        .next()
        .expect("requested one metric");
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

/// Leave one native source out at a time, keeping sibling slots and the baseline intact.
pub fn ablate(session: &Session, metric: MetricId) -> Vec<AblationRow> {
    use BuildPatch as P;
    let build = session.build();
    let base = session.eval(&[metric]);
    let baseline = base.metrics[&metric];
    let mut rows = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut probe = |kind: &'static str, id: String, patch| {
        if !seen.insert((kind, id.clone())) {
            return;
        }
        let after = session.eval_patched(&[patch], &[metric]);
        let without = after.metrics[&metric];
        let impact = baseline - without;
        rows.push(AblationRow {
            kind: kind.into(),
            id,
            baseline,
            without,
            impact,
            impact_pct: percent_change(impact, baseline),
            complete: base.complete && after.complete,
        });
    };
    for pkt in build
        .packets
        .iter()
        .filter(|p| p.provenance.reflection.is_none())
    {
        probe(
            "packet",
            pkt.instance_id.0.clone(),
            P::RemovePacket {
                instance_id: pkt.instance_id.clone(),
            },
        );
    }
    for sup in &build.supports {
        probe(
            "support",
            sup.id.clone(),
            P::RemoveSupport { id: sup.id.clone() },
        );
    }
    for id in &build.linked_supports {
        probe(
            "linked_support",
            id.clone(),
            P::RemoveLinkedSupport { id: id.clone() },
        );
    }
    for (id, _) in &build.active_buffs {
        probe("buff", id.clone(), P::RemoveBuff { id: id.clone() });
    }
    let sockets: std::collections::BTreeSet<_> = build
        .socketed_jewels
        .iter()
        .map(|x| x.0)
        .chain(build.socketed_jewel_anoints.iter().map(|x| x.0))
        .chain(build.radius_jewel_grants.iter().map(|x| x.0))
        .collect();
    for &graph_id in &build.allocated_passives {
        if !sockets.contains(&graph_id) {
            probe(
                "passive",
                graph_id.to_string(),
                P::DeallocatePassive { graph_id },
            );
        }
    }
    for graph_id in sockets {
        probe("jewel", graph_id.to_string(), P::RemoveJewel { graph_id });
    }
    for (index, (_, base)) in build.equipped_bases.iter().enumerate() {
        probe(
            "base",
            format!("{index}:{base}"),
            P::UnequipBaseAt { index },
        );
    }
    for weapon in &build.squire_weapons {
        probe(
            "squire_weapon",
            format!("{:?}", weapon.slot),
            P::RemoveSquireWeapon { slot: weapon.slot },
        );
    }
    rows.sort_by(|a, b| {
        b.impact
            .abs()
            .total_cmp(&a.impact.abs())
            .then_with(|| a.id.cmp(&b.id))
    });
    rows
}
