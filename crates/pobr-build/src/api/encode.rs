//! Edit state -> PoB2 Build XML -> a share code (`encode_build_json`).

use std::collections::BTreeMap;

use pobr_data::build_config::CustomModifierBlock;
use pobr_data::item::EquipmentSlot;
use pobr_gamedata::GameData;

use super::request::{
    CalculateBuildRequest, UtilitySlotInput, normalize_beast_companion, normalize_tattoo_runes,
    validate_equipment_jewels, validate_utilities,
};
use super::{ApiError, limb_slot_from_id, slot_from_id, squire_slot_from_id};
use crate::xml_write::{
    XmlConfigValue, XmlGem, XmlInput, XmlSkillGroup, XmlUtility, weapon_slot_suffix,
    write_build_xml_with_spec_identity,
};
use crate::{BuildData, decode_pob_code, encode_pob_code};

/// [`EquipmentSlot`] -> PoB `<Slot name>` (the inverse of `slot_from_pob_name`, used for encoding).
pub fn pob_slot_name(slot: EquipmentSlot) -> &'static str {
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
        EquipmentSlot::Coin1 => "Prospero's Coin 1",
        EquipmentSlot::Coin2 => "Prospero's Coin 2",
    }
}

/// Edit state -> a PoB2 share code.
///
/// The request shape is the same as [`CalculateBuildRequest`] (the web side
/// always sends a full override, plus optional `notes`); `character.class_name`
/// is required. Round-trip contract: re-decoding and calculating the
/// produced code matches calculating directly from the request with the same
/// runtime calculation options. `mode_effective` selects a calculation view
/// and is not stored in PoB XML.
///
/// **Multi-set preservation**: when the request carries `base_code` (the
/// original code from import), the output is based on it, replacing only
/// the currently active sets and editable global fields,
/// with every other Spec / SkillSet / ItemSet — along with each one's `title`
/// — preserved as-is.
pub fn encode_build_json<D, G>(
    request_json: &str,
    get_data: impl FnOnce() -> Result<D, ApiError>,
    get_game: impl FnOnce() -> Result<G, ApiError>,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<String, ApiError>
where
    D: std::ops::Deref<Target = BuildData>,
    G: std::ops::Deref<Target = GameData>,
{
    let req: CalculateBuildRequest = serde_json::from_slice(request_json.as_bytes())
        .map_err(|e| ApiError::bad_request(format!("invalid request json: {e}")))?;
    ApiError::validate_tree(req.tree_version.as_deref())?;
    let data = get_data()?;
    let ch = req
        .character
        .as_ref()
        .ok_or_else(|| ApiError::bad_request("character is required to encode"))?;
    let class_name = ch
        .class_name
        .clone()
        .ok_or_else(|| ApiError::bad_request("character.class_name is required to encode"))?;

    let active_weapon_set = req.weapon_swap.as_ref().map_or(1, |swap| swap.active);
    let active_set = crate::WeaponSet::from_number(active_weapon_set);
    if active_set.is_none()
        || req
            .socket_groups
            .as_deref()
            .unwrap_or_default()
            .iter()
            .any(|g| g.weapon_set.is_some_and(|s| !matches!(s, 1..=3)))
    {
        return Err(ApiError::bad_request("weapon set must be 1, 2, or 3"));
    }
    let active_set = active_set.unwrap();
    let [alt_set, third_set] = active_set.others();
    if req
        .socket_groups
        .as_deref()
        .unwrap_or_default()
        .iter()
        .flat_map(|group| &group.gems)
        .any(|gem| gem.skill_id.is_empty() && gem.name_spec.as_deref().is_none_or(str::is_empty))
    {
        return Err(ApiError::bad_request(
            "unresolved gem slots require a non-empty name_spec to export",
        ));
    }
    let mut items: Vec<(String, String)> = Vec::new();
    let equipment_jewels = req.equipment_jewels.as_deref().unwrap_or_default();
    validate_equipment_jewels(equipment_jewels)?;
    items.extend(
        equipment_jewels
            .iter()
            .map(|jewel| (jewel.slot.clone(), localize(&jewel.text))),
    );
    for item in req.items.as_deref().unwrap_or_default() {
        let slot = slot_from_id(&item.slot)?;
        let name = pob_slot_name(slot);
        items.push((
            if matches!(slot, EquipmentSlot::Weapon1 | EquipmentSlot::Weapon2) {
                format!("{name}{}", weapon_slot_suffix(active_set.number()))
            } else {
                name.into()
            },
            localize(&item.text),
        ));
    }
    let mut allocated_nodes = req.allocated_nodes.clone().unwrap_or_default();
    let weapon_set_nodes = req.weapon_swap.as_ref().map_or_else(
        || [Vec::new(), Vec::new(), Vec::new()],
        |swap| swap.all_exclusive_nodes(),
    );
    if let Some(swap) = &req.weapon_swap {
        for item in &swap.alternate_items {
            if !matches!(item.slot.as_str(), "weapon1" | "weapon2") {
                return Err(ApiError::bad_request(
                    "alternate_items must contain only weapons",
                ));
            }
            let name = pob_slot_name(slot_from_id(&item.slot)?);
            items.push((
                format!("{name}{}", weapon_slot_suffix(alt_set.number())),
                localize(&item.text),
            ));
        }
        for item in swap.third_items.as_deref().unwrap_or_default() {
            if !matches!(item.slot.as_str(), "weapon1" | "weapon2") {
                return Err(ApiError::bad_request(
                    "third_items must contain only weapons",
                ));
            }
            let name = pob_slot_name(slot_from_id(&item.slot)?);
            items.push((
                format!("{name}{}", weapon_slot_suffix(third_set.number())),
                localize(&item.text),
            ));
        }
        allocated_nodes.extend(weapon_set_nodes.iter().flatten());
        allocated_nodes.sort_unstable();
        allocated_nodes.dedup();
    }
    for limb in req.limbs.as_deref().unwrap_or_default() {
        let slot = limb_slot_from_id(&limb.slot)
            .map_err(|e| ApiError::bad_request(e).with_slot(limb.slot.as_str()))?;
        items.push((slot.pob_name().into(), localize(&limb.text)));
    }
    for squire_item in req.squire_items.as_deref().unwrap_or_default() {
        let slot = squire_slot_from_id(&squire_item.slot)
            .map_err(|e| ApiError::bad_request(e).with_slot(squire_item.slot.as_str()))?;
        items.push((slot.pob_name().into(), localize(&squire_item.text)));
    }
    // A supplied base owns all inactive sets. Never silently replace it with a single set.
    let base_xml = req
        .base_code
        .as_deref()
        .map(|code| decode_pob_code(code.trim()))
        .transpose()
        .map_err(|e| {
            ApiError::decode_error(format!("Cannot decode the original build (base_code): {e}"))
        })?;
    if let Some(base) = &base_xml {
        crate::xml_build::check_build_trees(base).map_err(ApiError::build_xml)?;
    }
    let source_xml = if base_xml.is_none()
        && (req.flasks.is_none()
            || req.variant_overrides.is_none()
            || req.tattoo_runes.is_none()
            || req.beast_companion.is_none())
        && !req.pob_code.trim().is_empty()
    {
        Some(
            decode_pob_code(req.pob_code.trim())
                .map_err(|e| ApiError::decode_error(e.to_string()))?,
        )
    } else {
        None
    };
    let baseline = base_xml.as_deref().or(source_xml.as_deref());
    // Only omission inherits source utilities. An explicit empty list
    // must never resurrect an item removed in the editor.
    let mut flasks = match (&req.flasks, baseline) {
        (Some(flasks), _) => flasks.clone(),
        (None, None) => Vec::new(),
        (None, Some(xml)) => {
            let raw = crate::parse_raw_items_view(xml).map_err(ApiError::build_xml)?;
            raw.flasks
                .into_iter()
                .map(|(slot, text)| UtilitySlotInput {
                    slot,
                    text,
                    active: true,
                })
                .chain(
                    raw.inactive_flasks
                        .into_iter()
                        .map(|(slot, text)| UtilitySlotInput {
                            slot,
                            text,
                            active: false,
                        }),
                )
                .collect()
        }
    };
    validate_utilities(&flasks)?;
    for utility in &mut flasks {
        utility.text = localize(&utility.text);
    }
    let jewels = req
        .jewels
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|j| crate::build_file::DecodedSocketJewel {
            socket_node: j.socket_node,
            text: localize(&j.text),
            timeless_choices: j.timeless_choices.clone(),
        })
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
                        stat_set_indexes: gem.stat_set_indexes.clone(),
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
                weapon_set_mask: g.weapon_set_mask,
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
                    .map(|line| localize(line))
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
        lines.extend(req.extra_modifiers.iter().map(|line| localize(line)));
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
                return Err(ApiError::bad_request(format!("unknown enemy_tier: {tier}")));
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
        for key in crate::default_true_condition_keys() {
            config_inputs
                .entry(key.to_string())
                .or_insert(serde_json::Value::Bool(false));
        }
    }

    let empty_choices = BTreeMap::new();
    let tree_version = match &req.tree_version {
        Some(version) => version.clone(),
        None => get_game()?
            .tree_version()
            .map_err(ApiError::from)?
            .to_string(),
    };
    let variant_overrides = match (req.variant_overrides, baseline) {
        (Some(choices), _) => choices,
        (None, None) => BTreeMap::new(),
        (None, Some(source)) => crate::xml_build::parse_passive_overrides(source)
            .map_err(ApiError::build_xml)?
            .variants
            .into_iter()
            .map(|(node, effect)| (node.0, effect))
            .collect(),
    };
    let ascendancy_name = ch.ascendancy_name.as_deref().unwrap_or("");
    // Both a standalone code and a merged active Spec need the game's
    // numeric class ID. An empty ascendancyInternalId means unascended.
    let spec_identity = data
        .passive_classes
        .iter()
        .find(|class| class.name == class_name)
        .and_then(|class| {
            let id = class.integer_id?;
            let ascendancy = if matches!(ascendancy_name, "" | "None") {
                ""
            } else {
                class
                    .ascendancies
                    .iter()
                    .find(|asc| asc.name == ascendancy_name)?
                    .id
                    .as_str()
            };
            Some((id, ascendancy))
        });
    let party = req
        .party
        .clone()
        .or_else(|| {
            base_xml
                .as_deref()
                .and_then(|xml| crate::party::parse_party(xml).ok())
        })
        .unwrap_or_default();
    let tattoo_runes = match (&req.tattoo_runes, baseline) {
        (Some(runes), _) => normalize_tattoo_runes(runes),
        (None, None) => BTreeMap::new(),
        (None, Some(source)) => {
            crate::xml_build::parse_active_tattoo_runes(source).map_err(ApiError::build_xml)?
        }
    };
    let beast_companion = match (&req.beast_companion, baseline) {
        (Some(beast), _) => normalize_beast_companion(beast),
        (None, None) => None,
        (None, Some(source)) => {
            crate::xml_build::parse_beast_companion(source).map_err(ApiError::build_xml)?
        }
    };
    let xml_config_inputs: BTreeMap<&str, XmlConfigValue<'_>> = config_inputs
        .iter()
        .map(|(name, value)| {
            let value = match value {
                serde_json::Value::Bool(value) => XmlConfigValue::Bool(*value),
                serde_json::Value::Number(value) if value.as_f64().is_some_and(f64::is_finite) => {
                    XmlConfigValue::Number(value.to_string())
                }
                serde_json::Value::String(value) => XmlConfigValue::Text(value.as_str()),
                _ => {
                    return Err(ApiError::bad_request(format!(
                        "config input `{name}` must be a boolean, finite number, or string"
                    )));
                }
            };
            Ok((name.as_str(), value))
        })
        .collect::<Result<_, ApiError>>()?;
    let input = XmlInput {
        active_weapon_set,
        weapon_set_nodes: &weapon_set_nodes,
        level: ch.level.unwrap_or(1),
        class_name: &class_name,
        ascendancy_name,
        tree_version: &tree_version,
        allocated_nodes: &allocated_nodes,
        attribute_choices: req.attribute_choices.as_ref().unwrap_or(&empty_choices),
        variant_overrides: &variant_overrides,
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
        tattoo_runes: &tattoo_runes,
        beast_companion: beast_companion.as_deref(),
        socket_groups,
        main_socket_group: req.main_socket_group,
        config_inputs: xml_config_inputs,
        custom_modifier_blocks: &custom_modifier_blocks,
        notes: req.notes.as_deref(),
        party: &party,
    };
    let xml = write_build_xml_with_spec_identity(&input, spec_identity);
    let xml = match base_xml {
        Some(base) => crate::xml_merge::merge_active_sets(&base, &xml),
        None => xml,
    };
    Ok(encode_pob_code(&xml).map_err(|e| format!("encode: {e}"))?)
}
