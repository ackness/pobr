//! `pobr optimize` subcommands: `variants`, `supports` (+ `--compare`),
//! `passives`, `jewel-passives`, `equipment`, `gems`, `affixes`, and `priority`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::rc::Rc;

use pobr_build::api::analysis;
use pobr_build::api::planner::{PlanRequest, PlanResponse};
use pobr_build::api::request::JewelInput;
use pobr_build::planner::equipment::EquipmentCandidate;
use pobr_build::planner::jewel_passive::JewelPassiveCandidate;
use pobr_build::planner::objective::feasible_of;
use pobr_build::planner::passive::{PASSIVE_POINT_LIMIT, PassivePlanMode};
use pobr_build::planner::support::SupportComparisonStatus;
use pobr_data::catalog::PassiveNodeKind;
use pobr_gamedata::ResolveOptions;
use serde_json::{Value, json};

use crate::calc_cmd::{CalcOverrides, resolve_socket_group_selector, session_to_calc_request};
use crate::error::CliFailure;
use crate::output::{CsvBuilder, OutputFormat};
use crate::planner_fmt::{
    canonical_planner_slot, canonical_priority_slot, default_priority_slots, dps_stat_key,
    format_node_list, objective_dps_key, parse_objective, pct_delta, run_plan,
    session_to_typed_calc_request, single_affix_gain_columns, split_raw_items, stat_or_zero,
};
use crate::runtime::{
    BuildDoc, RuntimeData, apply_limit, fmt_num, fmt_pct, read_text_or_file, summarize_item_text,
};
use crate::skill_cmd::resolve_gem_skill_ids;

// ---------------------------------------------------------------------------
// 1. `pobr optimize variants` (existing)
// ---------------------------------------------------------------------------

