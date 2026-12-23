//! Full build calculation and independently evaluated skill metrics.
//! A selected skill controls the detailed panel, not whether other skills can calculate.

use std::collections::BTreeMap;

use pobr_gamedata::GameData;
use serde::Serialize;

use super::ApiError;
use super::config_context::ConfigContext;
use super::request::{
    CalculateBuildRequest, CalculatedBuild, SlotIssue, apply_request_overrides_with,
    full_dps_for_build, import_build_from_request_with_classes, orchestrator_options_with,
};
use crate::breakdown::detail::{
    DetailKind, StatDetail, detail_descriptors_ref, minion_detail_descriptors, minion_stat_detail,
    stat_detail,
};
use crate::breakdown::{
    BREAKDOWN_STATS, BreakdownActor, MainSkillBreakdown, main_skill_breakdown_in_view,
};
use crate::calc_orchestrator::{BuildEvent, MainBuildEvent, main_event_in_view};
use crate::{Build, BuildData};

/// What a full calculation says regardless of which breakdowns are asked for: the
/// completed session (the breakdown queries run against it), the values read from
/// it, and the facts about the build it calculated. A request that differs from an
/// earlier one only in its breakdown selection reuses this and produces just the
/// breakdowns it asks for.
pub struct CalculationSnapshot {
    pub calculated: CalculatedBuild,
    pub provenance: crate::provenance::CalculationProvenance,
    pub config_context: Option<ConfigContext>,
    pub unsupported_modifiers: Vec<String>,
    pub main_skill: Option<MainSkillBreakdown>,
    pub main_event: Option<MainBuildEvent>,
    pub item_errors: Vec<SlotIssue>,
    pub tree_effects: crate::jewel_tree::PassiveJewelState,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct CalculateBuildResponse<'a> {
    #[cfg_attr(
        feature = "ts-rs",
        ts(as = "Option<&'a crate::provenance::CalculationProvenance>", optional)
    )]
    pub provenance: &'a crate::provenance::CalculationProvenance,
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<Vec<MinionOutputJson>>", optional))]
    pub minions: Vec<MinionOutputJson>,
    #[cfg_attr(feature = "ts-rs", ts(optional = nullable))]
    pub main_minion_index: Option<usize>,
    /// Absent unless requested. Rows include counts and their allocated DPS.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub full_dps: Option<&'a pobr_calc::calc::output::FullDpsOutput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub energy_trigger: Option<&'a pobr_calc::calc::energy::EnergyTriggerTerms>,
    /// The main skill's meta gem cannot supply a modelled Energy event rate.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub unmodelled_meta_trigger: Option<UnmodelledMetaTrigger>,
    /// The full set of display_catalog Computed fields (id/value/category).
    pub stats: &'a [pobr_data::display_stat::DisplayStatValue],
    /// Only requested by a client displaying configuration applicability.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub config_context: Option<&'a ConfigContext>,
    /// Unparsed modifier text and confirmed source-specific calculation limits,
    /// preserved verbatim for display and baseline-versus-edit comparison.
    pub unsupported_modifiers: &'a [String],
    /// The mod-line breakdown for aggregated stats (keyed by display stat id, see [`BREAKDOWN_STATS`]).
    pub breakdowns: BTreeMap<String, StatDetail>,
    /// Present only when the request asks for it (`include_descriptors`); the table is
    /// otherwise available once from [`breakdown_descriptors_json`].
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub breakdown_descriptors: Option<&'static BTreeMap<String, DetailKind>>,
    /// The main skill's identity plus damage breakdown (`null` = the build has no resolvable damage main skill).
    pub main_skill: Option<&'a MainSkillBreakdown>,
    /// The selected PoB event and its static values, when the main group selects one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub main_event: Option<&'a MainBuildEvent>,
    /// Degraded records for a single equipment/flask/jewel item's text
    /// failing to parse (that item is skipped, everything else still
    /// calculates; the frontend flags it red by slot). An empty array means
    /// everything parsed successfully.
    pub item_errors: &'a [SlotIssue],
    #[cfg_attr(
        feature = "ts-rs",
        ts(as = "Option<&'a crate::jewel_tree::PassiveJewelState>", optional)
    )]
    pub tree_effects: &'a crate::jewel_tree::PassiveJewelState,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct UnmodelledMetaTrigger {
    pub meta_gem_id: String,
    pub host_skill_id: String,
}

