//! Thin, core-driven CLI for both AI agents and humans.
//! Zero heavy CLI/async deps; shares exact primitives with `pobr-wasm`.

mod format;
mod serve;
mod skill;
use std::env;
use std::fs;
use std::io::{self, Read};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use format::{OutputFormat, check_output_limit, project_fields, render_csv, render_kv};
use pobr_core::{
    BuildPatch, BuildSpec, ClipboardDecoder, GamePack, LocaleCode, MetricId, Session, SlotKind,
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

#[derive(Default)]
pub(crate) struct GlobalOpts {
    format: Option<OutputFormat>,
    fields: Vec<String>,
    max_output_bytes: Option<usize>,
    offline: bool,
    build: Option<String>,
    pub(crate) pack: Option<PathBuf>,
    lang: Option<String>,
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let json_err = args
        .iter()
        .any(|a| matches!(a.as_str(), "--json" | "--compact"));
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
    let mut g = GlobalOpts::default();
    let mut rest = Vec::new();
    let mut i = 0;

    while i < raw_args.len() {
        let is_decode_item = rest.first().map(String::as_str) == Some("decode-item");
        match raw_args[i].as_str() {
            "--skill" => {
                let topic = raw_args
                    .get(i + 1)
                    .filter(|s| !s.starts_with('-'))
                    .map_or("", String::as_str);
                let text = skill::render_skill(topic)
                    .map_err(|m| CliErr::new(EXIT_BAD_REQUEST, "bad_request", m))?;
                print!("{text}");
                return Ok(());
            }
            "--json" => g.format = Some(OutputFormat::Json),
            "--compact" => g.format = Some(OutputFormat::CompactJson),
            "--csv" => g.format = Some(OutputFormat::Csv),
            "--text" if !is_decode_item => g.format = Some(OutputFormat::Text),
            "--offline" => g.offline = true,
            "--format" => {
                let v = next_val(raw_args, &mut i, "--format")?;
                g.format = Some(match v {
                    "auto" => OutputFormat::Auto,
                    "csv" => OutputFormat::Csv,
                    "json" => OutputFormat::Json,
                    "compact" => OutputFormat::CompactJson,
                    "text" => OutputFormat::Text,
                    _ => {
                        return Err(CliErr::new(
                            EXIT_BAD_REQUEST,
                            "bad_request",
                            format!("unknown format `{v}`"),
                        ));
                    }
                });
            }
            "--fields" => {
                let v = next_val(raw_args, &mut i, "--fields")?;
                g.fields = v
                    .split(',')
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .collect();
            }
            "--max-output-bytes" => {
                let v = next_val(raw_args, &mut i, "--max-output-bytes")?;
                let n: usize = v.parse().map_err(|_| {
                    CliErr::new(
                        EXIT_BAD_REQUEST,
                        "bad_request",
                        "invalid --max-output-bytes",
                    )
                })?;
                g.max_output_bytes = Some(n);
            }
            "-b" | "--build" => g.build = Some(next_val(raw_args, &mut i, "--build")?.to_owned()),
            "--pack" => g.pack = Some(PathBuf::from(next_val(raw_args, &mut i, "--pack")?)),
            "--lang" => g.lang = Some(next_val(raw_args, &mut i, "--lang")?.to_owned()),
            _ => rest.push(raw_args[i].clone()),
        }
        i += 1;
    }

    let Some(cmd) = rest.first().map(String::as_str) else {
        print!("{}", skill::render_skill("overview").unwrap());
        return Ok(());
    };
    let tail = &rest[1..];
    let fmt = g.format.unwrap_or(OutputFormat::Auto);

    match cmd {
        "--help" | "-h" | "help" => {
            print!("{}", skill::render_skill("overview").unwrap());
            Ok(())
        }
        "doctor" => cmd_doctor(&g, fmt),
        "calc" => cmd_calc(&g, tail, fmt),
        "what-if" => cmd_what_if(&g, tail, fmt),
        "verify" => cmd_verify(&g, tail, fmt),
        "ablate" => cmd_ablate(&g, tail, fmt),
        "plan" => cmd_plan(&g, tail, fmt),
        "decode-item" => cmd_decode_item(&g, tail, fmt),
        "decode-code" => cmd_decode_code(&g, tail, fmt),
        "serve" => serve::cmd_serve(&g, tail),
        "live" => {
            if g.offline {
                return Err(CliErr::new(
                    EXIT_OFFLINE,
                    "offline",
                    "live endpoints are hard-blocked under --offline",
                ));
            }
            Err(CliErr::new(
                EXIT_BAD_REQUEST,
                "bad_request",
                "no live endpoint configured in Stage 1 experiment",
            ))
        }
        other => Err(CliErr::new(
            EXIT_BAD_REQUEST,
            "bad_request",
            format!("unknown command `{other}` (run `pobr --skill`)"),
        )),
    }
}

fn next_val<'a>(args: &'a [String], i: &mut usize, flag: &str) -> Result<&'a str, CliErr> {
    *i += 1;
    args.get(*i).map(String::as_str).ok_or_else(|| {
        CliErr::new(
            EXIT_BAD_REQUEST,
            "bad_request",
            format!("missing value for {flag}"),
        )
    })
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

