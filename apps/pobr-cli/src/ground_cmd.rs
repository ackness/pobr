//! `pobr ground` — verified PoE2 1.0 mechanics grounding cards with optional
//! live `BuildData.runtime_constants` probe (`--verify` / `--strict`) and
//! custom user logic markdown loading (`--logic` or `~/.config/pobr/poe2-logic.md`).

use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

use pobr_build::ground::query_ground_cards;
use pobr_gamedata::ResolveOptions;

use crate::error::CliFailure;
use crate::output::{CsvBuilder, OutputFormat};
use crate::runtime::RuntimeData;

pub struct GroundCmdOpts {
    pub queries: Vec<String>,
    pub category: Option<String>,
    pub verify: bool,
    pub strict: bool,
    pub logic_path: Option<PathBuf>,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

fn default_user_logic_path() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.trim().is_empty()
    {
        return Some(PathBuf::from(xdg).join("pobr").join("poe2-logic.md"));
    }
    std::env::var_os("HOME").map(|h| {
        PathBuf::from(h)
            .join(".config")
            .join("pobr")
            .join("poe2-logic.md")
    })
}

pub fn run_ground(opts: &GroundCmdOpts, format: OutputFormat) -> Result<String, CliFailure> {
    let rt = if opts.verify {
        Some(RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?)
    } else {
        None
    };

    let user_md = if let Some(explicit) = &opts.logic_path {
        Some(fs::read_to_string(explicit).map_err(|e| {
            CliFailure::bad_request(format!("read --logic {}: {e}", explicit.display()))
        })?)
    } else if let Some(default_path) = default_user_logic_path()
        && default_path.is_file()
    {
        fs::read_to_string(&default_path).ok()
    } else {
        None
    };

    let report = query_ground_cards(
        &opts.queries,
        opts.category.as_deref(),
        rt.as_ref().map(|r| r.data.as_ref()),
        user_md.as_deref(),
    );

    if opts.strict && opts.verify && !report.all_probes_passed {
        return Err(CliFailure::expectation_mismatch(format!(
            "ground --verify --strict failed: {} mechanics constant probe(s) drifted from loaded BuildData",
            report.failed_probes
        ))
        .with_hint(
            "Inspect `pobr ground --verify --json` to update cards for the new game patch.",
        ));
    }

    if format.is_json() {
        return format.format_json(&report);
    }
    if format.is_csv() {
        let mut csv = CsvBuilder::new(&[
            "id",
            "category",
            "title",
            "poe1_trap",
            "poe2_rule",
            "formula",
            "verified",
        ]);
        for c in &report.cards {
            csv.row([
                c.id.as_str(),
                c.category.as_str(),
                c.title.as_str(),
                c.poe1_trap.as_str(),
                c.poe2_rule.as_str(),
                c.formula.as_str(),
                &c.probe
                    .as_ref()
                    .map(|p| p.verified.to_string())
                    .unwrap_or_default(),
            ]);
        }
        return Ok(csv.finish());
    }

    let mut out = String::new();
    let _ = writeln!(
        out,
        "poe2 grounding cards ({} matched, verify={}, all_passed={}):",
        report.cards.len(),
        report.verified_mode,
        report.all_probes_passed
    );
    for c in &report.cards {
        let _ = writeln!(out, "\n[{}] {} ({})", c.category, c.title, c.id);
        if !c.poe1_trap.is_empty() {
            let _ = writeln!(out, "  PoE1 trap: {}", c.poe1_trap);
        }
        let _ = writeln!(out, "  PoE2 rule: {}", c.poe2_rule);
        if !c.formula.is_empty() {
            let _ = writeln!(out, "  formula:   {}", c.formula);
        }
        if let Some(p) = &c.probe {
            let _ = writeln!(
                out,
                "  probe:     {} [{}] expected={} actual={}",
                p.constant_path,
                if p.verified { "OK" } else { "DRIFT" },
                p.expected,
                p.actual
            );
        }
    }
    Ok(out)
}