/// Adapt the engine's existing limitation channel once at the JSON boundary.
pub fn unmodelled_meta_trigger(
    limits: &[String],
    host_skill_id: &str,
) -> Option<UnmodelledMetaTrigger> {
    limits.iter().find_map(|limit| {
        let detail = limit.strip_circumfix(
            "MetaTrigger:",
            ": Energy trigger event rate is not modelled",
        )?;
        let (meta_gem_id, detail) = detail.split_once(":stat=")?;
        let (_, host) = detail.rsplit_once(":host=")?;
        (host == host_skill_id).then_some(UnmodelledMetaTrigger {
            meta_gem_id: meta_gem_id.to_string(),
            host_skill_id: host.to_string(),
        })
    })
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "MinionOutput"))]
pub struct MinionOutputJson {
    pub index: usize,
    pub minion_id: String,
    /// The game's `MonsterVarieties.Id`, which display names are keyed by;
    /// absent when the data links none.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub monster_variety_id: Option<String>,
    pub name: String,
    pub summoned_by: String,
    pub skill_id: String,
    pub level: u32,
    pub dps: f64,
    pub life: f64,
    pub armour: f64,
    pub evasion: f64,
    pub energy_shield: f64,
    pub stats: BTreeMap<String, f64>,
    pub breakdowns: BTreeMap<String, StatDetail>,
    #[cfg_attr(
        feature = "ts-rs",
        ts(as = "Option<BTreeMap<String, DetailKind>>", optional)
    )]
    pub breakdown_descriptors: BTreeMap<String, DetailKind>,
}