fn load_session(g: &GlobalOpts) -> Result<Session, CliErr> {
    let env_target = env::var("POBR_BUILD").ok();
    let target = g.build.as_deref().or(env_target.as_deref());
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

fn parse_metrics(csv_str: &str) -> Result<Vec<MetricId>, CliErr> {
    let out: Vec<MetricId> = csv_str
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|tok| {
            serde_json::from_value::<MetricId>(Value::String(tok.to_owned())).map_err(|_| {
                CliErr::new(
                    EXIT_BAD_REQUEST,
                    "bad_request",
                    format!("unknown metric `{tok}`"),
                )
            })
        })
        .collect::<Result<_, _>>()?;
    (!out.is_empty())
        .ok_or_else(|| CliErr::new(EXIT_BAD_REQUEST, "bad_request", "empty --metric"))?;
    Ok(out)
}

fn parse_single_metric(s: &str) -> Result<MetricId, CliErr> {
    let list = parse_metrics(s)?;
    match list.as_slice() {
        [one] => Ok(*one),
        _ => Err(CliErr::new(
            EXIT_BAD_REQUEST,
            "bad_request",
            "expected exactly one metric",
        )),
    }
}

fn emit_value(
    g: &GlobalOpts,
    fmt: OutputFormat,
    val: &Value,
    text_fallback: String,
) -> Result<(), CliErr> {
    let projected = if g.fields.is_empty() {
        val.clone()
    } else {
        project_fields(val, &g.fields)
    };
    let rendered = match fmt {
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

fn cmd_doctor(g: &GlobalOpts, fmt: OutputFormat) -> Result<(), CliErr> {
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
    emit_value(g, fmt, &val, kv)
}

fn cmd_calc(g: &GlobalOpts, args: &[String], fmt: OutputFormat) -> Result<(), CliErr> {
    let mut metrics = vec![
        MetricId::CombinedDps,
        MetricId::CombinedAps,
        MetricId::MaxLife,
    ];
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--metrics" {
            metrics = parse_metrics(next_val(args, &mut i, "--metrics")?)?;
        }
        i += 1;
    }
    let sess = load_session(g)?;
    let rep = sess.eval(&metrics);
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
    emit_value(g, fmt, &val, render_kv(&pairs))
}

fn parse_patches_arg(args: &[String]) -> Result<Vec<BuildPatch>, CliErr> {
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--patch" {
            let raw = load_payload(next_val(args, &mut i, "--patch")?)?;
            if raw.trim_start().starts_with('[') {
                return serde_json::from_str(&raw).map_err(|e| {
                    CliErr::new(
                        EXIT_BAD_REQUEST,
                        "bad_request",
                        format!("bad patches json: {e}"),
                    )
                });
            }
            let one: BuildPatch = serde_json::from_str(&raw).map_err(|e| {
                CliErr::new(
                    EXIT_BAD_REQUEST,
                    "bad_request",
                    format!("bad patch json: {e}"),
                )
            })?;
            return Ok(vec![one]);
        }
        i += 1;
    }
    Err(CliErr::new(
        EXIT_BAD_REQUEST,
        "bad_request",
        "missing --patch <@file|json>",
    ))
}

fn cmd_what_if(g: &GlobalOpts, args: &[String], fmt: OutputFormat) -> Result<(), CliErr> {
    let patches = parse_patches_arg(args)?;
    let mut metrics = vec![MetricId::CombinedDps, MetricId::MaxLife];
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--metrics" {
            metrics = parse_metrics(next_val(args, &mut i, "--metrics")?)?;
        }
        i += 1;
    }
    let sess = load_session(g)?;
    let rep = what_if(&sess, &patches, &metrics);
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
    emit_value(g, fmt, &val, csv)
}

