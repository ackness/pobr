//! Shared decoded-build wire DTOs, the legacy China-server `.build` decoder,
//! and unified JSON build-file dispatch (WeGame share / Build Planner v1 /
//! legacy `.build`).
//!
//! Callers (WASM, CLI, or library consumers) supply lazy data accessors and a
//! localized line translator so format recognition and structural validation
//! always execute before any game-data requirement.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use pobr_data::build_config::CustomModifierBlock;
use pobr_gamedata::GameData;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::build_data::BuildData;
use crate::party::Party;
use crate::planner_file::{
    PlannerError, apply_planner_import, gem_granted_effect_id, parse_planner_file,
    project_legacy_input,
};
use crate::wegame;

/// Errors produced by JSON build-file decoding (legacy `.build`, planner v1
/// `.build`, and WeGame share bundles).
///
/// The variants carry the outward error classification (`decode_error` /
/// `bad_request` / `internal`), while [`Self::Host`] wraps the caller's own
/// data-accessor error (such as WASM's `not_initialized`) unchanged.
#[derive(Debug, thiserror::Error)]
pub enum BuildFileError<E = std::convert::Infallible> {
    /// Malformed JSON, unsupported format/identity, or invalid field values
    /// belonging to the imported document (the contract's `decode_error`).
    #[error("{0}")]
    Decode(String),
    /// A structurally valid request with an invalid caller-supplied option
    /// (the contract's `bad_request`).
    #[error("{0}")]
    BadRequest(String),
    /// A game-data load failure needing the caller's version classification.
    #[error(transparent)]
    Load(#[from] pobr_gamedata::LoadError),
    /// Any other lookup or serialization failure (the contract's `internal`).
    #[error("{0}")]
    Internal(String),
    /// Error returned by the caller's data accessors.
    #[error("{0}")]
    Host(E),
}

impl<E> From<String> for BuildFileError<E> {
    fn from(message: String) -> Self {
        Self::Internal(message)
    }
}

impl<E> From<PlannerError<E>> for BuildFileError<E> {
    fn from(error: PlannerError<E>) -> Self {
        match error {
            PlannerError::Decode(message) => Self::Decode(message),
            PlannerError::BadRequest(message) => Self::BadRequest(message),
            PlannerError::Load(error) => Self::Load(error),
            PlannerError::Internal(message) => Self::Internal(message),
            PlannerError::Host(error) => Self::Host(error),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "CharacterJson"))]
pub struct DecodedCharacter {
    pub level: u32,
    pub class_name: String,
    pub ascendancy_name: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "TreeJson"))]
pub struct DecodedTree {
    pub allocated_nodes: Vec<u32>,
    pub tree_version: Option<String>,
    /// Attribute-choice small nodes (node skill id -> `"str"|"dex"|"int"`).
    #[cfg_attr(
        feature = "ts-rs",
        ts(as = "BTreeMap<String, pobr_data::passive_tree::AttributeChoice>")
    )]
    pub attribute_choices: BTreeMap<u32, &'static str>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "SlotItemJson"))]
pub struct DecodedSlotItem {
    pub slot: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "UtilitySlotJson"))]
pub struct DecodedUtilitySlot {
    pub slot: String,
    pub text: String,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "SocketJewelJson"))]
pub struct DecodedSocketJewel {
    /// The tree node's skill id for the jewel socket.
    pub socket_node: u32,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "ItemsJson"))]
pub struct DecodedItems {
    pub equipped: Vec<DecodedSlotItem>,
    pub jewels: Vec<String>,
    /// Tree-socketed jewels (editable: maintained per-socket on the passive tree page).
    pub socket_jewels: Vec<DecodedSocketJewel>,
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<Vec<DecodedSlotItem>>", optional))]
    pub equipment_jewels: Vec<DecodedSlotItem>,
    pub flasks: Vec<DecodedUtilitySlot>,
    /// Transcendent limbs, by stable slot id (`arm1` … `leg2`).
    pub limbs: Vec<DecodedSlotItem>,
}

