//! Build decoding: PoB Build Code -> structured build JSON
//! (`decode_build_json`), plus current game planner and legacy China-server
//! `.build` files (`decode_build_file_json`).

use pobr_build::loadout::{LoadoutDecodeError, decode_selected_build};
use pobr_build::{
    Build, SetKind, SetSelection, active_selection, decode_pob_code, derive_loadouts,
    duplicate_set, parse_build_sets, parse_notes, parse_raw_items_view, remove_set, rename_set,
    select_sets,
};
use pobr_core::rules::config_interpreter::ConfigInputValue;
use serde::{Deserialize, Serialize};

use crate::state;

#[path = "planner_file.rs"]
mod planner_file;
#[path = "wegame.rs"]
mod wegame;
pub use planner_file::encode_build_file_json;
pub use wegame::import_trade_items_json;

use pobr_build::build_file::{
    DecodedBuild as BuildJson, DecodedCharacter as CharacterJson, DecodedGem as GemJson,
    DecodedItems as ItemsJson, DecodedLoadout as LoadoutJson, DecodedNamedSet as NamedSetJson,
    DecodedSlotItem as SlotItemJson, DecodedSocketGroup as SocketGroupJson,
    DecodedSocketJewel as SocketJewelJson, DecodedTree as TreeJson,
    DecodedUtilitySlot as UtilitySlotJson, DecodedWeaponSwap,
};

// 0.1 decode_build_json

/// The JSON shape for a config `<Input>` value (the three types output directly).
fn config_value_json(value: &ConfigInputValue) -> serde_json::Value {
    match value {
        ConfigInputValue::Bool(b) => serde_json::Value::from(*b),
        ConfigInputValue::Number(n) => serde_json::Value::from(*n),
        ConfigInputValue::Text(t) => serde_json::Value::from(t.clone()),
    }
}