fn cmd_verify(g: &GlobalOpts, args: &[String], fmt: OutputFormat) -> Result<(), CliErr> {
    let patches = parse_patches_arg(args)?;
    let mut metric = MetricId::CombinedDps;
    let mut expect = ExpectDirection::Up;
    let mut fail_on_mismatch = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--metric" => metric = parse_single_metric(next_val(args, &mut i, "--metric")?)?,
            "--expect" => {
                expect = match next_val(args, &mut i, "--expect")? {
                    "up" => ExpectDirection::Up,
                    "down" => ExpectDirection::Down,
                    "same" => ExpectDirection::Same,
                    other => {
                        return Err(CliErr::new(
                            EXIT_BAD_REQUEST,
                            "bad_request",
                            format!("bad --expect `{other}`"),
                        ));
                    }
                };
            }
            "--fail-on-mismatch" => fail_on_mismatch = true,
            _ => {}
        }
        i += 1;
    }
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
    emit_value(g, fmt, &val, kv)?;
    if fail_on_mismatch && !rep.passed {
        return Err(CliErr::new(
            EXIT_BAD_REQUEST,
            "verify_failed",
            "hypothesis check failed or build coverage incomplete",
        ));
    }
    Ok(())
}

fn cmd_ablate(g: &GlobalOpts, args: &[String], fmt: OutputFormat) -> Result<(), CliErr> {
    let mut metric = MetricId::CombinedDps;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--metric" {
            metric = parse_single_metric(next_val(args, &mut i, "--metric")?)?;
        }
        i += 1;
    }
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
    emit_value(g, fmt, &val, csv)
}

fn cmd_plan(g: &GlobalOpts, args: &[String], fmt: OutputFormat) -> Result<(), CliErr> {
    let kind = args.first().map(String::as_str).unwrap_or("");
    if !matches!(kind, "supports" | "passives" | "bases") {
        return Err(CliErr::new(
            EXIT_BAD_REQUEST,
            "bad_request",
            "usage: pobr plan <supports|passives|bases> --candidates <@file> [--slot <SlotKind>]",
        ));
    }
    let mut cand_spec: Option<String> = None;
    let mut slot: Option<SlotKind> = None;
    let mut metric = MetricId::CombinedDps;
    let mut top_k = 10usize;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--candidates" => cand_spec = Some(next_val(args, &mut i, "--candidates")?.to_owned()),
            "--slot" => {
                let s = next_val(args, &mut i, "--slot")?;
                slot = Some(
                    serde_json::from_value(Value::String(s.to_owned())).map_err(|_| {
                        CliErr::new(
                            EXIT_BAD_REQUEST,
                            "bad_request",
                            format!("unknown slot `{s}`"),
                        )
                    })?,
                );
            }
            "--metric" => metric = parse_single_metric(next_val(args, &mut i, "--metric")?)?,
            "--top" => {
                top_k = next_val(args, &mut i, "--top")?
                    .parse()
                    .map_err(|_| CliErr::new(EXIT_BAD_REQUEST, "bad_request", "invalid --top"))?;
            }
            _ => {}
        }
        i += 1;
    }
    let raw =
        load_payload(cand_spec.as_deref().ok_or_else(|| {
            CliErr::new(EXIT_BAD_REQUEST, "bad_request", "missing --candidates")
        })?)?;
    let sess = load_session(g)?;
    let rep = match kind {
        "supports" => {
            let candidates: Vec<SupportCandidate> = serde_json::from_str(&raw).map_err(|e| {
                CliErr::new(
                    EXIT_DECODE,
                    "decode",
                    format!("invalid candidates json: {e}"),
                )
            })?;
            rank_supports(&sess, &candidates, metric, top_k)
        }
        "passives" => {
            let candidates: Vec<u32> = serde_json::from_str(&raw).map_err(|e| {
                CliErr::new(
                    EXIT_DECODE,
                    "decode",
                    format!("invalid passive candidates json: {e}"),
                )
            })?;
            rank_passives(&sess, &candidates, metric, top_k)
        }
        "bases" => {
            let slot = slot.ok_or_else(|| {
                CliErr::new(
                    EXIT_BAD_REQUEST,
                    "bad_request",
                    "plan bases requires --slot <SlotKind>",
                )
            })?;
            let candidates: Vec<String> = serde_json::from_str(&raw).map_err(|e| {
                CliErr::new(
                    EXIT_DECODE,
                    "decode",
                    format!("invalid base candidates json: {e}"),
                )
            })?;
            rank_base_items(&sess, slot, &candidates, metric, top_k)
        }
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
    emit_value(g, fmt, &val, csv)
}