fn is_true(value: &bool) -> bool {
    *value
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "GemJson"))]
pub struct DecodedGem {
    #[serde(skip_serializing_if = "is_true")]
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<bool>", optional))]
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub count: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub enable_global_1: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub enable_global_2: Option<bool>,
    pub skill_id: String,
    pub level: u32,
    pub quality: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub stat_set_index: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub name_spec: Option<String>,
    /// Written only for a corrupted gem.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<bool>", optional))]
    pub corrupted: bool,
    /// The monster a minion gem summons, when the build chooses one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub minion: Option<String>,
    /// Which of the minion's skills it uses (1-based), when the build
    /// chooses one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub minion_skill: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "SocketGroupJson"))]
pub struct DecodedSocketGroup {
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<bool>", optional))]
    pub include_in_full_dps: bool,
    #[cfg_attr(feature = "ts-rs", ts(optional = nullable))]
    pub group_count: Option<f64>,
    #[cfg_attr(feature = "ts-rs", ts(optional = nullable, type = "1 | 2 | null"))]
    pub weapon_set: Option<u8>,
    pub slot: Option<String>,
    pub enabled: bool,
    /// PoB's 1-based selection among this group's active skills.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub main_active_skill: Option<usize>,
    /// PoB `<Skill source>` (equipment-granted skill groups get `Item:<id>:<name>`); `None` = a manual group.
    pub source: Option<String>,
    pub active_skill_id: Option<String>,
    pub gems: Vec<DecodedGem>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct DecodedWeaponSwap {
    #[cfg_attr(feature = "ts-rs", ts(type = "1 | 2"))]
    pub active: u8,
    pub alternate_items: Vec<DecodedSlotItem>,
    pub exclusive_nodes: [Vec<u32>; 2],
    /// Original weapon set numbers, in runtime slot order. Omission means [1, 2].
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub source_sets: Option<[u8; 2]>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "NamedSetJson"))]
pub struct DecodedNamedSet {
    pub id: usize,
    pub title: String,
}

/// A single switchable loadout. `tree`/`item`/`skill` are 1-based document
/// indices; `None` means that category did not participate in the binding.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "LoadoutJson"))]
pub struct DecodedLoadout {
    pub name: String,
    pub tree: usize,
    pub item: Option<usize>,
    pub skill: Option<usize>,
    #[cfg_attr(feature = "ts-rs", ts(optional = nullable))]
    pub config: Option<usize>,
}

/// Canonical editable build JSON contract shared across PoB XML decode,
/// legacy `.build`, Build Planner v1 `.build`, and WeGame share imports.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "BuildJson"))]
pub struct DecodedBuild {
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<Party>", optional))]
    pub party: Party,
    #[cfg_attr(feature = "ts-rs", ts(optional = nullable))]
    pub weapon_swap: Option<DecodedWeaponSwap>,
    pub character: DecodedCharacter,
    pub tree: DecodedTree,
    pub items: DecodedItems,
    pub socket_groups: Vec<DecodedSocketGroup>,
    /// The main socket group's index (0-based; `None` = unspecified).
    pub main_socket_group: Option<usize>,
    /// The raw `<Config>` input key/values.
    #[cfg_attr(
        feature = "ts-rs",
        ts(as = "BTreeMap<String, pobr_data::build_config::ConfigInputJson>")
    )]
    pub config_inputs: BTreeMap<String, Value>,
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<Vec<DecodedNamedSet>>", optional))]
    pub config_sets: Vec<DecodedNamedSet>,
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<usize>", optional))]
    pub active_config_set: usize,
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<Vec<DecodedNamedSet>>", optional))]
    pub skill_sets: Vec<DecodedNamedSet>,
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<usize>", optional))]
    pub active_skill_set: usize,
    /// Editable groups from the selected ConfigSet, including disabled text.
    #[cfg_attr(
        feature = "ts-rs",
        ts(as = "Option<Vec<CustomModifierBlock>>", optional)
    )]
    pub custom_modifier_blocks: Vec<CustomModifierBlock>,
    /// Free-text notes (`None` if absent).
    pub notes: Option<String>,
    /// Switchable loadouts.
    pub loadouts: Vec<DecodedLoadout>,
    /// Active loadout index within `loadouts`.
    pub active_loadout: Option<usize>,
    /// Original Build Planner JSON, attached only by the planner import projection.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub planner_source: Option<String>,
}

