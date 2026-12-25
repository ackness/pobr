//! `pobr solve` subcommands:
//! - `fix-gaps`: zero-buy multi-stage solver for elemental overcap (never
//!   equalizing), chaos floor (CI-aware), and attribute deficits via attribute
//!   travel swaps, overwriteable rune swaps, and shortest passive nodes.
//! - `spirit`: Weapon Set Spirit audit + persistent Spirit gem combination ranker.
//! - `runes`: slot rune/soul-core/idol ranker honoring build-wide `limit=1` /
//!   `limit_id="AncientAugment"`, `socket_bound`, and Shaman-only `Bonded:` gating.
//! - `instill`: real-engine amulet `Allocates <Notable>` ranking.

use std::fmt::Write as _;
use std::path::PathBuf;

use pobr_build::planner::solvers::{
    FixGapsOptions, InstillSolveOptions, RuneSolveOptions, SolverObjective, SpiritSolveOptions,
    solve_fix_gaps, solve_instill, solve_runes, solve_spirit,
};
use pobr_gamedata::ResolveOptions;

use crate::audit_cmd::check_coverage_gate;
use crate::calc_cmd::CalcOverrides;
use crate::checkpoint_cmd::record_undo_snapshot;
use crate::error::CliFailure;
use crate::output::{CsvBuilder, OutputFormat};
use crate::planner_fmt::session_to_typed_calc_request;
use crate::runtime::{BuildDoc, RuntimeData, finish_mutation, fmt_num, fmt_pct};

pub struct SolveFixGapsOpts {
    pub build_source: String,
    pub overcap: f64,
    pub chaos_floor: f64,
    pub max_points: usize,
    pub apply: bool,
    pub ack_coverage_gate: Option<String>,
    pub out: Option<PathBuf>,
    pub dry_run: bool,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn run_fix_gaps(
    opts: &SolveFixGapsOpts,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let mut doc = if opts.apply {
        Some(BuildDoc::open_editable(&opts.build_source)?)
    } else {
        None
    };
    let session = match doc.as_ref() {
        Some(d) => d.session()?.clone(),
        None => BuildDoc::load_readonly(&opts.build_source, Some(&rt))?,
    };
    let req = session_to_typed_calc_request(&session, &CalcOverrides::default(), &rt)?;
    let report = solve_fix_gaps(
        &req,
        &rt.data,
        Some(&rt.game),
        &FixGapsOptions {
            overcap: opts.overcap,
            chaos_floor: opts.chaos_floor,
            max_points: opts.max_points,
        },
        |s| rt.localize_input(s),
    )?;

    if opts.apply && !report.steps.is_empty() {
        check_coverage_gate(
            &session,
            &rt,
            &CalcOverrides::default(),
            opts.ack_coverage_gate.as_deref(),
            true,
        )?;
        if let Some(d) = doc.as_mut() {
            if !opts.dry_run
                && let Some(target_path) = opts.out.as_deref().or(d.source_path.as_deref())
            {
                let _ = record_undo_snapshot(target_path, "solve fix-gaps --apply");
            }
            let s = d.session_mut()?;
            if let Some(attrs) = report.patched_request.attribute_choices.as_ref() {
                s.state.attribute_choices = attrs.clone();
            }
            if let Some(alloc) = report.patched_request.allocated_nodes.as_ref() {
                s.state.allocated_nodes = alloc.clone();
            }
            if let Some(items) = report.patched_request.items.as_ref() {
                for pi in items {
                    if let Some(existing) = s
                        .state
                        .items
                        .iter_mut()
                        .find(|i| i.slot.eq_ignore_ascii_case(&pi.slot))
                    {
                        existing.text = pi.text.clone();
                    }
                }
            }
            let _ = finish_mutation(
                d,
                "solve-fix-gaps",
                Some(format!("applied {} fix-gaps step(s)", report.steps.len())),
                opts.out.as_deref(),
                opts.dry_run,
                format,
                is_tty,
            )?;
        }
    }

    if format.is_json() {
        return format.format_json(&report);
    }
    if format.is_csv() {
        let mut csv = CsvBuilder::new(&[
            "stage",
            "action",
            "target",
            "points_spent",
            "dps_delta_pct",
            "ehp_delta_pct",
            "detail",
        ]);
        for st in &report.steps {
            csv.row([
                st.stage,
                st.action.as_str(),
                st.target.as_str(),
                &st.points_spent.to_string(),
                &fmt_num(st.dps_delta_pct),
                &fmt_num(st.ehp_delta_pct),
                st.detail.as_str(),
            ]);
        }
        return Ok(csv.finish());
    }

    let mut out = String::new();
    let _ = writeln!(
        out,
        "fix-gaps (overcap=+{}%, chaos_floor={}%, max_points={}): {}",
        fmt_num(report.overcap_target),
        fmt_num(report.chaos_floor_target),
        report.max_points,
        if report.fully_resolved {
            "RESOLVED"
        } else if report.steps.is_empty() {
            "NO FREE FIX FOUND"
        } else {
            "PARTIALLY RESOLVED"
        }
    );
    let _ = writeln!(
        out,
        "  total impact: points_used={}  dps={}  ehp={}",
        report.points_used,
        fmt_pct(report.dps_delta_pct),
        fmt_pct(report.ehp_delta_pct)
    );
    for (idx, st) in report.steps.iter().enumerate() {
        let _ = writeln!(
            out,
            "  {}. [{}] {} -> {} (pts={}, dps={}, ehp={})",
            idx + 1,
            st.stage,
            st.target,
            st.detail,
            st.points_spent,
            fmt_pct(st.dps_delta_pct),
            fmt_pct(st.ehp_delta_pct)
        );
    }
    let rem = &report.remaining_deficits;
    if !rem.is_clean() {
        let _ = writeln!(
            out,
            "  remaining deficits: fire={} cold={} light={} chaos={} str={} dex={} int={} spirit={}",
            fmt_num(rem.fire_res_deficit),
            fmt_num(rem.cold_res_deficit),
            fmt_num(rem.lightning_res_deficit),
            fmt_num(rem.chaos_res_deficit),
            fmt_num(rem.str_deficit),
            fmt_num(rem.dex_deficit),
            fmt_num(rem.int_deficit),
            fmt_num(rem.spirit_deficit),
        );
    }
    Ok(out)
}

pub struct SolveSpiritOpts {
    pub build_source: String,
    pub weapon_set: Option<u8>,
    pub extra_spirit: f64,
    pub objective: String,
    pub limit: usize,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn run_spirit(opts: &SolveSpiritOpts, format: OutputFormat) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let mut session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;
    if let Some(ws) = opts.weapon_set {
        if !(1..=3).contains(&ws) {
            return Err(CliFailure::bad_request(format!(
                "invalid --weapon-set {ws}; expected 1, 2, or 3"
            )));
        }
        session.switch_weapon_set(ws);
    }
    let objective = SolverObjective::parse(&opts.objective)?;
    let req = session_to_typed_calc_request(&session, &CalcOverrides::default(), &rt)?;
    let report = solve_spirit(
        &req,
        &rt.data,
        &SpiritSolveOptions {
            extra_spirit: opts.extra_spirit,
            objective,
            limit: opts.limit,
        },
        |s| rt.localize_input(s),
    )?;

