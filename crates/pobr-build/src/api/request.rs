//! Calculation request DTOs plus shared request handling (decode/create a
//! build, apply overrides, orchestration options, session execution).

use std::cell::OnceCell;
use std::collections::BTreeMap;

use pobr_calc::calc::MinimalInput;
#[cfg(feature = "ts-rs")]
use pobr_data::build_config::ConfigInputJson;
use pobr_data::build_config::CustomModifierBlock;
use pobr_data::catalog::tree::PassiveClass;
use pobr_data::display_stat::{DisplayStatCategory, DisplayStatId, DisplayStatValue};
use pobr_data::item::{EquipmentSlot, Item};
use pobr_data::monster::EnemyTier;
use pobr_data::passive_tree::{AttributeChoice, NodeId};
use pobr_rules::ingest::item_text::{ItemTextError, parse_pob_xml_item};
use pobr_rules::rules::config_interpreter::ConfigInputValue;
use pobr_rules::session::CompletedCalculationSession;
use serde::{Deserialize, Serialize};

use super::{ApiError, limb_slot_from_id, slot_from_id};
use crate::build::GemSkillRef;
use crate::build_session::EquipmentTarget;
use crate::xml_build::import_build_with_classes;
use crate::{
    Build, BuildData, CharacterIdentity, DataOrchestratorOptions, SocketGroup, WeaponSet,
    calculate_with_data_session_prepared, decode_pob_code, radius_jewel_from_text,
};

/// A degraded record for a single source item's **text** failing to parse:
/// that item is skipped and the calculation continues, with this going into
/// the response's `item_errors`; the frontend uses it to flag that slot in
/// red without aborting the whole calculation. Structural errors (an
/// unknown slot name, etc. — client bugs) still go through the hard error
/// [`ApiError::bad_request`].
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct SlotIssue {
    /// The equipment slot id / `Flask N`·`Charm N` slot name / `Jewel@<socket_node>`.
    pub slot: String,
    pub message: String,
}

/// Keep request order even for successfully parsed slots. The public issue DTO
/// does not distinguish the two weapon sets and its array order is observable.
#[derive(Clone)]
pub struct EquipmentEntry {
    pub slot: EquipmentSlot,
    pub issue: Option<SlotIssue>,
}

#[derive(Default, Clone)]
pub struct BuildOverrideIssues {
    pub items: Option<Vec<EquipmentEntry>>,
    pub alternate_items: Option<Vec<EquipmentEntry>>,
    pub third_items: Option<Vec<EquipmentEntry>>,
    pub rest: Vec<SlotIssue>,
}

impl BuildOverrideIssues {
    pub fn with_imported(&self, imported: Vec<SlotIssue>) -> Vec<SlotIssue> {
        let mut issues = imported;
        issues.extend(
            self.items
                .iter()
                .chain(&self.alternate_items)
                .chain(&self.third_items)
                .flatten()
                .filter_map(|entry| entry.issue.clone()),
        );
        issues.extend_from_slice(&self.rest);
        issues
    }
}

pub fn equipment_slot(id: &str, target: EquipmentTarget) -> Result<EquipmentSlot, ApiError> {
    let slot = slot_from_id(id).map_err(|e| ApiError::bad_request(e).with_slot(id))?;
    if matches!(target, EquipmentTarget::Alternate | EquipmentTarget::Third)
        && !matches!(slot, EquipmentSlot::Weapon1 | EquipmentSlot::Weapon2)
    {
        let label = match target {
            EquipmentTarget::Alternate => "alternate_items",
            EquipmentTarget::Third => "third_items",
            EquipmentTarget::Active => unreachable!(),
        };
        return Err(
            ApiError::bad_request(format!("{label} must contain only weapons")).with_slot(id),
        );
    }
    Ok(slot)
}

pub fn parse_equipment_with_parser(
    slot: EquipmentSlot,
    text: &str,
    localize: impl Fn(&str) -> String,
    parse_item: impl Fn(&str) -> Result<Item, ItemTextError>,
) -> (Option<Item>, EquipmentEntry) {
    let (item, issue) = match parse_item(&localize(text)) {
        Ok(item) => (Some(item), None),
        Err(e) => (
            None,
            Some(SlotIssue {
                slot: slot.id().to_owned(),
                message: format!("{e:?}"),
            }),
        ),
    };
    (item, EquipmentEntry { slot, issue })
}

pub fn parse_equipment_with(
    slot: EquipmentSlot,
    text: &str,
    localize: impl Fn(&str) -> String,
) -> (Option<Item>, EquipmentEntry) {
    parse_equipment_with_parser(slot, text, localize, parse_pob_xml_item)
}

pub fn parse_attribute_choice(s: &str) -> Result<AttributeChoice, String> {
    match s {
        "str" => Ok(AttributeChoice::Strength),
        "dex" => Ok(AttributeChoice::Dexterity),
        "int" => Ok(AttributeChoice::Intelligence),
        other => Err(format!("unknown attribute choice: {other}")),
    }
}

/// A character-identity override (the necessary surface for starting a
/// build from scratch / changing level and class after import).
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(optional_fields))]
pub struct CharacterOverride {
    pub level: Option<u32>,
    pub class_name: Option<String>,
    pub ascendancy_name: Option<String>,
}

/// A gem entry for a manual skill group (either active or support; the
/// first one in the group is the active skill, matching XML import
/// semantics). `gem_id` isn't sent up — it's reverse-looked-up from the
/// `gem_effects` table by `skill_id` (support classification depends on the gem id).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(optional_fields = nullable))]
pub struct GemInput {
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<bool>", optional))]
    pub enabled: bool,
    pub count: Option<f64>,
    pub enable_global_1: Option<bool>,
    pub enable_global_2: Option<bool>,
    pub skill_id: String,
    pub level: u32,
    pub quality: u32,
    /// PoB stat-set selection (1-based); omitted selects the primary form.
    pub stat_set_index: Option<u32>,
    /// Per-granted-effect stat-set selections (PoB2 `<StatSetIndex grantedEffect="X" index="N"/>`,
    /// 1-based); takes precedence over `stat_set_index` for exact effect ids.
    #[serde(default)]
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<BTreeMap<String, u32>>", optional))]
    pub stat_set_indexes: BTreeMap<String, u32>,
    /// Source display metadata for unresolved slots; never used to resolve calculation effects.
    pub name_spec: Option<String>,
    /// Whether the gem is corrupted; omitted means it is not.
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<bool>", optional))]
    pub corrupted: bool,
    /// The monster a minion gem summons (PoB `skillMinion`); a Companion's
    /// beast and a Spectre's monster set the Spirit it reserves.
    pub minion: Option<String>,
    /// Which of the minion's skills it uses (PoB `skillMinionSkill`,
    /// 1-based); omitted is the first.
    pub minion_skill: Option<u32>,
}

impl Default for GemInput {
    fn default() -> Self {
        Self {
            enabled: true,
            count: None,
            enable_global_1: None,
            enable_global_2: None,
            skill_id: String::new(),
            level: 20,
            quality: 0,
            stat_set_index: None,
            stat_set_indexes: BTreeMap::new(),
            name_spec: None,
            corrupted: false,
            minion: None,
            minion_skill: None,
        }
    }
}

/// A manual skill group (wholesale replaces the build's socket_groups).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(optional_fields = nullable))]
pub struct SocketGroupInput {
    /// Legacy clients used this before masking enabled by weapon set. New
    /// requests preserve user enablement independently of weapon-set activity.
    pub full_dps_enabled: Option<bool>,
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<bool>", optional))]
    pub include_in_full_dps: bool,
    pub group_count: Option<f64>,
    #[cfg_attr(feature = "ts-rs", ts(optional = nullable, type = "1 | 2 | 3 | null"))]
    pub weapon_set: Option<u8>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-rs", ts(optional = nullable))]
    pub weapon_set_mask: Option<[bool; 3]>,
    pub slot: Option<String>,
    pub enabled: bool,
    /// PoB's 1-based selection among non-support gems; absent selects the first.
    pub main_active_skill: Option<usize>,
    /// The source marker for an equipment-granted skill group (passed
    /// through from decode; `None` for a manual group).
    pub source: Option<String>,
    pub gems: Vec<GemInput>,
}

impl Default for SocketGroupInput {
    fn default() -> Self {
        Self {
            full_dps_enabled: None,
            include_in_full_dps: false,
            group_count: None,
            weapon_set: None,
            weapon_set_mask: None,
            slot: None,
            enabled: true,
            main_active_skill: None,
            source: None,
            gems: Vec::new(),
        }
    }
}

/// Manual equipment (a raw PoB text block, using the same parser as the
/// import path; wholesale replaces the equipment slot).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct SlotItemInput {
    pub slot: String,
    pub text: String,
}

/// An equipped flask/charm and its selection, independent of effective application.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct UtilitySlotInput {
    pub slot: String,
    pub text: String,
    #[serde(default = "utility_active_default")]
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<bool>", optional))]
    pub active: bool,
}

