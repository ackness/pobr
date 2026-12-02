//! One bounded editor session per runtime. One-shot API calls do not mutate it.

use std::cell::{Cell, RefCell};

use pobr_build::build_session::{BuildPatch, BuildSession, EquipmentTarget};
use serde::Deserialize;
use serde_json::Value;

use super::calculate::calculate_retained_build;
use super::request::{
    BuildOverrideIssues, CalculateBuildRequest, SlotIssue, apply_build_overrides, config_overrides,
    equipment_slot, import_build_from_request, json_to_config_value, parse_equipment,
};
use super::{ApiError, localize_input_text};
use crate::state;

struct EditSession {
    revision: u32,
    build: BuildSession,
    request: CalculateBuildRequest,
    imported_issues: Vec<SlotIssue>,
    override_issues: BuildOverrideIssues,
}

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

/// Returns the normal calculation JSON and an opaque revision token. Parsing the
/// initial request is the only time this session needs the bulk equipment text.
fn start(request_json: &str) -> Result<(u32, String), ApiError> {
    let mut request: CalculateBuildRequest = serde_json::from_str(request_json)
        .map_err(|e| ApiError::bad_request(format!("invalid request json: {e}")))?;
    let data = state::build_data().map_err(ApiError::not_initialized)?;
    let (mut build, imported_issues) = import_build_from_request(&request)?;
    let override_issues = apply_build_overrides(&mut build, &request, &data)?;
    let build = BuildSession::new(build, config_overrides(&request)?, localize_input_text);
    let item_errors = override_issues.with_imported(imported_issues.clone());
    let response = calculate_retained_build(build.build(), &data, &request, &item_errors)?;
    // Keep only calculation/presentation options; the materialized build owns the inputs.
    request = CalculateBuildRequest {
        breakdowns: request.breakdowns,
        breakdown_actor: request.breakdown_actor,
        include_descriptors: request.include_descriptors,
        config_context: request.config_context,
        full_dps: request.full_dps,
        socket_groups: request
            .full_dps
            .then(|| request.socket_groups.take())
            .flatten(),
        mode_effective: request.mode_effective,
        enemy_tier: request.enemy_tier,
        extra_modifiers: request.extra_modifiers,
        ..Default::default()
    };
    let revision = next_revision()?;
    ACTIVE.with_borrow_mut(|active| {
        *active = Some(EditSession {
            revision,
            build,
            request,
            imported_issues,
            override_issues,
        });
    });
    Ok((revision, response))
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "BuildPatch", tag = "op", rename_all = "snake_case"))]
pub(super) enum BuildPatchInput {
    // `Value` requires the field to be present; explicit null removes the override.
    ConfigInput {
        key: String,
        #[cfg_attr(test, ts(as = "Option<pobr_data::build_config::ConfigInputJson>"))]
        value: Value,
    },
    EquipmentSlot {
        target: EquipmentTarget,
        slot: String,
        #[cfg_attr(test, ts(type = "string | null"))]
        text: Value,
        // Request order is observable in item_errors. Omitted on removal.
        #[cfg_attr(test, ts(optional))]
        index: Option<usize>,
    },
}

fn patch(revision: u32, patch_json: &str) -> Result<(u32, String), ApiError> {
    let patch = serde_json::from_str(patch_json)
        .map_err(|e| ApiError::bad_request(format!("invalid build patch: {e}")))?;
    ACTIVE.with_borrow_mut(|active| {
        let edit = active
            .as_mut()
            .filter(|edit| edit.revision == revision)
            .ok_or_else(|| ApiError::bad_request("stale build session revision"))?;
        let data = state::build_data().map_err(ApiError::not_initialized)?;
        let mut override_issues = None;
        let patch = match patch {
            BuildPatchInput::ConfigInput { key, value } => {
                let value = (!value.is_null())
                    .then(|| json_to_config_value(&value))
                    .transpose()
                    .map_err(ApiError::bad_request)?;
                BuildPatch::ConfigInput { key, value }
            }
            BuildPatchInput::EquipmentSlot {
                target,
                slot,
                text,
                index,
            } => {
                let slot = equipment_slot(&slot, target)?;
                let mut issues = edit.override_issues.clone();
                let entries = match target {
                    EquipmentTarget::Active => &mut issues.items,
                    EquipmentTarget::Alternate => &mut issues.alternate_items,
                };
                let entries = entries.as_mut().ok_or_else(|| {
                    ApiError::bad_request("equipment patch requires an explicit slot list")
                })?;
                let mut matching = entries
                    .iter()
                    .enumerate()
                    .filter(|(_, row)| row.slot == slot);
                let previous_index = matching.next().map(|(i, _)| i);
                if matching.next().is_some() {
                    return Err(ApiError::bad_request(
                        "cannot patch a duplicate equipment slot",
                    ));
                }
                if let Some(i) = previous_index {
                    entries.remove(i);
                }
                let item = match (text, index) {
                    (Value::Null, None) => None,
                    (Value::String(text), Some(index)) if index <= entries.len() => {
                        let (item, entry) = parse_equipment(slot, &text);
                        entries.insert(index, entry);
                        item
                    }
                    _ => {
                        return Err(ApiError::bad_request(
                            "invalid equipment patch text or index",
                        ));
                    }
                };
                override_issues = Some(issues);
                BuildPatch::EquipmentSlot { target, slot, item }
            }
        };
        let errors = override_issues
            .as_ref()
            .unwrap_or(&edit.override_issues)
            .with_imported(edit.imported_issues.clone());
        let next = next_revision()?;
        let response = edit
            .build
            .apply_patch(patch, localize_input_text, |build| {
                calculate_retained_build(build, &data, &edit.request, &errors)
            })?;
        if let Some(issues) = override_issues {
            edit.override_issues = issues;
        }
        edit.revision = next;
        Ok((next, response))
    })
}

