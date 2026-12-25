//! Zero-cookie international PoE2 Trade2 live commands:
//! - `pobr trade live-search`: execute a `securable` (instant buyout) Trade2 query
//!   and fetch structured listings + reconstructed item text.
//! - `pobr trade live-upgrades`: compute build marginal weights, search public
//!   `securable` listings under `--max-price`, reconstruct each item, and evaluate
//!   EVERY listing directly inside PoBR's Rust engine for exact DPS/EHP/Life deltas!
//! - `pobr trade price-check`: parse a pasted item, query comparable `securable`
//!   listings, and compute price floor/median/IQR + outlier check.
//!
//! Strictly zero cookies, HTTPS-only in production, hard-blocked under `--offline`
//! (exit code 5), and immediate termination on HTTP 403/429 without retry.

use std::fmt::Write as _;

use pobr_build::api::planner::{PlanRequest, PlanResponse, infer_slot_trade_category};
use pobr_build::api::request::SlotItemInput;
use pobr_build::planner::load_trade_catalog;
use pobr_build::planner::trade::{TradePriceCap, TradeQueryOptions, TradeRealm, reference_base};
use pobr_data::item::ItemRarity;
use pobr_gamedata::ResolveOptions;
use pobr_rules::ingest::item_text::{parse_item_text, parse_pob_xml_item};
use serde::Serialize;
use serde_json::{Value, json};

use crate::calc_cmd::CalcOverrides;
use crate::error::CliFailure;
use crate::live_net::{LiveEndpoints, MAX_LIVE_JSON_BYTES, live_get, live_post_json, pct_encode};
use crate::output::{CsvBuilder, OutputFormat};
use crate::planner_fmt::{
    canonical_planner_slot, parse_objective, run_plan, session_to_typed_calc_request,
};
use crate::runtime::{BuildDoc, RuntimeData, fmt_num, fmt_pct, read_text_or_file};

const TRADE_TTL_SECS: u64 = 60;
const GGG_FETCH_BATCH_CAP: usize = 10;
const INSTANT_BUYOUT_STATUS: &str = "securable";

/// Enforces PoBR's live public Trade2 instant-buyout-only (`securable`) policy.
fn enforce_securable_status(status: &str) -> Result<(), CliFailure> {
    if !status.trim().eq_ignore_ascii_case(INSTANT_BUYOUT_STATUS) {
        return Err(CliFailure::bad_request(format!(
            "live Trade2 queries only allow instant-buyout status `{INSTANT_BUYOUT_STATUS}`, got {status:?}"
        ))
        .with_hint(
            "Use `--status securable` for live queries, or offline `pobr trade url --status <online|any>` for a browser link.",
        ));
    }
    Ok(())
}

