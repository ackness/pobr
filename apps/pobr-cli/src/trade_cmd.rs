//! Pure offline `pobr trade` subcommands: `weights`, `score`, and `url`.
//!
//! Zero network calls: computes marginal affix weights, scores offline pasted/piped
//! items against weighted stats, and generates offline Path of Exile 2 trade URLs
//! + query JSON for both equipment slots and gems.

use std::fmt::Write as _;

use pobr_build::api::planner::{PlanRequest, PlanResponse, infer_slot_trade_category};
use pobr_build::planner::load_trade_catalog;
use pobr_build::planner::objective::{BuildVariantEvaluator, VariantEvaluator};
use pobr_build::planner::trade::{
    GemTradeFilter, TradePriceCap, TradeQueryOptions, TradeRealm, WeightedStat, reference_base,
    trade_item_variant,
};
use pobr_gamedata::ResolveOptions;
use serde_json::Value;

use crate::calc_cmd::CalcOverrides;
use crate::error::CliFailure;
use crate::output::{CsvBuilder, OutputFormat, render_kv_csv, render_kv_text};
use crate::planner_fmt::{
    canonical_planner_slot, dps_stat_key, parse_objective, pct_delta, run_plan,
    session_to_typed_calc_request, single_affix_gain_columns, split_raw_items,
};
use crate::runtime::{
    BuildDoc, RuntimeData, apply_limit, fmt_num, fmt_pct, read_text_or_file, summarize_item_text,
};

// ---------------------------------------------------------------------------
// 1. `pobr trade weights` (`TradeWeights`)
// ---------------------------------------------------------------------------

