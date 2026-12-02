//! Edit state -> PoB2 Build XML -> a share code (`encode_build_json`).

use std::collections::BTreeMap;

use pobr_build::xml_write::{
    XmlConfigValue, XmlGem, XmlInput, XmlSkillGroup, XmlUtility, write_build_xml,
};
use pobr_build::{decode_pob_code, encode_pob_code, merge_active_sets};
use pobr_data::build_config::CustomModifierBlock;
use pobr_data::item::EquipmentSlot;

use super::request::{CalculateBuildRequest, UtilitySlotInput, validate_utilities};
use super::slot_from_id;
use crate::state;

/// [`EquipmentSlot`] -> PoB `<Slot name>` (the inverse of `slot_from_pob_name`, used for encoding).
fn pob_slot_name(slot: EquipmentSlot) -> &'static str {
    match slot {
        EquipmentSlot::Weapon1 => "Weapon 1",
        EquipmentSlot::Weapon2 => "Weapon 2",
        EquipmentSlot::Helmet => "Helmet",
        EquipmentSlot::BodyArmour => "Body Armour",
        EquipmentSlot::Gloves => "Gloves",
        EquipmentSlot::Boots => "Boots",
        EquipmentSlot::Amulet => "Amulet",
        EquipmentSlot::Ring1 => "Ring 1",
        EquipmentSlot::Ring2 => "Ring 2",
        EquipmentSlot::Ring3 => "Ring 3",
        EquipmentSlot::Belt => "Belt",
    }
}

/// Edit state -> a PoB2 share code.
///
/// The request shape is the same as [`CalculateBuildRequest`] (the web side
/// always sends a full override, plus optional `notes`); `character.class_name`
/// is required. Round-trip contract: re-decoding and calculating the
/// produced code matches calculating directly from the request with the same
/// runtime calculation options (`contract_golden::encode_build_roundtrip`).
/// `mode_effective` selects a calculation view and is not stored in PoB XML.
///
/// **Multi-set preservation**: when the request carries `base_code` (the
/// original code from import), the output is based on it, replacing only
/// the currently active sets and editable global fields ([`merge_active_sets`]), with every other Spec
/// / SkillSet / ItemSet — along with each one's `title` — preserved as-is;
/// otherwise, exporting a multi-set build would leave only the set being
/// edited, breaking every loadout binding. A hand-built build has no `base_code` and still goes through full generation.
pub fn encode_build_json(request_json: &str) -> Result<String, String> {
    encode_build_impl(request_json).map_err(super::ApiError::into_json)
}