pub struct OptimizeVariantsOpts {
    pub build_source: Option<String>,
    pub spec_file: Option<String>,
    pub spec_inline: Option<String>,
    pub mods: Vec<String>,
    pub nodes: Vec<u32>,
    pub sort_by: String,
    pub limit: usize,
    pub overrides: CalcOverrides,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

const DEFAULT_RANK_STATS: &[&str] = &["TotalDPS", "TotalEHP", "Life", "EnergyShield"];

pub fn optimize_variants(
    opts: &OptimizeVariantsOpts,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;

    let req_payload: Value = if opts.spec_file.is_some() || opts.spec_inline.is_some() {
        let raw = read_text_or_file(opts.spec_file.as_deref(), opts.spec_inline.as_deref())?;
        let parsed: Value = serde_json::from_str(raw.trim())
            .map_err(|e| CliFailure::bad_request(format!("invalid variants JSON: {e}")))?;

        match parsed {
            Value::Object(mut obj) if obj.contains_key("request") => {
                ensure_rank_stats(&mut obj);
                Value::Object(obj)
            }
            Value::Object(mut obj) if obj.contains_key("variants") => {
                let build_src = opts.build_source.as_deref().ok_or_else(|| {
                    CliFailure::bad_request(
                        "variant spec omits `request`; pass `-b <BUILD>` or set POBR_BUILD",
                    )
                })?;
                let session = BuildDoc::load_readonly(build_src, Some(&rt))?;
                let calc_req = session_to_calc_request(&session, &opts.overrides, &rt)?;
                obj.insert("request".into(), calc_req);
                ensure_rank_stats(&mut obj);
                Value::Object(obj)
            }
            Value::Array(variants) => {
                let build_src = opts.build_source.as_deref().ok_or_else(|| {
                    CliFailure::bad_request(
                        "variant array requires `-b <BUILD>` or POBR_BUILD for the baseline build",
                    )
                })?;
                let session = BuildDoc::load_readonly(build_src, Some(&rt))?;
                let calc_req = session_to_calc_request(&session, &opts.overrides, &rt)?;
                json!({
                    "request": calc_req,
                    "stats": DEFAULT_RANK_STATS,
                    "variants": variants,
                    "include_baseline": true,
                })
            }
            _ => {
                return Err(CliFailure::bad_request(
                    "expected OptimizeVariantsRequest JSON object or array of VariantInput objects",
                ));
            }
        }
    } else if !opts.mods.is_empty() || !opts.nodes.is_empty() {
        let build_src = opts.build_source.as_deref().ok_or_else(|| {
            CliFailure::bad_request("pass `-b <BUILD>` or set POBR_BUILD for inline variants")
        })?;
        let session = BuildDoc::load_readonly(build_src, Some(&rt))?;
        let calc_req = session_to_calc_request(&session, &opts.overrides, &rt)?;
        let mut variants = Vec::new();
        for m in &opts.mods {
            variants.push(json!({
                "label": m,
                "extra_modifiers": [m],
            }));
        }
        for &node_id in &opts.nodes {
            let label = rt
                .data
                .passive_nodes
                .get(&node_id)
                .and_then(|n| n.name.as_deref())
                .map(|n| format!("node:{node_id} ({n})"))
                .unwrap_or_else(|| format!("node:{node_id}"));
            variants.push(json!({
                "label": label,
                "allocate_nodes": [node_id],
            }));
        }
        json!({
            "request": calc_req,
            "stats": DEFAULT_RANK_STATS,
            "variants": variants,
            "include_baseline": true,
        })
    } else {
        return Err(CliFailure::bad_request(
            "provide a variants JSON via `--file <PATH>` / `-` or inline `--mod` / `--node` flags",
        ));
    };

    let raw = analysis::optimize_variants_json(
        &req_payload.to_string(),
        || Ok(Rc::clone(&rt.data)),
        |text| rt.localize_input(text),
    )?;
    let resp: Value = serde_json::from_str(&raw)?;
    if format.is_json() {
        return format.format_json(&resp);
    }

    let baseline = resp.get("baseline").and_then(Value::as_object);
    let base_dps = baseline
        .and_then(|b| b.get("TotalDPS"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let base_ehp = baseline
        .and_then(|b| b.get("TotalEHP"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);

    struct Row {
        label: String,
        dps: f64,
        dps_pct: f64,
        ehp: f64,
        ehp_pct: f64,
        life: f64,
        es: f64,
        error: Option<String>,
    }

    let mut rows: Vec<Row> = resp
        .get("variants")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|v| {
            let idx = v.get("index").and_then(Value::as_u64).unwrap_or(0);
            let label = v
                .get("label")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| format!("variant-{idx}"));
            let stats = v.get("stats").and_then(Value::as_object);
            let dps = stats
                .and_then(|s| s.get("TotalDPS"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let ehp = stats
                .and_then(|s| s.get("TotalEHP"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let life = stats
                .and_then(|s| s.get("Life"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let es = stats
                .and_then(|s| s.get("EnergyShield"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let dps_pct = pct_delta(dps, base_dps);
            let ehp_pct = pct_delta(ehp, base_ehp);
            let error = v.get("error").and_then(Value::as_str).map(str::to_string);
            Row {
                label,
                dps,
                dps_pct,
                ehp,
                ehp_pct,
                life,
                es,
                error,
            }
        })
        .collect();

    let sort_key = opts.sort_by.trim().to_ascii_lowercase();
    if !matches!(
        sort_key.as_str(),
        "" | "dps" | "totaldps" | "ehp" | "totalehp" | "life" | "es" | "energyshield"
    ) {
        return Err(CliFailure::bad_request(format!(
            "unknown --sort key {:?}; expected dps, ehp, life, or es",
            opts.sort_by
        )));
    }
    rows.sort_by(|a, b| {
        a.error
            .is_some()
            .cmp(&b.error.is_some())
            .then_with(|| match sort_key.as_str() {
                "ehp" | "totalehp" => b.ehp.total_cmp(&a.ehp),
                "life" => b.life.total_cmp(&a.life),
                "es" | "energyshield" => b.es.total_cmp(&a.es),
                _ => b.dps.total_cmp(&a.dps),
            })
            .then_with(|| a.label.cmp(&b.label))
    });
    rows = apply_limit(rows, opts.limit);

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&[
                "rank", "label", "dps", "dps_pct", "ehp", "ehp_pct", "life", "es",
            ]);
            for (idx, r) in rows.iter().enumerate() {
                if let Some(err) = &r.error {
                    let err_label = format!("{} [error: {err}]", r.label);
                    csv.row([
                        &(idx + 1).to_string(),
                        err_label.as_str(),
                        "",
                        "",
                        "",
                        "",
                        "",
                        "",
                    ]);
                } else {
                    csv.row([
                        &(idx + 1).to_string(),
                        r.label.as_str(),
                        &fmt_num(r.dps),
                        &fmt_num(r.dps_pct),
                        &fmt_num(r.ehp),
                        &fmt_num(r.ehp_pct),
                        &fmt_num(r.life),
                        &fmt_num(r.es),
                    ]);
                }
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            let _ = writeln!(
                s,
                "baseline: dps={} ehp={}",
                fmt_num(base_dps),
                fmt_num(base_ehp)
            );
            for (idx, r) in rows.iter().enumerate() {
                if let Some(err) = &r.error {
                    let _ = writeln!(s, "  #{:<2} {} [error: {err}]", idx + 1, r.label);
                } else {
                    let _ = writeln!(
                        s,
                        "  #{:<2} {} dps={} ({}) ehp={} ({}) life={} es={}",
                        idx + 1,
                        r.label,
                        fmt_num(r.dps),
                        fmt_pct(r.dps_pct),
                        fmt_num(r.ehp),
                        fmt_pct(r.ehp_pct),
                        fmt_num(r.life),
                        fmt_num(r.es),
                    );
                }
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

fn ensure_rank_stats(obj: &mut serde_json::Map<String, Value>) {
    let stats = obj
        .entry("stats".to_string())
        .or_insert_with(|| json!(DEFAULT_RANK_STATS));
    if let Some(arr) = stats.as_array_mut() {
        for &needed in DEFAULT_RANK_STATS {
            if !arr.iter().any(|v| v.as_str() == Some(needed)) {
                arr.push(json!(needed));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 2. `pobr optimize supports` (`OptimizeSupports` + `--compare` `CompareSupports`)
// ---------------------------------------------------------------------------

pub struct OptimizeSupportsOpts {
    pub build_source: String,
    pub group: Option<String>,
    pub capacity: Option<usize>,
    pub objective: Option<String>,
    pub limit: usize,
    pub exclude: Vec<String>,
    pub include_lineage: bool,
    pub compare: Vec<String>,
    pub damage_stat: Option<String>,
    pub overrides: CalcOverrides,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

fn prepare_group_calc_request(
    session: &mut crate::session::SavedSession,
    group_sel: Option<&str>,
    primary_stat: &str,
    overrides: &CalcOverrides,
    rt: &RuntimeData,
) -> Result<
    (
        pobr_build::api::request::CalculateBuildRequest,
        Option<usize>,
    ),
    CliFailure,
> {
    let group_index = group_sel
        .map(|sel| resolve_socket_group_selector(session, sel, rt))
        .transpose()?;
    let local_group = group_index.filter(|_| {
        overrides.skill.is_none() && !pobr_build::api::request::is_full_dps_stat(primary_stat)
    });
    if let Some(idx) = local_group {
        let target_set = session.resolve_skill_weapon_set(idx);
        if target_set != session.active_weapon_set() {
            session.switch_weapon_set(target_set);
        }
    }
    let mut calc_req = session_to_typed_calc_request(session, overrides, rt)?;
    if let Some(idx) = local_group {
        calc_req.main_socket_group = Some(idx);
    }
    Ok((calc_req, group_index))
}

pub fn optimize_supports(
    opts: &OptimizeSupportsOpts,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let mut session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;

    if !opts.compare.is_empty() {
        let (calc_req, group_index) = prepare_group_calc_request(
            &mut session,
            opts.group.as_deref(),
            opts.damage_stat.as_deref().unwrap_or("TotalDPS"),
            &opts.overrides,
            &rt,
        )?;
        let mut skill_ids = Vec::with_capacity(opts.compare.len());
        for raw in &opts.compare {
            for id in resolve_gem_skill_ids(raw, true, &rt)? {
                if !skill_ids.contains(&id) {
                    skill_ids.push(id);
                }
            }
        }
        let plan_req = PlanRequest::CompareSupports {
            request: calc_req,
            group_index,
            skill_ids,
            candidate_gems: None,
            damage_stat: opts.damage_stat.clone(),
            baseline: None,
            catalog: None,
        };
        let resp = run_plan(&rt, &plan_req)?;
        if format.is_json() {
            return format.format_json(&resp);
        }
        let PlanResponse::CompareSupports(res) = resp else {
            return Err(CliFailure::internal("unexpected plan response kind"));
        };

        let mut entries: Vec<_> = res.results.values().collect();
        entries.sort_by(|a, b| {
            let ap = a.percent.unwrap_or(f64::NEG_INFINITY);
            let bp = b.percent.unwrap_or(f64::NEG_INFINITY);
            bp.total_cmp(&ap).then_with(|| a.skill_id.cmp(&b.skill_id))
        });
        entries = apply_limit(entries, opts.limit);

        return match format {
            OutputFormat::Auto | OutputFormat::Csv => {
                let mut csv = CsvBuilder::new(&[
                    "rank", "gems", "dps", "dps_pct", "ehp", "ehp_pct", "feasible",
                ]);
                for (i, entry) in entries.iter().enumerate() {
                    let rank = (i + 1).to_string();
                    let name = rt.gem_display_name(&entry.skill_id);
                    let dps = entry.after.map(fmt_num).unwrap_or_default();
                    let dps_p = entry.percent.map(fmt_num).unwrap_or_default();
                    let ehp = entry.ehp_after.map(fmt_num).unwrap_or_default();
                    let ehp_p = entry.ehp_percent.map(fmt_num).unwrap_or_default();
                    let feasible = matches!(
                        entry.status,
                        SupportComparisonStatus::Gain | SupportComparisonStatus::Flat
                    );
                    csv.row([
                        rank.as_str(),
                        name.as_str(),
                        dps.as_str(),
                        dps_p.as_str(),
                        ehp.as_str(),
                        ehp_p.as_str(),
                        if feasible { "true" } else { "false" },
                    ]);
                }
                Ok(csv.finish())
            }
            OutputFormat::Text => {
                let mut s = String::new();
                let dmg_key = opts
                    .damage_stat
                    .as_deref()
                    .unwrap_or_else(|| dps_stat_key(&res.baseline.stats));
                let _ = writeln!(
                    s,
                    "baseline: dps={} ehp={}",
                    fmt_num(stat_or_zero(&res.baseline.stats, dmg_key)),
                    fmt_num(stat_or_zero(&res.baseline.stats, "TotalEHP")),
                );
                for (i, entry) in entries.iter().enumerate() {
                    let name = rt.gem_display_name(&entry.skill_id);
                    let _ = writeln!(
                        s,
                        "  #{:<2} {} [{:?}] dps={} ({}) ehp={} ({})",
                        i + 1,
                        name,
                        entry.status,
                        entry.after.map(fmt_num).unwrap_or_else(|| "-".into()),
                        entry.percent.map(fmt_pct).unwrap_or_else(|| "-".into()),
                        entry.ehp_after.map(fmt_num).unwrap_or_else(|| "-".into()),
                        entry.ehp_percent.map(fmt_pct).unwrap_or_else(|| "-".into()),
                    );
                }
                Ok(s)
            }
            OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
        };
    }

    let objective = parse_objective(opts.objective.as_deref())?;
    let (calc_req, group_index) = prepare_group_calc_request(
        &mut session,
        opts.group.as_deref(),
        &objective.stat,
        &opts.overrides,
        &rt,
    )?;
    let mut excluded_skill_ids = Vec::with_capacity(opts.exclude.len());
    for raw in &opts.exclude {
        for id in resolve_gem_skill_ids(raw, true, &rt)? {
            if !excluded_skill_ids.contains(&id) {
                excluded_skill_ids.push(id);
            }
        }
    }
    let plan_req = PlanRequest::OptimizeSupports {
        request: calc_req,
        group_index,
        capacity: opts.capacity,
        objective: Some(objective.clone()),
        objective_preset: None,
        include_lineage: opts.include_lineage,
        excluded_skill_ids,
        catalog: None,
    };
    let resp = run_plan(&rt, &plan_req)?;
    if format.is_json() {
        return format.format_json(&resp);
    }
    let PlanResponse::OptimizeSupports(res) = resp else {
        return Err(CliFailure::internal("unexpected plan response kind"));
    };

    let dps_key = objective_dps_key(&res.baseline, &objective);
    let base_dps = stat_or_zero(&res.baseline, dps_key);
    let base_ehp = stat_or_zero(&res.baseline, "TotalEHP");
    let plans = apply_limit(res.plans, opts.limit);

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&[
                "rank", "gems", "dps", "dps_pct", "ehp", "ehp_pct", "feasible",
            ]);
            for (i, plan) in plans.iter().enumerate() {
                let gems = plan
                    .supports
                    .iter()
                    .map(|g| rt.gem_display_name(&g.skill_id))
                    .collect::<Vec<_>>()
                    .join(" + ");
                let dps = stat_or_zero(&plan.stats, dps_key);
                let ehp = stat_or_zero(&plan.stats, "TotalEHP");
                let feasible = feasible_of(&plan.stats, &objective);
                let rank = (i + 1).to_string();
                let dps_s = fmt_num(dps);
                let dps_p = fmt_num(pct_delta(dps, base_dps));
                let ehp_s = fmt_num(ehp);
                let ehp_p = fmt_num(pct_delta(ehp, base_ehp));
                csv.row([
                    rank.as_str(),
                    gems.as_str(),
                    dps_s.as_str(),
                    dps_p.as_str(),
                    ehp_s.as_str(),
                    ehp_p.as_str(),
                    if feasible { "true" } else { "false" },
                ]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            let _ = writeln!(
                s,
                "baseline: dps={} ehp={} (candidates={} evaluated={})",
                fmt_num(base_dps),
                fmt_num(base_ehp),
                res.candidates,
                res.evaluated,
            );
            for (i, plan) in plans.iter().enumerate() {
                let gems = plan
                    .supports
                    .iter()
                    .map(|g| rt.gem_display_name(&g.skill_id))
                    .collect::<Vec<_>>()
                    .join(" + ");
                let dps = stat_or_zero(&plan.stats, dps_key);
                let ehp = stat_or_zero(&plan.stats, "TotalEHP");
                let _ = writeln!(
                    s,
                    "  #{:<2} {} | dps={} ({}) ehp={} ({})",
                    i + 1,
                    gems,
                    fmt_num(dps),
                    fmt_pct(pct_delta(dps, base_dps)),
                    fmt_num(ehp),
                    fmt_pct(pct_delta(ehp, base_ehp)),
                );
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

// ---------------------------------------------------------------------------
// 3. `pobr optimize passives` (`PlanPassives`)
// ---------------------------------------------------------------------------

pub struct OptimizePassivesOpts {
    pub build_source: String,
    pub points: usize,
    pub refund: bool,
    pub objective: Option<String>,
    pub limit: usize,
    pub overrides: CalcOverrides,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn optimize_passives(
    opts: &OptimizePassivesOpts,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    if !(1..=PASSIVE_POINT_LIMIT).contains(&opts.points) {
        return Err(CliFailure::bad_request(format!(
            "--points must be between 1 and {PASSIVE_POINT_LIMIT}, got {}",
            opts.points
        )));
    }
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;
    let calc_req = session_to_typed_calc_request(&session, &opts.overrides, &rt)?;
    let objective = parse_objective(opts.objective.as_deref())?;
    let mode = if opts.refund {
        PassivePlanMode::Reallocate
    } else {
        PassivePlanMode::Allocate
    };

    let plan_req = PlanRequest::PlanPassives {
        request: calc_req,
        points: opts.points,
        mode,
        objective: Some(objective.clone()),
        objective_preset: None,
        exclusive_nodes: None,
        tree_effects: None,
    };
    let resp = run_plan(&rt, &plan_req)?;
    if format.is_json() {
        return format.format_json(&resp);
    }
    let PlanResponse::PlanPassives(res) = resp else {
        return Err(CliFailure::internal("unexpected plan response kind"));
    };

    let dps_key = objective_dps_key(&res.baseline, &objective);
    let base_dps = stat_or_zero(&res.baseline, dps_key);
    let base_life = stat_or_zero(&res.baseline, "Life");
    let base_ehp = stat_or_zero(&res.baseline, "TotalEHP");
    let plans = apply_limit(res.plans, opts.limit);

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&[
                "rank",
                "action",
                "add_nodes",
                "remove_nodes",
                "points",
                "dps_pct",
                "life_pct",
                "ehp_pct",
                "feasible",
            ]);
            for (i, plan) in plans.iter().enumerate() {
                let action = if plan.deallocate.is_empty() {
                    "allocate"
                } else {
                    "reallocate"
                };
                let add_nodes = format_node_list(&plan.allocate, &rt);
                let remove_nodes = format_node_list(&plan.deallocate, &rt);
                let pts = plan.allocate.len();
                let dps_p = pct_delta(stat_or_zero(&plan.stats, dps_key), base_dps);
                let life_p = pct_delta(stat_or_zero(&plan.stats, "Life"), base_life);
                let ehp_p = pct_delta(stat_or_zero(&plan.stats, "TotalEHP"), base_ehp);
                let feasible = feasible_of(&plan.stats, &objective);
                let rank = (i + 1).to_string();
                let pts_s = pts.to_string();
                let dps_s = fmt_num(dps_p);
                let life_s = fmt_num(life_p);
                let ehp_s = fmt_num(ehp_p);
                csv.row([
                    rank.as_str(),
                    action,
                    add_nodes.as_str(),
                    remove_nodes.as_str(),
                    pts_s.as_str(),
                    dps_s.as_str(),
                    life_s.as_str(),
                    ehp_s.as_str(),
                    if feasible { "true" } else { "false" },
                ]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            let _ = writeln!(
                s,
                "baseline: dps={} life={} ehp={} (evaluated={} limited={})",
                fmt_num(base_dps),
                fmt_num(base_life),
                fmt_num(base_ehp),
                res.evaluated,
                res.limited,
            );
            for (i, plan) in plans.iter().enumerate() {
                let add_nodes = format_node_list(&plan.allocate, &rt);
                let remove_nodes = format_node_list(&plan.deallocate, &rt);
                let dps_p = pct_delta(stat_or_zero(&plan.stats, dps_key), base_dps);
                let life_p = pct_delta(stat_or_zero(&plan.stats, "Life"), base_life);
                let ehp_p = pct_delta(stat_or_zero(&plan.stats, "TotalEHP"), base_ehp);
                if remove_nodes.is_empty() {
                    let _ = writeln!(
                        s,
                        "  #{:<2} +[{}] ({}pt) dps={} life={} ehp={}",
                        i + 1,
                        add_nodes,
                        plan.allocate.len(),
                        fmt_pct(dps_p),
                        fmt_pct(life_p),
                        fmt_pct(ehp_p),
                    );
                } else {
                    let _ = writeln!(
                        s,
                        "  #{:<2} +[{}] -[{}] ({}pt) dps={} life={} ehp={}",
                        i + 1,
                        add_nodes,
                        remove_nodes,
                        plan.allocate.len(),
                        fmt_pct(dps_p),
                        fmt_pct(life_p),
                        fmt_pct(ehp_p),
                    );
                }
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

// ---------------------------------------------------------------------------
// 4. `pobr optimize jewel-passives` (`PlanJewelPassives`)
// ---------------------------------------------------------------------------

pub struct OptimizeJewelPassivesOpts {
    pub build_source: String,
    pub candidates_file: Option<String>,
    pub inline_candidates: Vec<String>,
    pub socket: Option<u32>,
    pub points: usize,
    pub refund: bool,
    pub objective: Option<String>,
    pub limit: usize,
    pub overrides: CalcOverrides,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

fn read_candidate_chunks(file: Option<&str>, inline: &[String]) -> Result<Vec<String>, CliFailure> {
    let mut raw_chunks: Vec<String> = Vec::new();
    if let Some(src) = file {
        raw_chunks.push(read_text_or_file(Some(src), None)?);
    }
    raw_chunks.extend(inline.iter().cloned());
    if raw_chunks.is_empty() {
        raw_chunks.push(read_text_or_file(None, None)?);
    }
    Ok(raw_chunks)
}

fn parse_candidate_json_array(trimmed: &str, kind: &str) -> Result<Vec<Value>, CliFailure> {
    let val: Value = serde_json::from_str(trimmed)
        .map_err(|e| CliFailure::bad_request(format!("invalid {kind} candidate JSON: {e}")))?;
    match val {
        Value::Array(items) => Ok(items),
        Value::Object(mut obj) => {
            if let Some(Value::Array(items)) = obj.remove("candidates") {
                Ok(items)
            } else {
                Ok(vec![Value::Object(obj)])
            }
        }
        _ => Err(CliFailure::bad_request(format!(
            "{kind} candidates JSON must be an object or array"
        ))),
    }
}

fn optional_str_field(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    kind: &str,
) -> Result<Option<String>, CliFailure> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(CliFailure::bad_request(format!(
            "{kind} candidate `{key}` must be a string"
        ))),
    }
}

fn parse_jewel_candidates(
    file: Option<&str>,
    inline: &[String],
    default_socket: Option<u32>,
) -> Result<Vec<JewelPassiveCandidate>, CliFailure> {
    let raw_chunks = read_candidate_chunks(file, inline)?;
    let mut out = Vec::new();
    for chunk in raw_chunks {
        let trimmed = chunk.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('[') || trimmed.starts_with('{') {
            for item in parse_candidate_json_array(trimmed, "jewel")? {
                if let Ok(full) = serde_json::from_value::<JewelPassiveCandidate>(item.clone()) {
                    out.push(full);
                    continue;
                }
                let obj = item.as_object().ok_or_else(|| {
                    CliFailure::bad_request("each jewel candidate must be a JSON object")
                })?;
                let text = obj
                    .get("text")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        CliFailure::bad_request(
                            "jewel candidate requires `jewel: { socket_node, text }` or `{ socket_node, text }`",
                        )
                    })?
                    .to_string();
                let socket_node = match obj.get("socket_node") {
                    Some(v) => {
                        let raw_u64 = v.as_u64().ok_or_else(|| {
                            CliFailure::bad_request(
                                "jewel candidate `socket_node` must be a non-negative integer",
                            )
                        })?;
                        u32::try_from(raw_u64).map_err(|_| {
                            CliFailure::bad_request(format!(
                                "jewel candidate `socket_node` out of u32 range: {raw_u64}"
                            ))
                        })?
                    }
                    None => default_socket.ok_or_else(|| {
                        CliFailure::bad_request(
                            "jewel candidate missing `socket_node`; pass `--socket <NODE_ID>` or include `socket_node`",
                        )
                    })?,
                };
                let (_, name, base, _, _) = summarize_item_text(&text);
                let label = optional_str_field(obj, "label", "jewel")?
                    .unwrap_or(if name.is_empty() { base } else { name });
                let id = optional_str_field(obj, "id", "jewel")?
                    .unwrap_or_else(|| format!("jewel-{}", out.len() + 1));
                out.push(JewelPassiveCandidate {
                    id,
                    label,
                    jewel: JewelInput {
                        socket_node,
                        text,
                        timeless_choices: BTreeMap::new(),
                    },
                });
            }
        } else {
            let socket_node = default_socket.ok_or_else(|| {
                CliFailure::bad_request(
                    "raw jewel text requires `--socket <NODE_ID>` (or pass JSON candidates with `socket_node`)",
                )
            })?;
            for text in split_raw_items(trimmed) {
                let (_, name, base, _, _) = summarize_item_text(&text);
                let label = if name.is_empty() { base } else { name };
                let id = format!("jewel-{}", out.len() + 1);
                out.push(JewelPassiveCandidate {
                    id,
                    label,
                    jewel: JewelInput {
                        socket_node,
                        text,
                        timeless_choices: BTreeMap::new(),
                    },
                });
            }
        }
    }

    if out.is_empty() {
        return Err(CliFailure::bad_request(
            "no candidate jewels provided; pass `--file <PATH>`, `-` stdin, or `--inline <TEXT>`",
        ));
    }
    Ok(out)
}

pub fn optimize_jewel_passives(
    opts: &OptimizeJewelPassivesOpts,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    if !(1..=PASSIVE_POINT_LIMIT).contains(&opts.points) {
        return Err(CliFailure::bad_request(format!(
            "--points must be between 1 and {PASSIVE_POINT_LIMIT}, got {}",
            opts.points
        )));
    }
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;
    let default_socket = opts.socket.or_else(|| {
        session
            .state
            .jewels
            .first()
            .map(|j| j.socket_node)
            .or_else(|| {
                session.state.allocated_nodes.iter().copied().find(|id| {
                    rt.data
                        .passive_nodes
                        .get(id)
                        .is_some_and(|n| n.kind == PassiveNodeKind::JewelSocket)
                })
            })
    });
    let candidates = parse_jewel_candidates(
        opts.candidates_file.as_deref(),
        &opts.inline_candidates,
        default_socket,
    )?;
    let socket_by_id: BTreeMap<String, u32> = candidates
        .iter()
        .map(|c| (c.id.clone(), c.jewel.socket_node))
        .collect();

    let calc_req = session_to_typed_calc_request(&session, &opts.overrides, &rt)?;
    let objective = parse_objective(opts.objective.as_deref())?;
    let mode = if opts.refund {
        PassivePlanMode::Reallocate
    } else {
        PassivePlanMode::Allocate
    };

    let plan_req = PlanRequest::PlanJewelPassives {
        request: calc_req,
        candidates,
        points: opts.points,
        mode,
        objective: Some(objective.clone()),
        objective_preset: None,
        exclusive_nodes: None,
        catalog: None,
    };
    let resp = run_plan(&rt, &plan_req)?;
    if format.is_json() {
        return format.format_json(&resp);
    }
    let PlanResponse::PlanJewelPassives(res) = resp else {
        return Err(CliFailure::internal("unexpected plan response kind"));
    };

    let dps_key = objective_dps_key(&res.baseline, &objective);
    let base_dps = stat_or_zero(&res.baseline, dps_key);
    let base_ehp = stat_or_zero(&res.baseline, "TotalEHP");
    let plans = apply_limit(res.plans, opts.limit);

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&[
                "rank",
                "socket",
                "jewel",
                "add_nodes",
                "remove_nodes",
                "points",
                "dps_pct",
                "ehp_pct",
                "feasible",
            ]);
            for (i, plan) in plans.iter().enumerate() {
                let socket = plan
                    .candidate_id
                    .as_deref()
                    .and_then(|id| socket_by_id.get(id).copied())
                    .map(|id| id.to_string())
                    .unwrap_or_default();
                let add_nodes = format_node_list(&plan.allocate, &rt);
                let remove_nodes = format_node_list(&plan.deallocate, &rt);
                let dps_p = pct_delta(stat_or_zero(&plan.stats, dps_key), base_dps);
                let ehp_p = pct_delta(stat_or_zero(&plan.stats, "TotalEHP"), base_ehp);
                let feasible = feasible_of(&plan.stats, &objective);
                let rank = (i + 1).to_string();
                let pts_s = plan.allocate.len().to_string();
                let dps_s = fmt_num(dps_p);
                let ehp_s = fmt_num(ehp_p);
                csv.row([
                    rank.as_str(),
                    socket.as_str(),
                    plan.candidate_label.as_str(),
                    add_nodes.as_str(),
                    remove_nodes.as_str(),
                    pts_s.as_str(),
                    dps_s.as_str(),
                    ehp_s.as_str(),
                    if feasible { "true" } else { "false" },
                ]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            let _ = writeln!(
                s,
                "baseline: dps={} ehp={} (evaluated={} limited={})",
                fmt_num(base_dps),
                fmt_num(base_ehp),
                res.evaluated,
                res.limited,
            );
            for (i, plan) in plans.iter().enumerate() {
                let add_nodes = format_node_list(&plan.allocate, &rt);
                let remove_nodes = format_node_list(&plan.deallocate, &rt);
                let dps_p = pct_delta(stat_or_zero(&plan.stats, dps_key), base_dps);
                let ehp_p = pct_delta(stat_or_zero(&plan.stats, "TotalEHP"), base_ehp);
                if remove_nodes.is_empty() {
                    let _ = writeln!(
                        s,
                        "  #{:<2} {} +[{}] ({}pt) dps={} ehp={}",
                        i + 1,
                        plan.candidate_label,
                        add_nodes,
                        plan.allocate.len(),
                        fmt_pct(dps_p),
                        fmt_pct(ehp_p),
                    );
                } else {
                    let _ = writeln!(
                        s,
                        "  #{:<2} {} +[{}] -[{}] ({}pt) dps={} ehp={}",
                        i + 1,
                        plan.candidate_label,
                        add_nodes,
                        remove_nodes,
                        plan.allocate.len(),
                        fmt_pct(dps_p),
                        fmt_pct(ehp_p),
                    );
                }
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

// ---------------------------------------------------------------------------
// 5. `pobr optimize equipment` (`PlanEquipment`)
// ---------------------------------------------------------------------------

pub struct OptimizeEquipmentOpts {
    pub build_source: String,
    pub candidates_file: Option<String>,
    pub inline_candidates: Vec<String>,
    pub default_slot: Option<String>,
    pub max_replacements: Option<usize>,
    pub objective: Option<String>,
    pub limit: usize,
    pub overrides: CalcOverrides,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

fn parse_equipment_candidates(
    file: Option<&str>,
    inline: &[String],
    default_slot: Option<&str>,
) -> Result<Vec<EquipmentCandidate>, CliFailure> {
    let default_slot_id = default_slot.map(canonical_planner_slot).transpose()?;
    let raw_chunks = read_candidate_chunks(file, inline)?;
    let mut out = Vec::new();
    for chunk in raw_chunks {
        let trimmed = chunk.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('[') || trimmed.starts_with('{') {
            for item in parse_candidate_json_array(trimmed, "equipment")? {
                let obj = item.as_object().ok_or_else(|| {
                    CliFailure::bad_request("each equipment candidate must be a JSON object")
                })?;
                let text = obj
                    .get("text")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        CliFailure::bad_request("equipment candidate requires a `text` string")
                    })?
                    .to_string();
                let slot = match optional_str_field(obj, "slot", "equipment")? {
                    Some(raw_slot) => canonical_planner_slot(&raw_slot)?,
                    None => default_slot_id.clone().ok_or_else(|| {
                        CliFailure::bad_request(
                            "equipment candidate missing `slot`; pass `--slot <SLOT>` or include `slot`",
                        )
                    })?,
                };
                let (_, name, base, _, _) = summarize_item_text(&text);
                let label = optional_str_field(obj, "label", "equipment")?
                    .unwrap_or(if name.is_empty() { base } else { name });
                let idx = out.len() + 1;
                let id = optional_str_field(obj, "id", "equipment")?
                    .unwrap_or_else(|| format!("cand-{idx}"));
                let item_id = optional_str_field(obj, "item_id", "equipment")?
                    .or(optional_str_field(obj, "itemId", "equipment")?)
                    .unwrap_or_else(|| format!("item-{idx}"));
                out.push(EquipmentCandidate {
                    id,
                    item_id,
                    label,
                    slot,
                    text,
                });
            }
        } else {
            let slot = default_slot_id.clone().ok_or_else(|| {
                CliFailure::bad_request(
                    "raw item text candidates require `--slot <SLOT>` (or pass JSON candidates with `slot`)",
                )
            })?;
            for text in split_raw_items(trimmed) {
                let (_, name, base, _, _) = summarize_item_text(&text);
                let label = if name.is_empty() { base } else { name };
                let idx = out.len() + 1;
                out.push(EquipmentCandidate {
                    id: format!("cand-{idx}"),
                    item_id: format!("item-{idx}"),
                    label,
                    slot: slot.clone(),
                    text,
                });
            }
        }
    }

    if out.is_empty() {
        return Err(CliFailure::bad_request(
            "no candidate equipment provided; pass `--file <PATH>`, `-` stdin, or `--inline <TEXT>`",
        ));
    }
    Ok(out)
}

pub fn optimize_equipment(
    opts: &OptimizeEquipmentOpts,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;
    let candidates = parse_equipment_candidates(
        opts.candidates_file.as_deref(),
        &opts.inline_candidates,
        opts.default_slot.as_deref(),
    )?;
    let by_id: BTreeMap<String, (String, String)> = candidates
        .iter()
        .map(|c| (c.id.clone(), (c.slot.clone(), c.label.clone())))
        .collect();

    let calc_req = session_to_typed_calc_request(&session, &opts.overrides, &rt)?;
    let objective = parse_objective(opts.objective.as_deref())?;

    let plan_req = PlanRequest::PlanEquipment {
        request: calc_req,
        candidates,
        max_replacements: opts.max_replacements,
        objective: Some(objective.clone()),
        objective_preset: None,
        catalog: None,
    };
    let resp = run_plan(&rt, &plan_req)?;
    if format.is_json() {
        return format.format_json(&resp);
    }
    let PlanResponse::PlanEquipment(res) = resp else {
        return Err(CliFailure::internal("unexpected plan response kind"));
    };

    let dps_key = objective_dps_key(&res.baseline, &objective);
    let base_dps = stat_or_zero(&res.baseline, dps_key);
    let base_ehp = stat_or_zero(&res.baseline, "TotalEHP");
    let base_life = stat_or_zero(&res.baseline, "Life");
    let plans = apply_limit(res.plans, opts.limit);

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&[
                "rank",
                "slots",
                "items",
                "dps_pct",
                "ehp_pct",
                "life_delta",
                "feasible",
            ]);
            for (i, plan) in plans.iter().enumerate() {
                let slots = plan
                    .candidate_ids
                    .iter()
                    .filter_map(|id| by_id.get(id).map(|(s, _)| s.as_str()))
                    .collect::<Vec<_>>()
                    .join("; ");
                let items = plan
                    .candidate_ids
                    .iter()
                    .filter_map(|id| by_id.get(id).map(|(_, l)| l.as_str()))
                    .collect::<Vec<_>>()
                    .join("; ");
                let dps_p = pct_delta(stat_or_zero(&plan.stats, dps_key), base_dps);
                let ehp_p = pct_delta(stat_or_zero(&plan.stats, "TotalEHP"), base_ehp);
                let life_d = stat_or_zero(&plan.stats, "Life") - base_life;
                let feasible = plan.error.is_none() && feasible_of(&plan.stats, &objective);
                let rank = (i + 1).to_string();
                let dps_s = fmt_num(dps_p);
                let ehp_s = fmt_num(ehp_p);
                let life_s = fmt_num(life_d);
                csv.row([
                    rank.as_str(),
                    slots.as_str(),
                    items.as_str(),
                    dps_s.as_str(),
                    ehp_s.as_str(),
                    life_s.as_str(),
                    if feasible { "true" } else { "false" },
                ]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            let _ = writeln!(
                s,
                "baseline: dps={} ehp={} life={} (evaluated={} limited={})",
                fmt_num(base_dps),
                fmt_num(base_ehp),
                fmt_num(base_life),
                res.evaluated,
                res.limited,
            );
            for (i, plan) in plans.iter().enumerate() {
                let desc = plan
                    .candidate_ids
                    .iter()
                    .filter_map(|id| by_id.get(id).map(|(sl, lb)| format!("{sl}={lb}")))
                    .collect::<Vec<_>>()
                    .join("; ");
                if let Some(err) = &plan.error {
                    let _ = writeln!(s, "  #{:<2} {} [error: {err}]", i + 1, desc);
                    continue;
                }
                let dps_p = pct_delta(stat_or_zero(&plan.stats, dps_key), base_dps);
                let ehp_p = pct_delta(stat_or_zero(&plan.stats, "TotalEHP"), base_ehp);
                let life_d = stat_or_zero(&plan.stats, "Life") - base_life;
                let sign = if life_d > 0.0 && life_d.is_finite() {
                    "+"
                } else {
                    ""
                };
                let _ = writeln!(
                    s,
                    "  #{:<2} {} | dps={} ehp={} life={sign}{}",
                    i + 1,
                    desc,
                    fmt_pct(dps_p),
                    fmt_pct(ehp_p),
                    fmt_num(life_d),
                );
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

// ---------------------------------------------------------------------------
// 6. `pobr optimize gems` (`PlanGemUpgrades`)
// ---------------------------------------------------------------------------

pub struct OptimizeGemsOpts {
    pub build_source: String,
    pub group: Option<String>,
    pub objective: Option<String>,
    pub limit: usize,
    pub overrides: CalcOverrides,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn optimize_gems(opts: &OptimizeGemsOpts, format: OutputFormat) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let mut session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;
    let objective = parse_objective(opts.objective.as_deref())?;
    let (calc_req, group_index) = prepare_group_calc_request(
        &mut session,
        opts.group.as_deref(),
        &objective.stat,
        &opts.overrides,
        &rt,
    )?;

    let plan_req = PlanRequest::PlanGemUpgrades {
        request: calc_req,
        group_index,
        objective: Some(objective.clone()),
        objective_preset: None,
        catalog: None,
    };
    let resp = run_plan(&rt, &plan_req)?;
    if format.is_json() {
        return format.format_json(&resp);
    }
    let PlanResponse::PlanGemUpgrades { plans } = resp else {
        return Err(CliFailure::internal("unexpected plan response kind"));
    };
    let plans = apply_limit(plans, opts.limit);

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv =
                CsvBuilder::new(&["rank", "group", "gem", "from_lvl", "to_lvl", "dps_pct"]);
            for (i, plan) in plans.iter().enumerate() {
                let current_gem = session
                    .state
                    .socket_groups
                    .get(plan.group)
                    .and_then(|g| g.gems.get(plan.position));
                let (from_lvl, to_lvl) = match current_gem {
                    Some(cur) if cur.skill_id == plan.gem.skill_id => {
                        if cur.quality != plan.quality {
                            (
                                format!("{}/{}%", cur.level, cur.quality),
                                format!("{}/{}%", plan.level, plan.quality),
                            )
                        } else {
                            (cur.level.to_string(), plan.level.to_string())
                        }
                    }
                    _ => (
                        "0".to_string(),
                        if plan.quality > 0 {
                            format!("{}/{}%", plan.level, plan.quality)
                        } else {
                            plan.level.to_string()
                        },
                    ),
                };
                let dps_p = match (&plan.stats, &plan.baseline) {
                    (Some(st), Some(base)) => {
                        let key = objective_dps_key(base, &objective);
                        pct_delta(stat_or_zero(st, key), stat_or_zero(base, key))
                    }
                    _ => plan.gain_percent.unwrap_or(0.0),
                };
                let gem_label = rt.gem_display_name(&plan.gem.skill_id);
                csv.row([
                    &(i + 1).to_string(),
                    &plan.group.to_string(),
                    gem_label.as_str(),
                    from_lvl.as_str(),
                    to_lvl.as_str(),
                    &fmt_num(dps_p),
                ]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            for (i, plan) in plans.iter().enumerate() {
                let dps_p = match (&plan.stats, &plan.baseline) {
                    (Some(st), Some(base)) => {
                        let key = objective_dps_key(base, &objective);
                        pct_delta(stat_or_zero(st, key), stat_or_zero(base, key))
                    }
                    _ => plan.gain_percent.unwrap_or(0.0),
                };
                let gem_label = rt.gem_display_name(&plan.gem.skill_id);
                let _ = writeln!(
                    s,
                    "  #{:<2} [group {}] {} Lv{}/Q{}% ({:?}) dps={}",
                    i + 1,
                    plan.group,
                    gem_label,
                    plan.level,
                    plan.quality,
                    plan.acquisition,
                    fmt_pct(dps_p),
                );
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

// ---------------------------------------------------------------------------
// 7. `pobr optimize affixes` (`OptimizeTradeAffixes`)
// ---------------------------------------------------------------------------

pub struct OptimizeAffixesOpts {
    pub build_source: String,
    pub slot: String,
    pub category: Option<String>,
    pub item_level: Option<u32>,
    pub objective: Option<String>,
    pub max_evaluations: Option<usize>,
    pub beam_width: Option<usize>,
    pub combinations: bool,
    pub limit: usize,
    pub overrides: CalcOverrides,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn optimize_affixes(
    opts: &OptimizeAffixesOpts,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let slot = canonical_planner_slot(&opts.slot)?;
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;
    let calc_req = session_to_typed_calc_request(&session, &opts.overrides, &rt)?;
    let objective = parse_objective(opts.objective.as_deref())?;

    let plan_req = PlanRequest::OptimizeTradeAffixes {
        request: calc_req,
        slot,
        category: opts.category.clone(),
        item_level: opts.item_level,
        objective: Some(objective.clone()),
        objective_preset: None,
        max_evaluations: opts.max_evaluations,
        beam_width: opts.beam_width,
        combinations: opts.combinations,
        catalog: None,
    };
    let resp = run_plan(&rt, &plan_req)?;
    if format.is_json() {
        return format.format_json(&resp);
    }
    let PlanResponse::OptimizeTradeAffixes(res) = resp else {
        return Err(CliFailure::internal("unexpected plan response kind"));
    };

    let dps_key = objective_dps_key(&res.baseline, &objective);
    let base_dps = stat_or_zero(&res.baseline, dps_key);
    let base_ehp = stat_or_zero(&res.baseline, "TotalEHP");
    let is_ehp_only = objective.stat == "TotalEHP"
        && objective.secondary_stat.is_none()
        && objective.per.is_none();
    // When `--no-combinations` is passed (or evaluation budget stops before beam combinations),
    // fall back to single-affix rows from `res.weighted` instead of emitting an empty table.
    let use_weighted_fallback = res.combinations.is_empty() && !res.weighted.is_empty();
    let combos = apply_limit(res.combinations, opts.limit);
    let weighted = if use_weighted_fallback {
        apply_limit(res.weighted, opts.limit)
    } else {
        Vec::new()
    };

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["rank", "affixes", "dps_pct", "ehp_pct", "score"]);
            if use_weighted_fallback {
                for (i, row) in weighted.iter().enumerate() {
                    let (dps_col, ehp_col) =
                        single_affix_gain_columns(&objective, row.gain_percent);
                    csv.row([
                        &(i + 1).to_string(),
                        row.weighted.template.line.as_str(),
                        dps_col.as_str(),
                        ehp_col.as_str(),
                        &fmt_num(row.gain),
                    ]);
                }
            } else {
                for (i, combo) in combos.iter().enumerate() {
                    let affixes = combo
                        .mods
                        .iter()
                        .filter_map(|m| m.lines.first().map(String::as_str))
                        .collect::<Vec<_>>()
                        .join("; ");
                    let dps_p = pct_delta(stat_or_zero(&combo.stats, dps_key), base_dps);
                    let ehp_p = pct_delta(stat_or_zero(&combo.stats, "TotalEHP"), base_ehp);
                    csv.row([
                        &(i + 1).to_string(),
                        affixes.as_str(),
                        &fmt_num(dps_p),
                        &fmt_num(ehp_p),
                        &fmt_num(combo.score),
                    ]);
                }
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            let _ = writeln!(
                s,
                "baseline: dps={} ehp={} (evaluated={} limited={})",
                fmt_num(base_dps),
                fmt_num(base_ehp),
                res.evaluated,
                res.limited,
            );
            if use_weighted_fallback {
                let _ = writeln!(s, "mode: single-affix weights (no combinations)");
                let metric = if is_ehp_only { "ehp" } else { "gain" };
                for (i, row) in weighted.iter().enumerate() {
                    let _ = writeln!(
                        s,
                        "  #{:<2} [score={} w={}] {}={} | {}",
                        i + 1,
                        fmt_num(row.gain),
                        fmt_num(row.weighted.weight),
                        metric,
                        fmt_pct(row.gain_percent),
                        row.weighted.template.line,
                    );
                }
            } else {
                for (i, combo) in combos.iter().enumerate() {
                    let affixes = combo
                        .mods
                        .iter()
                        .filter_map(|m| m.lines.first().map(String::as_str))
                        .collect::<Vec<_>>()
                        .join("; ");
                    let dps_p = pct_delta(stat_or_zero(&combo.stats, dps_key), base_dps);
                    let ehp_p = pct_delta(stat_or_zero(&combo.stats, "TotalEHP"), base_ehp);
                    let _ = writeln!(
                        s,
                        "  #{:<2} [score={}] dps={} ehp={} | {}",
                        i + 1,
                        fmt_num(combo.score),
                        fmt_pct(dps_p),
                        fmt_pct(ehp_p),
                        affixes,
                    );
                }
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

// ---------------------------------------------------------------------------
// 8. `pobr optimize priority` (`TradePriority`)
// ---------------------------------------------------------------------------

pub struct OptimizePriorityOpts {
    pub build_source: String,
    pub slots: Vec<String>,
    pub objective: Option<String>,
    pub max_evaluations_per_slot: Option<usize>,
    pub limit: usize,
    pub overrides: CalcOverrides,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn optimize_priority(
    opts: &OptimizePriorityOpts,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;
    let calc_req = session_to_typed_calc_request(&session, &opts.overrides, &rt)?;
    let objective = parse_objective(opts.objective.as_deref())?;

    let slots = if opts.slots.is_empty() {
        default_priority_slots(&session)
    } else {
        opts.slots
            .iter()
            .map(|s| canonical_priority_slot(s))
            .collect::<Result<Vec<_>, _>>()?
    };

    let plan_req = PlanRequest::TradePriority {
        results: None,
        request: Some(calc_req),
        slots,
        objective: Some(objective),
        objective_preset: None,
        damage_stat: None,
        max_evaluations_per_slot: opts.max_evaluations_per_slot,
        catalog: None,
    };
    let resp = run_plan(&rt, &plan_req)?;
    if format.is_json() {
        return format.format_json(&resp);
    }
    let PlanResponse::TradePriority {
        positions,
        analyses,
    } = resp
    else {
        return Err(CliFailure::internal("unexpected plan response kind"));
    };
    let positions = apply_limit(positions, opts.limit);

    let describe_slot = |slot: &str| -> String {
        let Some(analysis) = analyses.get(slot) else {
            return String::new();
        };
        if let Some(weights) = &analysis.weights
            && let Some(top) = weights.weighted.first()
        {
            return top.weighted.template.line.clone();
        }
        if let Some(gems) = &analysis.gems
            && let Some(top) = gems.first()
        {
            return format!("{} Lv{}/Q{}%", top.gem.name, top.level, top.quality);
        }
        String::new()
    };

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["rank", "slot", "gain_pct", "top_affix", "note"]);
            for (i, pos) in positions.iter().enumerate() {
                let top_affix = describe_slot(&pos.slot);
                let mut note_parts = Vec::new();
                if let Some(dp) = pos.dps_percent {
                    note_parts.push(format!("dps={}", fmt_pct(dp)));
                }
                if let Some(ep) = pos.ehp_percent {
                    note_parts.push(format!("ehp={}", fmt_pct(ep)));
                }
                if pos.limited {
                    note_parts.push("limited".to_string());
                }
                let note = note_parts.join(" ");
                csv.row([
                    &(i + 1).to_string(),
                    pos.slot.as_str(),
                    &fmt_num(pos.gain_percent.unwrap_or(0.0)),
                    top_affix.as_str(),
                    note.as_str(),
                ]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            for (i, pos) in positions.iter().enumerate() {
                let top_affix = describe_slot(&pos.slot);
                let _ = writeln!(
                    s,
                    "  #{:<2} {:<12} gain={} dps={} ehp={} | {}",
                    i + 1,
                    pos.slot,
                    fmt_pct(pos.gain_percent.unwrap_or(0.0)),
                    pos.dps_percent.map(fmt_pct).unwrap_or_else(|| "-".into()),
                    pos.ehp_percent.map(fmt_pct).unwrap_or_else(|| "-".into()),
                    top_affix,
                );
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_dps_group_target_preserves_main_skill_and_weapon_set() {
        let rt = RuntimeData::load(
            &ResolveOptions {
                data_dir: Some(pobr_gamedata::current_data_dir()),
                ..Default::default()
            },
            None,
        )
        .unwrap();
        let mut session =
            crate::session::SavedSession::new_blank("Witch", "", 90, None, None, "").unwrap();
        session.state.params.main_socket_group = Some(0);
        session.state.socket_groups = serde_json::from_value(json!([
            {"include_in_full_dps":true, "gems":[{"skill_id":"FireballPlayer","level":20,"quality":0}]},
            {"include_in_full_dps":true, "weapon_set":2, "gems":[{"skill_id":"SparkPlayer","level":20,"quality":0}]}
        ])).unwrap();
        for stat in ["FullDPS", "FullDotDPS", "TotalDPS"] {
            let objective = parse_objective(Some(stat)).unwrap();
            let (request, target) = prepare_group_calc_request(
                &mut session,
                Some("1"),
                &objective.stat,
                &CalcOverrides::default(),
                &rt,
            )
            .unwrap();
            assert_eq!(target, Some(1));
            let local = stat == "TotalDPS";
            assert_eq!(request.main_socket_group, Some(usize::from(local)));
            assert_eq!(session.active_weapon_set(), if local { 2 } else { 1 });
            assert_eq!(objective_dps_key(&BTreeMap::new(), &objective), stat);
        }
    }
}
