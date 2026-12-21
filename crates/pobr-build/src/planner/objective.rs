//! Objective scoring, constraint checking, ranking, and in-memory variant evaluation.
//!
//! Mirrors `web/src/lib/optimize.ts` while executing build variants directly against
//! [`BuildData`] in memory without JSON round-trips.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use pobr_data::display_stat::DisplayStatValue;
use serde::{Deserialize, Serialize};

use crate::api::ApiError;
use crate::api::analysis::{VARIANT_CAP, VariantInput, VariantStatsJson, apply_variant};
use crate::api::config_context::{self, ConfigContext};
use crate::api::request::{
    CalculateBuildRequest, CalculatedBuild, FullDpsError, SlotIssue, apply_request_overrides_with,
    calculate_build_with_full_dps, import_build_from_request_with_classes,
    orchestrator_options_with, parse_build_from_request_with_data, requests_full_dps,
};
use crate::breakdown::{MainSkillBreakdown, main_skill_breakdown_in_view};
use crate::jewel_tree::PassiveJewelState;
use crate::{Build, BuildData, DataOrchestratorOptions};

/// Matches `api::analysis::VARIANT_CAP`.
pub const VARIANT_TOTAL_CAP: usize = VARIANT_CAP;

/// Available constraint display stat IDs.
pub const CONSTRAINT_STATS: &[&str] = &[
    "ActionRate",
    "ManaCost",
    "Life",
    "TotalDPS",
    "TotalEHP",
    "CritChance",
];

/// Full stat set collected during planner evaluations so objective switches
/// never require recalculating.
pub const COLLECT_STATS: &[&str] = &[
    "TotalDPS",
    "ManaCost",
    "Life",
    "TotalEHP",
    "ActionRate",
    "CritChance",
    "CombinedDPS",
    "MainMinionDPS",
    "FireResist",
    "ColdResist",
    "LightningResist",
    "ChaosResist",
    "ProjectileCount",
    "AoeRadius",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatConstraint {
    pub stat: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SoftMinimum {
    pub stat: String,
    pub min: f64,
}

/// Scoring objective: maximize `stat` (or `stat / per`, or geometric mean with
/// `secondary_stat`), subject to hard `constraints` and prioritized `soft_minimums`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Objective {
    #[serde(default = "default_objective_stat")]
    pub stat: String,
    /// Ratio denominator (e.g., `ManaCost` -> DPS per mana efficiency).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub per: Option<String>,
    /// Secondary stat for geometric-mean balancing (`sqrt(max(0, stat)) * sqrt(max(0, secondary))`).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        alias = "secondaryStat"
    )]
    pub secondary_stat: Option<String>,
    /// Soft minimums prioritized after hard constraints and before primary score.
    #[serde(default, skip_serializing_if = "Vec::is_empty", alias = "softMinimums")]
    pub soft_minimums: Vec<SoftMinimum>,
    #[serde(default)]
    pub constraints: Vec<StatConstraint>,
}

fn default_objective_stat() -> String {
    "TotalDPS".to_owned()
}

impl Default for Objective {
    fn default() -> Self {
        Self {
            stat: default_objective_stat(),
            per: None,
            secondary_stat: None,
            soft_minimums: Vec::new(),
            constraints: Vec::new(),
        }
    }
}

/// Preset objective descriptor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObjectivePreset {
    pub id: &'static str,
    pub stat: &'static str,
    pub per: Option<&'static str>,
    pub secondary_stat: Option<&'static str>,
}

pub const OBJECTIVE_PRESETS: &[ObjectivePreset] = &[
    ObjectivePreset {
        id: "balanced",
        stat: "TotalDPS",
        per: None,
        secondary_stat: Some("TotalEHP"),
    },
    ObjectivePreset {
        id: "dps",
        stat: "TotalDPS",
        per: None,
        secondary_stat: None,
    },
    ObjectivePreset {
        id: "dpsPerMana",
        stat: "TotalDPS",
        per: Some("ManaCost"),
        secondary_stat: None,
    },
    ObjectivePreset {
        id: "life",
        stat: "Life",
        per: None,
        secondary_stat: None,
    },
    ObjectivePreset {
        id: "ehp",
        stat: "TotalEHP",
        per: None,
        secondary_stat: None,
    },
];

