//! `pobr debug wegame`: WeGame PoE2 league listing, ladder build listing, and
//! share fetching/decoding/calculation debugging.
//!
//! Privacy & security invariants (aligned with `web/public/_worker.js`):
//! - Zero PII emitted: `account_name`, `role_id`, `role_name` are NEVER read or emitted.
//! - Equipment & skill items are stripped strictly to `_worker.js`'s `itemFields` allowlist.
//! - HTTPS-only in production, 15s timeout, redirects disabled, zero cookies,
//!   512 KiB limit for `poe2_leagueid`, 4 MiB limit for Profile RPCs.
//! - Immediate stop on HTTP 403/429 WITHOUT retrying.
//! - Single transient RPC retry ONLY for `8000014` / `WG_COMM_ERR_*` / `RequestFail`
//!   (and `8000114` with `status[5xx]` after `GetRoleInfo` succeeded).

use std::fmt::Write as _;
use std::path::PathBuf;
use std::rc::Rc;

use clap::ValueEnum;
use pobr_build::api::{calculate, decode};
use pobr_gamedata::ResolveOptions;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::calc_cmd::{CalcOverrides, session_to_calc_request};
use crate::error::CliFailure;
use crate::io::atomic_write;
use crate::output::{CsvBuilder, OutputFormat, render_kv_csv, render_kv_text};
use crate::runtime::{RuntimeData, fmt_num};
use crate::session::SavedSession;

use super::{ensure_online, http};

pub const DEFAULT_LEAGUE_URL: &str = "https://jsonschema.qpic.cn/7e7f45f7ba7d3d90663a1adac7e584c8/d819357faddfca7ea255b9548de69736/poe2_leagueid";
pub const DEFAULT_PROFILE_API_BASE: &str =
    "https://www.wegame.com.cn/api/v1/wegame.pallas.poe2.Profile/";

pub const LEAGUE_BODY_LIMIT: usize = 512 * 1024;
pub const PROFILE_BODY_LIMIT: usize = 4 * 1024 * 1024;
pub const MAX_RANK_ROWS: usize = 100;
const RANK_PAGE_SIZE: usize = 9;

/// Exact calculation-only item field allowlist from `web/public/_worker.js:44-49`.
const ITEM_FIELD_ALLOWLIST: &[&str] = &[
    "baseType",
    "typeLine",
    "name",
    "frameType",
    "ilvl",
    "inventoryId",
    "x",
    "properties",
    "requirements",
    "weaponRequirements",
    "implicitMods",
    "explicitMods",
    "runeMods",
    "enchantMods",
    "craftedMods",
    "fracturedMods",
    "desecratedMods",
    "mutatedMods",
    "corrupted",
    "doubleCorrupted",
    "duplicated",
    "sanctified",
    "isRelic",
    "unmodifiable",
    "tamedBeastProperties",
    "support",
    "socket",
    "sockets",
];

#[derive(Debug, Clone)]
pub struct WeGameEndpoints {
    pub league_url: String,
    pub profile_api_base: String,
    pub allow_insecure_loopback: bool,
}

impl Default for WeGameEndpoints {
    fn default() -> Self {
        Self {
            league_url: DEFAULT_LEAGUE_URL.to_string(),
            profile_api_base: DEFAULT_PROFILE_API_BASE.to_string(),
            allow_insecure_loopback: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum WeGameServer {
    Current,
    Permanent,
}

impl WeGameServer {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Current => "current",
            Self::Permanent => "permanent",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum WeGameMode {
    Normal,
    Hardcore,
    Ssf,
    #[value(name = "hardcore_ssf", alias = "hardcore-ssf")]
    HardcoreSsf,
}

impl WeGameMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Hardcore => "hardcore",
            Self::Ssf => "ssf",
            Self::HardcoreSsf => "hardcore_ssf",
        }
    }
}

// ---------------------------------------------------------------------------
// Share URL & share key validation (exact parity with `web/public/_worker.js`)
// ---------------------------------------------------------------------------

fn is_valid_share_code(code: &str) -> bool {
    (16..=256).contains(&code.len())
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Parses either a strict WeGame PoE2 share URL (`https://www.wegame.com.cn/helper/poe2/#/share/<code>`)
/// or a bare share code (`[A-Za-z0-9_-]{16,256}`).
pub fn parse_share_key(input: &str) -> Result<String, CliFailure> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(CliFailure::bad_request(
            "expected a WeGame PoE2 share URL or share code",
        ));
    }

