//! The ledger of a build's lines ([`crate::usage::line_usage`]) for a
//! [`CalculateBuildRequest`]: every line of the build's items, limbs, flasks,
//! jewels, allocated nodes and config with what the calculation did with it.

use serde::Serialize;

use super::ApiError;
use super::request::{
    CalculateBuildRequest, SlotIssue, apply_request_overrides_with,
    import_build_from_request_with_classes, orchestrator_options_with,
};
use crate::BuildData;
use crate::usage::LineUsage;

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct LineUsageResponse {
    pub usage: LineUsage,
    /// The items whose text could not be read, as `calculate_build_json`
    /// reports them: the ledger is of a character without them.
    pub item_errors: Vec<SlotIssue>,
}

/// Computes the line-usage ledger for a build request.
pub fn line_usage_json<D>(
    request_json: &str,
    get_data: impl FnOnce() -> Result<D, ApiError>,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<String, ApiError>
where
    D: std::ops::Deref<Target = BuildData>,
{
    let req: CalculateBuildRequest = serde_json::from_slice(request_json.as_bytes())
        .map_err(|e| ApiError::bad_request(format!("invalid request json: {e}")))?;
    let data = get_data()?;
    let (mut build, mut item_errors) =
        import_build_from_request_with_classes(&req, &data.passive_classes)?;
    item_errors.extend(apply_request_overrides_with(
        &mut build, &req, &data, localize,
    )?);
    let options = orchestrator_options_with(&req, localize)?;
    let diagnosis =
        crate::diagnose(&build, &data, &options).map_err(|e| format!("diagnose: {e}"))?;
    let response = LineUsageResponse {
        usage: crate::usage::line_usage(&diagnosis, &build, &data),
        item_errors,
    };
    Ok(serde_json::to_string(&response).map_err(|e| format!("serialize: {e}"))?)
}
