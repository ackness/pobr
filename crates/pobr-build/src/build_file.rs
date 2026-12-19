//! Canonical build DTOs and JSON dispatch for Build Planner v1 and WeGame.
//!
//! Callers (WASM, CLI, or library consumers) supply lazy data accessors and a
//! localized line translator so format recognition and structural validation
//! always execute before any game-data requirement.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use pobr_data::build_config::CustomModifierBlock;
use pobr_gamedata::GameData;
use serde::Serialize;
use serde_json::Value;

use crate::build_data::BuildData;
use crate::party::Party;
use crate::planner_file::{
    PlannerError, PlannerFile, apply_planner_import, gem_granted_effect_id, parse_planner_file,
};
use crate::wegame;

/// Errors produced by JSON build-file decoding (planner v1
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
    /// Alternate effect IDs keyed by passive node ID.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<BTreeMap<String, u32>>", optional))]
    pub variant_overrides: BTreeMap<u32, u32>,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "SocketJewelJson"))]
pub struct DecodedSocketJewel {
    /// The tree node's skill id for the jewel socket.
    pub socket_node: u32,
    pub text: String,
    /// Observed results for conquered notables, keyed by their original skill IDs.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "ts-rs",
        ts(as = "Option<BTreeMap<String, String>>", optional)
    )]
    pub timeless_choices: BTreeMap<u32, String>,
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
    /// Summon Squire equipment, by stable slot id (`squire_weapon1` … `squire_boots`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<Vec<DecodedSlotItem>>", optional))]
    pub squire_items: Vec<DecodedSlotItem>,
    /// Body-tattoo runes from Runic Meridians (`<RuneSlot slotName="..." runeName="..."/>`), keyed by slot name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "ts-rs",
        ts(as = "Option<BTreeMap<String, String>>", optional)
    )]
    pub tattoo_runes: BTreeMap<String, String>,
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
    /// Per-granted-effect stat-set selections (`<StatSetIndex grantedEffect="X" index="N"/>`, 1-based).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<BTreeMap<String, u32>>", optional))]
    pub stat_set_indexes: BTreeMap<String, u32>,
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
    #[cfg_attr(feature = "ts-rs", ts(optional = nullable, type = "1 | 2 | 3 | null"))]
    pub weapon_set: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub weapon_set_mask: Option<[bool; 3]>,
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
    #[cfg_attr(feature = "ts-rs", ts(type = "1 | 2 | 3"))]
    pub active: u8,
    pub alternate_items: Vec<DecodedSlotItem>,
    /// The second inactive weapon set's weapons (`active == 1|2` -> Set 3, `active == 3` -> Set 2).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub third_items: Option<Vec<DecodedSlotItem>>,
    pub exclusive_nodes: [Vec<u32>; 2],
    /// Weapon Set 3 exclusive passive nodes, present when Set 3 is active or populated.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub third_exclusive_nodes: Option<Vec<u32>>,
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

/// Category of a non-fatal diagnostic emitted while decoding a build file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub enum ImportWarningKind {
    SkippedItem,
    AmbiguousItemBase,
    EquipmentJewelsReview,
    ShamanBondOmitted,
    InactiveSpecialisationOmitted,
    UnknownPassiveNode,
    EquipmentSlotOmitted,
    UnknownJewelSocket,
    UnknownGem,
    MissingGemLevel,
    CheckSetup,
    WeaponSetBindings,
    ChoiceQuestsOmitted,
    SquireEquipmentOmitted,
    MegalomaniacModsOmitted,
    TimelessJewelReview,
}

/// Structured non-fatal diagnostic emitted while decoding a build file
/// (for example, skipped items or unrecognized gems in a WeGame share).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "ImportWarningJson"))]
pub struct DecodedImportWarning {
    pub kind: ImportWarningKind,
    /// Affected equipment slot, socket id, passive node id, gem name, or item base, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub target: Option<String>,
    /// Human-readable English diagnostic (also mirrored into `[import]` lines in `notes`).
    pub message: String,
}

impl DecodedImportWarning {
    pub fn plain(kind: ImportWarningKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            target: None,
            message: message.into(),
        }
    }

    pub fn with_target(
        kind: ImportWarningKind,
        target: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        let target = target.into();
        Self {
            kind,
            target: (!target.is_empty()).then_some(target),
            message: message.into(),
        }
    }
}

