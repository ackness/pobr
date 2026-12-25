//! Zero-cookie public `poe.ninja` PoE2 ladder/meta commands:
//! - `pobr ninja snapshots`: list active PoE2 build index snapshots and leagues.
//! - `pobr ninja search`: search/filter public PoE2 builds by class/skill/item.
//! - `pobr ninja character`: fetch a public character snapshot (zero cookies).
//!
//! Strictly zero cookies, HTTPS-only in production, hard-blocked under `--offline`
//! (exit code 5), and immediate stop on HTTP 403/429 without retry.

use std::fmt::Write as _;

use serde::Serialize;
use serde_json::Value;

use crate::error::CliFailure;
use crate::live_net::{LiveEndpoints, MAX_LIVE_JSON_BYTES, live_get, pct_encode};
use crate::output::{CsvBuilder, OutputFormat};

const NINJA_TTL_SECS: u64 = 300;

#[derive(Debug, Clone, Serialize)]
pub struct NinjaSnapshotEntry {
    pub league: String,
    pub snapshot_type: String,
    pub version: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct NinjaSnapshotsReport {
    pub fetched_at: u64,
    pub cached: bool,
    pub snapshots: Vec<NinjaSnapshotEntry>,
}

pub fn run_ninja_snapshots(
    offline: bool,
    no_cache: bool,
    endpoints: &LiveEndpoints,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let url = format!(
        "{}/poe2/api/data/build-index-state",
        endpoints.ninja_base.trim_end_matches('/')
    );
    let resp = live_get(
        &url,
        offline,
        NINJA_TTL_SECS,
        no_cache,
        MAX_LIVE_JSON_BYTES,
        endpoints.allow_insecure_loopback,
        "poe.ninja",
    )?;
    let val: Value = serde_json::from_str(&resp.body)
        .map_err(|e| CliFailure::network_error(format!("poe.ninja snapshots JSON parse: {e}")))?;

    let mut snapshots = Vec::new();
    if let Some(arr) = val.get("snapshotVersions").and_then(Value::as_array) {
        for item in arr {
            snapshots.push(NinjaSnapshotEntry {
                league: item
                    .get("name")
                    .or_else(|| item.get("url"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                snapshot_type: item
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("exp")
                    .to_string(),
                version: item
                    .get("version")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                url: item
                    .get("url")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            });
        }
    }

    let report = NinjaSnapshotsReport {
        fetched_at: resp.fetched_at,
        cached: resp.cached,
        snapshots,
    };
    if format.is_json() {
        return format.format_json(&report);
    }
    if format.is_csv() {
        let mut csv = CsvBuilder::new(&["league", "type", "version", "url"]);
        for s in &report.snapshots {
            csv.row([
                s.league.as_str(),
                s.snapshot_type.as_str(),
                s.version.as_str(),
                s.url.as_str(),
            ]);
        }
        return Ok(csv.finish());
    }
    let mut out = String::new();
    let _ = writeln!(
        out,
        "poe.ninja PoE2 snapshots ({}, cached={}):",
        report.snapshots.len(),
        report.cached
    );
    for s in &report.snapshots {
        let _ = writeln!(
            out,
            "  {:<24} [{}] version={} url={}",
            s.league, s.snapshot_type, s.version, s.url
        );
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize)]
pub struct NinjaBuildHit {
    pub name: String,
    pub account: String,
    pub class_name: String,
    pub level: u64,
    pub main_skill: String,
    pub dps: Option<f64>,
    pub life: Option<f64>,
    pub energy_shield: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NinjaSearchReport {
    pub league: String,
    pub fetched_at: u64,
    pub cached: bool,
    pub total_matched: usize,
    pub builds: Vec<NinjaBuildHit>,
}

pub struct NinjaSearchOpts {
    pub league: String,
    pub class_filter: Option<String>,
    pub skill_filter: Option<String>,
    pub item_filter: Option<String>,
    pub limit: usize,
    pub offline: bool,
    pub no_cache: bool,
    pub endpoints: LiveEndpoints,
}

pub fn run_ninja_search(
    opts: &NinjaSearchOpts,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let base = endpoints_base(&opts.endpoints);
    let mut params = vec![format!("overview={}", pct_encode(&opts.league))];
    if let Some(c) = opts.class_filter.as_deref().filter(|s| !s.is_empty()) {
        params.push(format!("class={}", pct_encode(c)));
    }
    if let Some(s) = opts.skill_filter.as_deref().filter(|s| !s.is_empty()) {
        params.push(format!("skill={}", pct_encode(s)));
    }
    if let Some(i) = opts.item_filter.as_deref().filter(|s| !s.is_empty()) {
        params.push(format!("item={}", pct_encode(i)));
    }
    let url = format!("{base}/poe2/api/builds/search?{}", params.join("&"));
    let resp = live_get(
        &url,
        opts.offline,
        NINJA_TTL_SECS,
        opts.no_cache,
        MAX_LIVE_JSON_BYTES,
        opts.endpoints.allow_insecure_loopback,
        "poe.ninja-search",
    )?;
    let val: Value = serde_json::from_str(&resp.body)
        .map_err(|e| CliFailure::network_error(format!("poe.ninja search JSON parse: {e}")))?;

    let mut builds = Vec::new();
    let arr = val
        .get("builds")
        .or_else(|| val.get("characters"))
        .and_then(Value::as_array)
        .or_else(|| val.as_array());
    if let Some(list) = arr {
        for b in list {
            builds.push(NinjaBuildHit {
                name: b
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                account: b
                    .get("account")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                class_name: b
                    .get("class")
                    .or_else(|| b.get("ascendancy"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                level: b.get("level").and_then(Value::as_u64).unwrap_or(0),
                main_skill: b
                    .get("mainSkill")
                    .or_else(|| b.get("skill"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                dps: b.get("dps").and_then(Value::as_f64),
                life: b.get("life").and_then(Value::as_f64),
                energy_shield: b.get("energyShield").and_then(Value::as_f64),
            });
        }
    }
    let total_matched = builds.len();
    if opts.limit > 0 && builds.len() > opts.limit {
        builds.truncate(opts.limit);
    }

    let report = NinjaSearchReport {
        league: opts.league.clone(),
        fetched_at: resp.fetched_at,
        cached: resp.cached,
        total_matched,
        builds,
    };
    if format.is_json() {
        return format.format_json(&report);
    }
    if format.is_csv() {
        let mut csv = CsvBuilder::new(&["name", "account", "class", "level", "main_skill", "dps"]);
        for b in &report.builds {
            csv.row([
                b.name.as_str(),
                b.account.as_str(),
                b.class_name.as_str(),
                &b.level.to_string(),
                b.main_skill.as_str(),
                &b.dps.map(|d| format!("{d:.0}")).unwrap_or_default(),
            ]);
        }
        return Ok(csv.finish());
    }
    let mut out = String::new();
    let _ = writeln!(
        out,
        "poe.ninja search (league={}, matched={}):",
        report.league, report.total_matched
    );
    for b in &report.builds {
        let _ = writeln!(
            out,
            "  Lv{:<3} {:<16} {:<20} skill={}",
            b.level, b.class_name, b.name, b.main_skill
        );
    }
    Ok(out)
}

pub fn run_ninja_character(
    account: &str,
    character: &str,
    league: &str,
    offline: bool,
    no_cache: bool,
    endpoints: &LiveEndpoints,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let base = endpoints_base(endpoints);
    let url = format!(
        "{base}/poe2/api/builds/character?account={}&name={}&overview={}",
        pct_encode(account),
        pct_encode(character),
        pct_encode(league)
    );
    let resp = live_get(
        &url,
        offline,
        NINJA_TTL_SECS,
        no_cache,
        MAX_LIVE_JSON_BYTES,
        endpoints.allow_insecure_loopback,
        "poe.ninja-character",
    )?;
    let val: Value = serde_json::from_str(&resp.body)
        .map_err(|e| CliFailure::network_error(format!("poe.ninja character JSON parse: {e}")))?;
    if format.is_json() {
        return format.format_json(&val);
    }
    let name = val.get("name").and_then(Value::as_str).unwrap_or(character);
    let cls = val.get("class").and_then(Value::as_str).unwrap_or("?");
    let lvl = val.get("level").and_then(Value::as_u64).unwrap_or(0);
    Ok(format!(
        "poe.ninja character: Lv{lvl} {cls} {name} (league={league}, cached={})\n",
        resp.cached
    ))
}

fn endpoints_base(ep: &LiveEndpoints) -> &str {
    ep.ninja_base.trim_end_matches('/')
}
