//! Game-planner `.build` export endpoint: thin adapter over
//! [`pobr_build::planner_file::encode_planner_files`]. Decoding a Build
//! Planner v1 `.build` is handled directly by
//! [`pobr_build::build_file::decode_build_file`] in `decode.rs`; this
//! module only remains for export.
use pobr_build::planner_file::{PlannerError, encode_planner_files};

use super::*;

/// Maps the domain error onto the contract's `{code, message}` shape.
/// `Host` errors are this adapter's own [`ApiError`]s and pass through
/// unchanged, so data-access failures keep their original classification.
fn api_error<E: Into<super::super::ApiError>>(error: PlannerError<E>) -> super::super::ApiError {
    match error {
        PlannerError::Decode(message) => super::super::ApiError::decode_error(message),
        PlannerError::BadRequest(message) => super::super::ApiError::bad_request(message),
        PlannerError::Load(error) => super::super::ApiError::from(error),
        PlannerError::Internal(message) => super::super::ApiError::from(message),
        PlannerError::Host(error) => error.into(),
    }
}

pub fn encode_build_file_json(request: &str) -> Result<String, String> {
    encode_planner_files(
        request,
        || state::build_data().map_err(super::super::ApiError::not_initialized),
        || state::game_data().map_err(super::super::ApiError::not_initialized),
    )
    .map_err(|error| api_error(error).into_json())
}
