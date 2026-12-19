//! Build decoding and loadout management: PoB Build Code -> structured build JSON
//! (`decode_build_json`), loadout switching/management, and `.build`/WeGame dispatch.

use pobr_data::catalog::tree::PassiveClass;
use pobr_gamedata::GameData;
use pobr_rules::rules::config_interpreter::ConfigInputValue;
use serde::{Deserialize, Serialize};

use super::ApiError;
use crate::build_file::{
    BuildFileError, DecodedBuild as BuildJson, DecodedCharacter as CharacterJson,
    DecodedGem as GemJson, DecodedItems as ItemsJson, DecodedLoadout as LoadoutJson,
    DecodedNamedSet as NamedSetJson, DecodedSlotItem as SlotItemJson,
    DecodedSocketGroup as SocketGroupJson, DecodedTree as TreeJson,
    DecodedUtilitySlot as UtilitySlotJson, DecodedWeaponSwap,
};
use crate::loadout::{LoadoutDecodeError, decode_selected_build_with_classes};
use crate::planner_file::{PlannerError, encode_planner_files};
use crate::{
    Build, BuildData, SetKind, SetSelection, active_selection, decode_pob_code, derive_loadouts,
    duplicate_set, parse_build_sets, parse_notes, parse_raw_items_view, remove_set, rename_set,
    select_sets,
};

/// The JSON shape for a config `<Input>` value (the three types output directly).
fn config_value_json(value: &ConfigInputValue) -> serde_json::Value {
    match value {
        ConfigInputValue::Bool(b) => serde_json::Value::from(*b),
        ConfigInputValue::Number(n) => serde_json::Value::from(*n),
        ConfigInputValue::Text(t) => serde_json::Value::from(t.clone()),
    }
}

pub fn build_to_json(build: &Build, xml: &str) -> Result<BuildJson, String> {
    let raw_items = parse_raw_items_view(xml).map_err(|e| format!("parse items: {e}"))?;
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
            && l.item.is_none_or(|i| i == active.item.unwrap_or(1))
            && l.skill.is_none_or(|s| s == active.skill.unwrap_or(1))
            && l.config.is_none_or(|s| s == active.config.unwrap_or(1))
    });
    let [set1_nodes, set2_nodes, set3_nodes] = raw_items.weapon_set_nodes;
    let has_third_set = raw_items.active_weapon_set == 3
        || !raw_items.third_weapons.is_empty()
        || !set3_nodes.is_empty();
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
            third_items: has_third_set.then(|| {
                raw_items
                    .third_weapons
                    .into_iter()
                    .map(|(slot, text)| SlotItemJson { slot, text })
                    .collect()
            }),
            exclusive_nodes: [set1_nodes, set2_nodes],
            third_exclusive_nodes: has_third_set.then_some(set3_nodes),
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
            variant_overrides: build
                .tree
                .variant_overrides
                .iter()
                .map(|(node, &effect)| (node.0, effect))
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
            socket_jewels: raw_items.socket_jewels,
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
            squire_items: raw_items
                .squire_items
                .into_iter()
                .map(|(slot, text)| SlotItemJson { slot, text })
                .collect(),
            tattoo_runes: build.tattoo_runes.clone(),
        },
        socket_groups: build
            .socket_groups
            .iter()
            .map(|g| SocketGroupJson {
                include_in_full_dps: g.include_in_full_dps,
                group_count: g.group_count,
                weapon_set: g.weapon_set,
                weapon_set_mask: g.weapon_set_mask,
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
                        stat_set_indexes: gem.stat_set_indexes.clone(),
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
        custom_modifier_blocks: crate::parse_custom_modifier_blocks(xml),
        notes: parse_notes(xml).map_err(|e| format!("parse notes: {e}"))?,
        loadouts,
        active_loadout,
        planner_source: None,
        beast_companion: build.beast_companion.clone(),
        import_warnings: Vec::new(),
    })
}