fn minion_outputs(
    session: &pobr_rules::session::CalculationSession,
    data: &BuildData,
    req: &CalculateBuildRequest,
) -> Vec<MinionOutputJson> {
    session
        .output()
        .minions
        .iter()
        .enumerate()
        .map(|(index, minion)| {
            let descriptors = minion_detail_descriptors();
            let selected = match req.breakdown_actor {
                Some(BreakdownActor::Minion { index: selected }) => selected == index,
                _ => req.breakdowns.is_none() && req.breakdown_actor.is_none(),
            };
            let requested: Vec<&str> = if selected {
                req.breakdowns.as_ref().map_or_else(
                    || descriptors.keys().map(String::as_str).collect(),
                    |ids| ids.iter().map(String::as_str).collect(),
                )
            } else {
                vec![]
            };
            let breakdowns =
                collect_breakdowns(requested, |stat| minion_stat_detail(session, index, stat));
            // Values come from the completed actor output, never from producing
            // unrequested explanation formulas merely to fill the stat table.
            let stats = session
                .minion_output(index)
                .map(|output| {
                    descriptors
                        .keys()
                        .map(|id| {
                            (
                                id.clone(),
                                crate::display::catalog::display_value(output, id),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            let def = data.minion_def(&minion.minion_id);
            MinionOutputJson {
                index,
                minion_id: minion.minion_id.clone(),
                monster_variety_id: def.and_then(|def| def.monster_variety_id.clone()),
                name: def.map(|def| def.name.clone()).unwrap_or_default(),
                summoned_by: minion.summoned_by.clone(),
                skill_id: minion.skill_id.clone(),
                level: minion.level,
                dps: minion.dps,
                life: minion.life,
                armour: minion.armour,
                evasion: minion.evasion,
                energy_shield: minion.energy_shield,
                stats,
                breakdowns,
                breakdown_descriptors: descriptors,
            }
        })
        .collect()
}

/// The kind of explanation each display stat has (`steps`, `sources`, `derived`, `none`).
pub fn breakdown_descriptors_json() -> Result<String, ApiError> {
    serde_json::to_string(detail_descriptors_ref())
        .map_err(|e| ApiError::from(format!("serialize: {e}")))
}

/// A cache key that ignores skill-selection fields the calculation never reads,
/// so switching the inspected skill reuses earlier results.
///
/// Only the main group's `main_active_skill` selects an effect
/// (`resolve::selected_group_effect`); other groups' ordinals are dropped. With
/// `keep_main == false` (per-skill metrics, which evaluate every effect) the
/// main group itself is dropped too. A request without an explicit main group
/// keeps every ordinal: the fallback group is not known here.
///
/// `ignore_detail_selection` also drops which breakdowns and which actor's are
/// asked for, and whether the descriptor table is wanted: those choose what is
/// explained or sent, never what is calculated.
pub fn selection_cache_key(
    request_json: &str,
    keep_main: bool,
    ignore_detail_selection: bool,
) -> String {
    /// Request fields that shape the response without changing the calculation.
    const DETAIL_FIELDS: [&str; 3] = ["breakdowns", "breakdown_actor", "include_descriptors"];
    let Ok(serde_json::Value::Object(mut request)) =
        serde_json::from_slice(request_json.as_bytes())
    else {
        return request_json.to_string();
    };
    // A request with no detail fields to drop stays keyed by its exact text, as
    // before: benchmarks rely on a different spelling of the same request being a
    // different key.
    let drops_detail = ignore_detail_selection
        && DETAIL_FIELDS
            .iter()
            .any(|field| request.contains_key(*field));
    if drops_detail {
        for field in DETAIL_FIELDS {
            request.remove(field);
        }
    }
    let main = request
        .get("main_socket_group")
        .and_then(serde_json::Value::as_u64);
    if keep_main && main.is_none() {
        return if drops_detail {
            serde_json::Value::Object(request).to_string()
        } else {
            request_json.to_string()
        };
    }
    if !keep_main {
        request.remove("main_socket_group");
        request.remove("breakdowns");
        request.remove("breakdown_actor");
    }
    if let Some(serde_json::Value::Array(groups)) = request.get_mut("socket_groups") {
        for (index, group) in groups.iter_mut().enumerate() {
            if keep_main && main == Some(index as u64) {
                continue;
            }
            if let serde_json::Value::Object(group) = group {
                group.remove("main_active_skill");
            }
        }
    }
    serde_json::Value::Object(request).to_string()
}

/// Builds a [`CalculationSnapshot`] from an already assembled [`Build`].
#[allow(clippy::too_many_arguments)]
pub fn snapshot_from_build<G>(
    build: &Build,
    data: &BuildData,
    get_game: impl FnOnce() -> Result<G, ApiError>,
    req: &CalculateBuildRequest,
    item_errors: Vec<SlotIssue>,
    engine_version: &str,
    localize: impl Fn(&str) -> String + Copy,
    full_dps_provider: impl FnOnce(
        &Build,
        &BuildData,
        &CalculateBuildRequest,
    ) -> Result<pobr_calc::calc::output::FullDpsOutput, ApiError>,
) -> Result<CalculationSnapshot, ApiError>
where
    G: std::ops::Deref<Target = GameData>,
{
    let options = orchestrator_options_with(req, localize)?;
    let (mut session, prepared) = if req.config_context {
        let (session, prepared) =
            crate::calc_orchestrator::calculate_with_data_session_tracked(build, data, &options)
                .map_err(|e| format!("calculate: {e}"))?;
        (session, std::borrow::Cow::Owned(prepared))
    } else {
        let (session, prepared) =
            crate::calculate_with_data_session_prepared(build, data, &options)
                .map_err(|e| format!("calculate: {e}"))?;
        (session, prepared)
    };
    let main_event = main_event_in_view(
        &prepared,
        data,
        &session,
        options.affinities,
        &options.affinity_stacks,
    );
    let config_context = req
        .config_context
        .then(|| super::config_context::collect(&prepared, data, &session));
    if req.full_dps {
        let full = full_dps_provider(build, data, req)?;
        session = session.with_full_dps(full);
    }
    // The facts below are read from the view the calculation used, rather than from
    // a build prepared again for each of them.
    let calculated = CalculatedBuild::new(session, &prepared, data);
    let session = &calculated.session;
    let game = get_game()?;
    let provenance = crate::provenance::CalculationProvenance::from_data(&game, engine_version)
        .map_err(|e| format!("data identity: {e}"))?;
    Ok(CalculationSnapshot {
        provenance,
        config_context,
        unsupported_modifiers: session.unsupported_modifier_texts().to_vec(),
        main_skill: main_skill_breakdown_in_view(&prepared, data, session.output()),
        main_event,
        item_errors,
        tree_effects: crate::calc_orchestrator::passive_jewel_state_in_view(&prepared, data),
        calculated,
    })
}

/// Imports the request's build, calculates it and gathers everything the response
/// reads from the result except the breakdowns.
#[allow(clippy::too_many_arguments)]
pub fn calculate_snapshot<D, G>(
    req: &CalculateBuildRequest,
    get_data: impl FnOnce() -> Result<D, ApiError>,
    get_game: impl FnOnce() -> Result<G, ApiError>,
    engine_version: &str,
    localize: impl Fn(&str) -> String + Copy,
    full_dps_provider: impl FnOnce(
        &Build,
        &BuildData,
        &CalculateBuildRequest,
    ) -> Result<pobr_calc::calc::output::FullDpsOutput, ApiError>,
) -> Result<CalculationSnapshot, ApiError>
where
    D: std::ops::Deref<Target = BuildData>,
    G: std::ops::Deref<Target = GameData>,
{
    let data = get_data()?;
    let (mut build, mut item_errors) =
        import_build_from_request_with_classes(req, &data.passive_classes)?;
    item_errors.extend(apply_request_overrides_with(
        &mut build, req, &data, localize,
    )?);
    snapshot_from_build(
        &build,
        &data,
        get_game,
        req,
        item_errors,
        engine_version,
        localize,
        full_dps_provider,
    )
}

/// Renders a finished [`CalculationSnapshot`] into the `calculate_build_json` JSON payload.
pub fn render_snapshot(
    snapshot: &CalculationSnapshot,
    data: &BuildData,
    req: &CalculateBuildRequest,
) -> Result<String, ApiError> {
    let session = &snapshot.calculated.session;
    let requested: Vec<&str> = req.breakdowns.as_ref().map_or_else(
        || BREAKDOWN_STATS.to_vec(),
        |ids| ids.iter().map(String::as_str).collect(),
    );
    let descriptors = detail_descriptors_ref();
    if let Some(unknown) = requested.iter().find(|id| !descriptors.contains_key(**id)) {
        return Err(ApiError::bad_request(format!(
            "unknown breakdown: {unknown}"
        )));
    }
    // Evaluate only selected ids, with duplicates collapsed before any query.
    if let Some(BreakdownActor::Minion { index }) = req.breakdown_actor
        && index >= session.minion_count()
    {
        return Err(ApiError::bad_request(format!(
            "unknown breakdown actor: minion {index}"
        )));
    }
    let breakdowns = if matches!(req.breakdown_actor, Some(BreakdownActor::Minion { .. })) {
        BTreeMap::new()
    } else {
        collect_breakdowns(requested, |id| stat_detail(session, id))
    };
    let response = CalculateBuildResponse {
        provenance: &snapshot.provenance,
        minions: minion_outputs(session, data, req),
        main_minion_index: snapshot.calculated.main_minion_index,
        full_dps: session.output().full_dps.as_ref(),
        energy_trigger: session.output().energy_trigger.as_ref(),
        unmodelled_meta_trigger: snapshot.main_skill.as_ref().and_then(|main| {
            unmodelled_meta_trigger(&snapshot.unsupported_modifiers, &main.skill_id)
        }),
        stats: snapshot.calculated.display_values(),
        config_context: snapshot.config_context.as_ref(),
        unsupported_modifiers: &snapshot.unsupported_modifiers,
        breakdowns,
        breakdown_descriptors: req.include_descriptors.then_some(descriptors),
        main_skill: snapshot.main_skill.as_ref(),
        main_event: snapshot.main_event.as_ref(),
        item_errors: &snapshot.item_errors,
        tree_effects: &snapshot.tree_effects,
    };
    Ok(serde_json::to_string(&response).map_err(|e| format!("serialize: {e}"))?)
}

/// Calculates a retained build directly (no one-shot response or snapshot cache).
pub fn calculate_retained_build<G>(
    build: &Build,
    data: &BuildData,
    get_game: impl FnOnce() -> Result<G, ApiError>,
    req: &CalculateBuildRequest,
    item_errors: &[SlotIssue],
    engine_version: &str,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<String, ApiError>
where
    G: std::ops::Deref<Target = GameData>,
{
    let snapshot = snapshot_from_build(
        build,
        data,
        get_game,
        req,
        item_errors.to_vec(),
        engine_version,
        localize,
        |build, data, req| full_dps_for_build(build, data, req, localize),
    )?;
    render_snapshot(&snapshot, data, req)
}

/// Non-cached full build calculation entry point for direct callers (such as `pobr-cli`).
pub fn calculate_build_json<D, G>(
    request_json: &str,
    get_data: impl FnOnce() -> Result<D, ApiError>,
    get_game: impl FnOnce() -> Result<G, ApiError>,
    engine_version: &str,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<String, ApiError>
where
    D: std::ops::Deref<Target = BuildData>,
    G: std::ops::Deref<Target = GameData>,
{
    let req: CalculateBuildRequest = serde_json::from_slice(request_json.as_bytes())
        .map_err(|e| ApiError::bad_request(format!("invalid request json: {e}")))?;
    let data = get_data()?;
    let (mut build, mut item_errors) =
        import_build_from_request_with_classes(&req, &data.passive_classes)?;
    item_errors.extend(apply_request_overrides_with(
        &mut build, &req, &data, localize,
    )?);
    let snapshot = snapshot_from_build(
        &build,
        &data,
        get_game,
        &req,
        item_errors,
        engine_version,
        localize,
        |build, data, req| full_dps_for_build(build, data, req, localize),
    )?;
    render_snapshot(&snapshot, &data, &req)
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct SkillMetricValues {
    pub hit_dps: f64,
    pub dot_dps: f64,
    pub combined_dps: f64,
    pub average_hit: f64,
    pub action_rate: f64,
    pub mana_cost: f64,
    pub life_cost: f64,
    pub cooldown: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub minion_dps: Option<f64>,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "SkillMetricsEntry"))]
pub struct SkillMetricsJson {
    pub group_index: usize,
    pub active_skill_index: usize,
    pub skill_id: String,
    #[cfg_attr(feature = "ts-rs", ts(type = "'calculated' | 'event' | 'unavailable'"))]
    pub status: &'static str,
    pub metrics: Option<SkillMetricValues>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub event: Option<BuildEvent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub unmodelled_meta_trigger: Option<UnmodelledMetaTrigger>,
    pub unsupported_modifiers: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct SkillMetricsResponse {
    pub skills: Vec<SkillMetricsJson>,
    pub item_errors: Vec<SlotIssue>,
}

/// Evaluate each active effect in its full build context, without requiring a primary
/// skill or summing mutually exclusive skills into a purported combat DPS total.
pub fn skill_metrics_json<D>(
    request_json: &str,
    get_data: impl FnOnce() -> Result<D, ApiError>,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<String, ApiError>
where
    D: std::ops::Deref<Target = BuildData>,
{
    let req: CalculateBuildRequest = serde_json::from_slice(request_json.as_bytes())
        .map_err(|e| ApiError::bad_request(format!("invalid request json: {e}")))?;
    let data = get_data()?;
    let (mut build, mut item_errors) =
        import_build_from_request_with_classes(&req, &data.passive_classes)?;
    item_errors.extend(apply_request_overrides_with(
        &mut build, &req, &data, localize,
    )?);
    let opts = orchestrator_options_with(&req, localize)?;
    let report = crate::calculate_skill_metrics(&build, &data, &opts)
        .map_err(|e| format!("calculate: {e}"))?;
    let response = SkillMetricsResponse {
        skills: report
            .skills
            .into_iter()
            .map(|skill| {
                let unmodelled_meta_trigger =
                    unmodelled_meta_trigger(&skill.unsupported_modifiers, &skill.skill_id);
                let mut error = skill.error;
                let metrics = skill.output.and_then(|output| {
                    let values = [
                        output.dps,
                        output.total_dot_dps,
                        output.combined_dps,
                        output.total_hit_avg,
                        output.effective_action_rate,
                        output.mana_cost,
                        output.life_cost,
                        output.cooldown,
                    ];
                    if values.iter().any(|value| !value.is_finite()) {
                        error = Some("Skill calculation produced non-finite metrics".to_string());
                        return None;
                    }
                    let minion_dps = skill.minion_dps.filter(|v| v.is_finite());
                    Some(SkillMetricValues {
                        hit_dps: output.dps,
                        dot_dps: output.total_dot_dps,
                        combined_dps: output.combined_dps,
                        average_hit: output.total_hit_avg,
                        action_rate: output.effective_action_rate,
                        mana_cost: output.mana_cost,
                        life_cost: output.life_cost,
                        cooldown: output.cooldown,
                        minion_dps,
                    })
                });
                SkillMetricsJson {
                    group_index: skill.group_index,
                    active_skill_index: skill.active_skill_index,
                    skill_id: skill.skill_id,
                    status: if metrics.is_some() {
                        "calculated"
                    } else if skill.event.is_some() {
                        "event"
                    } else {
                        "unavailable"
                    },
                    metrics,
                    event: skill.event,
                    unmodelled_meta_trigger,
                    unsupported_modifiers: skill.unsupported_modifiers,
                    error,
                }
            })
            .collect(),
        item_errors,
    };
    Ok(serde_json::to_string(&response).map_err(|e| format!("serialize: {e}"))?)
}

/// Selection happens before the producer runs: empty and duplicate requests
/// must not cause detail queries whose output is later discarded.
fn collect_breakdowns<'a, T>(
    ids: impl IntoIterator<Item = &'a str>,
    mut compute: impl FnMut(&str) -> Option<T>,
) -> BTreeMap<String, T> {
    ids.into_iter()
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .filter_map(|id| compute(id).map(|detail| (id.to_string(), detail)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unmodelled_meta_trigger_requires_a_complete_diagnostic_for_the_exact_host() {
        let limits = [
            "TriggerSource:MetaTrigger:MetaCastOnDodgePlayer:stat=first:host=CometPlayer: Energy trigger event rate is not modelled",
            "MetaTrigger:MetaCastOnDodgePlayer:stat=first:host=CometPlayerTwo: Energy trigger event rate is not modelled",
            "MetaTrigger:MetaCastOnDodgePlayer:stat=first:host=CometPlayer: another limitation",
            "MetaTrigger:MetaReapersInvocationPlayer:stat=first, second:host=CometPlayer: Energy trigger event rate is not modelled",
        ]
        .map(str::to_string);
        let trigger = unmodelled_meta_trigger(&limits, "CometPlayer").unwrap();
        assert_eq!(trigger.meta_gem_id, "MetaReapersInvocationPlayer");
        assert_eq!(trigger.host_skill_id, "CometPlayer");
        assert!(unmodelled_meta_trigger(&limits, "SparkPlayer").is_none());
        assert!(unmodelled_meta_trigger(&[], "CometPlayer").is_none());
    }

    #[test]
    fn unrequested_details_are_never_computed() {
        let mut called = Vec::new();
        let empty = collect_breakdowns([], |id| {
            called.push(id.to_string());
            Some(1)
        });
        assert!(empty.is_empty());
        assert!(called.is_empty());
        let selected = collect_breakdowns(["ManaCost", "Life", "ManaCost"], |id| {
            called.push(id.to_string());
            Some(1)
        });
        assert_eq!(called, ["Life", "ManaCost"]);
        assert_eq!(selected.len(), 2);
    }

    #[test]
    fn the_snapshot_key_ignores_only_which_breakdowns_are_asked_for() {
        let base = r#"{"pob_code":"x","main_socket_group":1}"#;
        let with_details = r#"{"pob_code":"x","main_socket_group":1,"breakdowns":["Life"],"breakdown_actor":{"kind":"player"}}"#;
        let edited = r#"{"pob_code":"y","main_socket_group":1,"breakdowns":["Life"]}"#;
        let key = |json: &str| selection_cache_key(json, true, true);
        assert_eq!(key(base), key(with_details));
        assert_ne!(key(base), key(edited));
        // Without a main group the whole request is the key, minus the detail choice.
        let no_main = r#"{"pob_code":"x"}"#;
        let no_main_details = r#"{"pob_code":"x","breakdowns":[]}"#;
        assert_eq!(key(no_main), key(no_main_details));
        // The exact-response key still tells those requests apart.
        assert_ne!(
            selection_cache_key(no_main, true, false),
            selection_cache_key(no_main_details, true, false)
        );
    }
}
