//! `pobr audit`: engine-native Pinnacle dewatering, LineUsage coverage gate,
//! 3-layer defense breakdown, and prioritized bottleneck diagnosis.

use std::fmt::Write as _;

use pobr_build::audit::{AuditOptions, AuditReport, BottleneckSeverity, audit_build};
use pobr_gamedata::ResolveOptions;

use crate::calc_cmd::CalcOverrides;
use crate::error::CliFailure;
use crate::output::{CsvBuilder, OutputFormat};
use crate::planner_fmt::session_to_typed_calc_request;
use crate::runtime::{BuildDoc, RuntimeData, fmt_num, fmt_pct};
use crate::session::SavedSession;

pub struct AuditCmdOpts {
    pub build_source: String,
    pub overcap: f64,
    pub chaos_floor: f64,
    pub hc: bool,
    pub all_unmodelled: bool,
    pub overrides: CalcOverrides,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn run_audit_for_session(
    session: &SavedSession,
    rt: &RuntimeData,
    opts: &AuditCmdOpts,
) -> Result<AuditReport, CliFailure> {
    let calc_req = session_to_typed_calc_request(session, &opts.overrides, rt)?;
    let audit_opts = AuditOptions {
        overcap: opts.overcap,
        chaos_floor: opts.chaos_floor,
        hc: opts.hc,
        all_unmodelled: opts.all_unmodelled,
        full_dps: opts.overrides.full_dps,
    };
    Ok(audit_build(&calc_req, &rt.data, &audit_opts, |s| {
        rt.localize_input(s)
    })?)
}

pub fn run_audit(opts: &AuditCmdOpts, format: OutputFormat) -> Result<String, CliFailure> {
    if !opts.overcap.is_finite() || opts.overcap < 0.0 || opts.overcap > 100.0 {
        return Err(CliFailure::bad_request(
            "--overcap must be between 0 and 100",
        ));
    }
    if !opts.chaos_floor.is_finite() || opts.chaos_floor < -60.0 || opts.chaos_floor > 100.0 {
        return Err(CliFailure::bad_request(
            "--chaos-floor must be between -60 and 100",
        ));
    }
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;
    let report = run_audit_for_session(&session, &rt, opts)?;
    format_audit_report(&report, format)
}

/// Checks the engine-native coverage gate before destructive/optimization advice.
/// Passes silently if no gate is required, `--autonomous` is set, or `--ack-coverage` matches `gate_key`.
pub fn check_coverage_gate(
    session: &SavedSession,
    rt: &RuntimeData,
    overrides: &CalcOverrides,
    ack_coverage: Option<&str>,
    autonomous: bool,
) -> Result<Option<String>, CliFailure> {
    if autonomous {
        return Ok(None);
    }
    let calc_req = session_to_typed_calc_request(session, overrides, rt)?;
    let report = audit_build(&calc_req, &rt.data, &AuditOptions::default(), |s| {
        rt.localize_input(s)
    })?;
    if !report.coverage_gate.required {
        return Ok(None);
    }
    if let Some(ack) = ack_coverage
        && ack.trim() == report.coverage_gate.gate_key
    {
        return Ok(Some(report.coverage_gate.gate_key));
    }
    Err(CliFailure::coverage_gate_required(
        format!(
            "coverage gate active (key={}, unparsed={}, unmodelled={}, item_errors={})",
            report.coverage_gate.gate_key,
            report.coverage_gate.unparsed_lines,
            report.coverage_gate.unmodelled_lines,
            report.coverage_gate.item_errors
        ),
        &report.coverage_gate.gate_key,
    ))
}

fn severity_str(s: BottleneckSeverity) -> &'static str {
    match s {
        BottleneckSeverity::Critical => "critical",
        BottleneckSeverity::High => "high",
        BottleneckSeverity::Medium => "medium",
        BottleneckSeverity::Low => "low",
    }
}