fn utility_active_default() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "WeaponSwap"))]
pub struct WeaponSwapInput {
    /// The weapon set in use, 1, 2, or 3.
    #[cfg_attr(feature = "ts-rs", ts(type = "1 | 2 | 3"))]
    pub active: u8,
    /// The first inactive set's weapons (`active == 1` -> Set 2, `active == 2|3` -> Set 1).
    pub alternate_items: Vec<SlotItemInput>,
    /// The second inactive set's weapons (`active == 1|2` -> Set 3, `active == 3` -> Set 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub third_items: Option<Vec<SlotItemInput>>,
    /// The passives allocated exclusively in Weapon Set 1 and Weapon Set 2.
    pub exclusive_nodes: [Vec<u32>; 2],
    /// The passives allocated exclusively in Weapon Set 3.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub third_exclusive_nodes: Option<Vec<u32>>,
}

impl WeaponSwapInput {
    pub(crate) fn all_exclusive_nodes(&self) -> [Vec<u32>; 3] {
        [
            self.exclusive_nodes[0].clone(),
            self.exclusive_nodes[1].clone(),
            self.third_exclusive_nodes.clone().unwrap_or_default(),
        ]
    }
}

/// A manual tree-socket jewel (wholesale replaces them; only takes effect
/// if the socket node is allocated, matching XML import gating).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct JewelInput {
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

/// A calculation request: at least one of `pob_code` and `character` must
/// be given — with a code, it's decoded as the baseline and overrides are
/// applied on top; without one, `character` starts an empty build from
/// scratch (PoB2's "new build" semantics).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(optional_fields))]
pub struct CalculateBuildRequest {
    /// Omitted: legacy defaults; empty: no detail work; otherwise only these ids.
    pub breakdowns: Option<Vec<String>>,
    /// Select an actor for requested ids; omitted keeps the player (legacy defaults include minions).
    pub breakdown_actor: Option<crate::breakdown::BreakdownActor>,
    /// Put `breakdown_descriptors` in the response. It is left out by default: the table
    /// depends only on the engine build and is about a third of a response, so a client
    /// takes it once from `breakdown_descriptors_json` instead. No other field changes.
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<bool>", optional))]
    pub include_descriptors: bool,
    /// Collect visibility facts for Config; ordinary calculations keep read tracking off.
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<bool>", optional))]
    pub config_context: bool,
    /// Opt in to evaluating all included effects; ordinary edits stay on the main-skill path.
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<bool>", optional))]
    pub full_dps: bool,
    /// The weapon set in use (`active`, which calculation reads), plus the
    /// editable inactive weapons and weapon-set passives that export writes.
    /// `None` keeps the set of the code's active item set (a new build: 1).
    #[cfg_attr(feature = "ts-rs", ts(optional = nullable))]
    pub weapon_swap: Option<WeaponSwapInput>,
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<String>", optional))]
    pub pob_code: String,
    /// Omit for the current tree. Older and unknown labels are rejected.
    #[cfg_attr(feature = "ts-rs", ts(optional = nullable))]
    pub tree_version: Option<String>,
    /// The character-identity override (level / class / ascendancy; each field optional).
    pub character: Option<CharacterOverride>,
    /// The allocated-node-set override (interactive point allocation:
    /// wholesale replaces the build's allocated_nodes).
    pub allocated_nodes: Option<Vec<u32>>,
    /// The attribute-choice small-node override (node skill id ->
    /// `"str"|"dex"|"int"`; wholesale replaces them).
    #[cfg_attr(
        feature = "ts-rs",
        ts(as = "Option<BTreeMap<String, pobr_data::passive_tree::AttributeChoice>>")
    )]
    pub attribute_choices: Option<BTreeMap<u32, String>>,
    /// Alternate effect IDs keyed by passive node ID. Omission keeps the code's choices;
    /// a supplied map replaces them, including when empty.
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<BTreeMap<String, u32>>"))]
    pub variant_overrides: Option<BTreeMap<u32, u32>>,
    /// The skill-group override (manual editing: wholesale replaces them;
    /// `None` = keep the code's decoded result).
    pub socket_groups: Option<Vec<SocketGroupInput>>,
    /// The equipment override (manual editing: wholesale replaces every equipment slot).
    pub items: Option<Vec<SlotItemInput>>,
    /// Equipped utilities: omission keeps both imported collections; an explicit
    /// list replaces both, partitioned by selection. Empty clears every utility.
    pub flasks: Option<Vec<UtilitySlotInput>>,
    /// The Transcendent limb override (wholesale replaces `limbs`; slots are
    /// `arm1`, `arm2`, `leg1`, `leg2`).
    pub limbs: Option<Vec<SlotItemInput>>,
    /// Summon Squire equipment override (wholesale replaces `squire_items`; slots are
    /// `squire_weapon1`, `squire_weapon2`, `squire_helmet`, `squire_bodyarmour`,
    /// `squire_gloves`, `squire_boots`).
    #[serde(default)]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub squire_items: Option<Vec<SlotItemInput>>,
    /// The tree-socket jewel override (including radius jewels: `in Radius
    /// also grant` lines rewrite passive mod lines via geometric expansion).
    pub jewels: Option<Vec<JewelInput>>,
    /// Equipment-socket jewels, by exact PoB ItemSet slot name. An explicit
    /// empty list clears these; omission retains imported equipment jewels.
    pub equipment_jewels: Option<Vec<SlotItemInput>>,
    /// Body-tattoo runes from Runic Meridians (`<RuneSlot slotName="..." runeName="..."/>`),
    /// keyed by slot name. An explicit empty map clears them; omission retains imported runes.
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<BTreeMap<String, String>>"))]
    pub tattoo_runes: Option<BTreeMap<String, String>>,
    /// Captured beast companion monster variety id (`<BeastCompanion id="..."/>`).
    /// Omission retains an imported companion; an empty string clears it.
    #[cfg_attr(feature = "ts-rs", ts(optional = nullable))]
    pub beast_companion: Option<String>,
    /// The main-socket-group override (0-based, used for switching the main skill on the Skills page).
    pub main_socket_group: Option<usize>,
    /// The effective-DPS basis (defaults to true, matching PoB2's main panel basis).
    pub mode_effective: Option<bool>,
    /// The enemy-tier override (`"none" | "boss" | "pinnacle" | "uber"`).
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<EnemyTier>"))]
    pub enemy_tier: Option<String>,
    /// Extra global modifier text (for debugging / hypothetical analysis).
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<Vec<String>>", optional))]
    pub extra_modifiers: Vec<String>,
    /// Editable PoB groups. `None` keeps the legacy request behavior; an
    /// explicit empty array clears imported custom modifiers.
    pub custom_modifier_blocks: Option<Vec<CustomModifierBlock>>,
    pub party: Option<crate::party::Party>,
    /// The `<Config>` input override (Config page toggles; bool/number/string).
    #[cfg_attr(
        feature = "ts-rs",
        ts(as = "Option<BTreeMap<String, ConfigInputJson>>", optional)
    )]
    pub config_inputs: BTreeMap<String, serde_json::Value>,
    /// Notes (only written into `<Notes>` by `encode_build_json`; ignored by the calculation path).
    #[cfg_attr(feature = "ts-rs", ts(optional = nullable))]
    pub notes: Option<String>,
    /// The original build code at import time (used only by
    /// `encode_build_json`): the output is based on it, replacing only the
    /// currently active set, with every other loadout preserved as-is.
    /// Defaults to generating a single set from scratch.
    #[serde(default)]
    pub base_code: Option<String>,
}

pub fn validate_utilities(utilities: &[UtilitySlotInput]) -> Result<(), ApiError> {
    let mut slots = std::collections::HashSet::new();
    for utility in utilities {
        if !matches!(utility.slot.as_str(), "Flask 1" | "Flask 2")
            && !pobr_calc::calc::utility::CHARM_SLOTS.contains(&utility.slot.as_str())
        {
            return Err(ApiError::bad_request(format!(
                "unknown flask/charm slot: {}",
                utility.slot
            ))
            .with_slot(utility.slot.as_str()));
        }
        if !slots.insert(utility.slot.as_str()) {
            return Err(ApiError::bad_request(format!(
                "duplicate flask/charm slot: {}",
                utility.slot
            ))
            .with_slot(utility.slot.as_str()));
        }
    }
    Ok(())
}

pub fn validate_equipment_jewels(jewels: &[SlotItemInput]) -> Result<(), ApiError> {
    let mut slots = std::collections::HashSet::new();
    for jewel in jewels {
        if !crate::xml_build::is_equipment_jewel_slot(&jewel.slot)
            || !slots.insert(jewel.slot.as_str())
        {
            return Err(ApiError::bad_request(format!(
                "invalid or duplicate equipment jewel slot: {}",
                jewel.slot
            ))
            .with_slot(jewel.slot.as_str()));
        }
    }
    Ok(())
}

pub(super) fn normalize_tattoo_runes(runes: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    runes
        .iter()
        .filter_map(|(slot, rune)| {
            let slot = slot.trim();
            let rune = rune.trim();
            (!slot.is_empty() && !rune.is_empty() && !rune.eq_ignore_ascii_case("None"))
                .then(|| (slot.to_string(), rune.to_string()))
        })
        .collect()
}