    if format.is_json() {
        return format.format_json(&report);
    }
    if format.is_csv() {
        let mut csv = CsvBuilder::new(&[
            "rank",
            "spirit_reserved",
            "spirit_unreserved",
            "dps_delta_pct",
            "ehp_delta_pct",
            "enabled_groups",
        ]);
        for rec in &report.recommendations {
            csv.row([
                &rec.rank.to_string(),
                &fmt_num(rec.spirit_reserved),
                &fmt_num(rec.spirit_unreserved),
                &fmt_num(rec.dps_delta_pct),
                &fmt_num(rec.ehp_delta_pct),
                &rec.enabled_groups.join(" | "),
            ]);
        }
        return Ok(csv.finish());
    }

    let mut out = String::new();
    let _ = writeln!(
        out,
        "spirit audit (objective={}, extra=+{}): total={} reserved={} unreserved={}{}",
        report.objective,
        fmt_num(report.extra_spirit),
        fmt_num(report.spirit_total),
        fmt_num(report.spirit_reserved),
        fmt_num(report.spirit_unreserved),
        if report.overflow { " [OVERFLOW]" } else { "" }
    );
    if !report.duplicate_reservations.is_empty() {
        let _ = writeln!(
            out,
            "  duplicate reservations: {}",
            report.duplicate_reservations.join(", ")
        );
    }
    for pg in &report.persistent_groups {
        let _ = writeln!(
            out,
            "  G{} {} [{}] base={} mult={}% est={}",
            pg.group_index,
            pg.name,
            if pg.enabled { "on" } else { "off" },
            fmt_num(pg.base_spirit_reservation),
            fmt_num(pg.support_cost_multiplier_pct),
            fmt_num(pg.estimated_spirit_cost),
        );
    }
    if !report.recommendations.is_empty() {
        let _ = writeln!(out, "top combinations:");
        for rec in &report.recommendations {
            let _ = writeln!(
                out,
                "  #{:<2} unres={} dps={} ehp={} enabled=[{}]",
                rec.rank,
                fmt_num(rec.spirit_unreserved),
                fmt_pct(rec.dps_delta_pct),
                fmt_pct(rec.ehp_delta_pct),
                rec.enabled_groups.join(", ")
            );
        }
    }
    Ok(out)
}

pub struct SolveRunesOpts {
    pub build_source: String,
    pub slot: String,
    pub objective: String,
    pub limit: usize,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn run_runes(opts: &SolveRunesOpts, format: OutputFormat) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;
    let objective = SolverObjective::parse(&opts.objective)?;
    let req = session_to_typed_calc_request(&session, &CalcOverrides::default(), &rt)?;
    let report = solve_runes(
        &req,
        &rt.data,
        &rt.game,
        &RuneSolveOptions {
            slot: opts.slot.clone(),
            objective,
            limit: opts.limit,
        },
        |s| rt.localize_input(s),
    )?;