/// Reconstructs PoBR/PoB clipboard item text from a single GGG `/api/trade2/fetch`
/// listing `item` JSON object so PoBR's Rust engine can equip and calculate it directly.
pub fn trade_item_json_to_text(item: &Value) -> String {
    let frame = item.get("frameType").and_then(Value::as_u64).unwrap_or(2);
    let rarity = match frame {
        0 => "NORMAL",
        1 => "MAGIC",
        2 => "RARE",
        3 => "UNIQUE",
        9 => "RELIC",
        _ => "RARE",
    };
    let mut lines = Vec::new();
    lines.push(format!("Rarity: {rarity}"));
    let name = item
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let base = item
        .get("baseType")
        .or_else(|| item.get("typeLine"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if !name.is_empty() {
        lines.push(name.to_string());
    }
    if !base.is_empty() {
        lines.push(base.to_string());
    }
    if let Some(ilvl) = item.get("ilvl").and_then(Value::as_u64) {
        lines.push(format!("Item Level: {ilvl}"));
    }
    if let Some(props) = item.get("properties").and_then(Value::as_array) {
        for p in props {
            let pname = p.get("name").and_then(Value::as_str).unwrap_or("");
            let first_val = p
                .get("values")
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .and_then(Value::as_array)
                .and_then(|pair| pair.first())
                .and_then(Value::as_str)
                .unwrap_or("");
            if !pname.is_empty() && !first_val.is_empty() {
                if pname == "Quality" {
                    let clean = first_val.trim_start_matches('+').trim_end_matches('%');
                    lines.push(format!("Quality: {clean}"));
                } else {
                    lines.push(format!("{pname}: {first_val}"));
                }
            }
        }
    }
    if let Some(sockets) = item.get("sockets").and_then(Value::as_array)
        && !sockets.is_empty()
    {
        let s = vec!["S"; sockets.len()].join(" ");
        lines.push(format!("Sockets: {s}"));
    }

    let str_list = |key: &str| -> Vec<String> {
        item.get(key)
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    };
    let runes = str_list("runeMods");
    let enchants = str_list("enchantMods");
    let implicits = str_list("implicitMods");
    let fractured = str_list("fracturedMods");
    let explicits = str_list("explicitMods");
    let crafted = str_list("craftedMods");
    let desecrated = str_list("desecratedMods");

    let header_mod_count = runes.len() + enchants.len() + implicits.len();
    lines.push(format!("Implicits: {header_mod_count}"));
    for r in runes {
        lines.push(format!("{{rune}}{r}"));
    }
    for e in enchants {
        lines.push(format!("{{enchant}}{e}"));
    }
    for imp in implicits {
        lines.push(imp);
    }
    for f in fractured {
        lines.push(format!("{{fractured}}{f}"));
    }
    for ex in explicits {
        lines.push(ex);
    }
    for cr in crafted {
        lines.push(format!("{{crafted}}{cr}"));
    }
    for des in desecrated {
        lines.push(format!("{{desecrated}}{des}"));
    }
    if item.get("corrupted").and_then(Value::as_bool) == Some(true) {
        lines.push("Corrupted".to_string());
    }
    if item.get("duplicated").and_then(Value::as_bool) == Some(true) {
        lines.push("Mirrored".to_string());
    }
    if item.get("sanctified").and_then(Value::as_bool) == Some(true) {
        lines.push("Sanctified".to_string());
    }
    lines.join("\n")
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveListing {
    pub listing_id: String,
    pub item_name: String,
    pub base_type: String,
    pub ilvl: Option<u64>,
    pub price_amount: Option<f64>,
    pub price_currency: Option<String>,
    pub buyout_type: Option<String>,
    pub item_text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveSearchReport {
    pub league: String,
    pub status_filter: String,
    pub query_id: String,
    pub trade_url: String,
    pub total_matches: u64,
    pub fetched_count: usize,
    pub fetched_at: u64,
    pub cached: bool,
    pub listings: Vec<LiveListing>,
}

fn execute_trade2_search(
    league: &str,
    query_payload: &Value,
    top: usize,
    offline: bool,
    no_cache: bool,
    endpoints: &LiveEndpoints,
) -> Result<LiveSearchReport, CliFailure> {
    let mut enforced_payload = query_payload.clone();
    let Some(query_obj) = enforced_payload
        .get_mut("query")
        .and_then(Value::as_object_mut)
    else {
        return Err(CliFailure::bad_request(
            "Trade2 query JSON must contain a top-level `query` object",
        ));
    };
    query_obj.insert(
        "status".to_string(),
        json!({ "option": INSTANT_BUYOUT_STATUS }),
    );
    let base = endpoints.trade2_base.trim_end_matches('/');
    let enc_league = pct_encode(league);
    let search_url = format!("{base}/api/trade2/search/poe2/{enc_league}");
    let body_str = serde_json::to_string(&enforced_payload)?;

    let search_resp = live_post_json(
        &search_url,
        &body_str,
        offline,
        TRADE_TTL_SECS,
        no_cache,
        MAX_LIVE_JSON_BYTES,
        endpoints.allow_insecure_loopback,
        "trade2-search",
    )?;
    let search_val: Value = serde_json::from_str(&search_resp.body)
        .map_err(|e| CliFailure::network_error(format!("trade2 search JSON parse: {e}")))?;
    let query_id = search_val
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let total_matches = search_val.get("total").and_then(Value::as_u64).unwrap_or(0);
    let ids: Vec<String> = search_val
        .get("result")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .take(top.clamp(1, GGG_FETCH_BATCH_CAP))
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default();

    let mut listings = Vec::new();
    let mut fetched_at = search_resp.fetched_at;
    let mut cached = search_resp.cached;
    if !ids.is_empty() {
        let fetch_url = format!(
            "{base}/api/trade2/fetch/{}?query={}&realm=poe2",
            ids.join(","),
            pct_encode(&query_id)
        );
        let fetch_resp = live_get(
            &fetch_url,
            offline,
            TRADE_TTL_SECS,
            no_cache,
            MAX_LIVE_JSON_BYTES,
            endpoints.allow_insecure_loopback,
            "trade2-fetch",
        )?;
        fetched_at = fetch_resp.fetched_at;
        cached = cached && fetch_resp.cached;
        let fetch_val: Value = serde_json::from_str(&fetch_resp.body)
            .map_err(|e| CliFailure::network_error(format!("trade2 fetch JSON parse: {e}")))?;
        if let Some(results) = fetch_val.get("result").and_then(Value::as_array) {
            for entry in results {
                let listing_id = entry
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let price = entry.get("listing").and_then(|l| l.get("price"));
                let price_amount = price.and_then(|p| p.get("amount")).and_then(Value::as_f64);
                let price_currency = price
                    .and_then(|p| p.get("currency"))
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                let buyout_type = price
                    .and_then(|p| p.get("type"))
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                let item = entry.get("item").unwrap_or(&Value::Null);
                let item_name = item
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let base_type = item
                    .get("baseType")
                    .or_else(|| item.get("typeLine"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let ilvl = item.get("ilvl").and_then(Value::as_u64);
                let item_text = trade_item_json_to_text(item);
                listings.push(LiveListing {
                    listing_id,
                    item_name,
                    base_type,
                    ilvl,
                    price_amount,
                    price_currency,
                    buyout_type,
                    item_text,
                });
            }
        }
    }

    let status_filter = query_payload
        .pointer("/query/status/option")
        .and_then(Value::as_str)
        .unwrap_or("securable")
        .to_string();

    Ok(LiveSearchReport {
        league: league.to_string(),
        status_filter,
        trade_url: format!("{base}/trade2/search/poe2/{enc_league}/{query_id}"),
        query_id,
        total_matches,
        fetched_count: listings.len(),
        fetched_at,
        cached,
        listings,
    })
}

pub struct TradeLiveSearchOpts {
    pub query_file_or_dash: String,
    pub league: String,
    pub status: String,
    pub top: usize,
    pub offline: bool,
    pub no_cache: bool,
    pub endpoints: LiveEndpoints,
}

pub fn run_trade_live_search(
    opts: &TradeLiveSearchOpts,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    crate::debug_cmd::ensure_online(opts.offline)?;
    enforce_securable_status(&opts.status)?;
    let raw = read_text_or_file(Some(&opts.query_file_or_dash), None)?;
    let payload: Value = serde_json::from_str(raw.trim())
        .map_err(|e| CliFailure::bad_request(format!("invalid Trade2 query JSON: {e}")))?;
    if let Some(opt) = payload
        .get("query")
        .and_then(|q| q.get("status"))
        .and_then(|s| s.get("option"))
        .and_then(Value::as_str)
    {
        enforce_securable_status(opt)?;
    }
    let report = execute_trade2_search(
        &opts.league,
        &payload,
        opts.top,
        opts.offline,
        opts.no_cache,
        &opts.endpoints,
    )?;
    if format.is_json() {
        return format.format_json(&report);
    }
    if format.is_csv() {
        let mut csv = CsvBuilder::new(&["listing_id", "name", "base", "ilvl", "price", "currency"]);
        for l in &report.listings {
            csv.row([
                l.listing_id.as_str(),
                l.item_name.as_str(),
                l.base_type.as_str(),
                &l.ilvl.map(|v| v.to_string()).unwrap_or_default(),
                &l.price_amount.map(fmt_num).unwrap_or_default(),
                l.price_currency.as_deref().unwrap_or(""),
            ]);
        }
        return Ok(csv.finish());
    }
    let mut out = String::new();
    let _ = writeln!(
        out,
        "trade2 live-search (league={}, status={}, total={}, fetched={}):\n  url: {}",
        report.league,
        report.status_filter,
        report.total_matches,
        report.fetched_count,
        report.trade_url
    );
    for (i, l) in report.listings.iter().enumerate() {
        let label = if l.item_name.is_empty() {
            l.base_type.clone()
        } else {
            format!("{} ({})", l.item_name, l.base_type)
        };
        let _ = writeln!(
            out,
            "  #{:<2} {:<36} {} {}",
            i + 1,
            label,
            l.price_amount
                .map(fmt_num)
                .unwrap_or_else(|| "?".to_string()),
            l.price_currency.as_deref().unwrap_or("")
        );
    }
    Ok(out)
}

pub struct TradeLiveUpgradesOpts {
    pub build_source: String,
    pub slot: String,
    pub league: String,
    pub status: String,
    pub max_price: Option<f64>,
    pub currency: String,
    pub objective: Option<String>,
    pub top: usize,
    pub offline: bool,
    pub no_cache: bool,
    pub endpoints: LiveEndpoints,
    pub overrides: CalcOverrides,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EvaluatedUpgradeListing {
    pub rank: usize,
    pub listing_id: String,
    pub item_name: String,
    pub base_type: String,
    pub price_amount: Option<f64>,
    pub price_currency: Option<String>,
    pub dps_delta_pct: f64,
    pub ehp_delta_pct: f64,
    pub life_delta: f64,
    pub price_per_1pct_dps: Option<f64>,
    pub item_text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TradeLiveUpgradesReport {
    pub slot: String,
    pub league: String,
    pub status_filter: String,
    pub trade_url: String,
    pub total_market_matches: u64,
    pub evaluated_in_engine: usize,
    pub fetched_at: u64,
    pub cached: bool,
    pub picks: Vec<EvaluatedUpgradeListing>,
}

fn calc_stats_for_session(
    session: &crate::session::SavedSession,
    overrides: &CalcOverrides,
    rt: &RuntimeData,
) -> Result<(f64, f64, f64), CliFailure> {
    let mut req = crate::calc_cmd::session_to_calc_request(session, overrides, rt)?;
    if let Some(obj) = req.as_object_mut() {
        obj.insert("breakdowns".into(), json!([]));
    }
    let raw = pobr_build::api::calculate::calculate_build_json(
        &req.to_string(),
        || Ok(std::rc::Rc::clone(&rt.data)),
        || Ok(std::rc::Rc::clone(&rt.game)),
        env!("CARGO_PKG_VERSION"),
        |t| rt.localize_input(t),
    )?;
    let val: Value = serde_json::from_str(&raw)?;
    let mut total_dps = 0.0;
    let mut comb_dps = 0.0;
    let mut ehp = 0.0;
    let mut life = 0.0;
    if let Some(stats) = val.get("stats").and_then(Value::as_array) {
        for st in stats {
            let id = st.get("id").and_then(Value::as_str).unwrap_or("");
            let v = st.get("value").and_then(Value::as_f64).unwrap_or(0.0);
            match id {
                "TotalDPS" => total_dps = v,
                "CombinedDPS" => comb_dps = v,
                "TotalEHP" => ehp = v,
                "Life" => life = v,
                _ => {}
            }
        }
    }
    let full = val
        .get("full_dps")
        .and_then(|f| f.get("dps"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let dps = if full > 0.0 {
        full
    } else if comb_dps > 0.0 {
        comb_dps
    } else {
        total_dps
    };
    Ok((dps, ehp, life))
}

pub fn run_trade_live_upgrades(
    opts: &TradeLiveUpgradesOpts,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    crate::debug_cmd::ensure_online(opts.offline)?;
    enforce_securable_status(&opts.status)?;
    let slot = canonical_planner_slot(&opts.slot)?;
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;
    let calc_req = session_to_typed_calc_request(&session, &opts.overrides, &rt)?;
    let objective = parse_objective(opts.objective.as_deref())?;

    // 1. Compute marginal affix weights in-engine.
    let weights_resp = run_plan(
        &rt,
        &PlanRequest::TradeWeights {
            request: calc_req.clone(),
            slot: slot.clone(),
            category: None,
            item_level: None,
            objective: Some(objective),
            objective_preset: None,
            max_evaluations: None,
            catalog: None,
        },
    )?;
    let PlanResponse::TradeWeights(wres) = weights_resp else {
        return Err(CliFailure::internal("unexpected weights response"));
    };
    let weighted_stats: Vec<_> = wres.weighted.iter().map(|w| w.weighted.clone()).collect();
    let catalog = load_trade_catalog(&rt.data, Some(&rt.game), None)?;
    let equipped_text = session
        .state
        .items
        .iter()
        .find(|i| i.slot.eq_ignore_ascii_case(&slot))
        .map(|i| i.text.as_str())
        .unwrap_or("");
    let fallback_cat = infer_slot_trade_category(&rt.data, &catalog, equipped_text);
    let category = reference_base(
        &catalog,
        &slot,
        equipped_text,
        fallback_cat,
        session.state.character.level,
        None,
    )
    .map(|b| b.category.clone())
    .or_else(|| fallback_cat.map(ToOwned::to_owned))
    .ok_or_else(|| {
        CliFailure::bad_request(format!("unable to infer trade category for slot {slot:?}"))
    })?;
    let price_cap = opts.max_price.map(|max| TradePriceCap {
        max,
        currency: Some(opts.currency.clone()),
    });

    // 2. Build Trade2 search JSON locked to instant-buyout `securable`.
    let query_resp = run_plan(
        &rt,
        &PlanRequest::BuildTradeUrl {
            league: opts.league.clone(),
            weighted: weighted_stats,
            options: TradeQueryOptions {
                category,
                realm: TradeRealm::Intl,
                price: price_cap,
                minimum_weight: Some(wres.minimum_weight),
                max_level: Some(session.state.character.level),
                include_unique: false,
                required_stats: Vec::new(),
                status: Some(INSTANT_BUYOUT_STATUS.to_string()),
            },
        },
    )?;
    let PlanResponse::BuildTradeUrl { query, .. } = query_resp else {
        return Err(CliFailure::internal("unexpected trade query response"));
    };

    // 3. Query international Trade2 live API (zero cookies!).
    let search = execute_trade2_search(
        &opts.league,
        &query,
        opts.top.clamp(1, GGG_FETCH_BATCH_CAP),
        opts.offline,
        opts.no_cache,
        &opts.endpoints,
    )?;

    // 4. Equip and evaluate EVERY listing directly in PoBR's Rust engine!
    let (base_dps, base_ehp, base_life) = calc_stats_for_session(&session, &opts.overrides, &rt)?;
    let mut picks = Vec::new();
    for listing in &search.listings {
        let mut trial = session.clone();
        if let Some(existing) = trial
            .state
            .items
            .iter_mut()
            .find(|i| i.slot.eq_ignore_ascii_case(&slot))
        {
            existing.text = listing.item_text.clone();
        } else {
            trial.state.items.push(SlotItemInput {
                slot: slot.clone(),
                text: listing.item_text.clone(),
            });
        }
        let Ok((dps, ehp, life)) = calc_stats_for_session(&trial, &opts.overrides, &rt) else {
            continue;
        };
        let dps_delta_pct = if base_dps > 1e-9 {
            (dps - base_dps) / base_dps * 100.0
        } else {
            0.0
        };
        let ehp_delta_pct = if base_ehp > 1e-9 {
            (ehp - base_ehp) / base_ehp * 100.0
        } else {
            0.0
        };
        let price_per_1pct_dps = listing
            .price_amount
            .filter(|&p| p > 0.0 && dps_delta_pct > 0.05)
            .map(|p| (p / dps_delta_pct * 100.0).round() / 100.0);
        picks.push(EvaluatedUpgradeListing {
            rank: 0,
            listing_id: listing.listing_id.clone(),
            item_name: listing.item_name.clone(),
            base_type: listing.base_type.clone(),
            price_amount: listing.price_amount,
            price_currency: listing.price_currency.clone(),
            dps_delta_pct,
            ehp_delta_pct,
            life_delta: life - base_life,
            price_per_1pct_dps,
            item_text: listing.item_text.clone(),
        });
    }
    picks.sort_by(|a, b| {
        let sa = a.dps_delta_pct + 0.5 * a.ehp_delta_pct;
        let sb = b.dps_delta_pct + 0.5 * b.ehp_delta_pct;
        sb.total_cmp(&sa)
    });
    for (idx, p) in picks.iter_mut().enumerate() {
        p.rank = idx + 1;
    }

    let report = TradeLiveUpgradesReport {
        slot,
        league: search.league,
        status_filter: search.status_filter,
        trade_url: search.trade_url,
        total_market_matches: search.total_matches,
        evaluated_in_engine: picks.len(),
        fetched_at: search.fetched_at,
        cached: search.cached,
        picks,
    };

    if format.is_json() {
        return format.format_json(&report);
    }
    if format.is_csv() {
        let mut csv = CsvBuilder::new(&[
            "rank",
            "name",
            "base",
            "price",
            "currency",
            "dps_delta_pct",
            "ehp_delta_pct",
            "life_delta",
            "price_per_1pct_dps",
        ]);
        for p in &report.picks {
            csv.row([
                &p.rank.to_string(),
                p.item_name.as_str(),
                p.base_type.as_str(),
                &p.price_amount.map(fmt_num).unwrap_or_default(),
                p.price_currency.as_deref().unwrap_or(""),
                &fmt_num(p.dps_delta_pct),
                &fmt_num(p.ehp_delta_pct),
                &fmt_num(p.life_delta),
                &p.price_per_1pct_dps.map(fmt_num).unwrap_or_default(),
            ]);
        }
        return Ok(csv.finish());
    }
    let mut out = String::new();
    let _ = writeln!(
        out,
        "trade2 live-upgrades (slot={}, league={}, status={}, evaluated={}):\n  url: {}",
        report.slot,
        report.league,
        report.status_filter,
        report.evaluated_in_engine,
        report.trade_url
    );
    for p in &report.picks {
        let _ = writeln!(
            out,
            "  #{:<2} {} ({}) [{} {}] dps={} ehp={} life={:+}",
            p.rank,
            p.item_name,
            p.base_type,
            p.price_amount
                .map(fmt_num)
                .unwrap_or_else(|| "?".to_string()),
            p.price_currency.as_deref().unwrap_or(""),
            fmt_pct(p.dps_delta_pct),
            fmt_pct(p.ehp_delta_pct),
            p.life_delta.round() as i64
        );
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize)]
pub struct PriceCheckReport {
    pub item_name: String,
    pub base_type: String,
    pub rarity: String,
    pub league: String,
    pub status_filter: String,
    pub trade_url: String,
    pub sample_size: usize,
    pub currency: Option<String>,
    pub min_price: Option<f64>,
    pub median_price: Option<f64>,
    pub max_price: Option<f64>,
    pub outlier_warning: Option<String>,
    pub fetched_at: u64,
    pub listings: Vec<LiveListing>,
}

pub struct TradePriceCheckOpts {
    pub file_or_dash: Option<String>,
    pub inline: Option<String>,
    pub league: String,
    pub status: String,
    pub top: usize,
    pub offline: bool,
    pub no_cache: bool,
    pub endpoints: LiveEndpoints,
}

pub fn run_trade_price_check(
    opts: &TradePriceCheckOpts,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    crate::debug_cmd::ensure_online(opts.offline)?;
    enforce_securable_status(&opts.status)?;
    let raw = read_text_or_file(opts.file_or_dash.as_deref(), opts.inline.as_deref())?;
    let parsed = parse_item_text(&raw)
        .or_else(|_| parse_pob_xml_item(&raw))
        .map_err(|e| CliFailure::bad_request(format!("parse item: {e}")))?;
    let header_lines: Vec<&str> = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("Rarity:") && !l.starts_with("Item Class:"))
        .take(2)
        .collect();
    let title = if matches!(parsed.rarity, ItemRarity::Unique | ItemRarity::Rare)
        && header_lines.len() >= 2
    {
        Some(header_lines[0].to_string())
    } else {
        None
    };
    let base_name = parsed.base.to_string();
    let rarity_str = format!("{:?}", parsed.rarity).to_ascii_uppercase();
    let mut query_obj = serde_json::Map::new();
    query_obj.insert(
        "status".to_string(),
        json!({ "option": INSTANT_BUYOUT_STATUS }),
    );
    if parsed.rarity == ItemRarity::Unique
        && let Some(t) = title.as_deref()
    {
        query_obj.insert("name".to_string(), json!(t));
    }
    if !base_name.is_empty() {
        query_obj.insert("type".to_string(), json!(base_name));
    }
    let payload = json!({
        "query": Value::Object(query_obj),
        "sort": { "price": "asc" }
    });
    let search = execute_trade2_search(
        &opts.league,
        &payload,
        opts.top.clamp(1, GGG_FETCH_BATCH_CAP),
        opts.offline,
        opts.no_cache,
        &opts.endpoints,
    )?;

    let mut prices: Vec<(f64, String)> = search
        .listings
        .iter()
        .filter_map(|l| Some((l.price_amount?, l.price_currency.clone()?)))
        .collect();
    prices.sort_by(|a, b| a.0.total_cmp(&b.0));
    let currency = prices.first().map(|p| p.1.clone());
    let same_cur: Vec<f64> = currency
        .as_deref()
        .map(|cur| {
            prices
                .iter()
                .filter(|(_, c)| c == cur)
                .map(|(v, _)| *v)
                .collect()
        })
        .unwrap_or_default();
    let min_price = same_cur.first().copied();
    let max_price = same_cur.last().copied();
    let median_price = if same_cur.is_empty() {
        None
    } else {
        Some(same_cur[same_cur.len() / 2])
    };
    let outlier_warning = match (min_price, median_price) {
        (Some(lo), Some(med)) if med > 0.0 && lo < med * 0.45 && same_cur.len() >= 3 => {
            Some("Lowest listing is <45% of median — possible price-fix/outlier.".to_string())
        }
        _ => None,
    };

    let report = PriceCheckReport {
        item_name: title.unwrap_or_else(|| base_name.clone()),
        base_type: base_name,
        rarity: rarity_str,
        league: search.league,
        status_filter: search.status_filter,
        trade_url: search.trade_url,
        sample_size: same_cur.len(),
        currency,
        min_price,
        median_price,
        max_price,
        outlier_warning,
        fetched_at: search.fetched_at,
        listings: search.listings,
    };
    if format.is_json() {
        return format.format_json(&report);
    }
    let mut out = String::new();
    let _ = writeln!(
        out,
        "price-check: {} ({}) [league={}, status={}, n={}]:",
        report.item_name, report.base_type, report.league, report.status_filter, report.sample_size
    );
    let _ = writeln!(
        out,
        "  min={}  median={}  max={} {}",
        report
            .min_price
            .map(fmt_num)
            .unwrap_or_else(|| "?".to_string()),
        report
            .median_price
            .map(fmt_num)
            .unwrap_or_else(|| "?".to_string()),
        report
            .max_price
            .map(fmt_num)
            .unwrap_or_else(|| "?".to_string()),
        report.currency.as_deref().unwrap_or("")
    );
    if let Some(w) = &report.outlier_warning {
        let _ = writeln!(out, "  WARNING: {w}");
    }
    let _ = writeln!(out, "  url: {}", report.trade_url);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn trade_item_json_to_text_reconstructs_parseable_item_draft() {
        let sample = json!({
            "frameType": 2,
            "name": "Storm Wing",
            "baseType": "Expert Dualstring Bow",
            "ilvl": 82,
            "properties": [{"name": "Quality", "values": [["+20%", 1]]}],
            "implicitMods": ["Bow Attacks fire an additional Arrow"],
            "explicitMods": ["145% increased Physical Damage", "+24% to Fire Resistance"],
            "corrupted": false
        });
        let text = trade_item_json_to_text(&sample);
        let parsed = parse_pob_xml_item(&text).unwrap();
        assert_eq!(parsed.rarity, ItemRarity::Rare);
        assert_eq!(parsed.base.to_string(), "Expert Dualstring Bow");
        assert_eq!(parsed.quality, 20);
        assert_eq!(parsed.implicit_texts.len(), 1);
        assert_eq!(parsed.modifier_texts.len(), 2);
    }

    fn read_http_request(stream: &mut std::net::TcpStream) -> String {
        let mut raw = Vec::new();
        let mut buf = [0u8; 4096];
        let mut content_len: Option<usize> = None;
        let mut header_end: Option<usize> = None;
        loop {
            let n = stream.read(&mut buf).unwrap_or(0);
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&buf[..n]);
            if header_end.is_none()
                && let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n")
            {
                header_end = Some(pos + 4);
                let hdrs = String::from_utf8_lossy(&raw[..pos]);
                for line in hdrs.lines() {
                    if let Some((k, v)) = line.split_once(':')
                        && k.trim().eq_ignore_ascii_case("content-length")
                    {
                        content_len = v.trim().parse::<usize>().ok();
                    }
                }
            }
            if let Some(hend) = header_end {
                let want = content_len.unwrap_or(0);
                if raw.len() >= hend + want {
                    break;
                }
            }
        }
        String::from_utf8_lossy(&raw).to_string()
    }

    #[test]
    fn price_check_against_loopback_mock_enforces_securable_and_computes_median() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            for idx in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let req = read_http_request(&mut stream);
                assert!(!req.to_ascii_lowercase().contains("cookie:"));
                let body = if idx == 0 {
                    assert!(req.contains("\"securable\""), "req was: {req}");
                    r#"{"id":"q123","total":3,"result":["a1","a2","a3"]}"#
                } else {
                    r#"{"result":[
                        {"id":"a1","listing":{"price":{"amount":10,"currency":"exalted","type":"~price"}},"item":{"frameType":3,"name":"Headhunter","baseType":"Heavy Belt","ilvl":80}},
                        {"id":"a2","listing":{"price":{"amount":50,"currency":"exalted","type":"~price"}},"item":{"frameType":3,"name":"Headhunter","baseType":"Heavy Belt","ilvl":81}},
                        {"id":"a3","listing":{"price":{"amount":55,"currency":"exalted","type":"~price"}},"item":{"frameType":3,"name":"Headhunter","baseType":"Heavy Belt","ilvl":82}}
                    ]}"#
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
            }
        });
        let ep = LiveEndpoints {
            trade2_base: format!("http://{addr}"),
            allow_insecure_loopback: true,
            ..Default::default()
        };
        let out = run_trade_price_check(
            &TradePriceCheckOpts {
                file_or_dash: None,
                inline: Some("Rarity: UNIQUE\nHeadhunter\nHeavy Belt\nImplicits: 0".to_string()),
                league: "Standard".to_string(),
                status: "securable".to_string(),
                top: 5,
                offline: false,
                no_cache: true,
                endpoints: ep,
            },
            OutputFormat::JsonCompact,
        )
        .unwrap();
        handle.join().unwrap();
        let val: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(val["median_price"], 50.0);
        assert!(val["outlier_warning"].as_str().is_some());
    }

    #[test]
    fn live_trade_commands_reject_non_securable_status() {
        for bad in ["online", "any", "onlineleague", ""] {
            let err = enforce_securable_status(bad).unwrap_err();
            assert_eq!(err.exit_code, crate::error::EXIT_BAD_REQUEST);
            assert!(err.message.contains("securable"));
        }
        assert!(enforce_securable_status("securable").is_ok());
        assert!(enforce_securable_status("SECURABLE").is_ok());
    }
}
