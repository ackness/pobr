//! Zero-cookie public live network layer with short-TTL local caching for
//! `pobr econ`, `pobr trade live-*`, `pobr ninja`, and public build share URL
//! imports (`pobb.in`, `pastebin.com`, `poe2db.tw`, `wegame`).
//!
//! Security & hygiene invariants:
//! - **Zero cookies ever**: NEVER accepts, reads, stores, or transmits `POESESSID`
//!   or any `Cookie` header.
//! - **Offline hard-block**: every live call checks `ensure_online(offline)` first
//!   and exits with code `5` (`network_error`) without touching sockets.
//! - **HTTPS-only in production**: plain HTTP is permitted ONLY on explicit
//!   loopback (`127.0.0.1` / `localhost` / `[::1]`) test endpoints.
//! - **Immediate stop on HTTP 403/429**: NEVER retries or bypasses rate limits
//!   or anti-bot gates.

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use pobr_gamedata::sha256_hex;
use serde::{Deserialize, Serialize};

use crate::debug_cmd::{ensure_online, http};
use crate::error::CliFailure;
use crate::io::atomic_write;

pub const DEFAULT_TRADE2_API_BASE: &str = "https://www.pathofexile.com";
pub const DEFAULT_POE2SCOUT_API_BASE: &str = "https://poe2scout.com";
pub const DEFAULT_NINJA_API_BASE: &str = "https://poe.ninja";
pub const DEFAULT_POBBIN_BASE: &str = "https://pobb.in";
pub const DEFAULT_PASTEBIN_BASE: &str = "https://pastebin.com";
pub const DEFAULT_POE2DB_BASE: &str = "https://poe2db.tw";

pub const MAX_LIVE_JSON_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_SHARE_CODE_BYTES: usize = 512 * 1024;

#[derive(Debug, Clone)]
pub struct LiveEndpoints {
    pub trade2_base: String,
    pub poe2scout_base: String,
    pub ninja_base: String,
    pub pobbin_base: String,
    pub pastebin_base: String,
    pub poe2db_base: String,
    pub allow_insecure_loopback: bool,
}

