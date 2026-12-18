//! `pobr optimize` subcommands: `variants` (`optimizeVariantsJson`).

use std::fmt::Write as _;
use std::rc::Rc;

use pobr_build::api::analysis;
use pobr_gamedata::ResolveOptions;
use serde_json::{Value, json};

use crate::calc_cmd::{CalcOverrides, session_to_calc_request};
use crate::error::CliFailure;
use crate::output::{CsvBuilder, OutputFormat};
use crate::runtime::{BuildDoc, RuntimeData, apply_limit, fmt_num, fmt_pct, read_text_or_file};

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
            let dps_pct = if base_dps.abs() > f64::EPSILON {
                ((dps - base_dps) / base_dps) * 100.0
            } else {
                0.0
            };
            let ehp_pct = if base_ehp.abs() > f64::EPSILON {
                ((ehp - base_ehp) / base_ehp) * 100.0
            } else {
                0.0
            };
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
    rows.sort_by(|a, b| {
        let primary = match sort_key.as_str() {
            "ehp" | "totalehp" => b.ehp.total_cmp(&a.ehp),
            "life" => b.life.total_cmp(&a.life),
            "es" | "energyshield" => b.es.total_cmp(&a.es),
            _ => b.dps.total_cmp(&a.dps),
        };
        primary.then(a.label.cmp(&b.label))
    });
    rows = apply_limit(rows, opts.limit);

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&[
                "rank", "label", "dps", "dps_pct", "ehp", "ehp_pct", "life", "es",
            ]);
            for (idx, r) in rows.iter().enumerate() {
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