/// The shape of a legacy China-server `.build` file (exported from PoE2's
/// China-server marketplace: JSON, passives as string slugs, equipment with
/// only Simplified Chinese mod lines, and gems as base metadata ids with no level/quality).
#[derive(Debug, Deserialize)]
struct CnBuildFile {
    #[serde(default)]
    name: String,
    #[serde(default)]
    ascendancy: Option<String>,
    // Required collections identify a legacy export; empty arrays are valid.
    passives: Vec<CnPassive>,
    items: Vec<CnItem>,
    skills: Vec<CnSkill>,
}

#[derive(Debug, Deserialize)]
struct CnPassive {
    id: String,
    #[serde(default)]
    weapon_set: Option<u8>,
}

#[derive(Debug, Deserialize)]
struct CnItem {
    inventory_id: String,
    #[serde(default)]
    additional_text: String,
}

#[derive(Debug, Deserialize)]
struct CnSkill {
    id: String,
    #[serde(default)]
    weapon_set: Option<u8>,
    #[serde(default)]
    support_skills: Vec<CnPassive>,
}

/// `.build` slot -> our active equipment slot id (weapon set 1).
fn cn_inventory_slot(inventory_id: &str) -> Option<&'static str> {
    Some(match inventory_id {
        "Weapon1" => "weapon1",
        "Offhand1" => "weapon2",
        "Helm1" => "helmet",
        "BodyArmour1" => "bodyarmour",
        "Gloves1" => "gloves",
        "Boots1" => "boots",
        "Amulet1" => "amulet",
        "Ring1" => "ring1",
        "Ring2" => "ring2",
        "Belt1" => "belt",
        _ => return None,
    })
}

/// `.build` weapon set 2 slot -> our weapon slot id in `weapon_swap.alternate_items`.
fn cn_alternate_slot(inventory_id: &str) -> Option<&'static str> {
    Some(match inventory_id {
        "Weapon2" => "weapon1",
        "Offhand2" => "weapon2",
        _ => return None,
    })
}

