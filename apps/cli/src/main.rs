//! Thin, core-driven CLI for both AI agents and humans.
//! Zero heavy CLI/async deps; shares exact primitives with `pobr-wasm`.

mod args;
mod format;
mod serve;
mod skill;
use std::env;
use std::fs;
use std::io::{self, Read};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use args::{Options, bad_request};
use format::{OutputFormat, check_output_limit, project_fields, render_csv, render_kv};
use pobr_core::{
    BuildPatch, BuildSpec, ClipboardDecoder, GamePack, LocaleCode, MetricId, Session,
    build_default_registry, decode_build_code,
};
use pobr_planner::{
    ExpectDirection, SupportCandidate, ablate, rank_base_items, rank_passives, rank_supports,
    verify_hypothesis, what_if,
};
use serde_json::{Value, json};

pub(crate) const MAX_STDIO_LINE_BYTES: usize = 1024 * 1024;

// Deterministic exit codes matching Agent CLI contract.
pub(crate) const EXIT_BAD_REQUEST: u8 = 2;
const EXIT_DECODE: u8 = 3;
pub(crate) const EXIT_DATA: u8 = 4;
const EXIT_OFFLINE: u8 = 5;

pub(crate) struct CliErr {
    code: u8,
    kind: &'static str,
    message: String,
}