fn build_to_json(build: &Build, xml: &str) -> Result<BuildJson, String> {
    let raw_items = parse_raw_items_view(xml).map_err(|e| format!("parse items: {e}"))?;
    // The loadout list plus the current selection: reverse-looked-up
    // against the XML's active triple (after switching and re-decoding, the
    // rewritten active values point at the new group, which the frontend uses to highlight it).
    let sets = parse_build_sets(xml).map_err(|e| format!("parse sets: {e}"))?;
    let active = active_selection(xml);
    let loadouts: Vec<LoadoutJson> = derive_loadouts(&sets)
        .into_iter()
        .map(|l| LoadoutJson {
            name: l.name,
            tree: l.tree,
            item: l.item,
            skill: l.skill,
            config: l.config,
        })
        .collect();
    let active_loadout = loadouts.iter().position(|l| {
        l.tree == active.tree.unwrap_or(1)
            && l.item.is_none_or(|i| Some(i) == active.item)
            && l.skill.is_none_or(|s| Some(s) == active.skill)
            && l.config.is_none_or(|s| s == active.config.unwrap_or(1))
    });
    Ok(BuildJson {
        party: build.party.clone(),
        skill_sets: if sets.skills.is_empty() {
            vec![NamedSetJson {
                id: 1,
                title: "Default".into(),
            }]
        } else {
            sets.skills
                .into_iter()
                .map(|s| NamedSetJson {
                    id: s.id,
                    title: s.title,
                })
                .collect()
        },
        active_skill_set: active.skill.unwrap_or(1),
        config_sets: if sets.configs.is_empty() {
            vec![NamedSetJson {
                id: 1,
                title: "Default".into(),
            }]
        } else {
            sets.configs
                .into_iter()
                .map(|s| NamedSetJson {
                    id: s.id,
                    title: s.title,
                })
                .collect()
        },
        active_config_set: active.config.unwrap_or(1),
        weapon_swap: Some(DecodedWeaponSwap {
            active: raw_items.active_weapon_set,
            alternate_items: raw_items
                .alternate_weapons
                .into_iter()
                .map(|(slot, text)| SlotItemJson { slot, text })
                .collect(),
            exclusive_nodes: raw_items.weapon_set_nodes,
        }),
        character: CharacterJson {
            level: build.character.level,
            class_name: build.character.class_name.clone(),
            ascendancy_name: build.character.ascendancy_name.clone(),
        },
        tree: TreeJson {
            allocated_nodes: build.tree.allocated_nodes.iter().map(|n| n.0).collect(),
            tree_version: build.tree_version.clone(),
            attribute_choices: build
                .tree
                .attribute_overrides
                .iter()
                .map(|(node, choice)| (node.0, choice.as_str()))
                .collect(),
        },
        items: ItemsJson {
            equipped: raw_items
                .equipped
                .into_iter()
                .map(|(slot, text)| SlotItemJson { slot, text })
                .collect(),
            jewels: raw_items.jewels,
            equipment_jewels: raw_items
                .equipment_jewels
                .into_iter()
                .map(|(slot, text)| SlotItemJson { slot, text })
                .collect(),
            socket_jewels: raw_items
                .socket_jewels
                .into_iter()
                .map(|(socket_node, text)| SocketJewelJson { socket_node, text })
                .collect(),
            flasks: raw_items
                .flasks
                .into_iter()
                .map(|(slot, text)| UtilitySlotJson {
                    slot,
                    text,
                    active: true,
                })
                .chain(
                    raw_items
                        .inactive_flasks
                        .into_iter()
                        .map(|(slot, text)| UtilitySlotJson {
                            slot,
                            text,
                            active: false,
                        }),
                )
                .collect(),
            limbs: raw_items
                .limbs
                .into_iter()
                .map(|(slot, text)| SlotItemJson { slot, text })
                .collect(),
        },
        socket_groups: build
            .socket_groups
            .iter()
            .map(|g| SocketGroupJson {
                include_in_full_dps: g.include_in_full_dps,
                group_count: g.group_count,
                weapon_set: g.weapon_set,
                slot: g.slot.clone(),
                enabled: g.enabled,
                main_active_skill: g.main_active_skill,
                source: g.source.clone(),
                active_skill_id: g.active_skill_id.clone(),
                gems: g
                    .gem_skills
                    .iter()
                    .map(|gem| GemJson {
                        count: gem.count,
                        enable_global_1: gem.enable_global_1,
                        enable_global_2: gem.enable_global_2,
                        skill_id: gem.skill_id.clone(),
                        level: gem.gem_level,
                        quality: gem.quality,
                        enabled: gem.enabled,
                        stat_set_index: gem.stat_set_index,
                        name_spec: if gem.skill_id.is_empty() {
                            gem.name_spec.clone()
                        } else {
                            None
                        },
                        corrupted: gem.corrupted,
                        minion: gem.minion.clone(),
                        minion_skill: gem.minion_skill,
                    })
                    .collect(),
            })
            .collect(),
        // Build's internal representation is 1-based (matching PoB XML) -> the contract is 0-based (web index semantics).
        main_socket_group: build.main_socket_group.map(|m| m.saturating_sub(1)),
        config_inputs: build
            .config
            .raw_inputs
            .values
            .iter()
            .map(|(k, v)| (k.clone(), config_value_json(v)))
            .collect(),
        custom_modifier_blocks: pobr_build::parse_custom_modifier_blocks(xml),
        notes: parse_notes(xml).map_err(|e| format!("parse notes: {e}"))?,
        loadouts,
        active_loadout,
        planner_source: None,
    })
}

/// 0.1: PoB Build Code -> structured build JSON (character/tree/equipment text blocks/skill groups/config).
///
/// Pure decoding; doesn't require game data to be initialized.
pub fn decode_build_json(code: &str) -> Result<String, String> {
    decode_build_impl(code).map_err(super::ApiError::into_json)
}

fn decode_build_impl(code: &str) -> Result<String, super::ApiError> {
    let (build, _) = decode_selected(code, &SetSelection::default())?;
    Ok(serde_json::to_string(&build).map_err(|e| format!("serialize: {e}"))?)
}

/// 0.1b: same as [`decode_build_json`], but first switches to a specified loadout (group switching).
///
/// Request shape `{ "code": "...", "tree": 2, "item": 2, "skill": null }` —
/// the three indices are taken from the `loadouts[]` entries in the
/// response; omitted/`null` means that category is left as-is (the
/// single-set exemption). Switching happens at the **XML level** (rewrite
/// the three active attributes, then re-parse), so the result exactly
/// matches manually switching all three dropdowns in PoB2.
/// The response adds `code`, containing the selected XML for persistence and export.
pub fn decode_build_loadout_json(request_json: &str) -> Result<String, String> {
    state::cached_response("decode_loadout", request_json, || {
        decode_loadout_impl(request_json).map_err(super::ApiError::into_json)
    })
}