// The production path embeds already-serialized calculation JSON. ts-rs
// describes the envelope without parsing or re-serializing that response.
#[cfg(test)]
#[derive(ts_rs::TS)]
#[allow(dead_code)]
pub(super) struct BuildSessionResponse {
    revision: u32,
    response: super::calculate::CalculateBuildResponse<'static>,
}

fn envelope(result: Result<(u32, String), ApiError>) -> Result<String, String> {
    let (revision, response) = result.map_err(ApiError::into_json)?;
    // `response` is already serialized by the shared calculation renderer.
    Ok(format!(
        r#"{{"revision":{revision},"response":{response}}}"#
    ))
}

pub fn start_build_session_json(request_json: &str) -> Result<String, String> {
    envelope(start(request_json))
}

pub fn apply_build_patch_json(revision: u32, patch_json: &str) -> Result<String, String> {
    envelope(patch(revision, patch_json))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::build_api::{calculate_build_json, request::ITEM_PARSE_CALLS};

    const RING: &str = "Rarity: RARE\nTest Ring\nSapphire Ring\nImplicits: 0\n+50 to maximum Life";
    const BOW: &str =
        "Rarity: RARE\nTest Bow\nCrude Bow\nImplicits: 0\nAdds 10 to 20 Physical Damage";
    const LOCALIZED_RING: &str =
        "Rarity: MAGIC\n奇异戒指\n蓝玉戒指\n+50 生命上限\n生命上限提高 10%";

    #[test]
    fn equipment_edits_parse_only_the_changed_slot_and_preserve_issue_order() {
        state::init_data_from_dir(pobr_gamedata::current_data_dir().to_str().unwrap()).unwrap();
        let mut request = json!({
            "character": {"level": 70, "class_name": "Witch"},
            "items": [
                {"slot":"weapon1","text":""}, {"slot":"ring1","text": RING},
                {"slot":"ring2","text":""}, {"slot":"amulet","text":""}
            ],
            "weapon_swap": {"active":1, "alternate_items":[{"slot":"weapon1","text":""}], "exclusive_nodes":[[],[]]},
            "flasks": [{"slot":"Flask 1","text":""}],
            "breakdowns": []
        });
        let (mut revision, initial) = start(&request.to_string()).unwrap();
        let full = |request: &Value| {
            serde_json::from_str::<Value>(&calculate_build_json(&request.to_string()).unwrap())
                .unwrap()
        };
        assert_eq!(
            serde_json::from_str::<Value>(&initial).unwrap(),
            full(&request)
        );
        for (target, slot, text, index) in [
            ("active", "ring1", Some(""), Some(3)),
            ("active", "ring1", Some(LOCALIZED_RING), Some(1)),
            ("active", "weapon1", None, None),
            ("alternate", "weapon1", Some(BOW), Some(0)),
            ("alternate", "weapon1", None, None),
        ] {
            let mut input =
                json!({"op":"equipment_slot", "target":target, "slot":slot, "text":text});
            let items = if target == "alternate" {
                &mut request["weapon_swap"]["alternate_items"]
            } else {
                &mut request["items"]
            }
            .as_array_mut()
            .unwrap();
            items.retain(|entry| entry["slot"] != slot);
            if let Some(index) = index {
                input["index"] = json!(index);
                items.insert(index, json!({"slot":slot, "text":text}));
            }
            let before = ITEM_PARSE_CALLS.get();
            let (next, response) = patch(revision, &input.to_string()).unwrap();
            assert_ne!(next, revision);
            revision = next;
            assert_eq!(ITEM_PARSE_CALLS.get() - before, usize::from(text.is_some()));
            assert_eq!(
                serde_json::from_str::<Value>(&response).unwrap(),
                full(&request)
            );
        }
        let before = ITEM_PARSE_CALLS.get();
        for input in [
            json!({"op":"equipment_slot", "target":"alternate", "slot":"ring1", "text":null}),
            json!({"op":"equipment_slot", "target":"active", "slot":"not-a-slot", "text":null}),
            json!({"op":"equipment_slot", "target":"active", "slot":"ring1", "text":RING, "index":99}),
            json!({"op":"equipment_slot", "target":"active", "slot":"ring1", "index":0}),
        ] {
            assert!(patch(revision, &input.to_string()).is_err());
        }
        assert_eq!(ITEM_PARSE_CALLS.get(), before);
        let (_, after) = patch(
            revision,
            r#"{"op":"config_input","key":"conditionMoving","value":null}"#,
        )
        .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&after).unwrap(),
            full(&request)
        );
    }

    #[test]
    fn failed_equipment_render_restores_the_item_diagnostics_and_revision() {
        state::init_data_from_dir(pobr_gamedata::current_data_dir().to_str().unwrap()).unwrap();
        let request = json!({
            "character": {"level": 70, "class_name": "Witch"},
            "items": [{"slot":"ring1","text":"Rarity: RARE\nMinion Ring\nSapphire Ring\nImplicits: 0\nGrants Skill: Level 10 Raise Zombie"}],
            "breakdowns": ["Life"], "breakdown_actor": {"kind":"minion","index":0}
        });
        let (revision, initial) = start(&request.to_string()).unwrap();
        let before = ITEM_PARSE_CALLS.get();
        let invalid =
            json!({"op":"equipment_slot", "target":"active", "slot":"ring1", "text":"", "index":0});
        let error = apply_build_patch_json(revision, &invalid.to_string()).unwrap_err();
        assert!(
            error.contains("unknown breakdown actor: minion 0"),
            "{error}"
        );
        assert_eq!(ITEM_PARSE_CALLS.get() - before, 1);
        // Same revision and no new item parse; the prior minion and diagnostics survived.
        let (_, after) = patch(
            revision,
            r#"{"op":"config_input","key":"conditionMoving","value":null}"#,
        )
        .unwrap();
        assert_eq!(ITEM_PARSE_CALLS.get() - before, 1);
        assert_eq!(
            serde_json::from_str::<Value>(&after).unwrap(),
            serde_json::from_str::<Value>(&initial).unwrap()
        );
    }

    #[test]
    fn config_edits_retain_parsed_items_and_imported_defaults() {
        state::init_data_from_dir(pobr_gamedata::current_data_dir().to_str().unwrap()).unwrap();
        let key = "questAct 1Ogham ManorCandlemass";
        let code = pobr_build::encode_pob_code(&format!(
            r#"<PathOfBuilding2><Build level="70" className="Witch"/><Config><Input name="{key}" boolean="false"/></Config></PathOfBuilding2>"#
        ))
        .unwrap();
        let mut request = json!({
            "pob_code": code,
            "items": [
                {"slot":"ring1","text":"Rarity: RARE\nTest Ring\nSapphire Ring\nImplicits: 0\n+50 to maximum Life"},
                {"slot":"ring2","text":""}
            ],
            "config_inputs": { (key): true },
            "config_context": true,
            "breakdowns": []
        });
        let start = ITEM_PARSE_CALLS.get();
        let (mut revision, initial) = super::start(&request.to_string()).unwrap();
        let after_start = ITEM_PARSE_CALLS.get();
        assert_eq!(after_start - start, 2);
        let initial: Value = serde_json::from_str(&initial).unwrap();
        assert_eq!(initial["item_errors"].as_array().unwrap().len(), 1);
        let mut compared = Vec::new();
        for value in [Value::Null, json!(true), json!(false), Value::Null] {
            let patch = json!({ "op": "config_input", "key": key, "value": value });
            let (next, response) = super::patch(revision, &patch.to_string()).unwrap();
            assert_ne!(next, revision);
            revision = next;
            if value.is_null() {
                request["config_inputs"]
                    .as_object_mut()
                    .unwrap()
                    .remove(key);
            } else {
                request["config_inputs"][key] = value;
            }
            compared.push((
                request.to_string(),
                serde_json::from_str::<Value>(&response).unwrap(),
            ));
        }
        assert_eq!(
            ITEM_PARSE_CALLS.get(),
            after_start,
            "no item text is parsed during edits"
        );
        let life = |response: &Value| {
            response["stats"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["id"] == "Life")
                .unwrap()["value"]
                .as_f64()
                .unwrap()
        };
        assert!(life(&initial) > life(&compared[0].1));
        assert_eq!(compared[0].1, compared[3].1);
        for (request, response) in compared {
            assert_eq!(
                response,
                serde_json::from_str::<Value>(&calculate_build_json(&request).unwrap()).unwrap()
            );
            assert_eq!(response["item_errors"], initial["item_errors"]);
        }
    }
}