/// PoB Build Code -> structured build JSON (pure decoding; needs no game data).
pub fn decode_build_json(code: &str) -> Result<String, ApiError> {
    decode_build_json_with_classes(code, &[])
}

pub fn decode_build_json_with_classes(
    code: &str,
    classes: &[PassiveClass],
) -> Result<String, ApiError> {
    let (build, _) = decode_selected(code, &SetSelection::default(), classes)?;
    Ok(serde_json::to_string(&build).map_err(|e| format!("serialize: {e}"))?)
}

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(optional_fields = nullable))]
pub struct LoadoutRequest {
    pub code: String,
    #[serde(default)]
    pub tree: Option<usize>,
    #[serde(default)]
    pub item: Option<usize>,
    #[serde(default)]
    pub skill: Option<usize>,
    #[serde(default)]
    pub config: Option<usize>,
}

#[derive(Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct SelectedLoadoutJson {
    #[serde(flatten)]
    pub build: BuildJson,
    pub code: String,
}

pub fn decode_build_loadout_json(request_json: &str) -> Result<String, ApiError> {
    decode_build_loadout_json_with_classes(request_json, &[])
}

pub fn decode_build_loadout_json_with_classes(
    request_json: &str,
    classes: &[PassiveClass],
) -> Result<String, ApiError> {
    let req: LoadoutRequest = serde_json::from_slice(request_json.as_bytes())
        .map_err(|e| ApiError::bad_request(format!("parse request: {e}")))?;
    let (build, xml) = decode_selected(
        &req.code,
        &SetSelection {
            tree: req.tree,
            item: req.item,
            skill: req.skill,
            config: req.config,
        },
        classes,
    )?;
    let selected = SelectedLoadoutJson {
        build,
        code: crate::encode_pob_code(&xml).map_err(|e| format!("encode selected build: {e}"))?,
    };
    Ok(serde_json::to_string(&selected).map_err(|e| format!("serialize: {e}"))?)
}

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "ManageLoadoutRequest"))]
#[cfg_attr(feature = "ts-rs", ts(optional_fields = nullable))]
pub struct ManageRequest {
    #[serde(default)]
    pub kind: Option<String>,
    pub code: String,
    pub op: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub tree: Option<usize>,
    #[serde(default)]
    pub item: Option<usize>,
    #[serde(default)]
    pub skill: Option<usize>,
    #[serde(default)]
    pub config: Option<usize>,
}