/// Decodes a parsed legacy China-server `.build` JSON object into [`DecodedBuild`].
///
/// Structural deserialization and `weapon_set` range validation run before
/// calling `data` or `game`, preserving the contract's error precedence.
///
/// Known limitations: equipment has no base name/rarity (constructed as
/// RARE plus a placeholder name, with base defence values missing); gems
/// have no level/quality (defaulted to 20/0).
pub fn decode_legacy_build_file<E>(
    value: Value,
    data: impl Fn() -> Result<Rc<BuildData>, E>,
    game: impl Fn() -> Result<Rc<GameData>, E>,
) -> Result<DecodedBuild, BuildFileError<E>> {
    let file: CnBuildFile = serde_json::from_value(value)
        .map_err(|e| BuildFileError::Decode(format!("invalid .build json: {e}")))?;
    if file
        .passives
        .iter()
        .any(|p| p.weapon_set.is_some_and(|s| s > 2))
        || file
            .skills
            .iter()
            .any(|s| s.weapon_set.is_some_and(|w| w > 2))
    {
        return Err(BuildFileError::Decode(
            "invalid .build weapon_set (must be 0, 1, or 2)".into(),
        ));
    }
    let data = data().map_err(BuildFileError::Host)?;
    let game = game().map_err(BuildFileError::Host)?;

    // Level: from `Lv.98` in the build name.
    let level = file
        .name
        .split("Lv")
        .nth(1)
        .and_then(|rest| {
            let digits: String = rest
                .chars()
                .skip_while(|c| !c.is_ascii_digit())
                .take_while(char::is_ascii_digit)
                .collect();
            digits.parse::<u32>().ok()
        })
        .unwrap_or(1);

    // Ascendancy id (e.g. `Sorceress3`) -> class name plus ascendancy name.
    let mut class_name = String::new();
    let mut ascendancy_name = String::new();
    if let Some(asc_id) = &file.ascendancy {
        let meta = game
            .passive_tree_meta()
            .map_err(|e| BuildFileError::Internal(format!("load tree meta: {e}")))?;
        for class in &meta.classes {
            if let Some(asc) = class.ascendancies.iter().find(|a| &a.id == asc_id) {
                class_name = class.name.clone();
                ascendancy_name = asc.name.clone();
                break;
            }
        }
        if class_name.is_empty() {
            return Err(BuildFileError::Decode(format!(
                "unknown ascendancy id: {asc_id}"
            )));
        }
    }

    // Passive slug -> numeric skill id.
    let slug_to_skill: HashMap<&str, u32> = data
        .passive_nodes
        .values()
        .map(|n| (n.id.as_str(), n.skill))
        .collect();
    let mut allocated_nodes: Vec<u32> = Vec::new();
    let mut exclusive_nodes = [Vec::<u32>::new(), Vec::new()];
    let mut unknown_passives = 0usize;
    for p in &file.passives {
        match slug_to_skill.get(p.id.as_str()) {
            Some(&skill) => match p.weapon_set {
                Some(set @ 1..=2) => {
                    exclusive_nodes[usize::from(set - 1)].push(skill);
                    if set == 1 {
                        allocated_nodes.push(skill);
                    }
                }
                _ => allocated_nodes.push(skill),
            },
            None => unknown_passives += 1,
        }
    }
    for nodes in &mut exclusive_nodes {
        nodes.sort_unstable();
        nodes.dedup();
    }
    if exclusive_nodes[0]
        .iter()
        .any(|id| exclusive_nodes[1].contains(id))
    {
        return Err(BuildFileError::Decode(
            "passive appears in both exclusive weapon sets".into(),
        ));
    }
    allocated_nodes.retain(|id| !exclusive_nodes[1].contains(id));
    allocated_nodes.sort_unstable();
    allocated_nodes.dedup();

    // Equipment: only mod lines are available -> construct PoB text (RARE
    // plus a placeholder name; Chinese mod lines are handled by the calc-side translation layer).
    let mut equipped: Vec<DecodedSlotItem> = Vec::new();
    let mut alternate_items: Vec<DecodedSlotItem> = Vec::new();
    for item in &file.items {
        let text = format!(
            "Rarity: RARE\nImported Item\n{}",
            item.additional_text.trim()
        );
        if let Some(slot) = cn_inventory_slot(&item.inventory_id) {
            equipped.push(DecodedSlotItem {
                slot: slot.to_string(),
                text,
            });
        } else if let Some(slot) = cn_alternate_slot(&item.inventory_id) {
            alternate_items.push(DecodedSlotItem {
                slot: slot.to_string(),
                text,
            });
        }
    }

    // Skill groups: gem base id -> effect id (level/quality default to 20/0).
    let mut unknown_gems = 0usize;
    let socket_groups: Vec<DecodedSocketGroup> = file
        .skills
        .iter()
        .filter_map(|group| {
            let active = match gem_granted_effect_id(&data, &group.id) {
                Some(id) => id,
                None => {
                    unknown_gems += 1;
                    return None;
                }
            };
            let mut gems = vec![DecodedGem {
                count: None,
                enable_global_1: None,
                enable_global_2: None,
                skill_id: active.clone(),
                level: 20,
                quality: 0,
                enabled: true,
                stat_set_index: None,
                name_spec: None,
                corrupted: false,
                minion: None,
                minion_skill: None,
            }];
            for support in &group.support_skills {
                match gem_granted_effect_id(&data, &support.id) {
                    Some(id) => gems.push(DecodedGem {
                        count: None,
                        enable_global_1: None,
                        enable_global_2: None,
                        skill_id: id,
                        level: 20,
                        quality: 0,
                        enabled: true,
                        stat_set_index: None,
                        name_spec: None,
                        corrupted: false,
                        minion: None,
                        minion_skill: None,
                    }),
                    None => unknown_gems += 1,
                }
            }
            Some(DecodedSocketGroup {
                include_in_full_dps: false,
                group_count: None,
                weapon_set: group.weapon_set.filter(|set| matches!(*set, 1 | 2)),
                slot: None,
                enabled: true,
                main_active_skill: None,
                source: None,
                active_skill_id: Some(active),
                gems,
            })
        })
        .collect();

    let weapon_swap = (!alternate_items.is_empty()
        || exclusive_nodes.iter().any(|nodes| !nodes.is_empty()))
    .then_some(DecodedWeaponSwap {
        source_sets: None,
        active: 1,
        alternate_items,
        exclusive_nodes,
    });

    Ok(DecodedBuild {
        party: Default::default(),
        weapon_swap,
        character: DecodedCharacter {
            level,
            class_name,
            ascendancy_name,
        },
        tree: DecodedTree {
            allocated_nodes,
            tree_version: None,
            attribute_choices: BTreeMap::new(),
        },
        items: DecodedItems {
            equipped,
            jewels: Vec::new(),
            socket_jewels: Vec::new(),
            equipment_jewels: Vec::new(),
            flasks: Vec::new(),
            limbs: Vec::new(),
        },
        socket_groups,
        main_socket_group: None,
        config_inputs: BTreeMap::new(),
        config_sets: vec![DecodedNamedSet {
            id: 1,
            title: "Default".into(),
        }],
        active_config_set: 1,
        skill_sets: vec![DecodedNamedSet {
            id: 1,
            title: "Default".into(),
        }],
        active_skill_set: 1,
        custom_modifier_blocks: Vec::new(),
        notes: (!file.name.trim().is_empty()).then(|| {
            let mut note = file.name.trim().to_string();
            if unknown_passives + unknown_gems > 0 {
                note.push_str(&format!(
                    "\n[import] skipped: {unknown_passives} unknown passives, {unknown_gems} unknown gems"
                ));
            }
            if file.passives.iter().any(|p| p.id.starts_with("jewel_slot")) {
                note.push_str(
                    "\n[import] .build has no jewel body (only socket allocations) -- add jewels manually on the passive tree page",
                );
            }
            note
        }),
        // A China-server `.build` has no multi-set concept: give it one
        // fully-exempt Default entry, so the frontend's dropdown shape stays consistent.
        loadouts: vec![DecodedLoadout {
            name: "Default".to_string(),
            tree: 1,
            item: None,
            skill: None,
            config: None,
        }],
        active_loadout: Some(0),
        planner_source: None,
    })
}

