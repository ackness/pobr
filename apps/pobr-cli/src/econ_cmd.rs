//! Zero-cookie live PoE2 economy commands (`pobr econ rates|price|scan`).
//!
//! Fetches public currency/unique market quotes from `poe2scout.com` (normalized
//! to `Exalted Orb = 1.0`, with Divine ratio and `fetched_at` freshness metadata).
//! Hard-blocked under `--offline` (exit code 5). Never sends cookies; stops
//! immediately on HTTP 403/429.

use std::fmt::Write as _;

use serde::Serialize;
use serde_json::Value;

use crate::error::CliFailure;
use crate::live_net::{LiveEndpoints, MAX_LIVE_JSON_BYTES, live_get, pct_encode};
use crate::output::{CsvBuilder, OutputFormat};
use crate::runtime::fmt_num;

const ECON_TTL_SECS: u64 = 180;
pub const DEFAULT_POE2_LEAGUE: &str = "Standard";

#[derive(Debug, Clone, Serialize)]
pub struct EconQuote {
    pub name: String,
    pub category: String,
    pub exalted_value: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub divine_value: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EconReport {
    pub league: String,
    pub source: String,
    pub base_currency: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub divine_in_exalted: Option<f64>,
    pub fetched_at: u64,
    pub cached: bool,
    pub total_items: usize,
    pub quotes: Vec<EconQuote>,
}

fn parse_scout_items(val: &Value, category: &str) -> Vec<EconQuote> {
    let arr = val
        .get("items")
        .and_then(Value::as_array)
        .or_else(|| val.get("lines").and_then(Value::as_array))
        .or_else(|| val.as_array());
    let Some(items) = arr else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let name = item
            .get("text")
            .or_else(|| item.get("name"))
            .or_else(|| item.get("currencyTypeName"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if name.is_empty() {
            continue;
        }
        let ex_val = item
            .get("currentPrice")
            .or_else(|| item.get("exaltedValue"))
            .or_else(|| item.get("chaosEquivalent"))
            .or_else(|| item.get("value"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let volume = item
            .get("volume")
            .or_else(|| item.get("count"))
            .and_then(Value::as_f64);
        out.push(EconQuote {
            name: name.to_string(),
            category: category.to_string(),
            exalted_value: ex_val,
            divine_value: None,
            volume,
        });
    }
    out
}

fn fetch_category_quotes(
    league: &str,
    category: &str,
    offline: bool,
    no_cache: bool,
    endpoints: &LiveEndpoints,
) -> Result<(Vec<EconQuote>, u64, bool, String), CliFailure> {
    let base = endpoints.poe2scout_base.trim_end_matches('/');
    let enc_league = pct_encode(league);
    let url = match category {
        "currency" | "rates" => format!("{base}/api/items/currency/currency?league={enc_league}"),
        "rune" | "runes" => format!("{base}/api/items/currency/runes?league={enc_league}"),
        "soulcore" | "soulcores" => {
            format!("{base}/api/items/currency/ultimatum?league={enc_league}")
        }
        "unique" | "uniques" => format!("{base}/api/items/unique/accessory?league={enc_league}"),
        other => format!(
            "{base}/api/items/currency/{}?league={enc_league}",
            pct_encode(other)
        ),
    };
    let resp = live_get(
        &url,
        offline,
        ECON_TTL_SECS,
        no_cache,
        MAX_LIVE_JSON_BYTES,
        endpoints.allow_insecure_loopback,
        "poe2scout",
    )?;
    let val: Value = serde_json::from_str(&resp.body)
        .map_err(|e| CliFailure::network_error(format!("poe2scout JSON parse failed: {e}")))?;
    let quotes = parse_scout_items(&val, category);
    Ok((quotes, resp.fetched_at, resp.cached, url))
}

fn attach_divine_ratio(quotes: &mut [EconQuote]) -> Option<f64> {
    let div_ex = quotes
        .iter()
        .find(|q| q.name.eq_ignore_ascii_case("Divine Orb"))
        .map(|q| q.exalted_value)
        .filter(|&v| v > 1e-6);
    if let Some(d) = div_ex {
        for q in quotes.iter_mut() {
            q.divine_value = Some((q.exalted_value / d * 1000.0).round() / 1000.0);
        }
    }
    div_ex
}

pub fn run_econ_rates(
    league: &str,
    limit: usize,
    offline: bool,
    no_cache: bool,
    endpoints: &LiveEndpoints,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let (mut quotes, fetched_at, cached, source) =
        fetch_category_quotes(league, "currency", offline, no_cache, endpoints)?;
    quotes.sort_by(|a, b| {
        b.exalted_value
            .total_cmp(&a.exalted_value)
            .then_with(|| a.name.cmp(&b.name))
    });
    let divine_in_exalted = attach_divine_ratio(&mut quotes);
    let total_items = quotes.len();
    if limit > 0 && quotes.len() > limit {
        quotes.truncate(limit);
    }
    render_econ_report(
        &EconReport {
            league: league.to_string(),
            source,
            base_currency: "Exalted Orb",
            divine_in_exalted,
            fetched_at,
            cached,
            total_items,
            quotes,
        },
        format,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_econ_price(
    query: &str,
    league: &str,
    category: &str,
    limit: usize,
    offline: bool,
    no_cache: bool,
    endpoints: &LiveEndpoints,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let needle = query.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return Err(CliFailure::bad_request("price query must not be empty"));
    }
    let cats: Vec<&str> = if category.eq_ignore_ascii_case("all") {
        vec!["currency", "rune", "unique"]
    } else {
        vec![category]
    };
    let mut all_quotes = Vec::new();
    let mut fetched_at = 0u64;
    let mut cached = false;
    let mut source = String::new();
    for cat in cats {
        let (q, ts, c, src) = fetch_category_quotes(league, cat, offline, no_cache, endpoints)?;
        fetched_at = ts;
        cached = c;
        source = src;
        all_quotes.extend(q);
    }
    let divine_in_exalted = attach_divine_ratio(&mut all_quotes);
    let mut matched: Vec<EconQuote> = all_quotes
        .into_iter()
        .filter(|q| q.name.to_ascii_lowercase().contains(&needle))
        .collect();
    matched.sort_by(|a, b| {
        b.exalted_value
            .total_cmp(&a.exalted_value)
            .then_with(|| a.name.cmp(&b.name))
    });
    let total_items = matched.len();
    if limit > 0 && matched.len() > limit {
        matched.truncate(limit);
    }
    render_econ_report(
        &EconReport {
            league: league.to_string(),
            source,
            base_currency: "Exalted Orb",
            divine_in_exalted,
            fetched_at,
            cached,
            total_items,
            quotes: matched,
        },
        format,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_econ_scan(
    league: &str,
    category: &str,
    min_ex: Option<f64>,
    max_ex: Option<f64>,
    limit: usize,
    offline: bool,
    no_cache: bool,
    endpoints: &LiveEndpoints,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let (mut quotes, fetched_at, cached, source) =
        fetch_category_quotes(league, category, offline, no_cache, endpoints)?;
    let divine_in_exalted = attach_divine_ratio(&mut quotes);
    quotes.retain(|q| {
        min_ex.is_none_or(|lo| q.exalted_value >= lo)
            && max_ex.is_none_or(|hi| q.exalted_value <= hi)
    });
    quotes.sort_by(|a, b| {
        b.exalted_value
            .total_cmp(&a.exalted_value)
            .then_with(|| a.name.cmp(&b.name))
    });
    let total_items = quotes.len();
    if limit > 0 && quotes.len() > limit {
        quotes.truncate(limit);
    }
    render_econ_report(
        &EconReport {
            league: league.to_string(),
            source,
            base_currency: "Exalted Orb",
            divine_in_exalted,
            fetched_at,
            cached,
            total_items,
            quotes,
        },
        format,
    )
}

fn render_econ_report(report: &EconReport, format: OutputFormat) -> Result<String, CliFailure> {
    if format.is_json() {
        return format.format_json(report);
    }
    if format.is_csv() {
        let mut csv = CsvBuilder::new(&[
            "name",
            "category",
            "exalted_value",
            "divine_value",
            "volume",
        ]);
        for q in &report.quotes {
            csv.row([
                q.name.as_str(),
                q.category.as_str(),
                &fmt_num(q.exalted_value),
                &q.divine_value.map(fmt_num).unwrap_or_default(),
                &q.volume.map(fmt_num).unwrap_or_default(),
            ]);
        }
        return Ok(csv.finish());
    }
    let mut out = String::new();
    let _ = writeln!(
        out,
        "econ (league={}, div={}ex, items={}, cached={}):",
        report.league,
        report
            .divine_in_exalted
            .map(fmt_num)
            .unwrap_or_else(|| "?".to_string()),
        report.total_items,
        report.cached
    );
    for q in &report.quotes {
        let _ = writeln!(
            out,
            "  {:<32} {:>8} ex{}",
            q.name,
            fmt_num(q.exalted_value),
            q.divine_value
                .map(|d| format!("  ({} div)", fmt_num(d)))
                .unwrap_or_default()
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn econ_rates_parses_and_normalizes_divine_ratio_from_loopback_mock() {
        let body = r#"{"items":[{"text":"Divine Orb","currentPrice":120.0,"volume":500},{"text":"Exalted Orb","currentPrice":1.0,"volume":9000},{"text":"Chaos Orb","currentPrice":12.0,"volume":1200}]}"#;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 2048];
            let _ = stream.read(&mut buf);
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
        });
        let ep = LiveEndpoints {
            poe2scout_base: format!("http://{addr}"),
            allow_insecure_loopback: true,
            ..Default::default()
        };
        let out =
            run_econ_rates("Standard", 10, false, true, &ep, OutputFormat::JsonCompact).unwrap();
        let _ = handle.join();
        let parsed: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(parsed["divine_in_exalted"], 120.0);
        assert_eq!(parsed["quotes"][0]["name"], "Divine Orb");
        assert_eq!(parsed["quotes"][1]["name"], "Chaos Orb");
        assert_eq!(parsed["quotes"][1]["divine_value"], 0.1);
    }
}