pub struct TradeWeightsOpts {
    pub build_source: String,
    pub slot: String,
    pub category: Option<String>,
    pub item_level: Option<u32>,
    pub objective: Option<String>,
    pub max_evaluations: Option<usize>,
    pub limit: usize,
    pub overrides: CalcOverrides,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn trade_weights(opts: &TradeWeightsOpts, format: OutputFormat) -> Result<String, CliFailure> {
    let slot = canonical_planner_slot(&opts.slot)?;
    if opts.max_evaluations == Some(0) {
        return Err(CliFailure::bad_request("--max-evaluations must be >= 1"));
    }
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;
    let calc_req = session_to_typed_calc_request(&session, &opts.overrides, &rt)?;
    let objective = parse_objective(opts.objective.as_deref())?;

    let plan_req = PlanRequest::TradeWeights {
        request: calc_req,
        slot,
        category: opts.category.clone(),
        item_level: opts.item_level,
        objective: Some(objective.clone()),
        objective_preset: None,
        max_evaluations: opts.max_evaluations,
        catalog: None,
    };
    let resp = run_plan(&rt, &plan_req)?;
    if format.is_json() {
        return format.format_json(&resp);
    }
    let PlanResponse::TradeWeights(res) = resp else {
        return Err(CliFailure::internal("unexpected plan response kind"));
    };

    let rows = apply_limit(res.weighted, opts.limit);

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv =
                CsvBuilder::new(&["rank", "stat_id", "affix", "weight", "dps_pct", "ehp_pct"]);
            for (i, row) in rows.iter().enumerate() {
                let (dps_col, ehp_col) = single_affix_gain_columns(&objective, row.gain_percent);
                csv.row([
                    &(i + 1).to_string(),
                    row.weighted.template.id.as_str(),
                    row.weighted.template.line.as_str(),
                    &fmt_num(row.weighted.weight),
                    dps_col.as_str(),
                    ehp_col.as_str(),
                ]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            let _ = writeln!(
                s,
                "minimum_weight: {} (evaluated={} limited={})",
                fmt_num(res.minimum_weight),
                res.evaluated,
                res.limited,
            );
            if let Some(cur) = &res.current_item_score {
                let _ = writeln!(
                    s,
                    "current_item_score: {} ({}/{} lines matched)",
                    fmt_num(cur.score),
                    cur.matched_lines,
                    cur.total_lines
                );
            }
            for (i, row) in rows.iter().enumerate() {
                let _ = writeln!(
                    s,
                    "  #{:<2} [w={}] ({}) {} ({})",
                    i + 1,
                    fmt_num(row.weighted.weight),
                    fmt_pct(row.gain_percent),
                    row.weighted.template.line,
                    row.weighted.template.id,
                );
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

// ---------------------------------------------------------------------------
// 2. `pobr trade score` (`ScoreTradeItems`)
// ---------------------------------------------------------------------------

pub struct TradeScoreOpts {
    pub build_source: Option<String>,
    pub slot: Option<String>,
    pub items_file_or_dash: String,
    pub weights_file: Option<String>,
    pub category: Option<String>,
    pub item_level: Option<u32>,
    pub objective: Option<String>,
    pub limit: usize,
    pub overrides: CalcOverrides,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

fn parse_weights_json_with_meta(raw: &str) -> Result<(Vec<WeightedStat>, Option<f64>), CliFailure> {
    let val: Value = serde_json::from_str(raw.trim())
        .map_err(|e| CliFailure::bad_request(format!("invalid weights JSON: {e}")))?;
    let (arr, min_weight) = match val {
        Value::Array(items) => (Value::Array(items), None),
        Value::Object(mut obj) => {
            let min_w = obj
                .get("minimum_weight")
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite());
            let weighted = obj.remove("weighted").ok_or_else(|| {
                CliFailure::bad_request(
                    "weights JSON object must contain a `weighted` array (from `pobr trade weights --json`)",
                )
            })?;
            (weighted, min_w)
        }
        _ => {
            return Err(CliFailure::bad_request(
                "weights JSON must be an array of WeightedStat or a `trade weights --json` output",
            ));
        }
    };
    let parsed: Vec<WeightedStat> = serde_json::from_value(arr)
        .map_err(|e| CliFailure::bad_request(format!("invalid weighted stat entries: {e}")))?;
    Ok((parsed, min_weight))
}

fn equipped_slot_text(
    session: &crate::session::SavedSession,
    slot: &str,
    rt: &RuntimeData,
) -> String {
    if let Some(rest) = slot.strip_prefix("Jewel@")
        && let Ok(node_id) = rest.parse::<u32>()
    {
        return session
            .state
            .jewels
            .iter()
            .find(|j| j.socket_node == node_id)
            .map(|j| rt.localize_input(&j.text))
            .unwrap_or_default();
    }
    if let Some(flask) = session
        .state
        .flasks
        .iter()
        .find(|f| f.slot.eq_ignore_ascii_case(slot))
    {
        return rt.localize_input(&flask.text);
    }
    session
        .state
        .items
        .iter()
        .chain(&session.state.limbs)
        .chain(session.state.squire_items.iter().flatten())
        .chain(session.state.equipment_jewels.iter().flatten())
        .find(|i| i.slot.eq_ignore_ascii_case(slot))
        .map(|i| rt.localize_input(&i.text))
        .unwrap_or_default()
}

fn parse_item_texts(raw: &str) -> Result<Vec<String>, CliFailure> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CliFailure::bad_request("items input is empty"));
    }
    if trimmed.starts_with('[') || trimmed.starts_with('{') {
        let val: Value = serde_json::from_str(trimmed)
            .map_err(|e| CliFailure::bad_request(format!("invalid items JSON: {e}")))?;
        let arr = match val {
            Value::Array(items) => items,
            Value::Object(mut obj) => {
                if let Some(Value::Array(items)) = obj.remove("items") {
                    items
                } else {
                    vec![Value::Object(obj)]
                }
            }
            _ => {
                return Err(CliFailure::bad_request(
                    "items JSON must be an array of item texts or `{text}` objects",
                ));
            }
        };
        let mut texts = Vec::with_capacity(arr.len());
        for (idx, entry) in arr.into_iter().enumerate() {
            match entry {
                Value::String(s) if !s.trim().is_empty() => texts.push(s),
                Value::Object(obj) => {
                    let Some(t) = obj
                        .get("text")
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                    else {
                        return Err(CliFailure::bad_request(format!(
                            "items JSON entry #{idx} object must contain a non-empty string `text`"
                        )));
                    };
                    texts.push(t.to_string());
                }
                _ => {
                    return Err(CliFailure::bad_request(format!(
                        "items JSON entry #{idx} must be a non-empty string or `{{text}}` object"
                    )));
                }
            }
        }
        if texts.is_empty() {
            return Err(CliFailure::bad_request(
                "no item texts found in items JSON input",
            ));
        }
        return Ok(texts);
    }
    let items = split_raw_items(trimmed);
    if items.is_empty() {
        return Err(CliFailure::bad_request("no item texts found in input"));
    }
    Ok(items)
}

pub fn trade_score(opts: &TradeScoreOpts, format: OutputFormat) -> Result<String, CliFailure> {
    let raw_items = read_text_or_file(Some(opts.items_file_or_dash.as_str()), None)?;
    let items = parse_item_texts(&raw_items)?;
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;

    let canonical_slot = opts
        .slot
        .as_deref()
        .map(canonical_planner_slot)
        .transpose()?;

    let mut typed_calc_req = None;
    let weighted: Vec<WeightedStat> = if let Some(weights_path) = &opts.weights_file {
        let raw_w = read_text_or_file(Some(weights_path.as_str()), None)?;
        if canonical_slot.is_some()
            && let Some(build_src) = opts.build_source.as_deref()
        {
            let session = BuildDoc::load_readonly(build_src, Some(&rt))?;
            typed_calc_req = Some(session_to_typed_calc_request(
                &session,
                &opts.overrides,
                &rt,
            )?);
        }
        parse_weights_json_with_meta(&raw_w)?.0
    } else {
        let build_src = opts.build_source.as_deref().ok_or_else(|| {
            CliFailure::bad_request(
                "pass `-b <BUILD>` with `--slot <SLOT>` or supply `--weights <FILE>`",
            )
        })?;
        let slot = canonical_slot.clone().ok_or_else(|| {
            CliFailure::bad_request(
                "`pobr trade score` requires `--slot <SLOT>` when computing weights from a build",
            )
        })?;
        let session = BuildDoc::load_readonly(build_src, Some(&rt))?;
        let calc_req = session_to_typed_calc_request(&session, &opts.overrides, &rt)?;
        let objective = parse_objective(opts.objective.as_deref())?;
        let weights_resp = run_plan(
            &rt,
            &PlanRequest::TradeWeights {
                request: calc_req.clone(),
                slot,
                category: opts.category.clone(),
                item_level: opts.item_level,
                objective: Some(objective),
                objective_preset: None,
                max_evaluations: None,
                catalog: None,
            },
        )?;
        typed_calc_req = Some(calc_req);
        match weights_resp {
            PlanResponse::TradeWeights(w) => {
                w.weighted.into_iter().map(|entry| entry.weighted).collect()
            }
            _ => return Err(CliFailure::internal("unexpected plan response kind")),
        }
    };

    let resp = run_plan(
        &rt,
        &PlanRequest::ScoreTradeItems {
            items: items.clone(),
            weighted,
            templates: None,
            catalog: None,
        },
    )?;
    if format.is_json() {
        return format.format_json(&resp);
    }
    let PlanResponse::ScoreTradeItems { scores } = resp else {
        return Err(CliFailure::internal("unexpected plan response kind"));
    };

    let mut ranked: Vec<(usize, &String, &pobr_build::planner::trade::EquipmentScore)> = items
        .iter()
        .zip(&scores)
        .enumerate()
        .map(|(i, (text, sc))| (i, text, sc))
        .collect();
    ranked.sort_by(|a, b| b.2.score.total_cmp(&a.2.score).then_with(|| a.0.cmp(&b.0)));
    ranked = apply_limit(ranked, opts.limit);

    // When a build + slot is available, batch-evaluate the ranked items in memory for real dps_pct / ehp_pct.
    let mut deltas: Vec<(Option<f64>, Option<f64>)> = vec![(None, None); ranked.len()];
    if let (Some(calc_req), Some(slot)) = (typed_calc_req.as_ref(), canonical_slot.as_deref())
        && !ranked.is_empty()
    {
        let variants: Vec<_> = ranked
            .iter()
            .map(|(_, text, _)| trade_item_variant(calc_req, slot, text))
            .collect();
        let mut evaluator = BuildVariantEvaluator::new(&rt.data, |text| rt.localize_input(text));
        let batch = evaluator
            .evaluate(
                calc_req,
                &variants,
                &["TotalDPS", "MainMinionDPS", "TotalEHP"],
            )
            .map_err(CliFailure::from)?;
        let dps_key = dps_stat_key(&batch.baseline);
        let base_dps = batch.baseline.get(dps_key).copied().unwrap_or(0.0);
        let base_ehp = batch.baseline.get("TotalEHP").copied().unwrap_or(0.0);
        for row in batch.results {
            if row.index < deltas.len() && row.error.is_none() {
                let dp = row
                    .stats
                    .get(dps_key)
                    .copied()
                    .map(|n| pct_delta(n, base_dps));
                let ep = row
                    .stats
                    .get("TotalEHP")
                    .copied()
                    .map(|n| pct_delta(n, base_ehp));
                deltas[row.index] = (dp, ep);
            }
        }
    }

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["rank", "name", "base", "score", "dps_pct", "ehp_pct"]);
            for (rank_idx, ((_, text, sc), (dp, ep))) in ranked.iter().zip(&deltas).enumerate() {
                let (_, name, base, _, _) = summarize_item_text(text);
                let display_name = if name.is_empty() { &base } else { &name };
                csv.row([
                    &(rank_idx + 1).to_string(),
                    display_name.as_str(),
                    base.as_str(),
                    &fmt_num(sc.score),
                    &dp.map(fmt_num).unwrap_or_default(),
                    &ep.map(fmt_num).unwrap_or_default(),
                ]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            for (rank_idx, ((_, text, sc), (dp, ep))) in ranked.iter().zip(&deltas).enumerate() {
                let (_, name, base, _, _) = summarize_item_text(text);
                let title = if name.is_empty() {
                    base
                } else {
                    format!("{name} ({base})")
                };
                let _ = writeln!(
                    s,
                    "  #{:<2} {} score={} dps={} ehp={} ({}/{} lines)",
                    rank_idx + 1,
                    title,
                    fmt_num(sc.score),
                    dp.map(fmt_pct).unwrap_or_else(|| "-".into()),
                    ep.map(fmt_pct).unwrap_or_else(|| "-".into()),
                    sc.matched_lines,
                    sc.total_lines,
                );
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

// ---------------------------------------------------------------------------
// 3. `pobr trade url` (`BuildTradeUrl` + `--gem` `BuildGemTradeUrl`)
// ---------------------------------------------------------------------------

pub struct TradeUrlOpts {
    pub build_source: Option<String>,
    pub slot: Option<String>,
    pub gem: Option<String>,
    pub gem_level: u32,
    pub gem_quality: u32,
    pub realm: String,
    pub league: Option<String>,
    pub weights_file: Option<String>,
    pub category: Option<String>,
    pub item_level: Option<u32>,
    pub min_weight: Option<f64>,
    pub max_level: Option<u32>,
    pub max_price: Option<f64>,
    pub currency: Option<String>,
    /// Listing availability (`securable` default for instant buyout, `online`, or `any`).
    pub status: Option<String>,
    pub include_unique: bool,
    pub objective: Option<String>,
    pub overrides: CalcOverrides,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

fn parse_realm(raw: &str) -> Result<TradeRealm, CliFailure> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "intl" | "international" | "global" | "ggg" => Ok(TradeRealm::Intl),
        "tw" | "taiwan" | "garena" => Ok(TradeRealm::Tw),
        "cn" | "china" | "tencent" | "qq" => Ok(TradeRealm::Cn),
        other => Err(CliFailure::bad_request(format!(
            "unknown --realm {other:?}; expected `intl`, `tw`, or `cn`"
        ))),
    }
}

fn resolve_trade_status(raw: Option<&str>) -> Result<String, CliFailure> {
    let s = raw.unwrap_or("securable").trim().to_ascii_lowercase();
    match s.as_str() {
        "securable" | "online" | "any" => Ok(s),
        other => Err(CliFailure::bad_request(format!(
            "unknown --status {other:?}; expected `securable`, `online`, or `any`"
        ))),
    }
}

pub fn trade_url(opts: &TradeUrlOpts, format: OutputFormat) -> Result<String, CliFailure> {
    let realm = parse_realm(&opts.realm)?;
    let status = resolve_trade_status(opts.status.as_deref())?;
    let league = opts
        .league
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| realm.default_league().to_string());
    if let Some(p) = opts.max_price
        && (!p.is_finite() || p <= 0.0)
    {
        return Err(CliFailure::bad_request(format!(
            "--max-price must be a finite positive number, got {p}"
        )));
    }
    if let Some(w) = opts.min_weight
        && (!w.is_finite() || w < 0.0)
    {
        return Err(CliFailure::bad_request(format!(
            "--min-weight must be a finite non-negative number, got {w}"
        )));
    }
    let price = opts.max_price.map(|max| TradePriceCap {
        max,
        currency: opts.currency.clone(),
    });

    // Gem trade URL mode (`--gem <NAME>`)
    if let Some(gem_name) = &opts.gem {
        let trimmed_gem = gem_name.trim();
        if trimmed_gem.is_empty() {
            return Err(CliFailure::bad_request("--gem must not be empty"));
        }
        let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
        let category = opts
            .category
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "gem".to_string());
        let resp = run_plan(
            &rt,
            &PlanRequest::BuildGemTradeUrl {
                league: league.clone(),
                gem: GemTradeFilter {
                    name: trimmed_gem.to_string(),
                    level: opts.gem_level,
                    quality: opts.gem_quality,
                },
                options: TradeQueryOptions {
                    category: category.clone(),
                    realm,
                    price,
                    minimum_weight: None,
                    max_level: opts.max_level,
                    include_unique: opts.include_unique,
                    required_stats: Vec::new(),
                    status: Some(status.clone()),
                },
            },
        )?;
        if format.is_json() {
            return format.format_json(&resp);
        }
        let PlanResponse::BuildGemTradeUrl { url } = resp else {
            return Err(CliFailure::internal("unexpected plan response kind"));
        };
        let kv = vec![
            ("realm", opts.realm.to_ascii_lowercase()),
            ("league", league),
            (
                "gem",
                format!(
                    "{} (Lv{}/Q{}%)",
                    trimmed_gem, opts.gem_level, opts.gem_quality
                ),
            ),
            ("url", url),
        ];
        return match format {
            OutputFormat::Csv => Ok(render_kv_csv(kv)),
            OutputFormat::Auto | OutputFormat::Text => Ok(render_kv_text(kv)),
            OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
        };
    }

    // Equipment slot trade URL mode (`--slot <SLOT>`)
    let slot_raw = opts.slot.as_deref().ok_or_else(|| {
        CliFailure::bad_request("pass either `--slot <SLOT>` or `--gem <NAME>` to `pobr trade url`")
    })?;
    let slot = canonical_planner_slot(slot_raw)?;
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;

    let (weighted, inferred_min_weight, inferred_category, inferred_max_level) =
        if let Some(weights_path) = &opts.weights_file {
            let raw_w = read_text_or_file(Some(weights_path.as_str()), None)?;
            let (weighted, saved_min_weight) = parse_weights_json_with_meta(&raw_w)?;
            let catalog = load_trade_catalog(&rt.data, Some(&rt.game), None)?;
            let (equipped_text, char_level) = if let Some(build_src) = opts.build_source.as_deref()
            {
                let session = BuildDoc::load_readonly(build_src, Some(&rt))?;
                (
                    equipped_slot_text(&session, &slot, &rt),
                    Some(session.state.character.level),
                )
            } else {
                (String::new(), None)
            };
            let cat = opts.category.clone().or_else(|| {
                let fallback_cat = infer_slot_trade_category(&rt.data, &catalog, &equipped_text);
                reference_base(
                    &catalog,
                    &slot,
                    &equipped_text,
                    fallback_cat,
                    char_level.unwrap_or(80),
                    None,
                )
                .map(|b| b.category.clone())
            });
            (weighted, saved_min_weight, cat, char_level)
        } else {
            let build_src = opts.build_source.as_deref().ok_or_else(|| {
                CliFailure::bad_request(
                    "pass `-b <BUILD>` (or `--weights <FILE>`) with `--slot <SLOT>`",
                )
            })?;
            let session = BuildDoc::load_readonly(build_src, Some(&rt))?;
            let calc_req = session_to_typed_calc_request(&session, &opts.overrides, &rt)?;
            let char_level = session.state.character.level;
            let objective = parse_objective(opts.objective.as_deref())?;
            let weights_resp = run_plan(
                &rt,
                &PlanRequest::TradeWeights {
                    request: calc_req,
                    slot: slot.clone(),
                    category: opts.category.clone(),
                    item_level: opts.item_level,
                    objective: Some(objective),
                    objective_preset: None,
                    max_evaluations: None,
                    catalog: None,
                },
            )?;
            let PlanResponse::TradeWeights(w) = weights_resp else {
                return Err(CliFailure::internal("unexpected plan response kind"));
            };
            let catalog = load_trade_catalog(&rt.data, Some(&rt.game), None)?;
            let equipped_text = equipped_slot_text(&session, &slot, &rt);
            let cat = opts.category.clone().or_else(|| {
                let fallback_cat = infer_slot_trade_category(&rt.data, &catalog, &equipped_text);
                reference_base(
                    &catalog,
                    &slot,
                    &equipped_text,
                    fallback_cat,
                    char_level,
                    None,
                )
                .map(|b| b.category.clone())
            });
            let weighted: Vec<WeightedStat> =
                w.weighted.into_iter().map(|entry| entry.weighted).collect();
            (weighted, Some(w.minimum_weight), cat, Some(char_level))
        };

    let category = inferred_category.ok_or_else(|| {
        CliFailure::bad_request(format!(
            "unable to infer trade category for slot {slot}; pass `--category <CAT>`"
        ))
        .with_slot(&slot)
    })?;

    let resp = run_plan(
        &rt,
        &PlanRequest::BuildTradeUrl {
            league: league.clone(),
            weighted,
            options: TradeQueryOptions {
                category: category.clone(),
                realm,
                price,
                minimum_weight: opts.min_weight.or(inferred_min_weight),
                max_level: opts.max_level.or(inferred_max_level),
                include_unique: opts.include_unique,
                required_stats: Vec::new(),
                status: Some(status),
            },
        },
    )?;
    if format.is_json() {
        return format.format_json(&resp);
    }
    let PlanResponse::BuildTradeUrl { url, .. } = resp else {
        return Err(CliFailure::internal("unexpected plan response kind"));
    };

    let kv = vec![
        ("realm", opts.realm.to_ascii_lowercase()),
        ("league", league),
        ("slot", slot),
        ("category", category),
        ("url", url),
    ];
    match format {
        OutputFormat::Csv => Ok(render_kv_csv(kv)),
        OutputFormat::Auto | OutputFormat::Text => Ok(render_kv_text(kv)),
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}