impl Default for LiveEndpoints {
    fn default() -> Self {
        Self {
            trade2_base: DEFAULT_TRADE2_API_BASE.to_string(),
            poe2scout_base: DEFAULT_POE2SCOUT_API_BASE.to_string(),
            ninja_base: DEFAULT_NINJA_API_BASE.to_string(),
            pobbin_base: DEFAULT_POBBIN_BASE.to_string(),
            pastebin_base: DEFAULT_PASTEBIN_BASE.to_string(),
            poe2db_base: DEFAULT_POE2DB_BASE.to_string(),
            allow_insecure_loopback: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct NetCacheEntry {
    fetched_at: u64,
    ttl_secs: u64,
    body: String,
}

#[derive(Debug, Clone)]
pub struct LiveResponse {
    pub body: String,
    pub fetched_at: u64,
    pub cached: bool,
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn net_cache_dir() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("POBR_NET_CACHE_DIR")
        && !explicit.trim().is_empty()
    {
        return Some(PathBuf::from(explicit));
    }
    if let Ok(xdg) = std::env::var("XDG_CACHE_HOME")
        && !xdg.trim().is_empty()
    {
        return Some(PathBuf::from(xdg).join("pobr").join("net-cache"));
    }
    std::env::var_os("HOME").map(|h| {
        PathBuf::from(h)
            .join(".cache")
            .join("pobr")
            .join("net-cache")
    })
}

fn cache_file(cache_key: &str) -> Option<PathBuf> {
    let dir = net_cache_dir()?;
    let hash = sha256_hex(cache_key.as_bytes());
    Some(dir.join(format!("{}.json", &hash[..24])))
}

fn try_read_cache(cache_key: &str) -> Option<LiveResponse> {
    let path = cache_file(cache_key)?;
    let raw = fs::read_to_string(path).ok()?;
    let entry: NetCacheEntry = serde_json::from_str(&raw).ok()?;
    if now_unix().saturating_sub(entry.fetched_at) <= entry.ttl_secs {
        Some(LiveResponse {
            body: entry.body,
            fetched_at: entry.fetched_at,
            cached: true,
        })
    } else {
        None
    }
}

fn try_write_cache(cache_key: &str, ttl_secs: u64, body: &str, fetched_at: u64) {
    if ttl_secs == 0 {
        return;
    }
    let Some(path) = cache_file(cache_key) else {
        return;
    };
    let entry = NetCacheEntry {
        fetched_at,
        ttl_secs,
        body: body.to_string(),
    };
    if let Ok(serialized) = serde_json::to_string(&entry) {
        let _ = atomic_write(&path, serialized.as_bytes());
    }
}

/// Zero-cookie GET with `--offline` enforcement and optional short-TTL local caching.
pub fn live_get(
    url: &str,
    offline: bool,
    ttl_secs: u64,
    no_cache: bool,
    max_bytes: usize,
    allow_insecure_loopback: bool,
    label: &str,
) -> Result<LiveResponse, CliFailure> {
    ensure_online(offline)?;
    let cache_key = format!("GET:{url}");
    if !no_cache
        && ttl_secs > 0
        && let Some(hit) = try_read_cache(&cache_key)
    {
        return Ok(hit);
    }
    let body = http::get_text(url, max_bytes, allow_insecure_loopback, label)?;
    let fetched_at = now_unix();
    if !no_cache {
        try_write_cache(&cache_key, ttl_secs, &body, fetched_at);
    }
    Ok(LiveResponse {
        body,
        fetched_at,
        cached: false,
    })
}

/// Zero-cookie POST JSON with `--offline` enforcement and optional short-TTL caching.
#[allow(clippy::too_many_arguments)]
pub fn live_post_json(
    url: &str,
    body_json: &str,
    offline: bool,
    ttl_secs: u64,
    no_cache: bool,
    max_bytes: usize,
    allow_insecure_loopback: bool,
    label: &str,
) -> Result<LiveResponse, CliFailure> {
    ensure_online(offline)?;
    let cache_key = format!("POST:{url}:{body_json}");
    if !no_cache
        && ttl_secs > 0
        && let Some(hit) = try_read_cache(&cache_key)
    {
        return Ok(hit);
    }
    let body = http::post_json(url, body_json, max_bytes, allow_insecure_loopback, label)?;
    let fetched_at = now_unix();
    if !no_cache {
        try_write_cache(&cache_key, ttl_secs, &body, fetched_at);
    }
    Ok(LiveResponse {
        body,
        fetched_at,
        cached: false,
    })
}

/// Minimal URL percent-encoder for query parameters and league path segments.
pub fn pct_encode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            use std::fmt::Write as _;
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// Resolves a public PoE2 build share URL (`pobb.in`, `pastebin.com`, `poe2db.tw`,
/// or `wegame.com.cn`) into raw build text / JSON without cookies.
pub fn fetch_public_share_url(
    url: &str,
    offline: bool,
    endpoints: &LiveEndpoints,
) -> Result<String, CliFailure> {
    ensure_online(offline)?;
    let trimmed = url.trim();

    // 1. WeGame share link -> reuse existing PII-stripped WeGame fetcher.
    if trimmed.contains("wegame.com.cn") {
        let payload = crate::debug_cmd::wegame::fetch_stripped_wegame_share(
            trimmed,
            &crate::debug_cmd::wegame::WeGameEndpoints::default(),
            offline,
        )?;
        return Ok(payload.to_string());
    }

    // 2. pobb.in/<id> -> https://pobb.in/<id>/raw
    if let Some(rest) = trimmed
        .strip_prefix("https://pobb.in/")
        .or_else(|| trimmed.strip_prefix("http://pobb.in/"))
    {
        let id = rest
            .trim_end_matches("/raw")
            .trim_matches('/')
            .split(['/', '?', '#'])
            .next()
            .unwrap_or("");
        if id.is_empty()
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(CliFailure::bad_request(format!(
                "invalid pobb.in share URL: {trimmed}"
            )));
        }
        let target = format!("{}/{id}/raw", endpoints.pobbin_base.trim_end_matches('/'));
        return Ok(live_get(
            &target,
            offline,
            0,
            true,
            MAX_SHARE_CODE_BYTES,
            endpoints.allow_insecure_loopback,
            "pobb.in",
        )?
        .body);
    }

    // 3. pastebin.com/<id> -> https://pastebin.com/raw/<id>
    if let Some(rest) = trimmed
        .strip_prefix("https://pastebin.com/")
        .or_else(|| trimmed.strip_prefix("http://pastebin.com/"))
    {
        let cleaned = rest.strip_prefix("raw/").unwrap_or(rest).trim_matches('/');
        let id = cleaned.split(['/', '?', '#']).next().unwrap_or("");
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err(CliFailure::bad_request(format!(
                "invalid pastebin.com URL: {trimmed}"
            )));
        }
        let target = format!("{}/raw/{id}", endpoints.pastebin_base.trim_end_matches('/'));
        return Ok(live_get(
            &target,
            offline,
            0,
            true,
            MAX_SHARE_CODE_BYTES,
            endpoints.allow_insecure_loopback,
            "pastebin",
        )?
        .body);
    }

    // 4. poe2db.tw public share / raw code URL
    if trimmed.starts_with("https://poe2db.tw/") {
        return Ok(live_get(
            trimmed,
            offline,
            0,
            true,
            MAX_SHARE_CODE_BYTES,
            endpoints.allow_insecure_loopback,
            "poe2db",
        )?
        .body);
    }

    Err(CliFailure::bad_request(format!(
        "unsupported build URL {trimmed:?}; supported public zero-cookie URLs: pobb.in, pastebin.com, poe2db.tw, wegame.com.cn"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    fn spawn_one_shot_http(
        status: u16,
        body: &'static str,
    ) -> (String, thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let resp = format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
            req
        });
        (format!("http://{addr}/test"), handle)
    }

    #[test]
    fn offline_flag_hard_blocks_live_get_with_exit_code_5() {
        let err = live_get(
            "https://poe2scout.com/api/test",
            true,
            0,
            true,
            1024,
            false,
            "test",
        )
        .unwrap_err();
        assert_eq!(err.exit_code, crate::error::EXIT_NETWORK_ERROR);
    }

    #[test]
    fn live_get_sends_zero_cookies_and_stops_immediately_on_429() {
        let (url, handle) = spawn_one_shot_http(200, r#"{"ok":true}"#);
        let res = live_get(&url, false, 0, true, 1024, true, "mock").unwrap();
        assert_eq!(res.body, r#"{"ok":true}"#);
        let raw_req = handle.join().unwrap();
        assert!(
            !raw_req.to_ascii_lowercase().contains("cookie:"),
            "request must never send Cookie header: {raw_req}"
        );

        let (url429, handle429) = spawn_one_shot_http(429, "rate limited");
        let err = live_get(&url429, false, 0, true, 1024, true, "mock429").unwrap_err();
        let _ = handle429.join();
        assert_eq!(err.exit_code, crate::error::EXIT_NETWORK_ERROR);
        assert!(err.message.contains("429"));
    }
}