    if trimmed.contains("://") || trimmed.contains('/') || trimmed.contains('#') {
        let rest = trimmed.strip_prefix("https://").ok_or_else(|| {
            CliFailure::bad_request("expected an https://www.wegame.com.cn/helper/poe2/ share URL")
        })?;
        // Split authority vs path+hash.
        let (authority, path_and_hash) = rest
            .split_once('/')
            .ok_or_else(|| CliFailure::bad_request("expected a WeGame PoE2 share URL"))?;
        // Reject credentials (`user@`), port (`:443`), or wrong hostname.
        if authority != "www.wegame.com.cn" {
            return Err(CliFailure::bad_request(
                "expected a WeGame PoE2 share URL on www.wegame.com.cn with no port or credentials",
            ));
        }
        let (path_and_query, hash) = path_and_hash.split_once('#').ok_or_else(|| {
            CliFailure::bad_request("invalid WeGame share code (missing #/share/<code>)")
        })?;
        // Reject query string before `#` and require exact `/helper/poe2` or `/helper/poe2/`.
        let path = format!("/{path_and_query}");
        if path != "/helper/poe2/" && path != "/helper/poe2" {
            return Err(CliFailure::bad_request(
                "expected a WeGame PoE2 share URL with path /helper/poe2/",
            ));
        }
        let after_share = hash.strip_prefix("/share/").ok_or_else(|| {
            CliFailure::bad_request("invalid WeGame share code (expected #/share/<code>)")
        })?;
        // Optional trailing `/` and optional `?query` (no extra `#` or extra path segments).
        if after_share.contains('#') {
            return Err(CliFailure::bad_request("invalid WeGame share code"));
        }
        let code_part = after_share
            .split_once('?')
            .map_or(after_share, |(head, _)| head);
        let code = code_part.strip_suffix('/').unwrap_or(code_part);
        if !is_valid_share_code(code) {
            return Err(CliFailure::bad_request("invalid WeGame share code"));
        }
        return Ok(code.to_string());
    }

    if !is_valid_share_code(trimmed) {
        return Err(CliFailure::bad_request(
            "invalid WeGame share code (expected 16..=256 characters of [A-Za-z0-9_-])",
        ));
    }
    Ok(trimmed.to_string())
}

// ---------------------------------------------------------------------------
// 1. `pobr debug wegame leagues`
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct WeGameLeague {
    pub league_id: String,
    pub name_zh: String,
    pub name_en: String,
    pub server: String,
    pub mode: String,
}

fn normalize_server_value(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "current" | "season" | "challenge" | "1" => "current".to_string(),
        "permanent" | "standard" | "2" => "permanent".to_string(),
        other => other.to_string(),
    }
}

fn normalize_mode_value(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "normal" | "softcore" | "standard" | "0" => "normal".to_string(),
        "hardcore" | "hc" | "1" => "hardcore".to_string(),
        "ssf" | "solo" | "2" => "ssf".to_string(),
        "hardcore_ssf" | "hardcore-ssf" | "hcssf" | "hc_ssf" | "3" => "hardcore_ssf".to_string(),
        other => other.to_string(),
    }
}