fn resolve_pack_path(g: &GlobalOpts) -> Option<PathBuf> {
    g.pack
        .clone()
        .or_else(|| env::var("POBR_PACK").ok().map(PathBuf::from))
}

fn cmd_decode_item(g: &GlobalOpts, args: &[String], fmt: OutputFormat) -> Result<(), CliErr> {
    let pack_path = resolve_pack_path(g).ok_or_else(|| {
        CliErr::new(
            EXIT_DATA,
            "data",
            "decode-item requires --pack <game-pack.json> or POBR_PACK",
        )
    })?;
    let bytes = fs::read(pack_path).map_err(|e| CliErr::new(EXIT_DATA, "data", e.to_string()))?;
    let pack = GamePack::from_json_slice(&bytes).map_err(|e| CliErr::new(EXIT_DATA, "data", e))?;

    let mut slot = SlotKind::Unknown;
    let mut text_spec: Option<String> = None;
    let mut locale_pack_paths: Vec<PathBuf> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--slot" => {
                let s = next_val(args, &mut i, "--slot")?;
                slot = serde_json::from_value(Value::String(s.to_owned())).map_err(|_| {
                    CliErr::new(
                        EXIT_BAD_REQUEST,
                        "bad_request",
                        format!("unknown slot `{s}`"),
                    )
                })?;
            }
            "--text" => text_spec = Some(next_val(args, &mut i, "--text")?.to_owned()),
            "--locale-pack" => {
                locale_pack_paths.push(PathBuf::from(next_val(args, &mut i, "--locale-pack")?));
            }
            _ => {}
        }
        i += 1;
    }

    let mut loaded_locales = Vec::with_capacity(locale_pack_paths.len());
    for lp_path in &locale_pack_paths {
        let lp_bytes =
            fs::read(lp_path).map_err(|e| CliErr::new(EXIT_DATA, "data", e.to_string()))?;
        let lp = pobr_core::LocalePack::from_json_slice(&lp_bytes)
            .map_err(|e| CliErr::new(EXIT_DATA, "data", e))?;
        loaded_locales.push(lp);
    }
    let locale_refs: Vec<&pobr_core::LocalePack> = loaded_locales.iter().collect();
    let decoder = ClipboardDecoder::from_pack_with_locales(&pack, &locale_refs)
        .map_err(|e| CliErr::new(EXIT_DATA, "data", e))?;
    let text = load_payload(
        text_spec
            .as_deref()
            .ok_or_else(|| CliErr::new(EXIT_BAD_REQUEST, "bad_request", "missing --text"))?,
    )?;
    let locale = match g.lang.as_deref() {
        Some("zh-CN") => LocaleCode::ZhCn,
        Some("zh-TW") => LocaleCode::ZhTw,
        _ => LocaleCode::En,
    };
    let decoded = decoder
        .decode_block(&text, locale, slot)
        .map_err(|e| CliErr::new(EXIT_DECODE, "decode", e))?;
    let val = serde_json::to_value(&decoded).unwrap();
    let pretty = serde_json::to_string_pretty(&val).unwrap() + "\n";
    emit_value(g, fmt, &val, pretty)
}

fn cmd_decode_code(g: &GlobalOpts, args: &[String], fmt: OutputFormat) -> Result<(), CliErr> {
    let spec = args.first().ok_or_else(|| {
        CliErr::new(
            EXIT_BAD_REQUEST,
            "bad_request",
            "usage: pobr decode-code <code|@file|->",
        )
    })?;
    let raw = load_payload(spec)?;
    let decoded = decode_build_code(&raw).map_err(|e| CliErr::new(EXIT_DECODE, "decode", e))?;
    let val = serde_json::to_value(&decoded).unwrap();
    let kv = render_kv(&[
        ("level", decoded.level.to_string()),
        ("class_name", decoded.class_name.clone()),
        ("passive_nodes", decoded.passive_nodes.len().to_string()),
        ("items", decoded.raw_items.len().to_string()),
    ]);
    emit_value(g, fmt, &val, kv)
}