pub fn format_audit_report(
    report: &AuditReport,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    if format.is_json() {
        return format.format_json(report);
    }
    if format.is_csv() {
        let mut csv = CsvBuilder::new(&["section", "severity", "key", "value", "detail"]);
        csv.row([
            "baseline",
            "info",
            report.baseline.primary_dps_stat.as_str(),
            &fmt_num(report.baseline.primary_dps),
            &format!(
                "sustained={} inflation={}x",
                fmt_num(report.dewatering.sustained_dps),
                fmt_num(report.dewatering.inflation_ratio)
            ),
        ]);
        csv.row([
            "baseline",
            "info",
            "TotalEHP",
            &fmt_num(report.baseline.total_ehp),
            &format!(
                "Life={} ES={} Spirit={}/{}",
                fmt_num(report.baseline.life),
                fmt_num(report.baseline.energy_shield),
                fmt_num(report.baseline.spirit_unreserved),
                fmt_num(report.baseline.spirit)
            ),
        ]);
        csv.row([
            "coverage_gate",
            if report.coverage_gate.required {
                "warn"
            } else {
                "ok"
            },
            &report.coverage_gate.gate_key,
            &format!(
                "{}/{}",
                report.coverage_gate.applied_lines, report.coverage_gate.total_lines
            ),
            &format!(
                "unparsed={} unmodelled={} item_errors={}",
                report.coverage_gate.unparsed_lines,
                report.coverage_gate.unmodelled_lines,
                report.coverage_gate.item_errors
            ),
        ]);
        for b in &report.bottlenecks {
            csv.row([
                "bottleneck",
                severity_str(b.severity),
                b.category,
                b.title.as_str(),
                b.remediation.as_str(),
            ]);
        }
        return Ok(csv.finish());
    }

    // Concise human-and-agent-readable summary (Auto / Text)
    let mut s = String::new();
    let ch = &report.character;
    let b = &report.baseline;
    let dw = &report.dewatering;
    let cg = &report.coverage_gate;

    let asc = if ch.ascendancy_name.is_empty() {
        String::new()
    } else {
        format!(" / {}", ch.ascendancy_name)
    };
    let _ = writeln!(
        s,
        "character: Lv{} {}{asc} | main_skill={} | enemy_tier={}",
        ch.level,
        ch.class_name,
        ch.main_skill.as_deref().unwrap_or("<none>"),
        ch.enemy_tier
    );
    let _ = writeln!(
        s,
        "dps: raw {}={} | pinnacle_sustained={} (ratio={}x, unreliable={})",
        b.primary_dps_stat,
        fmt_num(dw.raw_dps),
        fmt_num(dw.sustained_dps),
        fmt_num(dw.inflation_ratio),
        dw.sheet_dps_unreliable
    );
    let _ = writeln!(
        s,
        "pools: Life={}/{} ES={} Mana={}/{} Spirit={}/{}",
        fmt_num(b.life_unreserved),
        fmt_num(b.life),
        fmt_num(b.energy_shield),
        fmt_num(b.mana_unreserved),
        fmt_num(b.mana),
        fmt_num(b.spirit_unreserved),
        fmt_num(b.spirit)
    );
    let _ = writeln!(
        s,
        "defence: EHP={} Armour={} Evasion={} Evade={} Block={} Deflect={} MoveSpeed={}x",
        fmt_num(b.total_ehp),
        fmt_num(b.armour),
        fmt_num(b.evasion),
        fmt_pct(b.evade_chance),
        fmt_pct(b.block_chance),
        fmt_pct(b.deflect_chance),
        fmt_num(b.movement_speed_mod)
    );
    let _ = writeln!(
        s,
        "max_hits: Phys={} Fire={} Cold={} Light={} Chaos={}",
        fmt_num(b.phys_max_hit),
        fmt_num(b.fire_max_hit),
        fmt_num(b.cold_max_hit),
        fmt_num(b.lightning_max_hit),
        fmt_num(b.chaos_max_hit)
    );
    let _ = writeln!(
        s,
        "resists: Fire={}% (+{}%) Cold={}% (+{}%) Light={}% (+{}%) Chaos={}%{}",
        fmt_num(b.fire_resist),
        fmt_num(b.fire_overcap),
        fmt_num(b.cold_resist),
        fmt_num(b.cold_overcap),
        fmt_num(b.lightning_resist),
        fmt_num(b.lightning_overcap),
        fmt_num(b.chaos_resist),
        if b.chaos_immune { " [CI]" } else { "" }
    );
    let _ = writeln!(
        s,
        "attributes: Str={}/{} Dex={}/{} Int={}/{}",
        fmt_num(b.str_val),
        fmt_num(b.req_str),
        fmt_num(b.dex_val),
        fmt_num(b.req_dex),
        fmt_num(b.int_val),
        fmt_num(b.req_int)
    );
    let _ = writeln!(
        s,
        "coverage_gate: required={} key={} applied={}/{} unparsed={} unmodelled={} item_errors={}",
        cg.required,
        cg.gate_key,
        cg.applied_lines,
        cg.total_lines,
        cg.unparsed_lines,
        cg.unmodelled_lines,
        cg.item_errors
    );
    if !dw.drivers.is_empty() {
        let _ = writeln!(s, "inflation_drivers:");
        for d in dw.drivers.iter().take(6) {
            let _ = writeln!(
                s,
                "  - [{}] {} ({} -> {}): +{}% DPS ({})",
                d.category,
                d.key,
                d.raw_value,
                d.sustained_value,
                fmt_num(d.dps_inflation_pct),
                d.reason
            );
        }
    }
    if !cg.core_suspects.is_empty() {
        let _ = writeln!(s, "coverage_suspects:");
        for sus in cg.core_suspects.iter().take(8) {
            let holder = sus.holder.as_deref().unwrap_or(&sus.source_kind);
            let _ = writeln!(
                s,
                "  - [{}|{}] {}: {}",
                sus.status,
                if sus.core_impact { "core" } else { "minor" },
                holder,
                sus.text
            );
        }
    }
    if !cg.inactive_config_hints.is_empty() {
        let _ = writeln!(s, "inactive_config_hints:");
        for h in cg.inactive_config_hints.iter().take(5) {
            let _ = writeln!(
                s,
                "  - condition `{}` -> native config `{}` ({} mods)",
                h.condition, h.config_option, h.affected_modifiers
            );
        }
    }
    if !report.bottlenecks.is_empty() {
        let _ = writeln!(s, "bottlenecks:");
        for bn in &report.bottlenecks {
            let _ = writeln!(
                s,
                "  - [{}|{}] {} — {} ({})",
                severity_str(bn.severity),
                bn.category,
                bn.title,
                bn.detail,
                bn.remediation
            );
        }
    }
    if let Some(hc) = &report.hc_summary {
        let _ = writeln!(
            s,
            "hc_audit: min_ele_max_hit={} phys_max_hit={} chaos_max_hit={} es_bypass_risk={}",
            fmt_num(hc.min_elemental_max_hit),
            fmt_num(hc.phys_max_hit),
            fmt_num(hc.chaos_max_hit),
            hc.es_bypass_risk
        );
        for note in &hc.risk_notes {
            let _ = writeln!(s, "  - {note}");
        }
    }
    Ok(s)
}
