//! `pobr regex` subcommands: `waystone`, `item`, and `vendor`.
//! Compiles verified <=50-char PoE2 search regexes with `!` strictly OUTSIDE quotes.

use std::fmt::Write as _;

use pobr_build::audit::{AuditOptions, audit_build};
use pobr_build::regex_compiler::{
    WAYSTONE_HAZARDS, compile_general_regex, compile_waystone_regex, hazards_from_audit,
};
use pobr_gamedata::ResolveOptions;

use crate::calc_cmd::CalcOverrides;
use crate::error::CliFailure;
use crate::output::OutputFormat;
use crate::planner_fmt::session_to_typed_calc_request;
use crate::runtime::{BuildDoc, RuntimeData};

pub struct RegexWaystoneOpts {
    pub avoid: Vec<String>,
    pub want: Vec<String>,
    pub from_build: Option<String>,
    pub max_chars: usize,
    pub list_hazards: bool,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn run_regex_waystone(
    opts: &RegexWaystoneOpts,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    if opts.list_hazards {
        let items: Vec<serde_json::Value> = WAYSTONE_HAZARDS
            .iter()
            .map(|h| {
                serde_json::json!({
                    "id": h.id,
                    "category": h.category,
                    "token": h.token,
                    "label": h.label,
                })
            })
            .collect();
        if format.is_json() {
            return format.format_json(&items);
        }
        let mut out = String::new();
        for h in WAYSTONE_HAZARDS {
            let _ = writeln!(
                out,
                "{:<18} [{:<8}] {:<16} {}",
                h.id, h.category, h.token, h.label
            );
        }
        return Ok(out);
    }

    let mut avoid = opts.avoid.clone();
    let mut reasons = Vec::new();
    if let Some(build_src) = opts.from_build.as_deref() {
        let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
        let session = BuildDoc::load_readonly(build_src, Some(&rt))?;
        let req = session_to_typed_calc_request(&session, &CalcOverrides::default(), &rt)?;
        let audit = audit_build(&req, &rt.data, &AuditOptions::default(), |s| {
            rt.localize_input(s)
        })?;
        let (auto_ids, auto_reasons) = hazards_from_audit(&audit);
        avoid.extend(auto_ids);
        reasons.extend(auto_reasons);
    }

    if avoid.is_empty() && opts.want.is_empty() {
        return Err(CliFailure::bad_request(
            "provide `--avoid <HAZARD>...`, `--want <TERM>...`, `--from-build`, or `--list-hazards`",
        ));
    }

    let report = compile_waystone_regex(&avoid, &opts.want, opts.max_chars, reasons)?;
    render_regex_report(&report, format)
}

pub fn run_regex_general(
    mode: &'static str,
    include: &[String],
    exclude: &[String],
    max_chars: usize,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let report = compile_general_regex(mode, include, exclude, max_chars)?;
    render_regex_report(&report, format)
}

fn render_regex_report(
    report: &pobr_build::regex_compiler::CompiledRegexReport,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    if format.is_json() {
        return format.format_json(report);
    }
    let mut out = String::new();
    let _ = writeln!(out, "{}", report.regex);
    if format == OutputFormat::Text {
        let _ = writeln!(
            out,
            "chars={}/{}  syntax_ok={}  fn={}  fp={}",
            report.char_count,
            report.max_chars,
            report.verification.syntax_valid,
            report.verification.false_negatives.len(),
            report.verification.false_positives.len()
        );
        for (i, p) in report.overflow_passes.iter().enumerate() {
            let _ = writeln!(out, "pass {}: {p} ({} chars)", i + 2, p.chars().count());
        }
        for r in &report.auto_selected_reasons {
            let _ = writeln!(out, "  auto: {r}");
        }
    }
    Ok(out)
}