pub fn manage_loadout_json(request_json: &str) -> Result<String, ApiError> {
    let req: ManageRequest = serde_json::from_slice(request_json.as_bytes())
        .map_err(|e| ApiError::bad_request(format!("parse request: {e}")))?;
    let xml = decode_pob_code(req.code.trim())
        .map_err(|e| ApiError::decode_error(format!("decode build code: {e}")))?;
    crate::xml_build::check_build_trees(&xml).map_err(ApiError::build_xml)?;
    let active = active_selection(&xml);
    if let Some(kind) = &req.kind {
        let (kind, id) = match kind.as_str() {
            "config" => (SetKind::Config, req.config.or(active.config).unwrap_or(1)),
            "skill" => (SetKind::Skill, req.skill.or(active.skill).unwrap_or(1)),
            _ => return Err(ApiError::bad_request("unknown set kind")),
        };
        let title = req.name.as_deref().unwrap_or("").trim();
        if req.op != "remove" && title.is_empty() {
            return Err(ApiError::bad_request("name is required"));
        }
        let out = crate::manage_named_set(&xml, kind, &req.op, id, title)
            .map_err(ApiError::bad_request)?;
        return Ok(serde_json::to_string(
            &crate::encode_pob_code(&out).map_err(|e| format!("encode: {e}"))?,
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
            out = crate::manage_named_set(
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
            .map_err(ApiError::bad_request)?;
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
                let name = req
                    .name
                    .as_deref()
                    .ok_or_else(|| ApiError::bad_request("name is required for duplicate"))?;
                duplicate_set(&out, kind, index, name)
            }
            "rename" => {
                let name = req
                    .name
                    .as_deref()
                    .ok_or_else(|| ApiError::bad_request("name is required for rename"))?;
                rename_set(&out, kind, index, name)
            }
            "remove" => remove_set(&out, kind, index),
            other => {
                return Err(ApiError::bad_request(format!("unknown op: {other}")));
            }
        };
        if let Some(next) = applied {
            out = next;
        }
    }
    Ok(
        serde_json::to_string(&crate::encode_pob_code(&out).map_err(|e| format!("encode: {e}"))?)
            .map_err(|e| format!("serialize: {e}"))?,
    )
}

fn decode_selected(
    code: &str,
    sel: &SetSelection,
    classes: &[PassiveClass],
) -> Result<(BuildJson, String), ApiError> {
    let (build, xml) =
        decode_selected_build_with_classes(code, sel, classes).map_err(|error| match error {
            LoadoutDecodeError::Xml(crate::error::XmlError::UnsupportedTree(v)) => {
                ApiError::unsupported_tree(&v)
            }
            LoadoutDecodeError::MissingConfig | LoadoutDecodeError::MissingSkill => {
                ApiError::bad_request(error.to_string())
            }
            _ => ApiError::decode_error(error.to_string()),
        })?;
    let json = build_to_json(&build, &xml)?;
    Ok((json, xml))
}

/// Decodes any supported JSON build document (WeGame share bundle, Build Planner v1
/// `.build`, ) into canonical build JSON.
pub fn decode_build_file_json(
    content: &str,
    get_data: impl Fn() -> Result<std::rc::Rc<BuildData>, ApiError>,
    get_game: impl Fn() -> Result<std::rc::Rc<GameData>, ApiError>,
    translate_line: impl Fn(&str) -> Option<String>,
) -> Result<String, ApiError> {
    crate::build_file::decode_build_file(content, get_data, get_game, translate_line)
        .map_err(build_file_api_error)
}

/// Encodes a Build Planner v1 `.build` export request.
pub fn encode_build_file_json(
    request: &str,
    get_data: impl Fn() -> Result<std::rc::Rc<BuildData>, ApiError>,
    get_game: impl Fn() -> Result<std::rc::Rc<GameData>, ApiError>,
) -> Result<String, ApiError> {
    encode_planner_files(request, get_data, get_game).map_err(planner_api_error)
}

/// Converts up to 100 GGG/WeGame trade/profile item JSON objects into canonical
/// PoB item texts, isolating per-item errors.
pub fn import_trade_items_json(
    input: &str,
    get_game: impl Fn() -> Option<std::rc::Rc<GameData>>,
    translate_line: impl Fn(&str) -> Option<String>,
) -> Result<String, ApiError> {
    let items: Vec<serde_json::Value> = serde_json::from_slice(input.as_bytes())
        .map_err(|e| ApiError::bad_request(format!("parse request: {e}")))?;
    let result = crate::wegame::import_trade_items(&items, get_game, translate_line)
        .map_err(ApiError::bad_request)?;
    Ok(serde_json::to_string(&result).map_err(|e| format!("serialize: {e}"))?)
}

fn planner_api_error(error: PlannerError<ApiError>) -> ApiError {
    match error {
        PlannerError::Decode(message) => ApiError::decode_error(message),
        PlannerError::BadRequest(message) => ApiError::bad_request(message),
        PlannerError::Load(error) => ApiError::from(error),
        PlannerError::Internal(message) => ApiError::from(message),
        PlannerError::Host(error) => error,
    }
}

fn build_file_api_error(error: BuildFileError<ApiError>) -> ApiError {
    match error {
        BuildFileError::Decode(message) => ApiError::decode_error(message),
        BuildFileError::BadRequest(message) => ApiError::bad_request(message),
        BuildFileError::Load(error) => ApiError::from(error),
        BuildFileError::Internal(message) => ApiError::from(message),
        BuildFileError::Host(error) => error,
    }
}