/// Canonical editable build JSON contract shared across PoB XML decode,
/// Build Planner v1 `.build`, and WeGame share imports.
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
    /// Captured beast companion monster variety id (`<BeastCompanion id="..."/>`), when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub beast_companion: Option<String>,
    /// Structured non-fatal diagnostics emitted while decoding a build file (e.g. WeGame share).
    /// Omitted when empty to keep PoB XML and planner responses backward-compatible.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(
        feature = "ts-rs",
        ts(as = "Option<Vec<DecodedImportWarning>>", optional)
    )]
    pub import_warnings: Vec<DecodedImportWarning>,
}

/// Resolve the current planner's identifiers before applying weapon-set and level hints.
fn planner_build<E>(
    file: &PlannerFile,
    data: &BuildData,
    game: &GameData,
) -> Result<DecodedBuild, BuildFileError<E>> {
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
    let mut unknown_passives = 0usize;
    for passive in &file.passives {
        if let Some(&skill) = slug_to_skill.get(passive.id()) {
            allocated_nodes.push(skill);
        } else {
            unknown_passives += 1;
        }
    }
    allocated_nodes.sort_unstable();
    allocated_nodes.dedup();

    // Skill groups: gem base id -> effect id (level/quality default to 20/0).
    let mut unknown_gems = 0usize;
    let socket_groups: Vec<DecodedSocketGroup> = file
        .skills
        .iter()
        .filter_map(|group| {
            let active = match gem_granted_effect_id(data, group.id()) {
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
                stat_set_indexes: BTreeMap::new(),
                name_spec: None,
                corrupted: false,
                minion: None,
                minion_skill: None,
            }];
            for support in group.supports() {
                match gem_granted_effect_id(data, support.id()) {
                    Some(id) => gems.push(DecodedGem {
                        count: None,
                        enable_global_1: None,
                        enable_global_2: None,
                        skill_id: id,
                        level: 20,
                        quality: 0,
                        enabled: true,
                        stat_set_index: None,
                        stat_set_indexes: BTreeMap::new(),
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
                weapon_set: None,
                weapon_set_mask: None,
                slot: None,
                enabled: true,
                main_active_skill: None,
                source: None,
                active_skill_id: Some(active),
                gems,
            })
        })
        .collect();

    Ok(DecodedBuild {
        party: Default::default(),
        weapon_swap: None,
        character: DecodedCharacter {
            level: 1,
            class_name,
            ascendancy_name,
        },
        tree: DecodedTree {
            allocated_nodes,
            tree_version: None,
            attribute_choices: BTreeMap::new(),
            variant_overrides: BTreeMap::new(),
        },
        items: DecodedItems {
            equipped: vec![],
            jewels: Vec::new(),
            socket_jewels: Vec::new(),
            equipment_jewels: Vec::new(),
            flasks: Vec::new(),
            limbs: Vec::new(),
            squire_items: Vec::new(),
            tattoo_runes: BTreeMap::new(),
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
        notes: {
            let mut lines = Vec::new();
            let trimmed_name = file.name.trim();
            if !trimmed_name.is_empty() {
                lines.push(trimmed_name.to_string());
            }
            if unknown_passives + unknown_gems > 0 {
                lines.push(format!(
                    "[import] skipped: {unknown_passives} unknown passives, {unknown_gems} unknown gems"
                ));
            }
            if file
                .passives
                .iter()
                .any(|p| p.id().starts_with("jewel_slot"))
            {
                lines.push(
                    "[import] .build has no jewel body (only socket allocations) -- add jewels manually on the passive tree page".to_string(),
                );
            }
            (!lines.is_empty()).then(|| lines.join("\n"))
        },
        // A planner file has no multi-set concept: give it one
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
        beast_companion: None,
        import_warnings: Vec::new(),
    })
}

/// Validate the format before fetching game data. Unknown or retired JSON
/// must not create an empty character or overwrite an existing workspace.
pub fn decode_build_file<E>(
    content: &str,
    data: impl Fn() -> Result<Rc<BuildData>, E>,
    game: impl Fn() -> Result<Rc<GameData>, E>,
    translate_line: impl Fn(&str) -> Option<String>,
) -> Result<String, BuildFileError<E>> {
    let value: Value = serde_json::from_slice(content.as_bytes())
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
        let data = data().map_err(BuildFileError::Host)?;
        let game = game().map_err(BuildFileError::Host)?;
        let decoded = planner_build(&file, &data, &game)?;
        let mut out = serde_json::to_value(&decoded)
            .map_err(|e| BuildFileError::Internal(format!("decode planner: {e}")))?;
        apply_planner_import::<E>(&mut out, &file, &value, &data)?;
        return Ok(out.to_string());
    }
    Err(BuildFileError::Decode(
        "Unsupported build document. Expected a current planner file or WeGame share.".into(),
    ))
}