pub(super) fn normalize_beast_companion(id: &str) -> Option<String> {
    let trimmed = id.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn parse_enemy_tier(s: &str) -> Result<EnemyTier, String> {
    match s {
        "none" => Ok(EnemyTier::None),
        "boss" => Ok(EnemyTier::Boss),
        "pinnacle" => Ok(EnemyTier::Pinnacle),
        "uber" => Ok(EnemyTier::Uber),
        other => Err(format!("unknown enemy_tier: {other}")),
    }
}

pub fn json_to_config_value(v: &serde_json::Value) -> Result<ConfigInputValue, String> {
    match v {
        serde_json::Value::Bool(b) => Ok(ConfigInputValue::Bool(*b)),
        serde_json::Value::Number(n) => Ok(ConfigInputValue::Number(n.as_f64().unwrap_or(0.0))),
        serde_json::Value::String(s) => Ok(ConfigInputValue::Text(s.clone())),
        other => Err(format!("unsupported config value: {other}")),
    }
}

/// A manual skill group -> [`SocketGroup`]: the active skill is the first
/// non-support gem in the group (determined by a data-table lookup, more
/// robust than XML's "the first one is active"); the gem id is
/// reverse-looked-up from the `gem_effects` table by effect id (support classification depends on it).
pub fn socket_group_from_input(input: &SocketGroupInput, data: &BuildData) -> SocketGroup {
    let mut group = SocketGroup {
        include_in_full_dps: input.include_in_full_dps,
        group_count: input.group_count,
        weapon_set: input.weapon_set,
        weapon_set_mask: input.weapon_set_mask,
        slot: input.slot.clone(),
        enabled: input.enabled,
        main_active_skill: input.main_active_skill,
        source: input.source.clone(),
        ..SocketGroup::default()
    };
    for gem in &input.gems {
        if gem.skill_id.is_empty() {
            continue;
        }
        let gem_id = data
            .gem_effects
            .get(&gem.skill_id)
            .map(|e| e.gem_id.clone());
        let is_support = gem_id
            .as_deref()
            .and_then(|id| data.is_support_gem(id))
            .unwrap_or(false);
        if gem.enabled && group.active_skill_id.is_none() && !is_support {
            group.active_skill_id = Some(gem.skill_id.clone());
            group.active_gem_level = Some(gem.level);
            group.active_gem_quality = Some(gem.quality);
        }
        group.gem_skills.push(GemSkillRef {
            enabled: gem.enabled,
            count: gem.count,
            enable_global_1: gem.enable_global_1,
            enable_global_2: gem.enable_global_2,
            skill_id: gem.skill_id.clone(),
            gem_level: gem.level,
            global_level_bonus: None,
            quality: gem.quality,
            stat_set_index: gem.stat_set_index,
            stat_set_indexes: gem.stat_set_indexes.clone(),
            name_spec: None,
            corrupted: gem.corrupted,
            minion: gem.minion.clone(),
            minion_skill: gem.minion_skill,
            ..Default::default()
        });
        if let Some(gem_id) = gem_id {
            group.gem_ids.push(gem_id);
        }
    }
    group
}

/// Applies the request's overrides to a decoded/newly-created build
/// (character / tree / skill groups / equipment and its weapon set / main
/// socket group / config).
pub fn apply_request_overrides_with(
    build: &mut Build,
    req: &CalculateBuildRequest,
    data: &BuildData,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<Vec<SlotIssue>, ApiError> {
    apply_request_overrides_with_parser(build, req, data, localize, parse_pob_xml_item)
}

pub fn apply_request_overrides_with_parser(
    build: &mut Build,
    req: &CalculateBuildRequest,
    data: &BuildData,
    localize: impl Fn(&str) -> String + Copy,
    parse_item: impl Fn(&str) -> Result<Item, ItemTextError> + Copy,
) -> Result<Vec<SlotIssue>, ApiError> {
    let issues = apply_build_overrides_with_parser(build, req, data, localize, parse_item)?;
    config_overrides(req)?.apply(&mut build.config, localize);
    Ok(issues.with_imported(Vec::new()))
}

/// Bulk overrides independent of configuration, also applied once when opening an edit session.
pub fn apply_build_overrides_with(
    build: &mut Build,
    req: &CalculateBuildRequest,
    data: &BuildData,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<BuildOverrideIssues, ApiError> {
    apply_build_overrides_with_parser(build, req, data, localize, parse_pob_xml_item)
}

pub fn apply_build_overrides_with_parser(
    build: &mut Build,
    req: &CalculateBuildRequest,
    data: &BuildData,
    localize: impl Fn(&str) -> String + Copy,
    parse_item: impl Fn(&str) -> Result<Item, ItemTextError> + Copy,
) -> Result<BuildOverrideIssues, ApiError> {
    let mut issues = BuildOverrideIssues::default();
    ApiError::validate_tree(build.tree_version.as_deref())?;
    ApiError::validate_tree(req.tree_version.as_deref())?;
    if let Some(version) = &req.tree_version {
        build.tree_version = Some(version.clone());
    }
    if let Some(ch) = &req.character {
        if let Some(level) = ch.level {
            build.character.level = level;
        }
        if let Some(class_name) = &ch.class_name {
            build.character.class_name = class_name.clone();
        }
        if let Some(ascendancy_name) = &ch.ascendancy_name {
            build.character.ascendancy_name = ascendancy_name.clone();
        }
    }
    if let Some(nodes) = &req.allocated_nodes {
        build.tree.allocated_nodes = nodes.iter().map(|&n| NodeId(n)).collect();
    }
    if let Some(choices) = &req.attribute_choices {
        build.tree.attribute_overrides = choices
            .iter()
            .map(|(&node, choice)| Ok((NodeId(node), parse_attribute_choice(choice)?)))
            .collect::<Result<_, String>>()
            .map_err(ApiError::bad_request)?;
    }
    if let Some(choices) = &req.variant_overrides {
        build.tree.variant_overrides = choices
            .iter()
            .map(|(&node, &effect)| (NodeId(node), effect))
            .collect();
    }
    if let Some(groups) = &req.socket_groups {
        build.socket_groups = groups
            .iter()
            .map(|g| socket_group_from_input(g, data))
            .collect();
    }
    if let Some(items) = &req.items {
        build.items.clear();
        let entries = issues.items.insert(Vec::with_capacity(items.len()));
        for item in items {
            let slot = equipment_slot(&item.slot, EquipmentTarget::Active)?;
            let (parsed, entry) =
                parse_equipment_with_parser(slot, &item.text, localize, parse_item);
            if let Some(parsed) = parsed {
                build.items.insert(slot, parsed);
            }
            entries.push(entry);
        }
    }
    // The weapon set in use decides modifiers "while using Weapon Set 1/2/3".
    // Without `weapon_swap` the build keeps its own set.
    if let Some(swap) = &req.weapon_swap {
        let active = swap.active;
        let active_set = WeaponSet::from_number(active).ok_or_else(|| {
            ApiError::bad_request(format!(
                "weapon_swap.active must be 1, 2, or 3, got {active}"
            ))
        })?;
        build.weapon_set = active_set;
        sync_inactive_weapon_set_nodes(build, Some(swap), &[], &[]);
        build.inactive_weapons.clear();
        let [alt_set, third_set] = active_set.others();
        let entries = issues
            .alternate_items
            .insert(Vec::with_capacity(swap.alternate_items.len()));
        for item in &swap.alternate_items {
            let slot = equipment_slot(&item.slot, EquipmentTarget::Alternate)?;
            let (parsed, entry) =
                parse_equipment_with_parser(slot, &item.text, localize, parse_item);
            if let Some(parsed) = parsed {
                build.set_inactive_weapon(alt_set, slot, parsed);
            }
            entries.push(entry);
        }
        if let Some(third_items) = &swap.third_items {
            let entries = issues
                .third_items
                .insert(Vec::with_capacity(third_items.len()));
            for item in third_items {
                let slot = equipment_slot(&item.slot, EquipmentTarget::Third)?;
                let (parsed, entry) =
                    parse_equipment_with_parser(slot, &item.text, localize, parse_item);
                if let Some(parsed) = parsed {
                    build.set_inactive_weapon(third_set, slot, parsed);
                }
                entries.push(entry);
            }
        }
    }
    if let Some(flasks) = &req.flasks {
        validate_utilities(flasks)?;
        build.utility_slots.clear();
        build.inactive_utility_slots.clear();
        for flask in flasks {
            let text = localize(&flask.text);
            match parse_item(&text) {
                Ok(parsed) => {
                    let slots = if flask.active {
                        &mut build.utility_slots
                    } else {
                        &mut build.inactive_utility_slots
                    };
                    slots.push((flask.slot.clone(), parsed));
                }
                Err(e) => issues.rest.push(SlotIssue {
                    slot: flask.slot.clone(),
                    message: format!("{e:?}"),
                }),
            }
        }
    }
    if let Some(limbs) = &req.limbs {
        build.limbs.clear();
        for limb in limbs {
            let slot = limb_slot_from_id(&limb.slot)
                .map_err(|e| ApiError::bad_request(e).with_slot(limb.slot.as_str()))?;
            let text = localize(&limb.text);
            match parse_item(&text) {
                Ok(parsed) => {
                    build.limbs.insert(slot, parsed);
                }
                Err(e) => issues.rest.push(SlotIssue {
                    slot: limb.slot.clone(),
                    message: format!("{e:?}"),
                }),
            }
        }
    }
    if let Some(squire_items) = &req.squire_items {
        build.squire_items.clear();
        for item in squire_items {
            let slot = super::squire_slot_from_id(&item.slot)
                .map_err(|e| ApiError::bad_request(e).with_slot(item.slot.as_str()))?;
            let text = localize(&item.text);
            match parse_item(&text) {
                Ok(parsed) => {
                    build.squire_items.insert(slot, parsed);
                }
                Err(e) => issues.rest.push(SlotIssue {
                    slot: item.slot.clone(),
                    message: format!("{e:?}"),
                }),
            }
        }
    }
    if let Some(jewels) = &req.equipment_jewels {
        validate_equipment_jewels(jewels)?;
        build
            .jewels
            .retain(|(socket, _)| *socket != crate::build::JewelSocket::Equipment);
        for jewel in jewels {
            let text = localize(&jewel.text);
            match parse_item(&text) {
                Ok(parsed) => build
                    .jewels
                    .push((crate::build::JewelSocket::Equipment, parsed)),
                Err(error) => issues.rest.push(SlotIssue {
                    slot: jewel.slot.clone(),
                    message: format!("{error:?}"),
                }),
            }
        }
    }
    if let Some(tattoo_runes) = &req.tattoo_runes {
        build.tattoo_runes = normalize_tattoo_runes(tattoo_runes);
    }
    if let Some(beast) = &req.beast_companion {
        build.beast_companion = normalize_beast_companion(beast);
    }
    if let Some(jewels) = &req.jewels {
        // Explicit allocations can be resolved now. Item-granted sockets are
        // resolved against the selected tree by the shared calculation path.
        let allocated: std::collections::HashSet<u32> =
            build.tree.allocated_nodes.iter().map(|n| n.0).collect();
        let mut plain = Vec::new();
        let mut radius = Vec::new();
        build.granted_socket_jewels.clear();
        for jewel in jewels {
            let text = localize(&jewel.text);
            let parsed = match parse_item(&text) {
                Ok(p) => p,
                Err(e) => {
                    issues.rest.push(SlotIssue {
                        slot: format!("Jewel@{}", jewel.socket_node),
                        message: format!("{e:?}"),
                    });
                    continue;
                }
            };
            let mut radius_jewel = radius_jewel_from_text(jewel.socket_node, &text);
            if let Some(radius) = &mut radius_jewel {
                radius.timeless_choices.clone_from(&jewel.timeless_choices);
            } else if !jewel.timeless_choices.is_empty() {
                return Err(ApiError::bad_request(format!(
                    "Jewel@{}: expected a timeless jewel",
                    jewel.socket_node
                )));
            }
            if !allocated.contains(&jewel.socket_node) {
                build
                    .granted_socket_jewels
                    .push((jewel.socket_node, parsed, radius_jewel));
                continue;
            }
            plain.push((crate::build::JewelSocket::Node(jewel.socket_node), parsed));
            if let Some(rj) = radius_jewel {
                radius.push(rj);
            }
        }
        build
            .jewels
            .retain(|(socket, _)| *socket == crate::build::JewelSocket::Equipment);
        build.jewels.extend(plain);
        build.radius_jewels = radius;
    }
    if let Some(main) = req.main_socket_group {
        // The contract is 0-based (web index semantics); Build's internal
        // representation matches PoB XML's 1-based indexing.
        let one_based = main
            .checked_add(1)
            .ok_or_else(|| ApiError::bad_request("main_socket_group overflow"))?;
        build.main_socket_group = Some(one_based);
    }
    if let Some(party) = &req.party {
        build.party = party.clone();
    }
    Ok(issues)
}

pub fn config_overrides(
    req: &CalculateBuildRequest,
) -> Result<crate::build_session::ConfigOverrides, ApiError> {
    Ok(crate::build_session::ConfigOverrides {
        inputs: req
            .config_inputs
            .iter()
            .map(|(key, value)| {
                Ok((
                    key.clone(),
                    json_to_config_value(value).map_err(ApiError::bad_request)?,
                ))
            })
            .collect::<Result<_, ApiError>>()?,
        custom_modifier_blocks: req.custom_modifier_blocks.clone(),
    })
}

pub fn orchestrator_options_with(
    req: &CalculateBuildRequest,
    localize: impl Fn(&str) -> String,
) -> Result<DataOrchestratorOptions, ApiError> {
    Ok(DataOrchestratorOptions {
        base_input: MinimalInput::default(),
        inject_character_base: true,
        mode_effective: req.mode_effective.unwrap_or(true),
        enemy_tier: req
            .enemy_tier
            .as_deref()
            .map(parse_enemy_tier)
            .transpose()
            .map_err(ApiError::bad_request)?
            .unwrap_or_default(),
        extra_modifier_texts: req
            .extra_modifiers
            .iter()
            .map(|line| localize(line))
            .collect(),
        ..Default::default()
    })
}

pub fn parse_build_from_request(req: &CalculateBuildRequest) -> Result<Build, ApiError> {
    Ok(import_build_from_request(req)?.0)
}

pub(crate) fn parse_build_from_request_with_data(
    req: &CalculateBuildRequest,
    data: &BuildData,
) -> Result<Build, ApiError> {
    Ok(import_build_from_request_with_classes(req, &data.passive_classes)?.0)
}

/// The request's baseline build, with an issue for each item its code uses
/// that could not be read and that the request does not replace. Without
/// this a `{ pob_code }` request is calculated minus that gear, silently.
pub fn import_build_from_request(
    req: &CalculateBuildRequest,
) -> Result<(Build, Vec<SlotIssue>), ApiError> {
    import_build_from_request_with_classes(req, &[])
}

pub(crate) fn import_build_from_request_with_classes(
    req: &CalculateBuildRequest,
    classes: &[PassiveClass],
) -> Result<(Build, Vec<SlotIssue>), ApiError> {
    ApiError::validate_tree(req.tree_version.as_deref())?;
    if req.pob_code.trim().is_empty() {
        // Starting a build from scratch (PoB2's "new build" semantics): an
        // empty build with no equipment/skill groups, with character
        // identity coming from the character override (class is required, level defaults to 1).
        let ch = req
            .character
            .as_ref()
            .ok_or_else(|| ApiError::bad_request("either pob_code or character is required"))?;
        let class_name = ch.class_name.clone().ok_or_else(|| {
            ApiError::bad_request("character.class_name is required for a scratch build")
        })?;
        // Quest rewards aren't injected here: they're uniformly rebuilt by
        // apply_request_overrides from the merged config inputs (the XML
        // and direct-construction paths share one basis, and rewards can be changed on the Config page after import).
        let build = Build::new().with_character(CharacterIdentity {
            level: ch.level.unwrap_or(1),
            class_name,
            ascendancy_name: ch.ascendancy_name.clone().unwrap_or_default(),
        });
        return Ok((build, Vec::new()));
    }
    let xml = decode_pob_code(req.pob_code.trim())
        .map_err(|e| ApiError::decode_error(format!("decode: {e}")))?;
    let imported = import_build_with_classes(&xml, req.allocated_nodes.as_deref(), classes)
        .map_err(ApiError::build_xml)?;

    let mut issues = Vec::new();
    for item in imported.report.missing_items() {
        for used in &item.used_in {
            // The request's own section replaces the code's; its items are
            // reported by `apply_request_overrides`.
            let (replaced, slot) = if let Some(node) = used.strip_prefix("socket:") {
                (req.jewels.is_some(), format!("Jewel@{node}"))
            } else if used == "jewel" {
                (req.equipment_jewels.is_some(), "Jewel".to_string())
            } else if matches!(used.as_str(), "arm1" | "arm2" | "leg1" | "leg2") {
                (req.limbs.is_some(), used.clone())
            } else if pobr_data::item::SquireSlot::from_id(used).is_some() {
                (req.squire_items.is_some(), used.clone())
            } else if used.starts_with("Flask ") || used.starts_with("Charm ") {
                (req.flasks.is_some(), used.clone())
            } else {
                (req.items.is_some(), used.clone())
            };
            if !replaced {
                issues.push(SlotIssue {
                    slot,
                    message: item.reason.clone(),
                });
            }
        }
    }
    Ok((imported.build, issues))
}

/// The display stat id for the hit DPS of one minion summoned by the calculated
/// skill. The display catalog reads only the player's output, and which minion
/// is the calculated skill's is known from the prepared build, so this API adds
/// it: to `calculate_build_json`'s stats, and as a stat the what-if endpoints
/// (node power, variants, attribution) can measure.
pub const MAIN_MINION_DPS: &str = "MainMinionDPS";

pub(crate) type FullDpsError = (usize, usize, String, String);

/// A finished calculation with the facts its stat reads need from the build view
/// it used.
pub struct CalculatedBuild {
    pub session: CompletedCalculationSession,
    pub main_minion_index: Option<usize>,
    display_values: OnceCell<Vec<DisplayStatValue>>,
}

impl CalculatedBuild {
    pub fn new(session: CompletedCalculationSession, prepared: &Build, data: &BuildData) -> Self {
        let output = session.output();
        let main_minion = crate::main_skill_minion_in_view(prepared, data, output);
        let main_minion_index = main_minion.and_then(|main| {
            output
                .minions
                .iter()
                .position(|minion| std::ptr::eq(main, minion))
        });
        Self {
            session,
            main_minion_index,
            display_values: OnceCell::new(),
        }
    }

    pub(crate) fn variant_unsupported(&self) -> Vec<String> {
        let main = self.session.unsupported_modifier_texts();
        let Some(full) = &self.session.output().full_dps else {
            return main.to_vec();
        };
        let mut seen = std::collections::BTreeSet::new();
        main.iter()
            .chain(
                full.skills
                    .iter()
                    .flat_map(|row| &row.unsupported_modifiers),
            )
            .filter(|line| seen.insert(line.as_str()))
            .cloned()
            .collect()
    }

    pub(crate) fn full_dps_errors(&self) -> impl Iterator<Item = FullDpsError> {
        self.session
            .output()
            .full_dps
            .iter()
            .flat_map(|full| &full.skills)
            .filter_map(|row| {
                let error = row.error.as_ref()?;
                Some((
                    row.group_index,
                    row.active_skill_index,
                    row.skill_id.clone(),
                    error.clone(),
                ))
            })
    }

    pub(crate) fn new_full_dps_error(&self, baseline: &[FullDpsError]) -> Option<String> {
        // Each baseline failure excuses only one identical row in this variant.
        let mut remaining: Vec<_> = baseline.iter().collect();
        for error in self.full_dps_errors() {
            let Some(index) = remaining.iter().position(|&old| old == &error) else {
                return Some(error.3);
            };
            remaining.swap_remove(index);
        }
        None
    }

    pub fn display_values(&self) -> &[DisplayStatValue] {
        self.display_values.get_or_init(|| {
            let mut values = crate::extract_display_values(self.session.output());
            if let Some(value) = self.stat_value(MAIN_MINION_DPS) {
                values.push(DisplayStatValue {
                    id: DisplayStatId::new(MAIN_MINION_DPS),
                    value,
                    category: DisplayStatCategory::Offence,
                });
            }
            values
        })
    }

    /// One display stat, by display catalog id or [`MAIN_MINION_DPS`] (0 without
    /// a main minion, as the catalog reads 0 for an absent output).
    /// Does not build the full display list.
    pub fn stat(&self, id: &str) -> f64 {
        self.stat_value(id).unwrap_or(0.0)
    }

    fn stat_value(&self, id: &str) -> Option<f64> {
        let output = self.session.output();
        if id == MAIN_MINION_DPS {
            return self
                .main_minion_index
                .map(|index| output.minions[index].dps);
        }
        Some(crate::display_value(output, id))
    }
}

/// Whether a display stat measures the whole build across included skill groups.
pub fn is_full_dps_stat(id: &str) -> bool {
    matches!(id, "FullDPS" | "FullDotDPS")
}

/// Returns true when any requested display stat is derived from Full DPS.
pub(crate) fn requests_full_dps<'a>(stat_ids: impl IntoIterator<Item = &'a str>) -> bool {
    stat_ids.into_iter().any(is_full_dps_stat)
}

pub(crate) fn has_legacy_full_dps_enabled(groups: Option<&[SocketGroupInput]>) -> bool {
    groups.is_some_and(|gs| {
        gs.iter()
            .any(|g| g.full_dps_enabled.is_some_and(|v| v != g.enabled))
    })
}

/// Calculates a build and keeps what [`CalculatedBuild::stat`] reads.
pub fn calculate_build(
    build: &Build,
    data: &BuildData,
    opts: &DataOrchestratorOptions,
) -> Result<CalculatedBuild, crate::BuildError> {
    let (session, prepared) = calculate_with_data_session_prepared(build, data, opts)?;
    Ok(CalculatedBuild::new(session, &prepared, data))
}

/// Recomputes or updates `build.inactive_weapon_set_nodes` after changes to
/// `build.tree.allocated_nodes`, keeping inactive weapon-set allocations in
/// sync for Full DPS calculations.
pub(crate) fn sync_inactive_weapon_set_nodes(
    build: &mut Build,
    weapon_swap: Option<&WeaponSwapInput>,
    added: &[u32],
    removed: &[u32],
) {
    if let Some(swap) = weapon_swap {
        let active_set = build.weapon_set;
        let all_exclusive = swap.all_exclusive_nodes();
        let shared_nodes: Vec<_> = build
            .tree
            .allocated_nodes
            .iter()
            .copied()
            .filter(|node| !all_exclusive[active_set.index()].contains(&node.0))
            .collect();
        build.inactive_weapon_set_nodes.clear();
        for other_set in active_set.others() {
            let mut other_nodes = shared_nodes.clone();
            for &node in &all_exclusive[other_set.index()] {
                if !other_nodes.contains(&NodeId(node)) {
                    other_nodes.push(NodeId(node));
                }
            }
            build
                .inactive_weapon_set_nodes
                .insert(other_set, other_nodes);
        }
    } else if !build.inactive_weapon_set_nodes.is_empty() {
        for other_nodes in build.inactive_weapon_set_nodes.values_mut() {
            for &node in added {
                if !other_nodes.contains(&NodeId(node)) {
                    other_nodes.push(NodeId(node));
                }
            }
            if !removed.is_empty() {
                other_nodes.retain(|node| !removed.contains(&node.0));
            }
        }
    }
}

pub(crate) fn apply_legacy_full_dps_enabled(
    build: &mut Build,
    socket_groups: Option<&[SocketGroupInput]>,
    disabled_group_index: Option<usize>,
) {
    for (idx, (group, input)) in build
        .socket_groups
        .iter_mut()
        .zip(socket_groups.into_iter().flatten())
        .enumerate()
    {
        if disabled_group_index == Some(idx) {
            group.enabled = false;
        } else {
            group.enabled = input.full_dps_enabled.unwrap_or(input.enabled);
        }
    }
}

/// Calculates a build, evaluating `FullDPS` / `FullDotDPS` only when requested,
/// and honoring legacy per-group `full_dps_enabled` overrides when present.
pub(crate) fn calculate_build_with_full_dps(
    build: &Build,
    data: &BuildData,
    opts: &DataOrchestratorOptions,
    want_full_dps: bool,
    socket_groups: Option<&[SocketGroupInput]>,
    disabled_group_index: Option<usize>,
) -> Result<CalculatedBuild, crate::BuildError> {
    if !want_full_dps {
        return calculate_build(build, data, opts);
    }
    if !has_legacy_full_dps_enabled(socket_groups) {
        let mut full_opts = opts.clone();
        full_opts.full_dps = true;
        return calculate_build(build, data, &full_opts);
    }
    let mut base_opts = opts.clone();
    base_opts.full_dps = false;
    let (session, prepared) = calculate_with_data_session_prepared(build, data, &base_opts)?;
    let mut full_build = build.clone();
    apply_legacy_full_dps_enabled(&mut full_build, socket_groups, disabled_group_index);
    let full = crate::calc_orchestrator::full_dps::calculate(&full_build, data, &base_opts)?;
    Ok(CalculatedBuild::new(
        session.with_full_dps(full),
        &prepared,
        data,
    ))
}

pub fn run_session_for_build(
    build: &Build,
    data: &BuildData,
    req: &CalculateBuildRequest,
    localize: impl Fn(&str) -> String,
) -> Result<CalculatedBuild, ApiError> {
    let opts = orchestrator_options_with(req, localize)?;
    Ok(calculate_build(build, data, &opts).map_err(|e| format!("calculate: {e}"))?)
}

pub fn full_dps_for_build(
    build: &Build,
    data: &BuildData,
    req: &CalculateBuildRequest,
    localize: impl Fn(&str) -> String,
) -> Result<pobr_calc::calc::output::FullDpsOutput, ApiError> {
    let mut full_build = build.clone();
    apply_legacy_full_dps_enabled(&mut full_build, req.socket_groups.as_deref(), None);
    Ok(crate::calc_orchestrator::full_dps::calculate(
        &full_build,
        data,
        &orchestrator_options_with(req, localize)?,
    )
    .map_err(|e| format!("Full DPS: {e}"))?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{decode::decode_build_json, encode::encode_build_json};
    use serde_json::{Value, json};

    #[test]
    fn passive_variant_overrides_roundtrip_through_structured_requests_and_xml() {
        let xml = r#"<PathOfBuilding2><Build level="20" className="Witch"/>
            <Tree activeSpec="2">
                <Spec title="First" nodes="60287" treeVersion="1_0">
                    <Overrides><VariantOverride nodeId="60287" effectId="63259"/></Overrides>
                </Spec>
                <Spec title="Second" nodes="100" treeVersion="1_0">
                    <Overrides>
                        <AttributeOverride dexNodes="100"/>
                        <VariantOverride nodeId="60287" effectId="37397"/>
                    </Overrides>
                    <VariantOverride nodeId="60287" effectId="1"/>
                </Spec>
            </Tree></PathOfBuilding2>"#;
        let code = crate::encode_pob_code(xml).unwrap();
        let decode_tree = |code: &str| {
            let decoded: Value = serde_json::from_str(&decode_build_json(code).unwrap()).unwrap();
            decoded["tree"].clone()
        };
        assert_eq!(
            decode_tree(&code)["variant_overrides"],
            json!({"60287": 37397})
        );

        let data = crate::synthetic_build_data();
        let game = crate::synthetic_game();
        let request = json!({
            "pob_code": code,
            "base_code": code,
            "character": {"class_name": "Witch"},
            "tree_version": "1_0",
            "main_socket_group": 0,
            "allocated_nodes": [100],
            "attribute_choices": {"100": "int"}
        });
        let build_from_request = |request: &Value| {
            let req = serde_json::from_value(request.clone()).unwrap();
            let mut build = parse_build_from_request(&req).unwrap();
            apply_request_overrides_with(&mut build, &req, &data, str::to_owned).unwrap();
            build
        };
        let export = |request: &Value| {
            encode_build_json(
                &request.to_string(),
                || Ok(&data),
                || Ok(&game),
                str::to_owned,
            )
            .unwrap()
        };

        let inherited = build_from_request(&request);
        assert_eq!(inherited.tree.allocated_nodes, [NodeId(100)]);
        assert_eq!(
            inherited.tree.variant_overrides,
            [(NodeId(60287), 37397)].into()
        );
        let mut edited = request.clone();
        edited["variant_overrides"] = json!({"60287": 63259, "200": 7});
        let replaced = build_from_request(&edited);
        assert_eq!(
            replaced.tree.variant_overrides,
            [(NodeId(60287), 63259), (NodeId(200), 7)].into()
        );
        assert_eq!(
            inherited.tree.attribute_overrides,
            replaced.tree.attribute_overrides
        );
        assert!(!crate::snapshot::same_build(&inherited, &replaced));
        let key = |request: &Value| {
            super::super::calculate::selection_cache_key(&request.to_string(), true, true)
        };
        assert_ne!(key(&request), key(&edited));

        let mut cleared = request.clone();
        cleared["variant_overrides"] = json!({});
        assert!(
            build_from_request(&cleared)
                .tree
                .variant_overrides
                .is_empty()
        );

        for absent in ["base_code", "pob_code"] {
            let mut source_only = request.clone();
            source_only.as_object_mut().unwrap().remove(absent);
            assert_eq!(
                decode_tree(&export(&source_only))["variant_overrides"],
                json!({"60287": 37397})
            );
        }
        for (request, expected) in [
            (&request, Some(json!({"60287": 37397}))),
            (&edited, Some(json!({"60287": 63259, "200": 7}))),
            (&cleared, None),
        ] {
            let exported = export(request);
            let tree = decode_tree(&exported);
            assert_eq!(tree.get("variant_overrides"), expected.as_ref());
            assert_eq!(tree["attribute_choices"], json!({"100": "int"}));
            let saved = crate::decode_pob_code(&exported).unwrap();
            let first = crate::select_sets(
                &saved,
                &crate::SetSelection {
                    tree: Some(1),
                    ..Default::default()
                },
            );
            assert_eq!(
                crate::xml_build::parse_build(&first)
                    .unwrap()
                    .tree
                    .variant_overrides,
                [(NodeId(60287), 63259)].into()
            );
        }

        let mut structured = edited;
        structured.as_object_mut().unwrap().remove("base_code");
        structured.as_object_mut().unwrap().remove("pob_code");
        assert_eq!(
            decode_tree(&export(&structured))["variant_overrides"],
            json!({"60287": 63259, "200": 7})
        );
    }

    #[test]
    fn retired_tree_cannot_be_masked_by_overrides_or_reintroduced_by_export() {
        let xml = r#"<PathOfBuilding2><Build level="20" className="Witch"/>
            <Tree activeSpec="1"><Spec nodes="1" treeVersion="1_0"/>
            <Spec nodes="2" treeVersion="0_5"/></Tree></PathOfBuilding2>"#;
        let code = crate::encode_pob_code(xml).unwrap();
        let error = decode_build_json(&code).unwrap_err();
        assert_eq!(error.code, "unknown_tree_version");
        assert!(error.message.contains("0_5"));
        for request in [
            json!({"character":{"class_name":"Witch"},"tree_version":"0_5"}),
            json!({"pob_code":code,"tree_version":"1_0","allocated_nodes":[3]}),
        ] {
            let request = serde_json::from_value(request).unwrap();
            assert_eq!(
                parse_build_from_request(&request).unwrap_err().code,
                "unknown_tree_version"
            );
        }
        let request =
            json!({"base_code":code,"character":{"class_name":"Witch"},"tree_version":"1_0"});
        let result = encode_build_json(
            &request.to_string(),
            || Ok(std::rc::Rc::new(crate::synthetic_build_data())),
            || Ok(std::rc::Rc::new(crate::synthetic_game())),
            str::to_owned,
        );
        assert_eq!(result.unwrap_err().code, "unknown_tree_version");
    }

    #[test]
    fn third_weapon_set_survives_structured_calculation_and_xml_roundtrip() {
        let mut data = crate::synthetic_build_data();
        data.passive_nodes.insert(
            10,
            pobr_data::catalog::PassiveNodeDef {
                skill: 10,
                id: "AscendancyDuelist1ThreeWeaponSetsNode_".into(),
                name: Some("Manifold Master".into()),
                kind: pobr_data::catalog::PassiveNodeKind::Notable,
                stats: vec!["Gain an additional Weapon Set".into()],
                native_stats: None,
                group: None,
                orbit: None,
                orbit_index: None,
                x: None,
                y: None,
                connections: vec![],
                ascendancy_id: None,
                unlock_constraint: None,
                variants: vec![],
                variant_effects: vec![],
                icon: None,
                apply_to_armour: false,
            },
        );
        let game = crate::synthetic_game();
        let item_text = |items: &Value| {
            assert_eq!(items.as_array().unwrap().len(), 1);
            assert_eq!(items[0]["slot"], "weapon1");
            items[0]["text"].as_str().unwrap().trim().to_owned()
        };
        let decode =
            |code: &str| serde_json::from_str::<Value>(&decode_build_json(code).unwrap()).unwrap();
        let export = |request: &Value| {
            encode_build_json(
                &request.to_string(),
                || Ok(&data),
                || Ok(&game),
                str::to_owned,
            )
            .unwrap()
        };
        let assert_condition = |request: &Value, expected: u8| {
            let request = serde_json::from_value::<CalculateBuildRequest>(request.clone()).unwrap();
            let mut build = parse_build_from_request(&request).unwrap();
            apply_request_overrides_with(&mut build, &request, &data, str::to_owned).unwrap();
            let calculated = run_session_for_build(&build, &data, &request, str::to_owned).unwrap();
            let conditions = &calculated.session.config().conditions;
            for set in 1..=3 {
                assert_eq!(
                    conditions
                        .get(format!("WeaponSet{set}").as_str())
                        .copied()
                        .unwrap_or(false),
                    set == expected,
                );
            }
        };

        let xml = r#"<PathOfBuilding2><Build level="20" className="Moonkeeper"/>
<Tree><Spec nodes="10,20,25,30"><WeaponSet1 nodes="20"/><WeaponSet2 nodes="25"/><WeaponSet3 nodes="30"/></Spec></Tree>
<Skills><Skill slot="Weapon 1 Set 3" source="Item:3:Staff" enabled="false" set1="false" set2="false" set3="true">
  <Gem skillId="FireballPlayer" level="1"/>
</Skill></Skills>
<Items><Item id="1">Rarity: NORMAL
Wooden Club</Item><Item id="2">Rarity: NORMAL
Crude Bow</Item><Item id="3">Rarity: NORMAL
Changeling Talisman</Item>
<ItemSet id="1" weaponSet="3"><Slot name="Weapon 1" itemId="1"/>
<Slot name="Weapon 1 Swap" itemId="2"/>
<Slot name="Weapon 1 Set 3" itemId="3"/></ItemSet></Items></PathOfBuilding2>"#;
        let code = crate::encode_pob_code(xml).unwrap();
        let decoded = decode(&code);
        assert_eq!(decoded["weapon_swap"]["active"], 3);
        assert_eq!(
            decoded["weapon_swap"]["exclusive_nodes"],
            json!([[20], [25]])
        );
        assert_eq!(decoded["weapon_swap"]["third_exclusive_nodes"], json!([30]));
        assert_eq!(
            item_text(&decoded["items"]["equipped"]),
            "Rarity: NORMAL\nChangeling Talisman"
        );
        assert_eq!(
            item_text(&decoded["weapon_swap"]["alternate_items"]),
            "Rarity: NORMAL\nWooden Club"
        );
        assert_eq!(
            item_text(&decoded["weapon_swap"]["third_items"]),
            "Rarity: NORMAL\nCrude Bow"
        );
        assert_eq!(decoded["socket_groups"][0]["weapon_set"], 3);
        assert_condition(&json!({"pob_code": code}), 3);

        // Without Manifold Master allocated, Set 3 falls back to Set 1 during calculation.
        assert_condition(&json!({"pob_code": code, "allocated_nodes": [30]}), 1);

        let mut socket_groups = decoded["socket_groups"].clone();
        socket_groups[0]
            .as_object_mut()
            .unwrap()
            .remove("active_skill_id");
        let mut request = json!({
            "character": decoded["character"],
            "allocated_nodes": decoded["tree"]["allocated_nodes"],
            "items": decoded["items"]["equipped"],
            "socket_groups": socket_groups,
            "weapon_swap": decoded["weapon_swap"],
        });
        assert_condition(&request, 3);

        // Switch active set from 3 -> 1: active gets Set 1, alternate gets Set 2, third gets Set 3.
        let set3_items = request["items"].clone();
        let set1_items = decoded["weapon_swap"]["alternate_items"].clone();
        let set2_items = decoded["weapon_swap"]["third_items"].clone();
        request["weapon_swap"]["active"] = json!(1);
        request["items"] = set1_items;
        request["weapon_swap"]["alternate_items"] = set2_items;
        request["weapon_swap"]["third_items"] = set3_items;
        request["allocated_nodes"] = json!([10, 20]);
        assert_condition(&request, 1);

        for base_code in [Value::Null, json!(code)] {
            request["base_code"] = base_code;
            let exported = export(&request);
            let xml = decode_pob_code(&exported).unwrap();
            assert!(xml.contains(r#"<WeaponSet3 nodes="30"/>"#));
            assert!(xml.contains(r#"weaponSet="1""#));
            let restored = decode(&exported);
            for key in ["active", "exclusive_nodes", "third_exclusive_nodes"] {
                assert_eq!(
                    restored["weapon_swap"][key], request["weapon_swap"][key],
                    "{key}"
                );
            }
            assert_eq!(
                item_text(&restored["items"]["equipped"]),
                item_text(&request["items"])
            );
            assert_eq!(
                item_text(&restored["weapon_swap"]["alternate_items"]),
                item_text(&request["weapon_swap"]["alternate_items"])
            );
            assert_eq!(
                item_text(&restored["weapon_swap"]["third_items"]),
                item_text(&request["weapon_swap"]["third_items"])
            );
            assert_eq!(
                restored["tree"]["allocated_nodes"],
                request["allocated_nodes"]
            );
            assert_eq!(restored["socket_groups"][0]["weapon_set"], 3);
            assert_eq!(
                restored["socket_groups"][0]["slot"],
                decoded["socket_groups"][0]["slot"]
            );
            assert_condition(&json!({"pob_code": exported}), 1);
        }

        // Clearing Set 3 weapons, nodes, and bindings omits third_* fields on re-decode.
        request["base_code"] = Value::Null;
        request["items"] = json!([]);
        request["socket_groups"] = json!([]);
        request["weapon_swap"]["alternate_items"] = json!([]);
        request["weapon_swap"]["third_items"] = json!([]);
        request["weapon_swap"]["third_exclusive_nodes"] = json!([]);
        let two_set = decode(&export(&request));
        assert!(two_set["weapon_swap"].get("third_items").is_none());
        assert!(
            two_set["weapon_swap"]
                .get("third_exclusive_nodes")
                .is_none()
        );
    }

    #[test]
    fn tattoo_runes_and_beast_companion_roundtrip_through_structured_requests_and_xml() {
        let code = crate::encode_pob_code(
            r#"<PathOfBuilding2>
<Build level="85" className="Monk" ascendClassName="Martial Artist">
  <BeastCompanion id="Metadata/Monsters/Quadrilla/QuadrillaBossMinion1"/>
</Build>
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes="100"/></Tree>
<Items activeItemSet="1">
  <ItemSet id="1">
    <RuneSlot slotName="Body Armour 1" runeName="Greater Glacial Rune"/>
    <RuneSlot slotName="Gloves 1" runeName="Greater Desert Rune"/>
    <RuneSlot slotName="Helmet 1" runeName="None"/>
  </ItemSet>
  <ItemSet id="2">
    <RuneSlot slotName="Boots 1" runeName="Greater Storm Rune"/>
  </ItemSet>
</Items>
</PathOfBuilding2>"#,
        )
        .unwrap();
        let decode = |code: &str| -> Value {
            serde_json::from_str(&decode_build_json(code).unwrap()).unwrap()
        };
        let decoded = decode(&code);
        assert_eq!(
            decoded["items"]["tattoo_runes"],
            json!({
                "Body Armour 1": "Greater Glacial Rune",
                "Gloves 1": "Greater Desert Rune",
            })
        );
        assert_eq!(
            decoded["beast_companion"],
            json!("Metadata/Monsters/Quadrilla/QuadrillaBossMinion1")
        );

        let data = crate::synthetic_build_data();
        let game = crate::synthetic_game();
        let request = json!({
            "pob_code": code,
            "base_code": code,
            "character": {"class_name": "Monk", "level": 85},
            "tree_version": "1_0",
            "allocated_nodes": [100],
        });
        let build_from_request = |request: &Value| {
            let req = serde_json::from_value(request.clone()).unwrap();
            let mut build = parse_build_from_request(&req).unwrap();
            apply_request_overrides_with(&mut build, &req, &data, str::to_owned).unwrap();
            build
        };
        let export = |request: &Value| {
            encode_build_json(
                &request.to_string(),
                || Ok(&data),
                || Ok(&game),
                str::to_owned,
            )
            .unwrap()
        };

        let inherited = build_from_request(&request);
        assert_eq!(inherited.tattoo_runes.len(), 2);
        assert_eq!(
            inherited.beast_companion.as_deref(),
            Some("Metadata/Monsters/Quadrilla/QuadrillaBossMinion1")
        );

        let mut edited = request.clone();
        edited["tattoo_runes"] = json!({"Boots 1": "Greater Storm Rune", "Helmet 1": "None"});
        edited["beast_companion"] = json!("Metadata/Monsters/Bear/BearBossMinion1");
        let replaced = build_from_request(&edited);
        assert_eq!(
            replaced.tattoo_runes,
            [("Boots 1".to_string(), "Greater Storm Rune".to_string())].into()
        );
        assert_eq!(
            replaced.beast_companion.as_deref(),
            Some("Metadata/Monsters/Bear/BearBossMinion1")
        );
        assert!(!crate::snapshot::same_build(&inherited, &replaced));

        let mut cleared = request.clone();
        cleared["tattoo_runes"] = json!({});
        cleared["beast_companion"] = json!("");
        let cleared_build = build_from_request(&cleared);
        assert!(cleared_build.tattoo_runes.is_empty());
        assert!(cleared_build.beast_companion.is_none());

        for (req, expected_runes, expected_beast) in [
            (
                &request,
                Some(json!({
                    "Body Armour 1": "Greater Glacial Rune",
                    "Gloves 1": "Greater Desert Rune",
                })),
                Some(json!("Metadata/Monsters/Quadrilla/QuadrillaBossMinion1")),
            ),
            (
                &edited,
                Some(json!({"Boots 1": "Greater Storm Rune"})),
                Some(json!("Metadata/Monsters/Bear/BearBossMinion1")),
            ),
            (&cleared, None, None),
        ] {
            for with_base in [false, true] {
                let mut payload = req.clone();
                if !with_base {
                    payload.as_object_mut().unwrap().remove("base_code");
                }
                let reopened = decode(&export(&payload));
                assert_eq!(
                    reopened["items"].get("tattoo_runes"),
                    expected_runes.as_ref()
                );
                assert_eq!(reopened.get("beast_companion"), expected_beast.as_ref());
            }
        }
    }

    #[test]
    fn stat_reads_do_not_build_the_display_list() {
        let data = crate::synthetic_build_data();
        let build = Build::new().with_character(CharacterIdentity {
            level: 80,
            class_name: "Moonkeeper".into(),
            ascendancy_name: String::new(),
        });
        let calculated = calculate_build(&build, &data, &Default::default()).unwrap();
        assert!(calculated.display_values.get().is_none());
        assert!(calculated.stat("Life") > 0.0);
        assert_eq!(calculated.stat("Life"), calculated.session.output().life);
        assert_eq!(calculated.stat(MAIN_MINION_DPS), 0.0);
        assert_eq!(calculated.stat("UnknownStat"), 0.0);
        assert!(calculated.display_values.get().is_none());

        let values = calculated.display_values();
        assert!(calculated.display_values.get().is_some());
        assert!(std::ptr::eq(values, calculated.display_values()));
        assert_eq!(
            serde_json::to_string(values).unwrap(),
            serde_json::to_string(&crate::extract_display_values(calculated.session.output()))
                .unwrap()
        );
        for value in values {
            assert_eq!(
                calculated.stat(value.id.as_str()).to_bits(),
                value.value.to_bits()
            );
        }
    }

    #[test]
    fn decode_encode_preserves_unbound_and_multi_set_skills_when_selected_differs_from_held() {
        use crate::api::{decode::decode_build_json, encode::encode_build_json};
        use crate::{decode_pob_code, encode_pob_code};
        use pobr_gamedata::{GameData, current_data_dir};
        use serde_json::{Value, json};

        let xml = r#"<PathOfBuilding2>
<Build level="90" className="Witch" ascendClassName="None" mainSocketGroup="1"/>
<Items activeItemSet="1">
<Item id="1">
Rarity: RARE
Granting Staff
Chiming Staff
Grants Skill: Level 20 Sigil of Power
</Item>
<Item id="2">
Rarity: RARE
Held Staff
Chiming Staff
+5 to Level of all Spell Skills
</Item>
<ItemSet id="1" useSecondWeaponSet="true">
<Slot name="Weapon 1" itemId="1"/>
<Slot name="Weapon 1 Swap" itemId="2"/>
</ItemSet>
</Items>
<Skills activeSkillSet="1"><SkillSet id="1">
<Skill enabled="true" mainActiveSkill="1"><Gem enabled="true" level="20" nameSpec="Sigil of Power" quality="0" skillId="SigilOfPowerPlayer"/></Skill>
<Skill enabled="true" mainActiveSkill="1"><Gem enabled="true" level="20" nameSpec="Fireball" quality="0" skillId="FireballPlayer"/></Skill>
<Skill enabled="true" set1="true" set2="true" set3="false"><Gem enabled="true" level="20" nameSpec="Spark" quality="0" skillId="SparkPlayer"/></Skill>
<Skill enabled="true" slot="Weapon 1" source="Item:1:Granting Staff, Chiming Staff"><Gem enabled="true" level="20" nameSpec="Sigil of Power" quality="0" skillId="SigilOfPowerPlayer"/></Skill>
</SkillSet></Skills>
</PathOfBuilding2>"#;
        let code = encode_pob_code(xml).unwrap();
        let decoded: Value = serde_json::from_str(&decode_build_json(&code).unwrap()).unwrap();
        let groups = decoded["socket_groups"].as_array().unwrap();
        // Calculation-time weapon_set stays projected to held Set 2 while
        // weapon_set_mask retains the XML-declared availability so encode does
        // not lock unbound or 2-of-3 skills to Set 2.
        assert_eq!(groups[1]["weapon_set"], json!(2));
        assert_eq!(groups[1]["weapon_set_mask"], json!([true, true, true]));
        assert_eq!(groups[2]["weapon_set"], json!(2));
        assert_eq!(groups[2]["weapon_set_mask"], json!([true, true, false]));

        let socket_groups_for_encode: Vec<Value> = groups
            .iter()
            .cloned()
            .map(|mut group| {
                group.as_object_mut().unwrap().remove("active_skill_id");
                group
            })
            .collect();
        let data = crate::BuildData::empty();
        let game = GameData::new(current_data_dir());
        for with_base in [false, true] {
            let mut encode_req = json!({
                "character": decoded["character"],
                "tree_version": "1_0",
                "allocated_nodes": decoded["tree"]["allocated_nodes"],
                "items": decoded["items"]["equipped"],
                "weapon_swap": decoded["weapon_swap"],
                "socket_groups": socket_groups_for_encode,
                "main_socket_group": decoded["main_socket_group"],
            });
            if with_base {
                encode_req["base_code"] = json!(code);
            }
            let reencoded = encode_build_json(
                &encode_req.to_string(),
                || Ok(&data),
                || Ok(&game),
                str::to_owned,
            )
            .unwrap();
            let reencoded_xml = decode_pob_code(&reencoded).unwrap();
            assert!(
                reencoded_xml.contains(r#"useSecondWeaponSet="true""#),
                "held set must stay Set 2 after decode->encode (with_base={with_base}):\n{reencoded_xml}"
            );
            // Switching mainSocketGroup to Fireball (group 2) proves Fireball
            // stayed unbound (set1=true, set2=true) rather than locked to Set 2.
            let switched_xml =
                reencoded_xml.replace(r#"mainSocketGroup="1""#, r#"mainSocketGroup="2""#);
            let switched = crate::import_build(&switched_xml).unwrap().build;
            assert_eq!(
                switched.socket_groups[1].weapon_set, None,
                "Fireball must remain unbound after decode->encode (with_base={with_base}):\n{reencoded_xml}"
            );
            assert_eq!(
                switched.socket_groups[1].weapon_set_mask, None,
                "Fireball mask must remain unbound (with_base={with_base}):\n{reencoded_xml}"
            );
            assert_eq!(
                switched.socket_groups[2].weapon_set_mask,
                Some([true, true, false]),
                "2-of-3 mask must survive decode->encode (with_base={with_base}):\n{reencoded_xml}"
            );
        }
    }

    #[test]
    fn encode_build_json_rejects_non_scalar_config_inputs() {
        use crate::api::encode::encode_build_json;
        use pobr_gamedata::{GameData, current_data_dir};
        use serde_json::json;

        let data = crate::BuildData::empty();
        let game = GameData::new(current_data_dir());
        for bad_value in [json!(null), json!([1, 2]), json!({"a": 1})] {
            let req = json!({
                "character": {"level": 70, "class_name": "Witch"},
                "tree_version": "1_0",
                "config_inputs": {"conditionMoving": bad_value},
            });
            let err =
                encode_build_json(&req.to_string(), || Ok(&data), || Ok(&game), str::to_owned)
                    .expect_err("non-scalar config input must be rejected");
            assert_eq!(err.code, "bad_request");
        }
    }

    #[test]
    fn import_build_from_request_suppresses_jewel_and_limb_errors_with_matching_sections() {
        use crate::encode_pob_code;

        let xml = r#"<PathOfBuilding2>
<Build level="70" className="Witch"/>
<Items activeItemSet="1">
  <Item id="1"></Item>
  <Item id="2"></Item>
  <ItemSet id="1">
    <Slot name="Gloves Jewel Socket 1" itemId="1"/>
    <Slot name="Arm 1" itemId="2"/>
  </ItemSet>
</Items>
</PathOfBuilding2>"#;
        let code = encode_pob_code(xml).unwrap();

        // Replacing `jewels` (tree sockets) or `items` (equipment) must NOT suppress
        // equipment-jewel or limb errors.
        let wrong_overrides = CalculateBuildRequest {
            pob_code: code.clone(),
            jewels: Some(Vec::new()),
            items: Some(Vec::new()),
            ..Default::default()
        };
        let (_, issues) = import_build_from_request(&wrong_overrides).unwrap();
        let slots: Vec<&str> = issues.iter().map(|i| i.slot.as_str()).collect();
        assert!(slots.contains(&"Jewel"), "got {slots:?}");
        assert!(slots.contains(&"arm1"), "got {slots:?}");

        // Replacing `equipment_jewels` and `limbs` suppresses their respective errors.
        let matching_overrides = CalculateBuildRequest {
            pob_code: code,
            equipment_jewels: Some(Vec::new()),
            limbs: Some(Vec::new()),
            ..Default::default()
        };
        let (_, issues) = import_build_from_request(&matching_overrides).unwrap();
        assert!(
            issues.is_empty(),
            "expected suppressed issues, got {issues:?}"
        );
    }

    #[test]
    fn decode_build_json_matches_active_loadout_when_active_item_and_skill_attrs_omitted() {
        use crate::api::decode::decode_build_json;
        use crate::encode_pob_code;
        use serde_json::{Value, json};

        let xml = r#"<PathOfBuilding2>
<Build level="70" className="Witch"/>
<Tree activeSpec="1"><Spec title="Starter {s1}" nodes="1"/></Tree>
<Skills><SkillSet id="1" title="Starter {s1}"/></Skills>
<Items><ItemSet id="1" title="Starter {s1}"/></Items>
<Config><ConfigSet id="1" title="Starter {s1}"/></Config>
</PathOfBuilding2>"#;
        let code = encode_pob_code(xml).unwrap();
        let decoded: Value = serde_json::from_str(&decode_build_json(&code).unwrap()).unwrap();
        assert_eq!(decoded["active_loadout"], json!(0));
    }

    #[test]
    fn main_socket_group_usize_max_returns_bad_request() {
        let data = crate::synthetic_build_data();
        let req = CalculateBuildRequest {
            main_socket_group: Some(usize::MAX),
            ..Default::default()
        };
        let mut build = Build::new();
        let err = apply_request_overrides_with(&mut build, &req, &data, str::to_owned).unwrap_err();
        assert_eq!(err.code, "bad_request");
    }
}
