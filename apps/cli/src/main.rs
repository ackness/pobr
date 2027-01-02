//! Thin, core-driven CLI for both AI agents and humans.

mod args;
mod cmds_extra;
mod format;
mod serve;
mod skill;

use std::fmt::Write;
use std::io::{self, Read};
use std::path::Path;
use std::{env, fs};

use args::Options;
use format::{OutputFormat, render_csv};
use pobr_core::{
    BuildPatch, BuildSpec, EvalReport, GamePack, LocaleCode, MetricId, Session, SessionStore,
    build_default_registry, decode_build_code,
};
use pobr_planner::{
    ExpectDirection, SupportCandidate, ablate, rank_base_items, rank_passives, rank_supports,
    verify_hypothesis, what_if,
};
use serde::Serialize;
use serde_json::{Value, json};

const MAX_STDIO_LINE_BYTES: usize = 1024 * 1024;

const EXIT_BAD_REQUEST: u8 = 2;
const EXIT_DECODE: u8 = 3;
const EXIT_DATA: u8 = 4;
const EXIT_OFFLINE: u8 = 5;

#[derive(Serialize)]
struct CliErr {
    code: u8,
    kind: &'static str,
    message: String,
}

impl CliErr {
    fn new(code: u8, kind: &'static str, msg: impl Into<String>) -> Self {
        Self {
            code,
            kind,
            message: msg.into(),
        }
    }
}

impl From<io::Error> for CliErr {
    fn from(e: io::Error) -> Self {
        Self::new(1, "io", e.to_string())
    }
}

fn bad_request(message: impl Into<String>) -> CliErr {
    CliErr::new(EXIT_BAD_REQUEST, "bad_request", message)
}

fn decode_error(message: impl Into<String>) -> CliErr {
    CliErr::new(EXIT_DECODE, "decode", message)
}

fn data_error(message: impl Into<String>) -> CliErr {
    CliErr::new(EXIT_DATA, "data", message)
}

fn main() -> std::process::ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    if let Err(err) = dispatch(&args) {
        if args::json_errors(&args) {
            eprintln!("{}", json!({"error": err}));
        } else {
            eprintln!("error [{}]: {}", err.kind, err.message);
        }
        return err.code.into();
    }
    std::process::ExitCode::SUCCESS
}

fn dispatch(raw_args: &[String]) -> Result<(), CliErr> {
    if let [arg] = raw_args
        && matches!(arg.as_str(), "--version" | "-V")
    {
        println!("pobr {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let mut g = args::parse(raw_args)?;
    if matches!(g.command, "" | "--skill") {
        return skill::render_skill(&g);
    }
    let env_build = env::var("POBR_BUILD").ok();
    g.build = g.build.or(env_build.as_deref());
    g.pack = g.pack.or_else(|| env::var_os("POBR_PACK").map(Into::into));
    let stdin_count = [g.build, g.other, g.patch, g.candidates, g.request]
        .into_iter()
        .filter(|arg| *arg == Some("-"))
        .count();
    if stdin_count > 1 {
        return Err(bad_request("stdin can supply only one payload"));
    }
    match g.command {
        "doctor" => cmd_doctor(&g),
        "calc" => cmd_calc(&g),
        "what-if" => cmd_what_if(&g),
        "verify" => cmd_verify(&g),
        "ablate" => cmd_ablate(&g),
        "plan" if g.operand == Some("tree") => cmds_extra::cmd_plan_tree(&g),
        "plan" => cmd_plan(&g),
        "inspect" => cmds_extra::cmd_inspect(&g),
        "diagnose" => cmds_extra::cmd_diagnose(&g),
        "diff" => cmds_extra::cmd_diff(&g),
        "apply" => cmds_extra::cmd_apply(&g),
        "catalog" => cmds_extra::cmd_catalog(&g),
        "decode-item" => cmd_decode_item(&g),
        "decode-code" | "import-code" => cmd_build_code(&g),
        "import-planner" => cmds_extra::cmd_import_planner(&g),
        "export-code" | "export-planner" => cmds_extra::cmd_export_doc(&g),
        "serve" => serve::cmd_serve(load_store(&g)?),
        "live" if g.offline => Err(CliErr::new(
            EXIT_OFFLINE,
            "offline",
            "live endpoints are hard-blocked under --offline",
        )),
        "live" => Err(bad_request("no live endpoint configured")),
        other => Err(bad_request(format!(
            "unknown command `{other}` (run `pobr --skill`)"
        ))),
    }
}

fn load_payload(spec: &str) -> Result<String, CliErr> {
    let limit = MAX_STDIO_LINE_BYTES as u64 + 1;
    let (raw, source) = if spec == "-" {
        let raw = io::read_to_string(io::stdin().take(limit))
            .map_err(|e| CliErr::new(EXIT_BAD_REQUEST, "io", e.to_string()))?;
        (raw, "stdin payload")
    } else if let Some(path) = spec
        .strip_prefix('@')
        .or_else(|| Path::new(spec).is_file().then_some(spec))
    {
        let raw = fs::File::open(path)
            .and_then(|f| io::read_to_string(f.take(limit)))
            .map_err(|e| data_error(format!("read input: {e}")))?;
        (raw, "input file")
    } else {
        return Ok(spec.to_owned());
    };
    (raw.len() <= MAX_STDIO_LINE_BYTES)
        .ok_or_else(|| bad_request(format!("{source} exceeds 1 MiB")))?;
    Ok(raw)
}

fn read_data(path: impl AsRef<Path>) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|e| format!("read data pack: {e}"))
}

