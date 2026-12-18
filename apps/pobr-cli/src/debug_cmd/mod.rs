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
/// for explicit loopback `127.0.0.1` / `localhost` test servers).
pub fn validate_endpoint_url(url: &str, allow_insecure_loopback: bool) -> Result<(), CliFailure> {
    if url.starts_with("https://") {
        return Ok(());
    }
    if allow_insecure_loopback
        && (url.starts_with("http://127.0.0.1:")
            || url.starts_with("http://127.0.0.1/")
            || url.starts_with("http://localhost:")
            || url.starts_with("http://localhost/"))
    {
        return Ok(());
    }
    Err(CliFailure::network_error(format!(
        "refusing non-HTTPS debug endpoint URL: {url}"
    )))
}

#[cfg(feature = "debug-net")]
pub(crate) mod http {
    use std::time::Duration;

    use crate::error::CliFailure;

    use super::validate_endpoint_url;

    const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

    fn build_agent() -> ureq::Agent {
        let config = ureq::Agent::config_builder()
            .max_redirects(0)
            .max_redirects_will_error(false)
            .timeout_global(Some(REQUEST_TIMEOUT))
            .http_status_as_error(false)
            .build();
        ureq::Agent::new_with_config(config)
    }

    pub fn get_text(
        url: &str,
        max_bytes: usize,
        allow_insecure_loopback: bool,
        label: &str,
    ) -> Result<String, CliFailure> {
        validate_endpoint_url(url, allow_insecure_loopback)?;
        let agent = build_agent();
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
        let agent = build_agent();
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