fn json_scalar_string(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn parse_league_entry(obj: &Map<String, Value>, fallback_id: Option<&str>) -> Option<WeGameLeague> {
    let league_id = ["iLeagueID", "league_id", "leagueId", "id", "value", "code"]
        .into_iter()
        .map(|k| json_scalar_string(obj.get(k)))
        .find(|s| !s.is_empty())
        .or_else(|| fallback_id.map(str::to_string))
        .unwrap_or_default();
    if league_id.is_empty() {
        return None;
    }

    let name_zh = [
        "LeagueNameCHS",
        "name_zh",
        "nameZh",
        "zh_name",
        "cn_name",
        "league_name",
        "label",
        "name",
    ]
    .into_iter()
    .map(|k| json_scalar_string(obj.get(k)))
    .find(|s| !s.is_empty())
    .unwrap_or_default();

    let name_en = [
        "LeagueNameEN",
        "name_en",
        "nameEn",
        "en_name",
        "english_name",
        "realm_name",
        "enName",
    ]
    .into_iter()
    .map(|k| json_scalar_string(obj.get(k)))
    .find(|s| !s.is_empty())
    .unwrap_or_default();

    let server_raw = ["serverType", "server_type", "server"]
        .into_iter()
        .map(|k| json_scalar_string(obj.get(k)))
        .find(|s| !s.is_empty())
        .unwrap_or_default();
    let mode_raw = ["modeType", "mode_type", "mode"]
        .into_iter()
        .map(|k| json_scalar_string(obj.get(k)))
        .find(|s| !s.is_empty())
        .unwrap_or_default();

    Some(WeGameLeague {
        league_id,
        name_zh,
        name_en,
        server: normalize_server_value(&server_raw),
        mode: normalize_mode_value(&mode_raw),
    })
}

pub fn parse_leagues_json(raw: &str) -> Result<Vec<WeGameLeague>, CliFailure> {
    let val: Value = serde_json::from_str(raw)
        .map_err(|e| CliFailure::network_error(format!("invalid WeGame leagues JSON: {e}")))?;
    let mut leagues = Vec::new();
    match val {
        Value::Array(arr) => {
            for item in arr {
                if let Value::Object(obj) = item
                    && let Some(entry) = parse_league_entry(&obj, None)
                {
                    leagues.push(entry);
                }
            }
        }
        Value::Object(obj) => {
            let list_arr = ["leagues", "list", "data", "items"]
                .into_iter()
                .find_map(|k| obj.get(k).and_then(Value::as_array));
            if let Some(arr) = list_arr {
                for item in arr {
                    if let Value::Object(entry_obj) = item
                        && let Some(entry) = parse_league_entry(entry_obj, None)
                    {
                        leagues.push(entry);
                    }
                }
            } else {
                for (k, v) in &obj {
                    if let Value::Object(entry_obj) = v
                        && let Some(entry) = parse_league_entry(entry_obj, Some(k))
                    {
                        leagues.push(entry);
                    }
                }
            }
        }
        _ => {
            return Err(CliFailure::network_error(
                "unexpected WeGame leagues JSON root type",
            ));
        }
    }
    Ok(leagues)
}

pub fn fetch_leagues(
    endpoints: &WeGameEndpoints,
    offline: bool,
) -> Result<Vec<WeGameLeague>, CliFailure> {
    ensure_online(offline)?;
    let raw = http::get_text(
        &endpoints.league_url,
        LEAGUE_BODY_LIMIT,
        endpoints.allow_insecure_loopback,
        "WeGame leagues",
    )?;
    parse_leagues_json(&raw)
}

pub fn debug_wegame_leagues(
    server: Option<WeGameServer>,
    mode: Option<WeGameMode>,
    offline: bool,
    endpoints: &WeGameEndpoints,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let mut leagues = fetch_leagues(endpoints, offline)?;
    if let Some(srv) = server {
        leagues.retain(|l| l.server.eq_ignore_ascii_case(srv.as_str()));
    }
    if let Some(m) = mode {
        leagues.retain(|l| l.mode.eq_ignore_ascii_case(m.as_str()));
    }
    if format.is_json() {
        return format.format_json(&leagues);
    }
    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["league_id", "name_zh", "name_en", "server", "mode"]);
            for l in &leagues {
                csv.row([
                    l.league_id.as_str(),
                    l.name_zh.as_str(),
                    l.name_en.as_str(),
                    l.server.as_str(),
                    l.mode.as_str(),
                ]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            for l in &leagues {
                let _ = writeln!(
                    s,
                    "{} | {} ({}) [{}/{}]",
                    l.league_id, l.name_zh, l.name_en, l.server, l.mode
                );
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

// ---------------------------------------------------------------------------
// 2. `pobr debug wegame build list`
// ---------------------------------------------------------------------------

pub struct WeGameBuildListOpts {
    pub league: Option<String>,
    pub server: Option<WeGameServer>,
    pub mode: Option<WeGameMode>,
    pub base_class: Option<String>,
    pub ascendancy: Option<String>,
    pub limit: usize,
    pub offset: usize,
    pub offline: bool,
}

/// Strictly privacy-safe ladder entry: NEVER holds `account_name`, `role_id`, or `role_name`.
#[derive(Debug, Clone, Serialize)]
pub struct WeGameRankRow {
    pub rank: u64,
    pub class: String,
    pub level: u64,
    pub main_skill: String,
    pub dps: u64,
    pub summary: String,
    pub url: String,
}

fn is_wegame_upstream_error(result: &Value, role_loaded: bool) -> bool {
    let code = result.get("error_code").and_then(Value::as_i64);
    let message = result
        .get("error_message")
        .and_then(Value::as_str)
        .unwrap_or("");
    let has_comm_err = message.contains("WG_COMM_ERR_")
        || message
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .any(|tok| tok == "RequestFail");
    let has_5xx_status = message.contains("status[5")
        && message.split("status[").skip(1).any(|rest| {
            let bytes = rest.as_bytes();
            bytes.len() >= 4
                && bytes[0] == b'5'
                && bytes[1].is_ascii_digit()
                && bytes[2].is_ascii_digit()
                && bytes[3] == b']'
        });
    code == Some(8000014)
        || has_comm_err
        || (role_loaded && code == Some(8000114) && has_5xx_status)
}

fn call_profile_rpc(
    endpoints: &WeGameEndpoints,
    method: &str,
    payload: &Value,
) -> Result<Value, CliFailure> {
    let base = endpoints.profile_api_base.trim_end_matches('/');
    let url = format!("{base}/{method}");
    let body = serde_json::to_string(payload)?;
    let raw = http::post_json(
        &url,
        &body,
        PROFILE_BODY_LIMIT,
        endpoints.allow_insecure_loopback,
        &format!("WeGame {method}"),
    )?;
    serde_json::from_str(&raw).map_err(|e| {
        CliFailure::network_error(format!("WeGame {method}: malformed JSON response: {e}"))
    })
}

fn extract_rank_items(resp: &Value) -> &[Value] {
    for key in [
        "entries",
        "rank_list",
        "ranks",
        "list",
        "items",
        "roles",
        "data",
    ] {
        if let Some(arr) = resp.get(key).and_then(Value::as_array) {
            return arr.as_slice();
        }
    }
    if let Some(data) = resp.get("data").and_then(Value::as_object) {
        for key in ["entries", "rank_list", "ranks", "list", "items", "roles"] {
            if let Some(arr) = data.get(key).and_then(Value::as_array) {
                return arr.as_slice();
            }
        }
    }
    &[]
}

fn parse_dps_scalar(v: &Value) -> Option<u64> {
    v.as_u64()
        .or_else(|| v.as_f64().map(|f| f.round().max(0.0) as u64))
        .or_else(|| {
            v.as_str().and_then(|s| {
                let t = s.trim();
                t.parse::<u64>()
                    .ok()
                    .or_else(|| t.parse::<f64>().ok().map(|f| f.round().max(0.0) as u64))
            })
        })
}

fn extract_main_skill_and_dps(item: &Value) -> (String, u64) {
    let explicit_skill = ["main_skill", "main_skill_name", "skill_name", "skill"]
        .into_iter()
        .filter_map(|k| item.get(k).and_then(Value::as_str))
        .map(str::trim)
        .find(|s| !s.is_empty())
        .map(str::to_string);
    let explicit_dps = item
        .get("dps")
        .or_else(|| item.get("main_skill_dps"))
        .or_else(|| item.get("panel_dps"))
        .and_then(parse_dps_scalar);

    let mut best_skill: Option<(String, u64)> = None;
    if let Some(skills) = item.get("skills").and_then(Value::as_array) {
        for s in skills {
            if let Some(name) = s.as_str().map(str::trim).filter(|n| !n.is_empty()) {
                if best_skill.is_none() {
                    best_skill = Some((name.to_string(), 0));
                }
                continue;
            }
            let name = s
                .get("name")
                .or_else(|| s.get("skill_name"))
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let dps = s
                .get("total_dps")
                .or_else(|| s.get("dps"))
                .and_then(parse_dps_scalar)
                .unwrap_or(0);
            if !name.is_empty()
                && best_skill
                    .as_ref()
                    .is_none_or(|(_, best_dps)| dps > *best_dps)
            {
                best_skill = Some((name.to_string(), dps));
            }
        }
    }

    let skill = explicit_skill
        .or_else(|| best_skill.as_ref().map(|(n, _)| n.clone()))
        .unwrap_or_default();
    let dps = explicit_dps
        .or_else(|| best_skill.map(|(_, d)| d))
        .unwrap_or(0);
    (skill, dps)
}

fn parse_rank_row(item: &Value, fallback_rank: u64) -> WeGameRankRow {
    let rank = item
        .get("rank")
        .or_else(|| item.get("ranking"))
        .and_then(Value::as_u64)
        .filter(|&r| r > 0)
        .unwrap_or(fallback_rank);
    let class = [
        "role_class_name",
        "ascendancy_class",
        "ascendancy",
        "class_name",
        "class",
        "base_class",
    ]
    .into_iter()
    .filter_map(|k| item.get(k).and_then(Value::as_str))
    .map(str::trim)
    .find(|s| !s.is_empty())
    .unwrap_or("")
    .to_string();
    let level = item
        .get("level")
        .or_else(|| item.get("role_level"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let (main_skill, dps) = extract_main_skill_and_dps(item);
    let share_code = ["share_code", "share_key", "shareCode"]
        .into_iter()
        .filter_map(|k| item.get(k).and_then(Value::as_str))
        .map(str::trim)
        .find(|s| is_valid_share_code(s))
        .unwrap_or("");
    let url = if share_code.is_empty() {
        String::new()
    } else {
        format!("https://www.wegame.com.cn/helper/poe2/#/share/{share_code}")
    };

    let mut summary = if level > 0 && !class.is_empty() {
        format!("Lv{level} {class}")
    } else if !class.is_empty() {
        class.clone()
    } else {
        format!("Lv{level}")
    };
    if !main_skill.is_empty() {
        if dps > 0 {
            let _ = write!(summary, " | {main_skill} ({dps} DPS)");
        } else {
            let _ = write!(summary, " | {main_skill}");
        }
    } else if dps > 0 {
        let _ = write!(summary, " ({dps} DPS)");
    }

    WeGameRankRow {
        rank,
        class,
        level,
        main_skill,
        dps,
        summary,
        url,
    }
}

pub fn debug_wegame_build_list(
    opts: &WeGameBuildListOpts,
    endpoints: &WeGameEndpoints,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    ensure_online(opts.offline)?;

    let league_id = match opts.league.as_deref().map(str::trim) {
        None | Some("") | Some("auto") => {
            let want_server = opts.server.unwrap_or(WeGameServer::Current).as_str();
            let want_mode = opts.mode.unwrap_or(WeGameMode::Normal).as_str();
            let leagues = fetch_leagues(endpoints, opts.offline)?;
            let matched = leagues
                .iter()
                .find(|l| {
                    l.server.eq_ignore_ascii_case(want_server)
                        && l.mode.eq_ignore_ascii_case(want_mode)
                })
                .or_else(|| {
                    (opts.mode.is_none())
                        .then(|| {
                            leagues
                                .iter()
                                .find(|l| l.server.eq_ignore_ascii_case(want_server))
                        })
                        .flatten()
                })
                .or_else(|| {
                    (opts.server.is_none() && opts.mode.is_none())
                        .then(|| leagues.first())
                        .flatten()
                });
            matched.map(|l| l.league_id.clone()).ok_or_else(|| {
                CliFailure::network_error(format!(
                    "no WeGame league found matching server={want_server} mode={want_mode}"
                ))
            })?
        }
        Some(explicit) => explicit.to_string(),
    };

    let target_limit = opts.limit.min(MAX_RANK_ROWS);
    let mut filters = vec![json!({
        "key": "league_id",
        "value": league_id,
        "operator": "="
    })];
    if let Some(cls) = opts
        .base_class
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        filters.push(json!({
            "key": "base_class",
            "value": cls,
            "operator": "="
        }));
    }
    if let Some(asc) = opts
        .ascendancy
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        filters.push(json!({
            "key": "ascendancy_class",
            "value": asc,
            "operator": "="
        }));
    }

    let mut rows: Vec<WeGameRankRow> = Vec::new();
    let mut offset = opts.offset;

    while rows.len() < target_limit {
        let payload = json!({
            "role_id": "",
            "offset": offset,
            "limit": RANK_PAGE_SIZE,
            "filters": filters,
            "from_src": "poe2_helper"
        });
        let mut resp = call_profile_rpc(endpoints, "GetRank", &payload)?;
        if let Some(res) = resp.get("result").filter(|v| v.is_object())
            && res.get("error_code").and_then(Value::as_i64) != Some(0)
            && is_wegame_upstream_error(res, false)
        {
            resp = call_profile_rpc(endpoints, "GetRank", &payload)?;
        }
        let Some(res) = resp.get("result").filter(|v| v.is_object()) else {
            return Err(CliFailure::network_error(
                "WeGame GetRank returned malformed response (missing result object)",
            ));
        };
        let code = res.get("error_code").and_then(Value::as_i64);
        if code != Some(0) {
            return Err(CliFailure::network_error(format!(
                "WeGame GetRank failed (error_code={})",
                code.map_or_else(|| "missing".to_string(), |c| c.to_string())
            )));
        }

        let page = extract_rank_items(&resp);
        if page.is_empty() {
            break;
        }
        for (i, item) in page.iter().enumerate() {
            if rows.len() >= target_limit {
                break;
            }
            let fallback_rank = (offset as u64).saturating_add(i as u64).saturating_add(1);
            rows.push(parse_rank_row(item, fallback_rank));
        }
        if page.len() < RANK_PAGE_SIZE
            || resp.get("has_next").and_then(Value::as_i64) == Some(0)
            || resp.get("has_next").and_then(Value::as_bool) == Some(false)
        {
            break;
        }
        offset = match offset.checked_add(page.len()) {
            Some(next) => next,
            None => break,
        };
    }

    if format.is_json() {
        return format.format_json(&json!({
            "league_id": league_id,
            "offset": opts.offset,
            "count": rows.len(),
            "builds": rows,
        }));
    }

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&[
                "rank",
                "class",
                "level",
                "main_skill",
                "dps",
                "summary",
                "url",
            ]);
            for r in &rows {
                csv.row([
                    &r.rank.to_string(),
                    r.class.as_str(),
                    &r.level.to_string(),
                    r.main_skill.as_str(),
                    &r.dps.to_string(),
                    r.summary.as_str(),
                    r.url.as_str(),
                ]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            for r in &rows {
                let _ = writeln!(s, "#{:<3} {} -> {}", r.rank, r.summary, r.url);
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

// ---------------------------------------------------------------------------
// 3. `pobr debug wegame build fetch`
// ---------------------------------------------------------------------------

/// Strips a WeGame item strictly to `web/public/_worker.js`'s `itemFields` allowlist.
pub fn strip_wegame_item_fields(item: &Value, depth: usize) -> Result<Value, CliFailure> {
    let Some(obj) = item.as_object() else {
        return Err(CliFailure::network_error(
            "invalid WeGame item (not an object)",
        ));
    };
    if depth > 8 {
        return Err(CliFailure::network_error(
            "invalid WeGame item (nesting depth > 8)",
        ));
    }
    let mut out = Map::new();
    for &key in ITEM_FIELD_ALLOWLIST {
        if let Some(val) = obj.get(key) {
            out.insert(key.to_string(), val.clone());
        }
    }
    if let Some(socketed) = obj.get("socketedItems").and_then(Value::as_array) {
        let mut stripped = Vec::with_capacity(socketed.len());
        for child in socketed {
            stripped.push(strip_wegame_item_fields(child, depth + 1)?);
        }
        out.insert("socketedItems".to_string(), Value::Array(stripped));
    }
    Ok(Value::Object(out))
}

/// Fetches the 5 public WeGame Profile RPCs, applies single transient retry,
/// and strips the merged payload strictly to the privacy-safe `format: "wegame"` v1 schema.
pub fn fetch_stripped_wegame_share(
    url_or_code: &str,
    endpoints: &WeGameEndpoints,
    offline: bool,
) -> Result<Value, CliFailure> {
    let code = parse_share_key(url_or_code)?;
    ensure_online(offline)?;

    let methods = [
        "GetRoleInfo",
        "GetEquipments",
        "GetTalentTree",
        "GetJewels",
        "GetSkills",
    ];
    let payload = json!({
        "share_code": code,
        "area": 0,
        "from_src": "poe2_helper"
    });

    let mut responses: Vec<Value> = Vec::with_capacity(methods.len());
    for method in methods {
        responses.push(call_profile_rpc(endpoints, method, &payload)?);
    }

    // Retry transient WeGame RPC failures once per failed sub-call (matching `_worker.js:81-94`).
    let role_ok = responses[0]
        .get("result")
        .and_then(|r| r.get("error_code"))
        .and_then(Value::as_i64)
        == Some(0);
    let retry_indices: Vec<usize> = responses
        .iter()
        .enumerate()
        .filter_map(|(i, data)| {
            let res = data.get("result")?;
            let ok = res.get("error_code").and_then(Value::as_i64) == Some(0);
            (!ok && is_wegame_upstream_error(res, i > 0 && role_ok)).then_some(i)
        })
        .collect();
    if !retry_indices.is_empty() && (role_ok || retry_indices.contains(&0)) {
        for idx in retry_indices {
            responses[idx] = call_profile_rpc(endpoints, methods[idx], &payload)?;
        }
    }

    // Validate GetRoleInfo first, then the sibling responses (matching `_worker.js:97-115`).
    for (i, data) in responses.iter().enumerate() {
        let Some(result) = data.get("result").filter(|r| r.is_object()) else {
            return Err(CliFailure::network_error(format!(
                "WeGame {} returned an unexpected response",
                methods[i]
            )));
        };
        let err_code = result.get("error_code");
        if err_code.and_then(Value::as_i64) == Some(0) {
            continue;
        }
        if is_wegame_upstream_error(result, i > 0) {
            return Err(CliFailure::network_error(format!(
                "WeGame {} failed due to an upstream error",
                methods[i]
            )));
        }
        if !err_code.is_some_and(Value::is_number) {
            return Err(CliFailure::network_error(format!(
                "WeGame {} returned an unexpected response",
                methods[i]
            )));
        }
        return Err(CliFailure::network_error(format!(
            "WeGame {} failed; the share may have expired or been made private",
            methods[i]
        )));
    }

    let role = responses[0]
        .get("role")
        .and_then(Value::as_object)
        .ok_or_else(|| {
            CliFailure::network_error("incomplete WeGame share response (missing role)")
        })?;
    let equipments = responses[1]
        .get("equipments")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            CliFailure::network_error("incomplete WeGame share response (missing equipments)")
        })?;
    let talent_tree = responses[2]
        .get("talent_tree")
        .filter(|v| v.is_object())
        .ok_or_else(|| {
            CliFailure::network_error("incomplete WeGame share response (missing talent_tree)")
        })?;
    let jewel_data = responses[3]
        .get("jewel_data")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            CliFailure::network_error("incomplete WeGame share response (missing jewel_data)")
        })?;
    let skills = responses[4]
        .get("skills")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            CliFailure::network_error("incomplete WeGame share response (missing skills)")
        })?;

    let stripped_equip: Vec<Value> = equipments
        .iter()
        .map(|i| strip_wegame_item_fields(i, 0))
        .collect::<Result<_, _>>()?;
    let stripped_skills: Vec<Value> = skills
        .iter()
        .map(|i| strip_wegame_item_fields(i, 0))
        .collect::<Result<_, _>>()?;

    Ok(json!({
        "format": "wegame",
        "version": 1,
        "role": {
            "level": role.get("level").cloned().unwrap_or(Value::Null),
            "class_name": role.get("class_name").cloned().unwrap_or(Value::Null),
        },
        "equipments": stripped_equip,
        "talent_tree": talent_tree,
        "jewel_data": jewel_data,
        "skills": stripped_skills,
    }))
}

pub struct WeGameFetchOpts {
    pub url_or_code: String,
    pub out: Option<PathBuf>,
    pub raw_out: Option<PathBuf>,
    pub calc: bool,
    pub offline: bool,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn debug_wegame_build_fetch(
    opts: &WeGameFetchOpts,
    endpoints: &WeGameEndpoints,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let stripped = fetch_stripped_wegame_share(&opts.url_or_code, endpoints, opts.offline)?;
    let stripped_pretty = {
        let mut s = serde_json::to_string_pretty(&stripped)?;
        s.push('\n');
        s
    };

    if let Some(raw_path) = &opts.raw_out {
        atomic_write(raw_path, stripped_pretty.as_bytes())
            .map_err(|e| CliFailure::internal(format!("write {}: {e}", raw_path.display())))?;
    }

    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let decoded_json = decode::decode_build_file_json(
        &stripped_pretty,
        || Ok(Rc::clone(&rt.data)),
        || Ok(Rc::clone(&rt.game)),
        |line| rt.translate_wegame_line(line),
    )?;
    let (session, import_warnings) =
        SavedSession::from_decoded_json(&decoded_json, None, rt.data_version())?;

    if let Some(out_path) = &opts.out {
        session.validate()?;
        let mut saved_pretty = serde_json::to_string_pretty(&session)?;
        saved_pretty.push('\n');
        atomic_write(out_path, saved_pretty.as_bytes())
            .map_err(|e| CliFailure::internal(format!("write {}: {e}", out_path.display())))?;
    }

    let calc_summary: Option<Value> = if opts.calc {
        let mut calc_req = session_to_calc_request(&session, &CalcOverrides::default(), &rt)?;
        calc_req
            .as_object_mut()
            .unwrap()
            .insert("breakdowns".into(), json!([]));
        let raw_calc = calculate::calculate_build_json(
            &calc_req.to_string(),
            || Ok(Rc::clone(&rt.data)),
            || Ok(Rc::clone(&rt.game)),
            env!("CARGO_PKG_VERSION"),
            |text| rt.localize_input(text),
        )?;
        let val: Value = serde_json::from_str(&raw_calc)?;
        let stat = |id: &str| {
            val.get("stats")
                .and_then(Value::as_array)
                .and_then(|arr| {
                    arr.iter()
                        .find(|s| s.get("id").and_then(Value::as_str) == Some(id))
                        .and_then(|s| s.get("value").and_then(Value::as_f64))
                })
                .unwrap_or(0.0)
        };
        let player_dps = stat("CombinedDPS").max(stat("TotalDPS"));
        let minion_dps = stat("MainMinionDPS");
        Some(json!({
            "dps": if player_dps > 0.0 { player_dps } else { minion_dps },
            "hit_dps": stat("TotalDPS"),
            "minion_dps": minion_dps,
            "life": stat("Life"),
            "es": stat("EnergyShield"),
            "ehp": stat("TotalEHP"),
            "unsupported_modifiers": val.get("unsupported_modifiers").cloned().unwrap_or_else(|| json!([])),
            "item_errors": val.get("item_errors").cloned().unwrap_or_else(|| json!([])),
        }))
    } else {
        None
    };

    let ch = &session.state.character;
    let report = json!({
        "ok": true,
        "character": ch,
        "counts": {
            "items": session.state.items.len(),
            "flasks": session.state.flasks.len(),
            "skills": session.state.socket_groups.len(),
            "nodes": session.state.allocated_nodes.len(),
            "jewels": session.state.jewels.len(),
        },
        "saved_path": opts.out.as_ref().map(|p| p.display().to_string()),
        "raw_path": opts.raw_out.as_ref().map(|p| p.display().to_string()),
        "import_warnings": import_warnings,
        "calc": calc_summary,
    });

    if format.is_json() {
        return format.format_json(&report);
    }

    let asc = if ch.ascendancy_name.is_empty() {
        "Unascended"
    } else {
        ch.ascendancy_name.as_str()
    };
    let mut kv = vec![
        ("status", "ok".to_string()),
        (
            "character",
            format!("Lv{} {} ({asc})", ch.level, ch.class_name),
        ),
        ("items", session.state.items.len().to_string()),
        ("skills", session.state.socket_groups.len().to_string()),
        ("nodes", session.state.allocated_nodes.len().to_string()),
        ("jewels", session.state.jewels.len().to_string()),
        ("import_warnings", import_warnings.len().to_string()),
    ];
    if let Some(p) = &opts.out {
        kv.push(("saved_path", p.display().to_string()));
    }
    if let Some(p) = &opts.raw_out {
        kv.push(("raw_path", p.display().to_string()));
    }
    if let Some(c) = &calc_summary {
        kv.push(("dps", fmt_num(c["dps"].as_f64().unwrap_or(0.0))));
        let minion_dps = c["minion_dps"].as_f64().unwrap_or(0.0);
        if minion_dps > 0.0 {
            kv.push(("minion_dps", fmt_num(minion_dps)));
        }
        kv.push(("life", fmt_num(c["life"].as_f64().unwrap_or(0.0))));
        kv.push(("es", fmt_num(c["es"].as_f64().unwrap_or(0.0))));
        kv.push(("ehp", fmt_num(c["ehp"].as_f64().unwrap_or(0.0))));
        kv.push((
            "unsupported_modifiers",
            c["unsupported_modifiers"]
                .as_array()
                .map_or(0, Vec::len)
                .to_string(),
        ));
        kv.push((
            "item_errors",
            c["item_errors"].as_array().map_or(0, Vec::len).to_string(),
        ));
    }

    match format {
        OutputFormat::Csv => Ok(render_kv_csv(kv)),
        OutputFormat::Auto | OutputFormat::Text => Ok(render_kv_text(kv)),
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn share_key_validation_matches_worker_js_strictly() {
        let code = "AbCdEfGh12345678_-Zz";
        assert_eq!(
            parse_share_key(&format!(
                "https://www.wegame.com.cn/helper/poe2/#/share/{code}"
            ))
            .unwrap(),
            code
        );
        assert_eq!(
            parse_share_key(&format!(
                "https://www.wegame.com.cn/helper/poe2#/share/{code}/?from=web"
            ))
            .unwrap(),
            code
        );
        assert_eq!(parse_share_key(code).unwrap(), code);

        // Reject wrong protocol, host, port, credentials, path, or short code.
        for bad in [
            "http://www.wegame.com.cn/helper/poe2/#/share/AbCdEfGh12345678",
            "https://evil.example/helper/poe2/#/share/AbCdEfGh12345678",
            "https://www.wegame.com.cn:443/helper/poe2/#/share/AbCdEfGh12345678",
            "https://user@www.wegame.com.cn/helper/poe2/#/share/AbCdEfGh12345678",
            "https://www.wegame.com.cn/other/#/share/AbCdEfGh12345678",
            "https://www.wegame.com.cn/helper/poe2/#/share/short",
            "short",
            "bad$chars!12345678",
        ] {
            let err = parse_share_key(bad).unwrap_err();
            assert_eq!(err.code, "bad_request", "should reject {bad:?}");
        }
    }

    #[test]
    fn strip_item_fields_drops_pii_and_keeps_allowlist_and_socketed_items() {
        let raw = json!({
            "baseType": "Iron Ring",
            "name": "Test",
            "account_name": "secret_acct",
            "role_name": "secret_char",
            "role_id": "999999",
            "icon": "https://cdn.example/ring.png",
            "explicitMods": ["+50 to maximum Life"],
            "socketedItems": [{
                "baseType": "Soul Core",
                "account_name": "nested_secret",
                "runeMods": ["+10 to Strength"]
            }]
        });
        let stripped = strip_wegame_item_fields(&raw, 0).unwrap();
        let obj = stripped.as_object().unwrap();
        assert_eq!(obj.get("baseType").unwrap(), "Iron Ring");
        assert!(!obj.contains_key("account_name"));
        assert!(!obj.contains_key("role_name"));
        assert!(!obj.contains_key("role_id"));
        assert!(!obj.contains_key("icon"));
        let nested = obj["socketedItems"][0].as_object().unwrap();
        assert_eq!(nested.get("baseType").unwrap(), "Soul Core");
        assert!(!nested.contains_key("account_name"));
    }
}