fn load_pack(g: &Options) -> Result<Option<GamePack>, CliErr> {
    g.pack
        .as_deref()
        .map(|p| GamePack::from_json_slice(&read_data(p)?))
        .transpose()
        .map_err(data_error)
}

fn load_session(g: &Options) -> Result<Session, CliErr> {
    let build = match g.build {
        Some(spec) => serde_json::from_str(&load_payload(spec)?)
            .map_err(|e| decode_error(format!("invalid build json: {e}")))?,
        None => BuildSpec::default(),
    };
    match load_pack(g)? {
        Some(pack) => Session::open_with_pack(build, pack.into()),
        None => Session::open(build),
    }
    .map_err(data_error)
}

fn cmd_doctor(g: &Options) -> Result<(), CliErr> {
    let reg = build_default_registry().map_err(data_error)?;
    let pack = load_pack(g)?.map(|p| p.meta);
    let single = reg.single_count();
    let multi = reg.multi_count();
    let version = env!("CARGO_PKG_VERSION");
    let report = json!({
        "status": "ok",
        "version": version,
        "single_bindings": single,
        "multi_bindings": multi,
        "pack": pack,
    });
    g.emit(&report, || {
        let patch = pack.as_ref().map_or("none", |m| m.game_patch.as_str());
        format!(
            "status: ok\nversion: {version}\nsingle_bindings: {single}\nmulti_bindings: {multi}\npack_patch: {patch}\n"
        )
    })
}

fn metric_name(metric: MetricId) -> String {
    let Value::String(name) = json!(metric) else {
        unreachable!()
    };
    name
}

fn eval(session: &Session, metrics: &[MetricId], sources: bool) -> EvalReport {
    if sources {
        session.eval_with_sources(metrics)
    } else {
        session.eval(metrics)
    }
}