/// Decodes any supported JSON build document (WeGame share bundle, Build
/// Planner v1 `.build`, or legacy China-server `.build`) into the canonical
/// decoded-build JSON string.
///
/// Format dispatch order and identity checks are preserved strictly:
/// 1. JSON parse & root object check;
/// 2. `format` key present -> WeGame share (never falls back to legacy);
/// 3. `items` absent and `name` present -> Build Planner v1 `.build`;
/// 4. otherwise -> legacy `.build` (requires `passives`, `items`, `skills`).
///
/// `data` and `game` are lazy so structural validation always precedes data
/// initialization checks.
pub fn decode_build_file<E>(
    content: &str,
    data: impl Fn() -> Result<Rc<BuildData>, E>,
    game: impl Fn() -> Result<Rc<GameData>, E>,
    translate_line: impl Fn(&str) -> Option<String>,
) -> Result<String, BuildFileError<E>> {
    let value: Value = serde_json::from_str(content)
        .map_err(|e| BuildFileError::Decode(format!("invalid build json: {e}")))?;
    if !value.is_object() {
        return Err(BuildFileError::Decode(
            "build json must be an object".into(),
        ));
    }
    if value.get("format").is_some() {
        let decoded = wegame::decode_wegame_share(value, data, game, translate_line)?;
        return serde_json::to_string(&decoded).map_err(|e| BuildFileError::Decode(e.to_string()));
    }
    if value.get("items").is_none() && value.get("name").is_some() {
        let file = parse_planner_file::<E>(&value)?;
        let legacy = project_legacy_input(&file);
        let decoded = decode_legacy_build_file(legacy, &data, &game)?;
        let mut out = serde_json::to_value(&decoded)
            .map_err(|e| BuildFileError::Internal(format!("decode planner: {e}")))?;
        let data = data().map_err(BuildFileError::Host)?;
        apply_planner_import::<E>(&mut out, &file, &value, &data)?;
        return Ok(out.to_string());
    }
    let decoded = decode_legacy_build_file(value, data, game)?;
    serde_json::to_string(&decoded).map_err(|e| BuildFileError::Internal(format!("serialize: {e}")))
}