/// Resolves a named preset (`balanced`, `dps`, `dpsPerMana`, `life`, `ehp`).
pub fn objective_preset(id: &str) -> Option<Objective> {
    OBJECTIVE_PRESETS
        .iter()
        .find(|p| p.id == id || p.id.eq_ignore_ascii_case(id))
        .map(|p| Objective {
            stat: p.stat.to_owned(),
            per: p.per.map(str::to_owned),
            secondary_stat: p.secondary_stat.map(str::to_owned),
            soft_minimums: Vec::new(),
            constraints: Vec::new(),
        })
}

#[inline]
fn max_zero(value: f64) -> f64 {
    if value.is_nan() {
        f64::NAN
    } else if value > 0.0 {
        value
    } else {
        0.0
    }
}

/// Normalizes `-0.0` to `+0.0` and orders `NaN` last for deterministic sorting.
#[inline]
pub fn cmp_f64_asc(a: f64, b: f64) -> Ordering {
    match (a.is_nan(), b.is_nan()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => {
            let a = if a == 0.0 { 0.0 } else { a };
            let b = if b == 0.0 { 0.0 } else { b };
            a.total_cmp(&b)
        }
    }
}

/// Descending float comparison (`NaN` last, `-0.0 == 0.0`).
#[inline]
pub fn cmp_f64_desc(a: f64, b: f64) -> Ordering {
    match (a.is_nan(), b.is_nan()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => {
            let a = if a == 0.0 { 0.0 } else { a };
            let b = if b == 0.0 { 0.0 } else { b };
            b.total_cmp(&a)
        }
    }
}

/// Objective score: when ratio denominator `<= 0`, falls back to the raw numerator.
pub fn score_of(stats: &BTreeMap<String, f64>, objective: &Objective) -> f64 {
    let obj = stats.get(&objective.stat).copied().unwrap_or(0.0);
    if let Some(secondary) = &objective.secondary_stat {
        let sec = stats.get(secondary).copied().unwrap_or(0.0);
        return max_zero(obj).sqrt() * max_zero(sec).sqrt();
    }
    if let Some(per_stat) = &objective.per {
        let per = stats.get(per_stat).copied().unwrap_or(0.0);
        return if per > 0.0 { obj / per } else { obj };
    }
    obj
}

/// Total deficit below soft minimum targets (0.0 when all targets are satisfied).
pub fn minimum_deficit(stats: &BTreeMap<String, f64>, objective: &Objective) -> f64 {
    objective
        .soft_minimums
        .iter()
        .map(|target| max_zero(target.min - stats.get(&target.stat).copied().unwrap_or(0.0)))
        .sum()
}

/// Whether all hard constraints are satisfied.
pub fn feasible_of(stats: &BTreeMap<String, f64>, objective: &Objective) -> bool {
    objective.constraints.iter().all(|c| {
        let value = stats.get(&c.stat).copied().unwrap_or(0.0);
        c.min.is_none_or(|min| value >= min) && c.max.is_none_or(|max| value <= max)
    })
}

/// `Ordering::Less` means `a` is preferred over `b`:
/// 1) feasible before infeasible,
/// 2) lower soft-minimum deficit,
/// 3) higher objective score.
pub fn compare_objective_stats(
    a: &BTreeMap<String, f64>,
    b: &BTreeMap<String, f64>,
    objective: &Objective,
) -> Ordering {
    feasible_of(b, objective)
        .cmp(&feasible_of(a, objective))
        .then_with(|| cmp_f64_asc(minimum_deficit(a, objective), minimum_deficit(b, objective)))
        .then_with(|| cmp_f64_desc(score_of(a, objective), score_of(b, objective)))
}

/// Whether every numeric stat in the map is finite.
pub fn all_stats_finite(stats: &BTreeMap<String, f64>) -> bool {
    stats.values().all(|value| value.is_finite())
}

/// Returns a sorted copy: non-errored first, then `compare_objective_stats`,
/// with original `index` as deterministic tie-breaker.
pub fn rank_variants(results: &[VariantStatsJson], objective: &Objective) -> Vec<VariantStatsJson> {
    let mut ranked = results.to_vec();
    ranked.sort_by(|a, b| {
        a.error
            .is_some()
            .cmp(&b.error.is_some())
            .then_with(|| compare_objective_stats(&a.stats, &b.stats, objective))
            .then_with(|| a.index.cmp(&b.index))
    });
    ranked
}