fn cmd_calc(g: &Options) -> Result<(), CliErr> {
    let metrics = g.metrics.as_deref().unwrap_or(&[
        MetricId::CombinedDps,
        MetricId::CombinedAps,
        MetricId::MaxLife,
    ]);
    let sources = g
        .fields
        .iter()
        .filter_map(|path| path.split('.').next())
        .any(|field| {
            [
                "source_stats",
                "source_routes",
                "hit_breakdown",
                "barrage_comparison",
                "spirit_budget",
            ]
            .iter()
            .any(|key| field.eq_ignore_ascii_case(key))
        });
    let rep = eval(&load_session(g)?, metrics, sources);
    g.emit(&rep, || {
        let gate = &rep.coverage_gate;
        let unsupported = gate.unsupported.len();
        let excluded = gate.excluded.len();
        let ambiguous = gate.ambiguous.len();
        if g.format == OutputFormat::Csv {
            let rows = rep.metrics.iter().map(|(&metric, value)| {
                [
                    metric_name(metric),
                    if rep.unavailable_metrics.contains_key(&metric) {
                        String::new()
                    } else {
                        value.to_string()
                    },
                    rep.complete.to_string(),
                    unsupported.to_string(),
                    excluded.to_string(),
                    ambiguous.to_string(),
                    gate.inactive.len().to_string(),
                ]
            });
            return render_csv(
                [
                    "metric",
                    "value",
                    "complete",
                    "unsupported",
                    "excluded",
                    "ambiguous",
                    "inactive",
                ],
                rows,
            );
        }
        let mut out = format!("complete: {}\nunsupported: {unsupported}\n", rep.complete);
        if excluded > 0 {
            writeln!(out, "excluded: {excluded}").unwrap();
        }
        if !gate.inactive.is_empty() {
            writeln!(out, "inactive: {}", gate.inactive.len()).unwrap();
        }
        let missing_inputs = gate
            .unsupported
            .iter()
            .filter(|u| u.reason.split(':').next() == Some("missing_scenario_input"))
            .count();
        if missing_inputs > 0 {
            writeln!(out, "missing_scenario_input: {missing_inputs}").unwrap();
        }
        let mut excluded_by_reason = std::collections::BTreeMap::<&str, usize>::new();
        for u in &gate.excluded {
            *excluded_by_reason.entry(u.reason.as_str()).or_default() += 1;
        }
        for (reason, count) in excluded_by_reason {
            writeln!(out, "{reason}: {count}").unwrap();
        }
        if ambiguous > 0 {
            writeln!(out, "ambiguous: {ambiguous}").unwrap();
        }
        for (&metric, value) in &rep.metrics {
            if let Some(reason) = rep.unavailable_metrics.get(&metric) {
                writeln!(out, "{}: unavailable ({reason})", metric_name(metric)).unwrap();
            } else {
                writeln!(out, "{}: {value:.4}", metric_name(metric)).unwrap();
            }
        }
        out
    })
}

fn load_patches(g: &Options) -> Result<Vec<BuildPatch>, CliErr> {
    let raw = load_payload(
        g.patch
            .ok_or_else(|| bad_request("missing --patch <@file|json|->"))?,
    )?;
    if raw.trim_start().starts_with('[') {
        serde_json::from_str(&raw)
    } else {
        serde_json::from_str(&raw).map(|patch| vec![patch])
    }
    .map_err(|e| bad_request(format!("bad patch json: {e}")))
}

fn cmd_what_if(g: &Options) -> Result<(), CliErr> {
    let patches = load_patches(g)?;
    let metrics = g
        .metrics
        .as_deref()
        .unwrap_or(&[MetricId::CombinedDps, MetricId::MaxLife]);
    let rep = what_if(&load_session(g)?, &patches, metrics);
    g.emit(&rep, || {
        let rows = rep.deltas.iter().map(|d| {
            [
                metric_name(d.metric),
                format!("{:.4}", d.before),
                format!("{:.4}", d.after),
                format!("{:+.4}", d.delta),
                format!("{:+.2}%", d.pct_change),
                rep.complete.to_string(),
            ]
        });
        render_csv(
            ["metric", "before", "after", "delta", "pct", "complete"],
            rows,
        )
    })
}

fn cmd_verify(g: &Options) -> Result<(), CliErr> {
    let patches = load_patches(g)?;
    let expect = g.expect.unwrap_or(ExpectDirection::Up);
    let rep = verify_hypothesis(&load_session(g)?, &patches, g.metric(), expect);
    g.emit(&rep, || {
        format!(
            "passed: {}\ncomplete: {}\nbefore: {:.4}\nafter: {:.4}\ndelta: {:+.4}\n",
            rep.passed, rep.complete, rep.delta.before, rep.delta.after, rep.delta.delta
        )
    })?;
    if g.fail_on_mismatch && !rep.passed {
        return Err(CliErr::new(
            EXIT_BAD_REQUEST,
            "verify_failed",
            "hypothesis check failed or build coverage incomplete",
        ));
    }
    Ok(())
}

fn cmd_ablate(g: &Options) -> Result<(), CliErr> {
    let report = ablate(&load_session(g)?, g.metric());
    g.emit(&report, || {
        let rows = report.iter().map(|r| {
            [
                r.kind.clone(),
                r.id.clone(),
                format!("{:.4}", r.baseline),
                format!("{:.4}", r.without),
                format!("{:+.4}", r.impact),
                format!("{:+.2}%", r.impact_pct),
                r.complete.to_string(),
            ]
        });
        render_csv(
            [
                "kind",
                "id",
                "baseline",
                "without",
                "impact",
                "impact_pct",
                "complete",
            ],
            rows,
        )
    })
}