    if format.is_json() {
        return format.format_json(&report);
    }
    if format.is_csv() {
        let mut csv = CsvBuilder::new(&[
            "rank",
            "rune_name",
            "kind",
            "limit",
            "bonded_active",
            "dps_delta_pct",
            "ehp_delta_pct",
            "life_delta",
            "spirit_delta",
            "active_lines",
        ]);
        for c in &report.candidates {
            csv.row([
                &c.rank.to_string(),
                c.rune_name.as_str(),
                c.kind.as_deref().unwrap_or(""),
                &c.limit.map(|l| l.to_string()).unwrap_or_default(),
                &c.bonded_active.to_string(),
                &fmt_num(c.dps_delta_pct),
                &fmt_num(c.ehp_delta_pct),
                &fmt_num(c.life_delta),
                &fmt_num(c.spirit_delta),
                &c.active_lines.join(" ; "),
            ]);
        }
        return Ok(csv.finish());
    }

    let mut out = String::new();
    let _ = writeln!(
        out,
        "solve runes (slot={}, sockets={}, objective={}, bonded_active={}):",
        report.slot, report.sockets, report.objective, report.shaman_bonded_active
    );
    if !report.excluded_by_limit.is_empty() {
        let _ = writeln!(
            out,
            "  excluded by build-wide limit: {}",
            report.excluded_by_limit.join(", ")
        );
    }
    for c in &report.candidates {
        let _ = writeln!(
            out,
            "  #{:<2} {} dps={} ehp={} life={:+} spirit={:+} | {}",
            c.rank,
            c.rune_name,
            fmt_pct(c.dps_delta_pct),
            fmt_pct(c.ehp_delta_pct),
            c.life_delta.round() as i64,
            c.spirit_delta.round() as i64,
            c.active_lines.join("; "),
        );
    }
    Ok(out)
}

pub struct SolveInstillOpts {
    pub build_source: String,
    pub objective: String,
    pub limit: usize,
    pub pool: usize,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn run_instill(opts: &SolveInstillOpts, format: OutputFormat) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;
    let objective = SolverObjective::parse(&opts.objective)?;
    let req = session_to_typed_calc_request(&session, &CalcOverrides::default(), &rt)?;
    let report = solve_instill(
        &req,
        &rt.data,
        &InstillSolveOptions {
            objective,
            limit: opts.limit,
            pool: opts.pool,
        },
        |s| rt.localize_input(s),
    )?;

    if format.is_json() {
        return format.format_json(&report);
    }
    if format.is_csv() {
        let mut csv = CsvBuilder::new(&[
            "rank",
            "node_id",
            "notable",
            "dps_delta_pct",
            "ehp_delta_pct",
            "life_delta",
            "stats",
        ]);
        for c in &report.candidates {
            csv.row([
                &c.rank.to_string(),
                &c.node_id.to_string(),
                c.notable.as_str(),
                &fmt_num(c.dps_delta_pct),
                &fmt_num(c.ehp_delta_pct),
                &fmt_num(c.life_delta),
                &c.stats.join(" ; "),
            ]);
        }
        return Ok(csv.finish());
    }

    let mut out = String::new();
    let _ = writeln!(
        out,
        "solve instill (objective={}, current={:?}, evaluated={}/{}):",
        report.objective,
        report.current_anoint.as_deref().unwrap_or("none"),
        report.evaluated_notables,
        report.total_unallocated_notables
    );
    for c in &report.candidates {
        let _ = writeln!(
            out,
            "  #{:<2} {} (#{}) dps={} ehp={} life={:+} | {}",
            c.rank,
            c.notable,
            c.node_id,
            fmt_pct(c.dps_delta_pct),
            fmt_pct(c.ehp_delta_pct),
            c.life_delta.round() as i64,
            c.stats.join("; "),
        );
    }
    Ok(out)
}