// ---------------------------------------------------------------------------
// In-memory variant and full-build evaluation shared across all planners
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct VariantEvalRow {
    pub index: usize,
    pub label: Option<String>,
    pub stats: BTreeMap<String, f64>,
    pub error: Option<String>,
    pub unsupported: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct VariantEvalBatch {
    pub baseline: BTreeMap<String, f64>,
    pub results: Vec<VariantEvalRow>,
}

/// Abstraction over batch variant evaluation so production planners run directly
/// in memory against [`BuildData`] while unit tests can supply synthetic oracles.
pub trait VariantEvaluator {
    fn evaluate(
        &mut self,
        request: &CalculateBuildRequest,
        variants: &[VariantInput],
        stats: &[&str],
    ) -> Result<VariantEvalBatch, ApiError>;
}

/// Collects `COLLECT_STATS` plus any custom stats referenced by `objective`
/// (`stat`, `per`, `secondary_stat`, `constraints`, `soft_minimums`) without duplicates.
pub fn objective_collect_stats<'a>(objective: &'a Objective) -> Vec<&'a str> {
    let mut out: Vec<&'a str> = Vec::with_capacity(COLLECT_STATS.len() + 8);
    let mut push = |id: &'a str| {
        if !id.is_empty() && !out.contains(&id) {
            out.push(id);
        }
    };
    for &id in COLLECT_STATS {
        push(id);
    }
    push(objective.stat.as_str());
    if let Some(per) = objective.per.as_deref() {
        push(per);
    }
    if let Some(sec) = objective.secondary_stat.as_deref() {
        push(sec);
    }
    for c in &objective.constraints {
        push(c.stat.as_str());
    }
    for s in &objective.soft_minimums {
        push(s.stat.as_str());
    }
    out
}

/// Parses an already-serialized `ApiError` JSON string back into a typed [`ApiError`],
/// preventing double-encoded `code: "internal"` envelopes when propagating variant errors.
pub fn parse_api_error_from_str(err: String) -> ApiError {
    if err.starts_with('{')
        && let Ok(val) = serde_json::from_slice::<serde_json::Value>(err.as_bytes())
        && let (Some(code_str), Some(message)) = (
            val.get("code").and_then(serde_json::Value::as_str),
            val.get("message").and_then(serde_json::Value::as_str),
        )
    {
        let code: &'static str = match code_str {
            "not_initialized" => "not_initialized",
            "bad_request" => "bad_request",
            "decode_error" => "decode_error",
            "unknown_tree_version" => "unknown_tree_version",
            "tree_version_mismatch" => "tree_version_mismatch",
            _ => "internal",
        };
        return ApiError {
            code,
            message: message.to_owned(),
            slot: val
                .get("slot")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
        };
    }
    ApiError::from(err)
}

/// Builds a stat map for `stat_ids` from a full [`PlannerBuildSnapshot`].
pub fn collect_snapshot_stats(
    snapshot: &PlannerBuildSnapshot,
    stat_ids: &[&str],
) -> BTreeMap<String, f64> {
    let mut out = BTreeMap::new();
    for &id in stat_ids {
        if let Some(&v) = snapshot.stats.get(id) {
            out.insert(id.to_owned(), v);
        } else if let Some(found) = snapshot.display_stats.iter().find(|s| s.id.as_str() == id) {
            out.insert(id.to_owned(), found.value);
        } else {
            out.insert(id.to_owned(), 0.0);
        }
    }
    out
}

struct CachedBase {
    req_key: String,
    stat_keys: Vec<String>,
    build: Build,
    opts: DataOrchestratorOptions,
    baseline: BTreeMap<String, f64>,
    baseline_full_dps_errors: Vec<FullDpsError>,
}

/// Direct in-memory variant evaluator backed by [`BuildData`].
/// Caches the prepared base build and baseline stats across consecutive batches
/// sharing the same request and collected stat set.
pub struct BuildVariantEvaluator<'a, F> {
    data: &'a BuildData,
    localize: F,
    cached_base: Option<CachedBase>,
}

impl<'a, F> BuildVariantEvaluator<'a, F>
where
    F: Fn(&str) -> String + Copy,
{
    pub fn new(data: &'a BuildData, localize: F) -> Self {
        Self {
            data,
            localize,
            cached_base: None,
        }
    }
}

fn collect_calculated_stats(
    calculated: &CalculatedBuild,
    stat_ids: &[&str],
) -> BTreeMap<String, f64> {
    stat_ids
        .iter()
        .map(|&id| (id.to_owned(), calculated.stat(id)))
        .collect()
}