fn candidates<T: serde::de::DeserializeOwned>(raw: &str) -> Result<Vec<T>, CliErr> {
    serde_json::from_str(raw).map_err(|e| decode_error(format!("invalid candidates json: {e}")))
}

fn cmd_plan(g: &Options) -> Result<(), CliErr> {
    let kind = g.operand.unwrap_or_default();
    if !matches!(kind, "supports" | "passives" | "bases") {
        return Err(bad_request(
            "usage: pobr plan <supports|passives|bases> --candidates <@file> [--slot <SlotKind>]",
        ));
    }
    if kind == "bases" && g.slot.is_none() {
        return Err(bad_request("plan bases requires --slot <SlotKind>"));
    }
    let metric = g.metric();
    let top_k = g.top.unwrap_or(10);
    let raw = load_payload(
        g.candidates
            .ok_or_else(|| bad_request("missing --candidates"))?,
    )?;
    let sess = load_session(g)?;
    let rep = match (kind, g.slot) {
        ("supports", _) => {
            rank_supports(&sess, &candidates::<SupportCandidate>(&raw)?, metric, top_k)
        }
        ("passives", _) => rank_passives(&sess, &candidates(&raw)?, metric, top_k),
        ("bases", Some(slot)) => rank_base_items(&sess, slot, &candidates(&raw)?, metric, top_k),
        _ => unreachable!(),
    };
    g.emit(&rep, || {
        let rows = rep.ranked.iter().chain(&rep.incomplete).map(|r| {
            [
                r.id.clone(),
                format!("{:.4}", r.after),
                format!("{:+.4}", r.delta),
                format!("{:+.2}%", r.pct_change),
                r.complete.to_string(),
                rep.baseline_complete.to_string(),
                r.unsupported_count.to_string(),
            ]
        });
        render_csv(
            [
                "id",
                "after",
                "delta",
                "pct",
                "complete",
                "baseline_complete",
                "unsupported",
            ],
            rows,
        )
    })
}

fn load_store(g: &Options) -> Result<SessionStore, CliErr> {
    let mut state = SessionStore::default();
    if let Some(path) = &g.pack {
        read_data(path)
            .and_then(|bytes| state.load_pack(&bytes))
            .map_err(data_error)?;
    } else if g.command == "decode-item" || !g.locale_packs.is_empty() {
        return Err(data_error(
            "decode-item and --locale-pack require --pack or POBR_PACK",
        ));
    }
    for path in &g.locale_packs {
        read_data(path)
            .and_then(|bytes| state.load_locale(&bytes))
            .map_err(data_error)?;
    }
    Ok(state)
}

fn cmd_decode_item(g: &Options) -> Result<(), CliErr> {
    let text_spec = g.text.ok_or_else(|| bad_request("missing --text"))?;
    let state = load_store(g)?;
    let text = load_payload(text_spec)?;
    let locale = g.lang.unwrap_or(LocaleCode::En);
    let decoded = state
        .decoder()
        .map_err(data_error)?
        .decode_block(&text, locale, g.slot.unwrap_or_default())
        .map_err(decode_error)?;
    g.emit_json(&decoded)
}

fn cmd_build_code(g: &Options) -> Result<(), CliErr> {
    let spec = g
        .operand
        .ok_or_else(|| bad_request(format!("usage: pobr {} <code|@file|->", g.command)))?;
    let code = load_payload(spec)?;
    if g.command == "import-code" {
        let imported = load_store(g)?.import_code(&code).map_err(decode_error)?;
        let unmatched = imported.summary.unmatched_item_lines;
        let unsupported = imported.build.import_unsupported.len();
        if g.document {
            let doc = pobr_core::BuildDocument {
                build: imported.build,
                meta: imported.meta.unwrap_or_default(),
            };
            g.emit_json(&doc)?;
        } else {
            g.emit_json(&imported.build)?;
        }
        if unmatched != 0 || unsupported != 0 {
            eprintln!(
                "{}",
                json!({"unmatched_item_lines": unmatched, "import_unsupported_count": unsupported})
            );
        }
        return Ok(());
    }
    let decoded = decode_build_code(&code).map_err(decode_error)?;
    g.emit(&decoded, || {
        format!(
            "level: {}\nclass_name: {}\npassive_nodes: {}\nitems: {}\n",
            decoded.level,
            decoded.class_name,
            decoded.passive_nodes.len(),
            decoded.raw_items.len()
        )
    })
}
