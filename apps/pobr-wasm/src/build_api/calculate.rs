//! Thin adapter over [`pobr_build::api::calculate`], owning the thread-local
//! snapshot LRU cache and response cache keys.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use pobr_build::api::calculate::{self as api_calc, CalculationSnapshot, selection_cache_key};

use super::request::CalculateBuildRequest;
use super::{ApiError, localize_input_text};
use crate::state;

const SNAPSHOT_CAP: usize = 2;

thread_local! {
    static SNAPSHOTS: RefCell<VecDeque<(String, Rc<CalculationSnapshot>)>> =
        const { RefCell::new(VecDeque::new()) };
}

pub(crate) fn clear_snapshots() {
    SNAPSHOTS.with_borrow_mut(VecDeque::clear);
}

fn cached_snapshot(
    key: String,
    calculate: impl FnOnce() -> Result<CalculationSnapshot, ApiError>,
) -> Result<Rc<CalculationSnapshot>, ApiError> {
    let hit = SNAPSHOTS.with_borrow_mut(|snapshots| {
        let position = snapshots.iter().position(|(cached, _)| *cached == key)?;
        let entry = snapshots.remove(position)?;
        let snapshot = entry.1.clone();
        snapshots.push_back(entry);
        Some(snapshot)
    });
    if let Some(snapshot) = hit {
        return Ok(snapshot);
    }
    let snapshot = Rc::new(calculate()?);
    SNAPSHOTS.with_borrow_mut(|snapshots| {
        if snapshots.len() >= SNAPSHOT_CAP {
            snapshots.pop_front();
        }
        snapshots.push_back((key, snapshot.clone()));
    });
    Ok(snapshot)
}

pub fn breakdown_descriptors_json() -> Result<String, String> {
    api_calc::breakdown_descriptors_json().map_err(ApiError::into_json)
}

pub fn calculate_build_json(request_json: &str) -> Result<String, String> {
    let key = selection_cache_key(request_json, true, false);
    state::cached_response_keyed("calculate_build", key, || {
        calculate_build_impl(request_json).map_err(ApiError::into_json)
    })
}

fn calculate_build_impl(request_json: &str) -> Result<String, ApiError> {
    let req: CalculateBuildRequest = serde_json::from_slice(request_json.as_bytes())
        .map_err(|e| ApiError::bad_request(format!("invalid request json: {e}")))?;
    let data = state::build_data().map_err(ApiError::not_initialized)?;
    let snapshot = cached_snapshot(selection_cache_key(request_json, true, true), || {
        api_calc::calculate_snapshot(
            &req,
            || Ok(Rc::clone(&data)),
            || state::game_data().map_err(ApiError::not_initialized),
            env!("CARGO_PKG_VERSION"),
            localize_input_text,
            |build, data, req| {
                let encoded = state::cached_response_keyed(
                    "full_dps",
                    selection_cache_key(request_json, true, true),
                    || -> Result<String, ApiError> {
                        let full = pobr_build::api::request::full_dps_for_build(
                            build,
                            data,
                            req,
                            localize_input_text,
                        )?;
                        serde_json::to_string(&full)
                            .map_err(|e| ApiError::from(format!("serialize Full DPS: {e}")))
                    },
                )?;
                serde_json::from_slice(encoded.as_bytes())
                    .map_err(|e| ApiError::from(format!("read cached Full DPS: {e}")))
            },
        )
    })?;
    api_calc::render_snapshot(&snapshot, &data, &req)
}

pub fn skill_metrics_json(request_json: &str) -> Result<String, String> {
    let key = selection_cache_key(request_json, true, true);
    state::cached_response_keyed("skill_metrics", key, || {
        api_calc::skill_metrics_json(
            request_json,
            || state::build_data().map_err(ApiError::not_initialized),
            localize_input_text,
        )
        .map_err(ApiError::into_json)
    })
}

#[cfg(test)]
mod detail_request_tests {
    use super::*;

    #[test]
    fn cached_api_error_is_serialized_once_without_double_wrapping() {
        let compute = || -> Result<String, ApiError> {
            state::cached_response_keyed(
                "api_error_no_double_wrap_test",
                "key".to_string(),
                || -> Result<String, ApiError> {
                    Err(ApiError::bad_request("invalid slot").with_slot("weapon1"))
                },
            )?;
            Ok(String::new())
        };
        let err_json = compute().map_err(ApiError::into_json).unwrap_err();
        let parsed: serde_json::Value =
            serde_json::from_str(&err_json).expect("valid ApiError JSON");
        assert_eq!(parsed["code"], "bad_request");
        assert_eq!(parsed["message"], "invalid slot");
        assert_eq!(parsed["slot"], "weapon1");
        assert!(
            serde_json::from_str::<serde_json::Value>(parsed["message"].as_str().unwrap()).is_err(),
            "message must not contain double-wrapped JSON: {err_json}"
        );
    }
}
