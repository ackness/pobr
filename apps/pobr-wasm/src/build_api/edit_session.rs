//! Thin thread-local WASM adapter over [`pobr_build::api::edit_session`].
//! One bounded editor session per runtime; one-shot API calls do not mutate it.

use std::cell::{Cell, RefCell};

use pobr_build::api::edit_session::{BuildPatchInput, EditSession, envelope};

use super::request::parse_request_item;
use super::{ApiError, localize_input_text};
use crate::state;

thread_local! {
    static ACTIVE: RefCell<Option<EditSession>> = const { RefCell::new(None) };
    // Never reset on data replacement: a stale patch cannot match a new session.
    static REVISION: Cell<u32> = const { Cell::new(0) };
}

pub(crate) fn clear_edit_session() {
    ACTIVE.with_borrow_mut(|active| *active = None);
}

fn next_revision() -> Result<u32, ApiError> {
    REVISION.with(|revision| {
        let next = revision
            .get()
            .checked_add(1)
            .ok_or_else(|| ApiError::from("edit revision exhausted".to_owned()))?;
        revision.set(next);
        Ok(next)
    })
}

fn start(request_json: &str) -> Result<(u32, String), ApiError> {
    let data = state::build_data().map_err(ApiError::not_initialized)?;
    let (session, revision, response) = EditSession::start(
        request_json,
        &data,
        || state::game_data().map_err(ApiError::not_initialized),
        env!("CARGO_PKG_VERSION"),
        localize_input_text,
        parse_request_item,
        next_revision,
    )?;
    ACTIVE.with_borrow_mut(|active| *active = Some(session));
    Ok((revision, response))
}

fn patch(revision: u32, patch_json: &str) -> Result<(u32, String), ApiError> {
    let input: BuildPatchInput = serde_json::from_slice(patch_json.as_bytes())
        .map_err(|e| ApiError::bad_request(format!("invalid build patch: {e}")))?;
    ACTIVE.with_borrow_mut(|active| {
        let edit = active
            .as_mut()
            .filter(|edit| edit.revision() == revision)
            .ok_or_else(|| ApiError::bad_request("stale build session revision"))?;
        let data = state::build_data().map_err(ApiError::not_initialized)?;
        edit.apply_patch(
            input,
            &data,
            || state::game_data().map_err(ApiError::not_initialized),
            env!("CARGO_PKG_VERSION"),
            localize_input_text,
            parse_request_item,
            next_revision,
        )
    })
}

pub fn start_build_session_json(request_json: &str) -> Result<String, String> {
    envelope(start(request_json))
}

pub fn apply_build_patch_json(revision: u32, patch_json: &str) -> Result<String, String> {
    envelope(patch(revision, patch_json))
}

#[cfg(all(feature = "test-real-data", not(test)))]
#[path = "../../tests/real_data/edit_session.rs"]
pub mod real_data;
