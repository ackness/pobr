//! Extensible `pobr debug` namespace.
//!
//! Currently provides `pobr debug wegame` (`leagues`, `build list`, `build fetch`)
//! behind the optional `debug-net` feature (enabled by default in `apps/pobr-cli`).
//! All network operations strictly honor global `--offline` (exit code 5),
//! HTTPS-only production URLs, zero cookies, disabled redirects, size caps,
//! and immediate termination on HTTP 403/429 without retrying.

pub mod wegame;

use crate::error::CliFailure;

/// Hard-blocks any network operation when `--offline` is active.
pub fn ensure_online(offline: bool) -> Result<(), CliFailure> {
    if offline {
        return Err(CliFailure::network_error(
            "network access is disabled by `--offline`",
        ));
    }
    Ok(())
}

/// Validates that a production endpoint URL uses HTTPS (allowing plain HTTP ONLY
/// for explicit loopback `127.0.0.1` / `localhost` / `[::1]` test servers), and
/// rejects userinfo (`@`), invalid ports, or control characters.
pub fn validate_endpoint_url(url: &str, allow_insecure_loopback: bool) -> Result<(), CliFailure> {
    if url.bytes().any(|b| b.is_ascii_control() || b == b' ') {
        return Err(CliFailure::network_error(format!(
            "refusing malformed debug endpoint URL: {url}"
        )));
    }
    let (is_http, rest) = if let Some(r) = url.strip_prefix("https://") {
        (false, r)
    } else if allow_insecure_loopback && let Some(r) = url.strip_prefix("http://") {
        (true, r)
    } else {
        return Err(CliFailure::network_error(format!(
            "refusing non-HTTPS debug endpoint URL: {url}"
        )));
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() || authority.contains('@') {
        return Err(CliFailure::network_error(format!(
            "refusing debug endpoint URL with empty authority or credentials: {url}"
        )));
    }
    let (host, port_opt) = if let Some(after_bracket) = authority.strip_prefix('[') {
        let Some((ipv6, tail)) = after_bracket.split_once(']') else {
            return Err(CliFailure::network_error(format!(
                "refusing debug endpoint URL with malformed IPv6 host: {url}"
            )));
        };
        let port = if tail.is_empty() {
            None
        } else if let Some(p) = tail.strip_prefix(':') {
            Some(p)
        } else {
            return Err(CliFailure::network_error(format!(
                "refusing debug endpoint URL with malformed host/port: {url}"
            )));
        };
        (format!("[{ipv6}]"), port)
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        (h.to_string(), Some(p))
    } else {
        (authority.to_string(), None)
    };
    if host.is_empty() {
        return Err(CliFailure::network_error(format!(
            "refusing debug endpoint URL with empty host: {url}"
        )));
    }
    if let Some(port_str) = port_opt {
        let parsed = port_str.parse::<u16>().ok().filter(|&p| p > 0);
        if parsed.is_none() {
            return Err(CliFailure::network_error(format!(
                "refusing debug endpoint URL with invalid port: {url}"
            )));
        }
    }
    if is_http {
        let host_lower = host.to_ascii_lowercase();
        if !matches!(host_lower.as_str(), "127.0.0.1" | "localhost" | "[::1]") {
            return Err(CliFailure::network_error(format!(
                "refusing non-loopback HTTP debug endpoint URL: {url}"
            )));
        }
    }
    Ok(())
}

#[cfg(feature = "debug-net")]
pub(crate) mod http {
    use std::sync::OnceLock;
    use std::time::Duration;

    use crate::error::CliFailure;

    use super::validate_endpoint_url;

    const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

    fn shared_agent(allow_insecure_loopback: bool) -> &'static ureq::Agent {
        static HTTPS_AGENT: OnceLock<ureq::Agent> = OnceLock::new();
        static LOOPBACK_AGENT: OnceLock<ureq::Agent> = OnceLock::new();
        let build = |https_only: bool| {
            let config = ureq::Agent::config_builder()
                .https_only(https_only)
                .max_redirects(0)
                .max_redirects_will_error(false)
                .timeout_global(Some(REQUEST_TIMEOUT))
                .http_status_as_error(false)
                .build();
            ureq::Agent::new_with_config(config)
        };
        if allow_insecure_loopback {
            LOOPBACK_AGENT.get_or_init(|| build(false))
        } else {
            HTTPS_AGENT.get_or_init(|| build(true))
        }
    }

    pub fn get_text(
        url: &str,
        max_bytes: usize,
        allow_insecure_loopback: bool,
        label: &str,
    ) -> Result<String, CliFailure> {
        validate_endpoint_url(url, allow_insecure_loopback)?;
        let agent = shared_agent(allow_insecure_loopback);
        let mut resp = agent
            .get(url)
            .header("accept", "application/json")
            .header("user-agent", concat!("pobr/", env!("CARGO_PKG_VERSION")))
            .call()
            .map_err(|e| CliFailure::network_error(format!("{label}: request failed: {e}")))?;
        read_checked_response(&mut resp, max_bytes, label)
    }

    pub fn post_json(
        url: &str,
        body: &str,
        max_bytes: usize,
        allow_insecure_loopback: bool,
        label: &str,
    ) -> Result<String, CliFailure> {
        validate_endpoint_url(url, allow_insecure_loopback)?;
        let agent = shared_agent(allow_insecure_loopback);
        let mut resp = agent
            .post(url)
            .header("content-type", "application/json")
            .header("accept", "application/json")
            .header("user-agent", concat!("pobr/", env!("CARGO_PKG_VERSION")))
            .send(body)
            .map_err(|e| CliFailure::network_error(format!("{label}: request failed: {e}")))?;
        read_checked_response(&mut resp, max_bytes, label)
    }

    fn read_checked_response(
        resp: &mut ureq::http::Response<ureq::Body>,
        max_bytes: usize,
        label: &str,
    ) -> Result<String, CliFailure> {
        let status = resp.status().as_u16();
        if status == 403 || status == 429 {
            return Err(CliFailure::network_error(format!(
                "{label}: HTTP {status} (forbidden or rate-limited; stopped immediately without retry)"
            )));
        }
        if (300..400).contains(&status) {
            return Err(CliFailure::network_error(format!(
                "{label}: HTTP {status} redirect rejected"
            )));
        }
        if !(200..300).contains(&status) {
            return Err(CliFailure::network_error(format!("{label}: HTTP {status}")));
        }
        // Read up to `max_bytes + 1` so responses strictly exceeding `max_bytes` fail deterministically.
        let bytes = resp
            .body_mut()
            .with_config()
            .limit((max_bytes as u64).saturating_add(1))
            .read_to_vec()
            .map_err(|e| CliFailure::network_error(format!("{label}: read body failed: {e}")))?;
        if bytes.len() > max_bytes {
            return Err(CliFailure::network_error(format!(
                "{label}: response exceeded {max_bytes} byte limit"
            )));
        }
        String::from_utf8(bytes)
            .map_err(|e| CliFailure::network_error(format!("{label}: response is not UTF-8: {e}")))
    }
}

#[cfg(not(feature = "debug-net"))]
pub(crate) mod http {
    use crate::error::CliFailure;

    pub fn get_text(
        _url: &str,
        _max_bytes: usize,
        _allow_insecure_loopback: bool,
        _label: &str,
    ) -> Result<String, CliFailure> {
        Err(CliFailure::network_error(
            "network debugging is disabled in this build (compiled without `debug-net` feature)",
        ))
    }

    pub fn post_json(
        _url: &str,
        _body: &str,
        _max_bytes: usize,
        _allow_insecure_loopback: bool,
        _label: &str,
    ) -> Result<String, CliFailure> {
        Err(CliFailure::network_error(
            "network debugging is disabled in this build (compiled without `debug-net` feature)",
        ))
    }
}