fn encode_build_impl(request_json: &str) -> Result<String, super::ApiError> {
    let req: CalculateBuildRequest = serde_json::from_str(request_json)
        .map_err(|e| super::ApiError::bad_request(format!("invalid request json: {e}")))?;
    let data = state::build_data().map_err(super::ApiError::not_initialized)?;
    let ch = req
        .character
        .as_ref()
        .ok_or_else(|| super::ApiError::bad_request("character is required to encode"))?;
    let class_name = ch.class_name.clone().ok_or_else(|| {
        super::ApiError::bad_request("character.class_name is required to encode")
    })?;

    let active_weapon_set = req.weapon_swap.as_ref().map_or(1, |swap| swap.active);
    if !matches!(active_weapon_set, 1 | 2)
        || req
            .socket_groups
            .as_deref()
            .unwrap_or_default()
            .iter()
            .any(|g| g.weapon_set.is_some_and(|s| !matches!(s, 1 | 2)))
    {
        return Err(super::ApiError::bad_request("weapon set must be 1 or 2"));
    }
    if req
        .socket_groups
        .as_deref()
        .unwrap_or_default()
        .iter()
        .flat_map(|group| &group.gems)
        .any(|gem| gem.skill_id.is_empty() && gem.name_spec.as_deref().is_none_or(str::is_empty))
    {
        return Err(super::ApiError::bad_request(
            "unresolved gem slots require a non-empty name_spec to export",
        ));
    }
    let mut items: Vec<(String, String)> = Vec::new();
    let equipment_jewels = req.equipment_jewels.as_deref().unwrap_or_default();
    super::request::validate_equipment_jewels(equipment_jewels)?;
    items.extend(
        equipment_jewels
            .iter()
            .map(|jewel| (jewel.slot.clone(), jewel.text.clone())),
    );
    for item in req.items.as_deref().unwrap_or_default() {
        let slot = slot_from_id(&item.slot)?;
        let name = pob_slot_name(slot);
        items.push((
            if active_weapon_set == 2 && matches!(name, "Weapon 1" | "Weapon 2") {
                format!("{name} Swap")
            } else {
                name.into()
            },
            item.text.clone(),
        ));
    }
    let mut allocated_nodes = req.allocated_nodes.clone().unwrap_or_default();
    let empty_weapon_nodes = [Vec::new(), Vec::new()];
    let weapon_set_nodes = req
        .weapon_swap
        .as_ref()
        .map_or(&empty_weapon_nodes, |swap| &swap.exclusive_nodes);
    if let Some(swap) = &req.weapon_swap {
        for item in &swap.alternate_items {
            if !matches!(item.slot.as_str(), "weapon1" | "weapon2") {
                return Err(super::ApiError::bad_request(
                    "alternate_items must contain only weapons",
                ));
            }
            let name = pob_slot_name(slot_from_id(&item.slot)?);
            items.push((
                if active_weapon_set == 1 {
                    format!("{name} Swap")
                } else {
                    name.into()
                },
                item.text.clone(),
            ));
        }
        allocated_nodes.extend(weapon_set_nodes.iter().flatten());
        allocated_nodes.sort_unstable();
        allocated_nodes.dedup();
    }
    for limb in req.limbs.as_deref().unwrap_or_default() {
        let slot = super::limb_slot_from_id(&limb.slot)
            .map_err(|e| super::ApiError::bad_request(e).with_slot(limb.slot.as_str()))?;
        items.push((slot.pob_name().into(), limb.text.clone()));
    }
    let flasks =
        match &req.flasks {
            Some(flasks) => flasks.clone(),
            None => {
                // Only omission inherits source utilities. An explicit empty list
                // must never resurrect an item removed in the editor.
                let baseline = req
                    .base_code
                    .as_deref()
                    .filter(|code| !code.trim().is_empty())
                    .unwrap_or(&req.pob_code);
                if baseline.trim().is_empty() {
                    Vec::new()
                } else {
                    let xml = decode_pob_code(baseline)
                        .map_err(|e| super::ApiError::decode_error(e.to_string()))?;
                    let raw = pobr_build::parse_raw_items_view(&xml)
                        .map_err(|e| super::ApiError::decode_error(e.to_string()))?;
                    raw.flasks
                        .into_iter()
                        .map(|(slot, text)| UtilitySlotInput {
                            slot,
                            text,
                            active: true,
                        })
                        .chain(raw.inactive_flasks.into_iter().map(|(slot, text)| {
                            UtilitySlotInput {
                                slot,
                                text,
                                active: false,
                            }
                        }))
                        .collect()
                }
            }
        };
    validate_utilities(&flasks)?;
    let jewels: Vec<(u32, String)> = req
        .jewels
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|j| (j.socket_node, j.text.clone()))
        .collect();
    let socket_groups: Vec<XmlSkillGroup> = req
        .socket_groups
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|g| {
            let mut gems: Vec<XmlGem> = g
                .gems
                .iter()
                .map(|gem| {
                    let gem_id = data
                        .gem_effects
                        .get(&gem.skill_id)
                        .map(|e| e.gem_id.clone())
                        .unwrap_or_default();
                    XmlGem {
                        count: gem.count,
                        enable_global_1: gem.enable_global_1,
                        enable_global_2: gem.enable_global_2,
                        gem_id,
                        skill_id: gem.skill_id.clone(),
                        level: gem.level,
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
                    }
                })
                .collect();
            // Put the first linked active before other identified rows, matching
            // the calculation view, without moving unresolved source slots.
            if let Some(active_pos) = gems.iter().position(|gem| {
                // Only a linked, identified gem can establish the active candidate.
                !gem.gem_id.is_empty() && !data.is_support_gem(&gem.gem_id).unwrap_or(false)
            }) && active_pos > 0
            {
                let mut current_pos = active_pos;
                for previous_pos in (0..active_pos).rev() {
                    if !gems[previous_pos].skill_id.is_empty() {
                        gems.swap(current_pos, previous_pos);
                        current_pos = previous_pos;
                    }
                }
            }
            XmlSkillGroup {
                include_in_full_dps: g.include_in_full_dps,
                group_count: g.group_count,
                weapon_set: g.weapon_set,
                slot: g.slot.clone(),
                enabled: g.enabled,
                main_active_skill: g.main_active_skill,
                source: g.source.clone(),
                gems,
            }
        })
        .collect();

    let mut config_inputs = req.config_inputs.clone();
    // PoB2 stores current custom modifiers as a CustomModifierBlock. Older
    // callers may still send the legacy customMods Input; keep accepting it,
    // but write only one source so PoB and PoBR cannot apply the lines twice.
    let legacy_custom_mods = config_inputs
        .remove("customMods")
        .and_then(|value| value.as_str().map(str::to_owned));
    let custom_modifier_blocks = if let Some(blocks) = &req.custom_modifier_blocks {
        let mut blocks = blocks.clone();
        if !req.extra_modifiers.is_empty() {
            blocks.push(CustomModifierBlock {
                title: "Default".into(),
                enabled: true,
                text: req
                    .extra_modifiers
                    .iter()
                    .map(|line| super::localize_input_text(line))
                    .collect::<Vec<_>>()
                    .join("\n"),
            });
        }
        blocks
    } else {
        let mut lines = Vec::new();
        if let Some(legacy) = legacy_custom_mods {
            lines.extend(legacy.lines().map(str::to_owned));
        }
        lines.extend(
            req.extra_modifiers
                .iter()
                .map(|line| super::localize_input_text(line)),
        );
        let text = lines.join("\n");
        if text.is_empty() {
            Vec::new()
        } else {
            vec![CustomModifierBlock {
                title: "Default".into(),
                enabled: true,
                text,
            }]
        }
    };
    if let Some(tier) = &req.enemy_tier {
        let pob_tier = match tier.as_str() {
            "none" => "None",
            "boss" => "Boss",
            "pinnacle" => "Pinnacle",
            "uber" => "Uber",
            _ => {
                return Err(super::ApiError::bad_request(format!(
                    "unknown enemy_tier: {tier}"
                )));
            }
        };
        // A raw Config Input has precedence in calculation, so preserve it
        // when both request surfaces are supplied by an older caller.
        config_inputs
            .entry("enemyIsBoss".to_string())
            .or_insert_with(|| serde_json::Value::String(pob_tier.to_string()));
    }
    // With a catalog, both direct requests and XML imports resolve omitted
    // conditions through the same interpreter. Keep absence intact: pinning
    // false here would disable an active default (for example inDemonForm).
    // Only the legacy, catalog-less direct path needs false-pinning to match
    // its uninitialized conditions after XML import. Explicit values win.
    if data.config_catalog.is_none() {
        for key in pobr_build::default_true_condition_keys() {
            config_inputs
                .entry(key.to_string())
                .or_insert(serde_json::Value::Bool(false));
        }
    }

    let empty_choices = BTreeMap::new();
    let tree_version = match &req.tree_version {
        Some(version) => version.clone(),
        None => state::game_data()
            .map_err(super::ApiError::not_initialized)?
            .tree_version()
            .map_err(super::ApiError::from)?
            .to_string(),
    };
    let party = req
        .party
        .clone()
        .or_else(|| {
            req.base_code
                .as_deref()
                .and_then(|code| decode_pob_code(code).ok())
                .and_then(|xml| pobr_build::party::parse_party(&xml).ok())
        })
        .unwrap_or_default();
    let xml = write_build_xml(&XmlInput {
        active_weapon_set,
        weapon_set_nodes,
        level: ch.level.unwrap_or(1),
        class_name: &class_name,
        ascendancy_name: ch.ascendancy_name.as_deref().unwrap_or(""),
        tree_version: &tree_version,
        allocated_nodes: &allocated_nodes,
        attribute_choices: req.attribute_choices.as_ref().unwrap_or(&empty_choices),
        items,
        flasks: flasks
            .iter()
            .map(|utility| XmlUtility {
                slot: &utility.slot,
                text: &utility.text,
                active: utility.active,
            })
            .collect(),
        jewels,
        socket_groups,
        main_socket_group: req.main_socket_group,
        config_inputs: config_inputs
            .iter()
            .map(|(name, value)| {
                let value = match value {
                    serde_json::Value::Bool(value) => XmlConfigValue::Bool(*value),
                    serde_json::Value::Number(value) => XmlConfigValue::Number(value.to_string()),
                    other => XmlConfigValue::Text(other.as_str().unwrap_or_default()),
                };
                (name.as_str(), value)
            })
            .collect(),
        custom_modifier_blocks: &custom_modifier_blocks,
        notes: req.notes.as_deref(),
        party: &party,
    });
    // With a base draft, write back the active sets and global fields, preserving
    // the other loadouts; if the base draft is corrupted, degrade to a
    // pure-edit-state output (better to lose the other sets than fail the export outright).
    let xml = match req
        .base_code
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
    {
        Some(code) => match decode_pob_code(code) {
            Ok(base) => merge_active_sets(&base, &xml),
            Err(_) => xml,
        },
        None => xml,
    };
    Ok(encode_pob_code(&xml).map_err(|e| format!("encode: {e}"))?)
}