fn prepare_base_build(
    request: &CalculateBuildRequest,
    data: &BuildData,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<(Build, DataOrchestratorOptions), ApiError> {
    let mut base_build = parse_build_from_request_with_data(request, data)?;
    let _ = apply_request_overrides_with(&mut base_build, request, data, localize)?;
    let base_opts = orchestrator_options_with(request, localize)?;
    Ok((base_build, base_opts))
}

impl<F> VariantEvaluator for BuildVariantEvaluator<'_, F>
where
    F: Fn(&str) -> String + Copy,
{
    fn evaluate(
        &mut self,
        request: &CalculateBuildRequest,
        variants: &[VariantInput],
        stats: &[&str],
    ) -> Result<VariantEvalBatch, ApiError> {
        let stat_ids = if stats.is_empty() {
            COLLECT_STATS
        } else {
            stats
        };
        let want_full_dps = requests_full_dps(stat_ids.iter().copied());
        let req_key = format!("{request:?}");
        let stat_keys: Vec<String> = stat_ids.iter().map(|s| (*s).to_owned()).collect();
        let cache_hit = self.cached_base.as_ref().is_some_and(|c| {
            !req_key.is_empty() && c.req_key == req_key && c.stat_keys == stat_keys
        });
        if !cache_hit {
            let (build, opts) = prepare_base_build(request, self.data, self.localize)?;
            let baseline_calc = calculate_build_with_full_dps(
                &build,
                self.data,
                &opts,
                want_full_dps,
                request.socket_groups.as_deref(),
                None,
            )
            .map_err(|e| ApiError::from(format!("calculate baseline: {e}")))?;
            let baseline = collect_calculated_stats(&baseline_calc, stat_ids);
            self.cached_base = Some(CachedBase {
                req_key,
                stat_keys,
                build,
                opts,
                baseline,
                baseline_full_dps_errors: baseline_calc.full_dps_errors().collect(),
            });
        }
        let cached = self.cached_base.as_ref().unwrap();
        let base_build = &cached.build;
        let base_opts = &cached.opts;
        let baseline = cached.baseline.clone();

        let mut results = Vec::with_capacity(variants.len());
        let mut imported_xml = None;
        for (index, variant) in variants.iter().enumerate() {
            let mut build = base_build.clone();
            let mut opts = base_opts.clone();
            let variant_groups = variant
                .socket_groups
                .as_deref()
                .or(request.socket_groups.as_deref());
            let calculation = apply_variant(
                &mut build,
                &mut opts,
                variant,
                request,
                self.data,
                &mut imported_xml,
                self.localize,
            )
            .and_then(|()| {
                calculate_build_with_full_dps(
                    &build,
                    self.data,
                    &opts,
                    want_full_dps,
                    variant_groups,
                    None,
                )
                .map_err(|e| format!("calculate: {e}"))
            });
            results.push(match calculation {
                Ok(calculated) => {
                    let error = calculated.new_full_dps_error(&cached.baseline_full_dps_errors);
                    VariantEvalRow {
                        index,
                        label: variant.label.clone(),
                        stats: if error.is_some() {
                            BTreeMap::new()
                        } else {
                            collect_calculated_stats(&calculated, stat_ids)
                        },
                        error,
                        unsupported: calculated.variant_unsupported(),
                    }
                }
                Err(error) => VariantEvalRow {
                    index,
                    label: variant.label.clone(),
                    stats: BTreeMap::new(),
                    error: Some(error),
                    unsupported: Vec::new(),
                },
            });
        }
        Ok(VariantEvalBatch { baseline, results })
    }
}

/// Lightweight in-memory calculation snapshot used by planners that need full
/// `tree_effects`, `item_errors`, `main_skill`, `config_context`, or full display stats.
#[derive(Debug, Clone)]
pub struct PlannerBuildSnapshot {
    pub stats: BTreeMap<String, f64>,
    pub display_stats: Vec<DisplayStatValue>,
    pub unsupported_modifiers: Vec<String>,
    pub item_errors: Vec<SlotIssue>,
    pub tree_effects: PassiveJewelState,
    pub main_skill: Option<MainSkillBreakdown>,
    pub main_minion_index: Option<usize>,
    pub energy_trigger: Option<pobr_calc::calc::energy::EnergyTriggerTerms>,
    pub config_context: Option<ConfigContext>,
    pub character_level: u32,
}

/// Evaluates a full [`CalculateBuildRequest`] in memory without `GameData` provenance.
pub fn calculate_planner_snapshot(
    data: &BuildData,
    request: &CalculateBuildRequest,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<PlannerBuildSnapshot, ApiError> {
    let (mut build, mut item_errors) =
        import_build_from_request_with_classes(request, &data.passive_classes)?;
    item_errors.extend(apply_request_overrides_with(
        &mut build, request, data, localize,
    )?);
    let options = orchestrator_options_with(request, localize)?;
    let (mut session, prepared) = if request.config_context {
        let (session, prepared) =
            crate::calc_orchestrator::calculate_with_data_session_tracked(&build, data, &options)
                .map_err(|e| ApiError::from(format!("calculate: {e}")))?;
        (session, std::borrow::Cow::Owned(prepared))
    } else {
        let (session, prepared) =
            crate::calculate_with_data_session_prepared(&build, data, &options)
                .map_err(|e| ApiError::from(format!("calculate: {e}")))?;
        (session, prepared)
    };
    let collected_context = request
        .config_context
        .then(|| config_context::collect(&prepared, data, &session));
    if request.full_dps {
        let full = crate::api::request::full_dps_for_build(&build, data, request, localize)?;
        session = session.with_full_dps(full);
    }
    let calculated = CalculatedBuild::new(session, &prepared, data);
    let display_stats = calculated.display_values().to_vec();
    let stats = collect_calculated_stats(&calculated, COLLECT_STATS);
    let unsupported_modifiers = calculated.variant_unsupported();
    let main_skill = main_skill_breakdown_in_view(&prepared, data, calculated.session.output());
    let tree_effects = crate::calc_orchestrator::passive_jewel_state_in_view(&prepared, data);
    let energy_trigger = calculated.session.output().energy_trigger.clone();
    let character_level = build.character.level;
    Ok(PlannerBuildSnapshot {
        stats,
        display_stats,
        unsupported_modifiers,
        item_errors,
        tree_effects,
        main_skill,
        main_minion_index: calculated.main_minion_index,
        energy_trigger,
        config_context: collected_context,
        character_level,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(entries: &[(&str, f64)]) -> BTreeMap<String, f64> {
        entries.iter().map(|&(k, v)| (k.to_owned(), v)).collect()
    }

    #[test]
    fn score_and_feasibility_match_ts_semantics() {
        let plain = Objective {
            stat: "TotalDPS".into(),
            ..Default::default()
        };
        assert_eq!(score_of(&map(&[("TotalDPS", 1000.0)]), &plain), 1000.0);

        let ratio = Objective {
            stat: "TotalDPS".into(),
            per: Some("ManaCost".into()),
            ..Default::default()
        };
        assert_eq!(
            score_of(&map(&[("TotalDPS", 1000.0), ("ManaCost", 50.0)]), &ratio),
            20.0
        );
        assert_eq!(
            score_of(&map(&[("TotalDPS", 1000.0), ("ManaCost", 0.0)]), &ratio),
            1000.0
        );

        let balanced = objective_preset("balanced").unwrap();
        assert!(
            (score_of(&map(&[("TotalDPS", 100.0), ("TotalEHP", 400.0)]), &balanced) - 200.0).abs()
                < 1e-9
        );

        let constrained = Objective {
            stat: "TotalDPS".into(),
            constraints: vec![StatConstraint {
                stat: "ActionRate".into(),
                min: Some(10.0),
                max: None,
            }],
            ..Default::default()
        };
        assert!(feasible_of(&map(&[("ActionRate", 12.0)]), &constrained));
        assert!(!feasible_of(&map(&[("ActionRate", 8.0)]), &constrained));
    }

    #[test]
    fn rank_variants_orders_feasible_then_score_then_errors_last() {
        let obj = Objective {
            stat: "TotalDPS".into(),
            constraints: vec![StatConstraint {
                stat: "ActionRate".into(),
                min: Some(10.0),
                max: None,
            }],
            ..Default::default()
        };
        let v = |index, stats, error: Option<&str>| VariantStatsJson {
            index,
            label: None,
            stats,
            error: error.map(str::to_owned),
            unsupported: Vec::new(),
        };
        let ranked = rank_variants(
            &[
                v(0, map(&[("TotalDPS", 900.0), ("ActionRate", 12.0)]), None),
                v(1, map(&[("TotalDPS", 2000.0), ("ActionRate", 5.0)]), None),
                v(2, BTreeMap::new(), Some("boom")),
                v(3, map(&[("TotalDPS", 1100.0), ("ActionRate", 11.0)]), None),
            ],
            &obj,
        );
        let indices: Vec<usize> = ranked.iter().map(|r| r.index).collect();
        assert_eq!(indices, vec![3, 0, 1, 2]);
    }
}