impl CliErr {
    pub(crate) fn new(code: u8, kind: &'static str, msg: impl Into<String>) -> Self {
        Self {
            code,
            kind,
            message: msg.into(),
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let json_err = args
        .iter()
        .any(|a| matches!(a.as_str(), "--json" | "--compact"))
        || args
            .array_windows()
            .any(|[flag, v]| flag == "--format" && matches!(v.as_str(), "json" | "compact"));
    match dispatch(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            if json_err {
                eprintln!(
                    "{}",
                    json!({"error": {"code": err.code, "kind": err.kind, "message": err.message}})
                );
            } else {
                eprintln!("error [{}]: {}", err.kind, err.message);
            }
            ExitCode::from(err.code)
        }
    }
}

fn dispatch(raw_args: &[String]) -> Result<(), CliErr> {
    let g = args::parse(raw_args)?;
    match g.command {
        "" | "--help" | "-h" | "help" | "--skill" => {
            print!(
                "{}",
                skill::render_skill(g.operand.unwrap_or("overview")).map_err(bad_request)?
            );
            Ok(())
        }
        "doctor" => cmd_doctor(&g),
        "calc" => cmd_calc(&g),
        "what-if" => cmd_what_if(&g),
        "verify" => cmd_verify(&g),
        "ablate" => cmd_ablate(&g),
        "plan" => cmd_plan(&g),
        "decode-item" => cmd_decode_item(&g),
        "decode-code" => cmd_decode_code(&g),
        "serve" => serve::cmd_serve(resolve_pack_path(&g)),
        "live" if g.offline => Err(CliErr::new(
            EXIT_OFFLINE,
            "offline",
            "live endpoints are hard-blocked under --offline",
        )),
        "live" => Err(bad_request(
            "no live endpoint configured in Stage 1 experiment",
        )),
        other => Err(bad_request(format!(
            "unknown command `{other}` (run `pobr --skill`)"
        ))),
    }
}

fn read_bounded_file(path: &str) -> Result<String, CliErr> {
    let f = fs::File::open(path)
        .map_err(|e| CliErr::new(EXIT_DATA, "data", format!("read {path}: {e}")))?;
    let mut buf = String::new();
    f.take(MAX_STDIO_LINE_BYTES as u64 + 1)
        .read_to_string(&mut buf)
        .map_err(|e| CliErr::new(EXIT_DATA, "data", format!("read {path}: {e}")))?;
    (buf.len() <= MAX_STDIO_LINE_BYTES).ok_or_else(|| {
        CliErr::new(
            EXIT_BAD_REQUEST,
            "bad_request",
            format!("file {path} exceeds 1 MiB"),
        )
    })?;
    Ok(buf)
}

fn load_payload(spec: &str) -> Result<String, CliErr> {
    if spec == "-" {
        let mut buf = String::new();
        io::stdin()
            .take(MAX_STDIO_LINE_BYTES as u64 + 1)
            .read_to_string(&mut buf)
            .map_err(|e| CliErr::new(EXIT_BAD_REQUEST, "io", e.to_string()))?;
        (buf.len() <= MAX_STDIO_LINE_BYTES).ok_or_else(|| {
            CliErr::new(
                EXIT_BAD_REQUEST,
                "bad_request",
                "stdin payload exceeds 1 MiB",
            )
        })?;
        Ok(buf)
    } else if let Some(path) = spec.strip_prefix('@') {
        read_bounded_file(path)
    } else if std::path::Path::new(spec).is_file() {
        read_bounded_file(spec)
    } else {
        Ok(spec.to_owned())
    }
}

fn load_session(g: &Options) -> Result<Session, CliErr> {
    let env_target = env::var("POBR_BUILD").ok();
    let target = g.build.or(env_target.as_deref());
    let build = if let Some(t) = target {
        let raw = load_payload(t)?;
        serde_json::from_str::<BuildSpec>(&raw)
            .map_err(|e| CliErr::new(EXIT_DECODE, "decode", format!("invalid build json: {e}")))?
    } else {
        BuildSpec::default()
    };
    let pack_path = resolve_pack_path(g);
    if let Some(p) = pack_path {
        let bytes = fs::read(&p).map_err(|e| CliErr::new(EXIT_DATA, "data", e.to_string()))?;
        let pack =
            GamePack::from_json_slice(&bytes).map_err(|e| CliErr::new(EXIT_DATA, "data", e))?;
        Session::open_with_pack(build, Arc::new(pack))
            .map_err(|e| CliErr::new(EXIT_DATA, "data", e))
    } else {
        Session::open(build).map_err(|e| CliErr::new(EXIT_DATA, "data", e))
    }
}

fn emit_value(g: &Options, val: &Value, text_fallback: String) -> Result<(), CliErr> {
    let projected = if g.fields.is_empty() {
        val.clone()
    } else {
        project_fields(val, &g.fields)
    };
    let rendered = match g.format.unwrap_or(OutputFormat::Auto) {
        OutputFormat::Json => serde_json::to_string_pretty(&projected).unwrap_or_default() + "\n",
        OutputFormat::CompactJson => serde_json::to_string(&projected).unwrap_or_default() + "\n",
        OutputFormat::Auto | OutputFormat::Csv | OutputFormat::Text => {
            if !g.fields.is_empty() {
                serde_json::to_string_pretty(&projected).unwrap_or_default() + "\n"
            } else {
                text_fallback
            }
        }
    };
    let checked = check_output_limit(rendered, g.max_output_bytes)
        .map_err(|m| CliErr::new(EXIT_BAD_REQUEST, "output_limit", m))?;
    print!("{checked}");
    Ok(())
}

fn cmd_doctor(g: &Options) -> Result<(), CliErr> {
    let reg = build_default_registry().map_err(|e| CliErr::new(EXIT_DATA, "data", e))?;
    let pack_meta = if let Some(p) = resolve_pack_path(g) {
        let bytes =
            fs::read(p).map_err(|e| CliErr::new(EXIT_DATA, "data", format!("read pack: {e}")))?;
        let pack =
            GamePack::from_json_slice(&bytes).map_err(|e| CliErr::new(EXIT_DATA, "data", e))?;
        Some(pack.meta)
    } else {
        None
    };
    let val = json!({
        "status": "ok",
        "single_bindings": reg.single_count(),
        "multi_bindings": reg.multi_count(),
        "pack": pack_meta,
    });
    let kv = render_kv(&[
        ("status", "ok".into()),
        ("single_bindings", reg.single_count().to_string()),
        ("multi_bindings", reg.multi_count().to_string()),
        (
            "pack_patch",
            pack_meta
                .as_ref()
                .map_or_else(|| "none".into(), |m| m.game_patch.clone()),
        ),
    ]);
    emit_value(g, &val, kv)
}

fn cmd_calc(g: &Options) -> Result<(), CliErr> {
    let metrics = g.metrics.as_deref().unwrap_or(&[
        MetricId::CombinedDps,
        MetricId::CombinedAps,
        MetricId::MaxLife,
    ]);
    let rep = load_session(g)?.eval(metrics);
    let val = serde_json::to_value(&rep).unwrap();
    let mut pairs = vec![
        ("complete".to_owned(), rep.complete.to_string()),
        (
            "unsupported".to_owned(),
            rep.coverage_gate.unsupported.len().to_string(),
        ),
    ];
    for (k, v) in &rep.metrics {
        let name = serde_json::to_string(k)
            .unwrap()
            .trim_matches('"')
            .to_owned();
        pairs.push((name, format!("{v:.4}")));
    }
    emit_value(g, &val, render_kv(&pairs))
}

fn load_patches(g: &Options) -> Result<Vec<BuildPatch>, CliErr> {
    let raw = load_payload(
        g.patch
            .ok_or_else(|| bad_request("missing --patch <@file|json>"))?,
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
    let val = serde_json::to_value(&rep).unwrap();
    let rows: Vec<Vec<String>> = rep
        .deltas
        .iter()
        .map(|d| {
            vec![
                serde_json::to_string(&d.metric)
                    .unwrap()
                    .trim_matches('"')
                    .to_owned(),
                format!("{:.4}", d.before),
                format!("{:.4}", d.after),
                format!("{:+.4}", d.delta),
                format!("{:+.2}%", d.pct_change),
                rep.complete.to_string(),
            ]
        })
        .collect();
    let csv = render_csv(
        &["metric", "before", "after", "delta", "pct", "complete"],
        &rows,
    );
    emit_value(g, &val, csv)
}

fn cmd_verify(g: &Options) -> Result<(), CliErr> {
    let patches = load_patches(g)?;
    let metric = g.metric.unwrap_or(MetricId::CombinedDps);
    let expect = g.expect.unwrap_or(ExpectDirection::Up);
    let sess = load_session(g)?;
    let rep = verify_hypothesis(&sess, &patches, metric, expect);
    let val = serde_json::to_value(&rep).unwrap();
    let kv = render_kv(&[
        ("passed", rep.passed.to_string()),
        ("complete", rep.complete.to_string()),
        ("before", format!("{:.4}", rep.delta.before)),
        ("after", format!("{:.4}", rep.delta.after)),
        ("delta", format!("{:+.4}", rep.delta.delta)),
    ]);
    emit_value(g, &val, kv)?;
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
    let metric = g.metric.unwrap_or(MetricId::CombinedDps);
    let sess = load_session(g)?;
    let rows = ablate(&sess, metric);
    let val = serde_json::to_value(&rows).unwrap();
    let csv_rows: Vec<Vec<String>> = rows
        .iter()
        .map(|r| {
            vec![
                r.kind.clone(),
                r.id.clone(),
                format!("{:.4}", r.baseline),
                format!("{:.4}", r.without),
                format!("{:+.4}", r.impact),
                format!("{:+.2}%", r.impact_pct),
                r.complete.to_string(),
            ]
        })
        .collect();
    let csv = render_csv(
        &[
            "kind",
            "id",
            "baseline",
            "without",
            "impact",
            "impact_pct",
            "complete",
        ],
        &csv_rows,
    );
    emit_value(g, &val, csv)
}

fn candidates<T: serde::de::DeserializeOwned>(raw: &str) -> Result<Vec<T>, CliErr> {
    serde_json::from_str(raw).map_err(|e| {
        CliErr::new(
            EXIT_DECODE,
            "decode",
            format!("invalid candidates json: {e}"),
        )
    })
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
    let metric = g.metric.unwrap_or(MetricId::CombinedDps);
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
    let val = serde_json::to_value(&rep).unwrap();
    let csv_rows: Vec<Vec<String>> = rep
        .ranked
        .iter()
        .chain(&rep.incomplete)
        .map(|r| {
            vec![
                r.id.clone(),
                format!("{:.4}", r.after),
                format!("{:+.4}", r.delta),
                format!("{:+.2}%", r.pct_change),
                r.complete.to_string(),
                rep.baseline_complete.to_string(),
                r.unsupported_count.to_string(),
            ]
        })
        .collect();
    let csv = render_csv(
        &[
            "id",
            "after",
            "delta",
            "pct",
            "complete",
            "baseline_complete",
            "unsupported",
        ],
        &csv_rows,
    );
    emit_value(g, &val, csv)
}

fn resolve_pack_path(g: &Options) -> Option<PathBuf> {
    g.pack
        .clone()
        .or_else(|| env::var("POBR_PACK").ok().map(PathBuf::from))
}

fn cmd_decode_item(g: &Options) -> Result<(), CliErr> {
    let text_spec = g.text.ok_or_else(|| bad_request("missing --text"))?;
    let pack_path = resolve_pack_path(g).ok_or_else(|| {
        CliErr::new(
            EXIT_DATA,
            "data",
            "decode-item requires --pack <game-pack.json> or POBR_PACK",
        )
    })?;
    let bytes = fs::read(pack_path).map_err(|e| CliErr::new(EXIT_DATA, "data", e.to_string()))?;
    let pack = GamePack::from_json_slice(&bytes).map_err(|e| CliErr::new(EXIT_DATA, "data", e))?;

    let mut loaded_locales = Vec::with_capacity(g.locale_packs.len());
    for lp_path in &g.locale_packs {
        let lp_bytes =
            fs::read(lp_path).map_err(|e| CliErr::new(EXIT_DATA, "data", e.to_string()))?;
        let lp = pobr_core::LocalePack::from_json_slice(&lp_bytes)
            .map_err(|e| CliErr::new(EXIT_DATA, "data", e))?;
        loaded_locales.push(lp);
    }
    let locale_refs: Vec<&pobr_core::LocalePack> = loaded_locales.iter().collect();
    let decoder = ClipboardDecoder::from_pack_with_locales(&pack, &locale_refs)
        .map_err(|e| CliErr::new(EXIT_DATA, "data", e))?;

    let text = load_payload(text_spec)?;
    let locale = g.lang.unwrap_or(LocaleCode::En);
    let slot = g.slot.unwrap_or_default();
    let decoded = decoder
        .decode_block(&text, locale, slot)
        .map_err(|e| CliErr::new(EXIT_DECODE, "decode", e))?;
    let val = serde_json::to_value(&decoded).unwrap();
    let pretty = serde_json::to_string_pretty(&val).unwrap() + "\n";
    emit_value(g, &val, pretty)
}

fn cmd_decode_code(g: &Options) -> Result<(), CliErr> {
    let spec = g
        .operand
        .ok_or_else(|| bad_request("usage: pobr decode-code <code|@file|->"))?;
    let raw = load_payload(spec)?;
    let decoded = decode_build_code(&raw).map_err(|e| CliErr::new(EXIT_DECODE, "decode", e))?;
    let val = serde_json::to_value(&decoded).unwrap();
    let kv = render_kv(&[
        ("level", decoded.level.to_string()),
        ("class_name", decoded.class_name.clone()),
        ("passive_nodes", decoded.passive_nodes.len().to_string()),
        ("items", decoded.raw_items.len().to_string()),
    ]);
    emit_value(g, &val, kv)
}