#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(optional_fields = nullable))]
pub(super) struct LoadoutRequest {
    code: String,
    #[serde(default)]
    tree: Option<usize>,
    #[serde(default)]
    item: Option<usize>,
    #[serde(default)]
    skill: Option<usize>,
    #[serde(default)]
    config: Option<usize>,
}

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub(super) struct SelectedLoadoutJson {
    #[serde(flatten)]
    build: BuildJson,
    code: String,
}

fn decode_loadout_impl(request_json: &str) -> Result<String, super::ApiError> {
    let req: LoadoutRequest = serde_json::from_str(request_json)
        .map_err(|e| super::ApiError::bad_request(format!("parse request: {e}")))?;
    let (build, xml) = decode_selected(
        &req.code,
        &SetSelection {
            tree: req.tree,
            item: req.item,
            skill: req.skill,
            config: req.config,
        },
    )?;
    let selected = SelectedLoadoutJson {
        build,
        code: pobr_build::encode_pob_code(&xml)
            .map_err(|e| format!("encode selected build: {e}"))?,
    };
    Ok(serde_json::to_string(&selected).map_err(|e| format!("serialize: {e}"))?)
}

/// 0.1c: group management — copies / renames / deletes a loadout, returning the **new build code**.
///
/// Request `{ code, op, name?, tree?, item?, skill? }`: `op` is one of
/// `duplicate` / `rename` / `remove`; the three indices specify which set
/// to operate on (default = the currently active one). All three set types
/// are operated on together — a loadout is their combination, and touching
/// only one type would misalign the bindings.
///
/// Copies rather than creating an empty new set (matching PoB2
/// `CustomLoadout`'s `CopyTree`/`CopyItemSet` semantics): a new stage is
/// always derived from the previous one, and an empty tree is useless to the user.
pub fn manage_loadout_json(request_json: &str) -> Result<String, String> {
    manage_loadout_impl(request_json).map_err(super::ApiError::into_json)
}

#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "ManageLoadoutRequest"))]
#[cfg_attr(test, ts(optional_fields = nullable))]
pub(super) struct ManageRequest {
    #[serde(default)]
    kind: Option<String>,
    code: String,
    op: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    tree: Option<usize>,
    #[serde(default)]
    item: Option<usize>,
    #[serde(default)]
    skill: Option<usize>,
    #[serde(default)]
    config: Option<usize>,
}

fn manage_loadout_impl(request_json: &str) -> Result<String, super::ApiError> {
    let req: ManageRequest = serde_json::from_str(request_json)
        .map_err(|e| super::ApiError::bad_request(format!("parse request: {e}")))?;
    let xml = decode_pob_code(req.code.trim())
        .map_err(|e| super::ApiError::decode_error(format!("decode build code: {e}")))?;
    let active = active_selection(&xml);
    if let Some(kind) = &req.kind {
        let (kind, id) = match kind.as_str() {
            "config" => (SetKind::Config, req.config.or(active.config).unwrap_or(1)),
            "skill" => (SetKind::Skill, req.skill.or(active.skill).unwrap_or(1)),
            _ => return Err(super::ApiError::bad_request("unknown set kind")),
        };
        let title = req.name.as_deref().unwrap_or("").trim();
        if req.op != "remove" && title.is_empty() {
            return Err(super::ApiError::bad_request("name is required"));
        }
        let out = pobr_build::manage_named_set(&xml, kind, &req.op, id, title)
            .map_err(super::ApiError::bad_request)?;
        return Ok(serde_json::to_string(
            &pobr_build::encode_pob_code(&out).map_err(|e| format!("encode: {e}"))?,
        )
        .map_err(|e| format!("serialize: {e}"))?);
    }
    let targets = [
        (SetKind::Tree, req.tree.or(active.tree).unwrap_or(1)),
        (SetKind::Item, req.item.or(active.item).unwrap_or(1)),
        (SetKind::Skill, req.skill.or(active.skill).unwrap_or(1)),
        (SetKind::Config, req.config.or(active.config).unwrap_or(1)),
    ];

    let mut out = xml;
    for (kind, index) in targets {
        if matches!(kind, SetKind::Config | SetKind::Skill) {
            let sets = parse_build_sets(&out).map_err(|e| format!("parse sets: {e}"))?;
            if (if kind == SetKind::Config {
                sets.configs
            } else {
                sets.skills
            })
            .is_empty()
            {
                continue;
            }
            let original = active_selection(&out);
            out = pobr_build::manage_named_set(
                &out,
                kind,
                &req.op,
                index,
                req.name.as_deref().unwrap_or("Default"),
            )
            .or_else(|error| {
                if req.op == "remove" && error == "cannot remove the last set" {
                    Ok(out.clone())
                } else {
                    Err(error)
                }
            })
            .map_err(super::ApiError::bad_request)?;
            if req.op != "remove" {
                out = select_sets(
                    &out,
                    &SetSelection {
                        config: if kind == SetKind::Config {
                            original.config
                        } else {
                            None
                        },
                        skill: if kind == SetKind::Skill {
                            original.skill
                        } else {
                            None
                        },
                        ..Default::default()
                    },
                );
            }
            continue;
        }
        let applied = match req.op.as_str() {
            "duplicate" => {
                let name = req.name.as_deref().ok_or_else(|| {
                    super::ApiError::bad_request("name is required for duplicate")
                })?;
                duplicate_set(&out, kind, index, name)
            }
            "rename" => {
                let name = req
                    .name
                    .as_deref()
                    .ok_or_else(|| super::ApiError::bad_request("name is required for rename"))?;
                rename_set(&out, kind, index, name)
            }
            "remove" => remove_set(&out, kind, index),
            other => {
                return Err(super::ApiError::bad_request(format!("unknown op: {other}")));
            }
        };
        // Skipped when a category lacks that set (e.g. only one skill set
        // exists) — normal under the single-set exemption.
        if let Some(next) = applied {
            out = next;
        }
    }
    Ok(serde_json::to_string(
        &pobr_build::encode_pob_code(&out).map_err(|e| format!("encode: {e}"))?,
    )
    .map_err(|e| format!("serialize: {e}"))?)
}

fn decode_selected(code: &str, sel: &SetSelection) -> Result<(BuildJson, String), super::ApiError> {
    let (build, xml) = decode_selected_build(code, sel).map_err(|error| match error {
        LoadoutDecodeError::MissingConfig | LoadoutDecodeError::MissingSkill => {
            super::ApiError::bad_request(error.to_string())
        }
        _ => super::ApiError::decode_error(error.to_string()),
    })?;
    let json = build_to_json(&build, &xml)?;
    Ok((json, xml))
}

// decode_build_file_json (any supported JSON build document -> BuildJson)

/// 0.2: decodes any supported JSON build document (WeGame share bundle,
/// Build Planner v1 `.build`, or legacy China-server `.build`) into the
/// canonical build JSON. Format dispatch order, identity checks, and
/// decode logic all live in [`pobr_build::build_file::decode_build_file`];
/// this entry point only wires the host's data accessors and locale
/// translator, and maps the domain error onto the JSON contract.
pub fn decode_build_file_json(content: &str) -> Result<String, String> {
    decode_build_file_impl(content).map_err(super::ApiError::into_json)
}

fn decode_build_file_impl(content: &str) -> Result<String, super::ApiError> {
    pobr_build::build_file::decode_build_file(
        content,
        || state::build_data().map_err(super::ApiError::not_initialized),
        || state::game_data().map_err(super::ApiError::not_initialized),
        translate_wegame_line,
    )
    .map_err(build_file_api_error)
}

/// A `zh-CN` (WeGame/Tencent-client) line -> canonical English, when the
/// installed data pack carries that locale's parser tables.
fn translate_wegame_line(line: &str) -> Option<String> {
    crate::locales::line_parser(pobr_build::wegame::WEGAME_LOCALE)?.translate_line(line)
}

/// Maps [`pobr_build::build_file::BuildFileError`] onto the contract's
/// `{code, message}` shape. `Host` errors are this adapter's own
/// [`super::ApiError`]s and pass through unchanged, so data-access
/// failures keep their original classification.
fn build_file_api_error(
    error: pobr_build::build_file::BuildFileError<super::ApiError>,
) -> super::ApiError {
    use pobr_build::build_file::BuildFileError;
    match error {
        BuildFileError::Decode(message) => super::ApiError::decode_error(message),
        BuildFileError::BadRequest(message) => super::ApiError::bad_request(message),
        BuildFileError::Load(error) => super::ApiError::from(error),
        BuildFileError::Internal(message) => super::ApiError::from(message),
        BuildFileError::Host(error) => error,
    }
}
