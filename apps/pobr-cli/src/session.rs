//! Web-compatible `.pobr.json` (`SavedSession` v1) and `BuildWorkspace` v1 schemas.
//!
//! Field names, optionality, validation, and `<Notes>` annotation encoding mirror
//! `web/src/hooks/buildSession/{types,serialization}.ts`, `web/src/lib/buildWorkspace.ts`,
//! and `web/src/lib/annotations.ts` for lossless round-trip with `pobr.win`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use pobr_build::api::request::{SlotItemInput, UtilitySlotInput, WeaponSwapInput};
use pobr_build::party::Party;
use pobr_data::build_config::CustomModifierBlock;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value, json};

use crate::error::CliFailure;

const ANNOTATION_MARKER: &str = "===== PoBR Annotations =====";
static ID_COUNTER: AtomicU64 = AtomicU64::new(0);

fn default_true() -> bool {
    true
}

fn is_true(v: &bool) -> bool {
    *v
}

fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: Deserializer<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// Generates a unique, URL-safe identifier matching Web workspace IDs.
pub fn generate_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let seq = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let seed = format!("{nanos}:{}:{seq}", std::process::id());
    let digest = pobr_gamedata::sha256_hex(seed.as_bytes());
    format!(
        "{}-{}-{}-{}-{}",
        &digest[0..8],
        &digest[8..12],
        &digest[12..16],
        &digest[16..20],
        &digest[20..32]
    )
}

// ---------------------------------------------------------------------------
// Annotations in PoB `<Notes>` (matches `web/src/lib/annotations.ts`)
// ---------------------------------------------------------------------------

/// Overview notes + per-entity annotations -> PoB `<Notes>` text.
pub fn compose_notes(overview: &str, annotations: &BTreeMap<String, String>) -> String {
    let entries: Vec<(&str, &str)> = annotations
        .iter()
        .filter_map(|(k, v)| {
            let trimmed = v.trim();
            (!trimmed.is_empty()).then_some((k.as_str(), trimmed))
        })
        .collect();
    if entries.is_empty() {
        return overview.to_string();
    }
    let blocks: Vec<String> = entries
        .into_iter()
        .map(|(k, text)| format!("[{k}]\n{text}"))
        .collect();
    let head = overview.trim_end();
    if head.is_empty() {
        format!("{ANNOTATION_MARKER}\n{}", blocks.join("\n\n"))
    } else {
        format!("{head}\n\n{ANNOTATION_MARKER}\n{}", blocks.join("\n\n"))
    }
}

fn parse_annotation_header(line: &str) -> Option<&str> {
    let inner = line.strip_prefix('[')?.strip_suffix(']')?;
    if inner.contains(']') {
        return None;
    }
    let valid_prefix = inner.starts_with("item:")
        || inner.starts_with("flask:")
        || inner.starts_with("jewel:")
        || inner.starts_with("skill:");
    (valid_prefix
        && inner
            .split_once(':')
            .is_some_and(|(_, rest)| !rest.is_empty()))
    .then_some(inner)
}

/// PoB `<Notes>` text -> `(overview, annotations)`.
pub fn split_notes(notes: &str) -> (String, BTreeMap<String, String>) {
    let lines: Vec<&str> = notes
        .split('\n')
        .map(|l| l.trim_end_matches('\r'))
        .collect();
    let Some(marker_idx) = lines.iter().position(|l| l.trim() == ANNOTATION_MARKER) else {
        return (notes.to_string(), BTreeMap::new());
    };

    let mut annotations = BTreeMap::new();
    let mut current_key: Option<String> = None;
    let mut buf: Vec<&str> = Vec::new();
    let flush =
        |key: &mut Option<String>, buf: &mut Vec<&str>, out: &mut BTreeMap<String, String>| {
            if let Some(k) = key.take() {
                out.insert(k, buf.join("\n").trim().to_string());
            }
            buf.clear();
        };

    for &line in &lines[marker_idx + 1..] {
        if let Some(header) = parse_annotation_header(line) {
            flush(&mut current_key, &mut buf, &mut annotations);
            current_key = Some(header.to_string());
        } else if current_key.is_some() {
            buf.push(line);
        }
    }
    flush(&mut current_key, &mut buf, &mut annotations);

    let overview = lines[..marker_idx].join("\n").trim_end().to_string();
    (overview, annotations)
}

// ---------------------------------------------------------------------------
// SavedSession v1 (`.pobr.json`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedSession {
    pub version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_version: Option<String>,
    pub state: BuildState,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CharacterState {
    #[serde(default = "default_level")]
    pub level: u32,
    pub class_name: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub ascendancy_name: String,
}

fn default_level() -> u32 {
    1
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CalcParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main_socket_group: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enemy_tier: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub config_inputs: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra_modifiers: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_modifier_blocks: Option<Vec<CustomModifierBlock>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub party: Option<Party>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedGem {
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enable_global_1: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enable_global_2: Option<bool>,
    pub skill_id: String,
    pub level: u32,
    pub quality: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stat_set_index: Option<u32>,
    #[serde(
        default,
        deserialize_with = "deserialize_null_default",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub stat_set_indexes: BTreeMap<String, u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_spec: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub corrupted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minion: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minion_skill: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedSocketGroup {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_dps_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_in_full_dps: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_count: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weapon_set: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weapon_set_mask: Option<[bool; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main_active_skill: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub gems: Vec<SavedGem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedJewel {
    pub socket_node: u32,
    pub text: String,
    #[serde(
        default,
        deserialize_with = "deserialize_null_default",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub timeless_choices: BTreeMap<u32, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildState {
    #[serde(
        rename = "plannerSource",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub planner_source: Option<String>,
    #[serde(
        rename = "sourceBackfillComplete",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub source_backfill_complete: Option<bool>,
    #[serde(
        rename = "treeVersion",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub tree_version: Option<String>,
    #[serde(
        rename = "weaponSwap",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub weapon_swap: Option<WeaponSwapInput>,
    #[serde(rename = "pobCode", default)]
    pub pob_code: Option<String>,
    pub character: CharacterState,
    #[serde(
        rename = "allocatedNodes",
        default,
        deserialize_with = "deserialize_null_default"
    )]
    pub allocated_nodes: Vec<u32>,
    #[serde(
        rename = "attributeChoices",
        default,
        deserialize_with = "deserialize_null_default"
    )]
    pub attribute_choices: BTreeMap<u32, String>,
    #[serde(
        rename = "variantOverrides",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub variant_overrides: Option<BTreeMap<u32, u32>>,
    #[serde(
        rename = "socketGroups",
        default,
        deserialize_with = "deserialize_null_default"
    )]
    pub socket_groups: Vec<SavedSocketGroup>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub items: Vec<SlotItemInput>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub flasks: Vec<UtilitySlotInput>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub limbs: Vec<SlotItemInput>,
    #[serde(
        rename = "squireItems",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub squire_items: Option<Vec<SlotItemInput>>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub jewels: Vec<SavedJewel>,
    #[serde(
        rename = "equipmentJewels",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub equipment_jewels: Option<Vec<SlotItemInput>>,
    #[serde(
        rename = "tattooRunes",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub tattoo_runes: Option<BTreeMap<String, String>>,
    #[serde(
        rename = "beastCompanion",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub beast_companion: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub annotations: BTreeMap<String, String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub params: CalcParams,
}

// Note: `WeaponSwapInput` does not derive `PartialEq` in `pobr-build`.
// Wait — check whether `WeaponSwapInput` and `SlotItemInput` and `UtilitySlotInput` derive `PartialEq`!
// Let's keep `BuildState`, `SavedSession`, `BuildWorkspace` without `PartialEq` if upstream DTOs lack it.
impl SavedSession {
    /// Creates a fresh blank `.pobr.json` session matching `web`'s `defaultStarterSession`.
    pub fn new_blank(
        class_name: impl Into<String>,
        ascendancy_name: impl Into<String>,
        level: u32,
        tree_version: Option<String>,
        data_version: Option<String>,
        notes: impl Into<String>,
    ) -> Result<Self, CliFailure> {
        let session = Self {
            version: 1,
            data_version,
            state: BuildState {
                planner_source: None,
                source_backfill_complete: None,
                tree_version,
                weapon_swap: None,
                pob_code: None,
                character: CharacterState {
                    level,
                    class_name: class_name.into(),
                    ascendancy_name: ascendancy_name.into(),
                },
                allocated_nodes: Vec::new(),
                attribute_choices: BTreeMap::new(),
                variant_overrides: None,
                socket_groups: Vec::new(),
                items: Vec::new(),
                flasks: Vec::new(),
                limbs: Vec::new(),
                squire_items: None,
                jewels: Vec::new(),
                equipment_jewels: None,
                tattoo_runes: None,
                beast_companion: None,
                annotations: BTreeMap::new(),
                params: CalcParams::default(),
            },
            notes: notes.into(),
        };
        session.validate()?;
        Ok(session)
    }

    /// Validates all invariants enforced by `web/src/hooks/buildSession/serialization.ts::parseSaved`.
    pub fn validate(&self) -> Result<(), CliFailure> {
        if self.version != 1 {
            return Err(CliFailure::decode_error(format!(
                "unsupported .pobr.json version {}, expected 1",
                self.version
            )));
        }
        let st = &self.state;
        if !(1..=100).contains(&st.character.level) {
            return Err(CliFailure::bad_request(format!(
                "character level must be between 1 and 100, got {}",
                st.character.level
            )));
        }
        if let Some(tree) = st.tree_version.as_deref()
            && !pobr_gamedata::supported_build_tree(tree)
        {
            return Err(CliFailure::unknown_tree_version(format!(
                "unsupported passive tree version: {tree}"
            )));
        }
        for (node, choice) in &st.attribute_choices {
            if !matches!(choice.as_str(), "str" | "dex" | "int") {
                return Err(CliFailure::decode_error(format!(
                    "invalid attribute choice for node {node}: {choice:?}"
                )));
            }
        }
        let mut flask_slots = BTreeSet::new();
        for flask in &st.flasks {
            if !flask_slots.insert(flask.slot.as_str()) {
                return Err(CliFailure::decode_error(format!(
                    "duplicate flask/charm slot in session: {}",
                    flask.slot
                )));
            }
        }
        if let Some(runes) = &st.tattoo_runes {
            for slot in runes.keys() {
                if slot.trim().is_empty() {
                    return Err(CliFailure::decode_error(
                        "tattooRunes contains an empty slot name",
                    ));
                }
            }
        }
        if let Some(swap) = &st.weapon_swap
            && !matches!(swap.active, 1..=3)
        {
            return Err(CliFailure::decode_error(format!(
                "weaponSwap.active must be 1, 2, or 3, got {}",
                swap.active
            )));
        }
        for (gi, group) in st.socket_groups.iter().enumerate() {
            if let Some(ws) = group.weapon_set
                && !matches!(ws, 1..=3)
            {
                return Err(CliFailure::decode_error(format!(
                    "socketGroups[{gi}].weapon_set must be 1, 2, or 3, got {ws}"
                )));
            }
            if let Some(idx) = group.main_active_skill
                && idx == 0
            {
                return Err(CliFailure::decode_error(format!(
                    "socketGroups[{gi}].main_active_skill must be >= 1"
                )));
            }
            if let Some(count) = group.group_count
                && (!count.is_finite() || count < 0.0)
            {
                return Err(CliFailure::decode_error(format!(
                    "socketGroups[{gi}].group_count must be a finite non-negative number"
                )));
            }
            for (gemi, gem) in group.gems.iter().enumerate() {
                if gem.level == 0 && !gem.skill_id.is_empty() {
                    return Err(CliFailure::decode_error(format!(
                        "socketGroups[{gi}].gems[{gemi}] has level 0 with non-empty skill_id {:?}",
                        gem.skill_id
                    )));
                }
                if gem.stat_set_index == Some(0) {
                    return Err(CliFailure::decode_error(format!(
                        "socketGroups[{gi}].gems[{gemi}].stat_set_index must be >= 1"
                    )));
                }
                for (effect, &idx) in &gem.stat_set_indexes {
                    if effect.is_empty() || idx == 0 {
                        return Err(CliFailure::decode_error(format!(
                            "socketGroups[{gi}].gems[{gemi}].stat_set_indexes has invalid entry ({effect:?}: {idx})"
                        )));
                    }
                }
                if gem.minion_skill == Some(0) {
                    return Err(CliFailure::decode_error(format!(
                        "socketGroups[{gi}].gems[{gemi}].minion_skill must be >= 1"
                    )));
                }
                if let Some(count) = gem.count
                    && (!count.is_finite() || count < 0.0)
                {
                    return Err(CliFailure::decode_error(format!(
                        "socketGroups[{gi}].gems[{gemi}].count must be finite and non-negative"
                    )));
                }
            }
        }
        for (key, val) in &st.params.config_inputs {
            let valid = match val {
                Value::Bool(_) | Value::String(_) => true,
                Value::Number(n) => n.as_f64().is_some_and(f64::is_finite),
                _ => false,
            };
            if !valid {
                return Err(CliFailure::decode_error(format!(
                    "config_inputs[{key:?}] must be a boolean, finite number, or string"
                )));
            }
        }
        if let Some(tier) = &st.params.enemy_tier
            && !matches!(tier.as_str(), "none" | "boss" | "pinnacle" | "uber")
        {
            return Err(CliFailure::decode_error(format!(
                "unknown enemy_tier: {tier}"
            )));
        }
        Ok(())
    }

    /// Parses a `.pobr.json` file (or extracts the active stage from a `workspaceEnvelope`,
    /// bare `BuildWorkspace`, or `pobr-build` file).
    pub fn parse_json(raw: &str) -> Result<Self, CliFailure> {
        let value: Value = serde_json::from_str(raw)
            .map_err(|e| CliFailure::decode_error(format!("invalid JSON: {e}")))?;
        Self::from_json_value(&value)
    }

    pub fn from_json_value(value: &Value) -> Result<Self, CliFailure> {
        let Some(obj) = value.as_object() else {
            return Err(CliFailure::decode_error(
                "expected a JSON object for .pobr.json session",
            ));
        };
        if obj.get("format").and_then(Value::as_str) == Some("pobr-build") {
            let local = LocalBuildFile::from_json_value(value)?;
            return Ok(local.active_stage()?.saved.clone());
        }
        if obj.contains_key("workspace") {
            let ws_file = WorkspaceFile::from_json_value(value)?;
            return Ok(ws_file.workspace.active_stage()?.saved.clone());
        }
        if obj.contains_key("builds") && obj.contains_key("activeBuild") {
            let ws_file = WorkspaceFile::from_json_value(value)?;
            return Ok(ws_file.workspace.active_stage()?.saved.clone());
        }
        let mut session: Self = serde_json::from_value(value.clone())
            .map_err(|e| CliFailure::decode_error(format!("invalid .pobr.json session: {e}")))?;
        normalize_calc_params(&mut session.state.params);
        session.validate()?;
        Ok(session)
    }

    /// Materializes a decoded build (`BuildJson` from `decode_build_json` / `decode_build_file_json`)
    /// into a Web-compatible [`SavedSession`] matching `web/src/hooks/buildSession/serialization.ts`.
    pub fn from_decoded_json(
        decoded_json: &str,
        pob_code: Option<String>,
        data_version: Option<String>,
    ) -> Result<(Self, Vec<Value>), CliFailure> {
        let v: Value = serde_json::from_str(decoded_json)
            .map_err(|e| CliFailure::internal(format!("parse decoded build JSON: {e}")))?;

        let character: CharacterState = serde_json::from_value(v["character"].clone())
            .map_err(|e| CliFailure::decode_error(format!("decoded character: {e}")))?;
        if !(1..=100).contains(&character.level) {
            return Err(CliFailure::decode_error(format!(
                "invalid character level: {}",
                character.level
            )));
        }

        let tree_version = v["tree"]["tree_version"].as_str().map(str::to_string);
        if let Some(tv) = tree_version.as_deref()
            && !pobr_gamedata::supported_build_tree(tv)
        {
            return Err(CliFailure::unknown_tree_version(format!(
                "unsupported passive tree version: {tv}"
            )));
        }
        let allocated_nodes: Vec<u32> =
            serde_json::from_value(v["tree"]["allocated_nodes"].clone()).unwrap_or_default();
        let attribute_choices: BTreeMap<u32, String> =
            serde_json::from_value(v["tree"]["attribute_choices"].clone()).unwrap_or_default();
        let variant_overrides: BTreeMap<u32, u32> = v["tree"]
            .get("variant_overrides")
            .cloned()
            .and_then(|val| serde_json::from_value(val).ok())
            .unwrap_or_default();

        let weapon_swap: Option<WeaponSwapInput> = v
            .get("weapon_swap")
            .filter(|val| !val.is_null())
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .map_err(|e| CliFailure::internal(format!("decoded weapon_swap: {e}")))?;

        let socket_groups = parse_decoded_socket_groups(&v["socket_groups"])?;

        let items: Vec<SlotItemInput> = v["items"]
            .get("equipped")
            .cloned()
            .and_then(|val| serde_json::from_value(val).ok())
            .unwrap_or_default();
        let equipment_jewels: Vec<SlotItemInput> = v["items"]
            .get("equipment_jewels")
            .cloned()
            .and_then(|val| serde_json::from_value(val).ok())
            .unwrap_or_default();
        let tattoo_runes: BTreeMap<String, String> = v["items"]
            .get("tattoo_runes")
            .cloned()
            .and_then(|val| serde_json::from_value(val).ok())
            .unwrap_or_default();
        let flasks: Vec<UtilitySlotInput> = v["items"]
            .get("flasks")
            .cloned()
            .and_then(|val| serde_json::from_value(val).ok())
            .unwrap_or_default();
        let limbs: Vec<SlotItemInput> = v["items"]
            .get("limbs")
            .cloned()
            .and_then(|val| serde_json::from_value(val).ok())
            .unwrap_or_default();
        let squire_items: Option<Vec<SlotItemInput>> = v["items"]
            .get("squire_items")
            .cloned()
            .and_then(|val| serde_json::from_value::<Vec<SlotItemInput>>(val).ok())
            .filter(|list| !list.is_empty());
        let jewels: Vec<SavedJewel> = v["items"]
            .get("socket_jewels")
            .cloned()
            .and_then(|val| serde_json::from_value(val).ok())
            .unwrap_or_default();

        let raw_notes = v.get("notes").and_then(Value::as_str).unwrap_or("");
        let (overview, annotations) = split_notes(raw_notes);

        let config_inputs: BTreeMap<String, Value> = v
            .get("config_inputs")
            .cloned()
            .and_then(|val| serde_json::from_value(val).ok())
            .unwrap_or_default();
        let custom_modifier_blocks: Option<Vec<CustomModifierBlock>> = v
            .get("custom_modifier_blocks")
            .filter(|val| !val.is_null())
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .map_err(|e| CliFailure::internal(format!("decoded custom_modifier_blocks: {e}")))?;
        let party: Option<Party> = v
            .get("party")
            .filter(|val| !val.is_null())
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .map_err(|e| CliFailure::internal(format!("decoded party: {e}")))?;
        let main_socket_group = v
            .get("main_socket_group")
            .and_then(Value::as_u64)
            .map(|n| n as usize);

        let mut params = CalcParams {
            main_socket_group,
            enemy_tier: None,
            config_inputs,
            extra_modifiers: None,
            custom_modifier_blocks,
            party,
        };
        normalize_calc_params(&mut params);

        let planner_source = v
            .get("planner_source")
            .and_then(Value::as_str)
            .map(str::to_string);
        let beast_companion = v
            .get("beast_companion")
            .and_then(Value::as_str)
            .map(str::to_string);
        let import_warnings = v
            .get("import_warnings")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        let session = Self {
            version: 1,
            data_version,
            state: BuildState {
                planner_source,
                source_backfill_complete: None,
                tree_version,
                weapon_swap,
                pob_code,
                character,
                allocated_nodes,
                attribute_choices,
                variant_overrides: Some(variant_overrides),
                socket_groups,
                items,
                flasks,
                limbs,
                squire_items,
                jewels,
                equipment_jewels: Some(equipment_jewels),
                tattoo_runes: Some(tattoo_runes),
                beast_companion,
                annotations,
                params,
            },
            notes: overview,
        };
        session.validate()?;
        Ok((session, import_warnings))
    }

    /// Converts this session into a `CalculateBuildRequest` JSON object suitable for
    /// `pobr_build::api::encode::encode_build_json`, matching `web`'s `toRequest` + `exportCode`.
    pub fn to_encode_request_json(&self) -> Value {
        let st = &self.state;
        let mut req = Map::new();
        if let Some(tv) = &st.tree_version {
            req.insert("tree_version".into(), json!(tv));
        }
        req.insert("character".into(), json!(st.character));
        req.insert("allocated_nodes".into(), json!(st.allocated_nodes));
        req.insert("attribute_choices".into(), json!(st.attribute_choices));
        if let Some(variants) = &st.variant_overrides {
            req.insert("variant_overrides".into(), json!(variants));
        }
        req.insert("socket_groups".into(), json!(st.socket_groups));

        let swap = match &st.weapon_swap {
            Some(swap) => json!(swap),
            None => json!({
                "active": 1,
                "alternate_items": [],
                "exclusive_nodes": [[], []],
            }),
        };
        req.insert("weapon_swap".into(), swap);

        if st
            .socket_groups
            .iter()
            .any(|g| g.include_in_full_dps == Some(true))
        {
            req.insert("full_dps".into(), json!(true));
        }
        req.insert("items".into(), json!(st.items));
        req.insert("flasks".into(), json!(st.flasks));
        req.insert("limbs".into(), json!(st.limbs));
        if let Some(squire) = &st.squire_items {
            req.insert("squire_items".into(), json!(squire));
        }
        req.insert("jewels".into(), json!(st.jewels));
        req.insert(
            "equipment_jewels".into(),
            json!(st.equipment_jewels.as_deref().unwrap_or(&[])),
        );
        if let Some(runes) = &st.tattoo_runes {
            req.insert("tattoo_runes".into(), json!(runes));
        }
        if let Some(beast) = &st.beast_companion {
            req.insert("beast_companion".into(), json!(beast));
        }
        if let Some(main) = st.params.main_socket_group {
            req.insert("main_socket_group".into(), json!(main));
        }
        if let Some(tier) = &st.params.enemy_tier {
            req.insert("enemy_tier".into(), json!(tier));
        }
        if let Some(extra) = &st.params.extra_modifiers {
            req.insert("extra_modifiers".into(), json!(extra));
        }
        if let Some(blocks) = &st.params.custom_modifier_blocks {
            req.insert("custom_modifier_blocks".into(), json!(blocks));
        }
        if let Some(party) = &st.params.party {
            req.insert("party".into(), json!(party));
        }
        req.insert("config_inputs".into(), json!(st.params.config_inputs));

        let full_notes = compose_notes(&self.notes, &st.annotations);
        req.insert("notes".into(), json!(full_notes));
        if let Some(base) = &st.pob_code {
            req.insert("base_code".into(), json!(base));
        }
        Value::Object(req)
    }

    /// Returns the active weapon set (`1`, `2`, or `3`).
    pub fn active_weapon_set(&self) -> u8 {
        self.state
            .weapon_swap
            .as_ref()
            .map_or(1, |s| s.active.clamp(1, 3))
    }

    /// Resolves which weapon set (`1..=3`) enables socket group `group_idx`, matching
    /// `web/src/lib/weaponSets.ts::resolveSkillWeaponSet`.
    pub fn resolve_skill_weapon_set(&self, group_idx: usize) -> u8 {
        let active = self.active_weapon_set();
        let Some(group) = self.state.socket_groups.get(group_idx) else {
            return active;
        };
        if group_enabled_in_weapon_set(group, active) {
            return active;
        }
        for set in [1u8, 2, 3] {
            if group_enabled_in_weapon_set(group, set) {
                return set;
            }
        }
        active
    }

    /// Switches active weapon set (`1`, `2`, or `3`), swapping weapon items and weapon-set
    /// exclusive passive nodes identically to `web/src/lib/weaponSets.ts::switchWeapons`.
    pub fn switch_weapon_set(&mut self, target: u8) {
        let target = target.clamp(1, 3);
        let cur = self.active_weapon_set();
        if cur == target {
            return;
        }
        let swap = self
            .state
            .weapon_swap
            .get_or_insert_with(|| WeaponSwapInput {
                active: 1,
                alternate_items: Vec::new(),
                third_items: None,
                exclusive_nodes: [Vec::new(), Vec::new()],
                third_exclusive_nodes: None,
            });
        let is_weapon = |item: &SlotItemInput| item.slot == "weapon1" || item.slot == "weapon2";
        let (old_alt, old_third) = other_weapon_sets(cur);
        let mut weapons_by_set: [Vec<SlotItemInput>; 3] = Default::default();
        let mut shared_items = Vec::with_capacity(self.state.items.len());
        for item in self.state.items.drain(..) {
            if is_weapon(&item) {
                weapons_by_set[(cur - 1) as usize].push(item);
            } else {
                shared_items.push(item);
            }
        }
        let mut opaque_alt = Vec::new();
        for item in swap.alternate_items.drain(..) {
            if is_weapon(&item) {
                weapons_by_set[(old_alt - 1) as usize].push(item);
            } else {
                opaque_alt.push(item);
            }
        }
        let had_third = swap.third_items.is_some();
        let mut opaque_third = Vec::new();
        if let Some(third) = swap.third_items.take() {
            for item in third {
                if is_weapon(&item) {
                    weapons_by_set[(old_third - 1) as usize].push(item);
                } else {
                    opaque_third.push(item);
                }
            }
        }

        let (new_alt, new_third) = other_weapon_sets(target);
        shared_items.extend(std::mem::take(&mut weapons_by_set[(target - 1) as usize]));
        self.state.items = shared_items;

        swap.active = target;
        let mut next_alt = std::mem::take(&mut weapons_by_set[(new_alt - 1) as usize]);
        next_alt.extend(opaque_alt);
        swap.alternate_items = next_alt;

        let mut next_third = std::mem::take(&mut weapons_by_set[(new_third - 1) as usize]);
        next_third.extend(opaque_third);
        if target == 3 || had_third || !next_third.is_empty() {
            swap.third_items = Some(next_third);
        }

        let old_excl: &[u32] = match cur {
            1 => &swap.exclusive_nodes[0],
            2 => &swap.exclusive_nodes[1],
            _ => swap.third_exclusive_nodes.as_deref().unwrap_or(&[]),
        };
        let new_excl: &[u32] = match target {
            1 => &swap.exclusive_nodes[0],
            2 => &swap.exclusive_nodes[1],
            _ => swap.third_exclusive_nodes.as_deref().unwrap_or(&[]),
        };
        self.state.allocated_nodes.retain(|n| !old_excl.contains(n));
        for &node in new_excl {
            if !self.state.allocated_nodes.contains(&node) {
                self.state.allocated_nodes.push(node);
            }
        }
    }
}

pub(crate) fn other_weapon_sets(active: u8) -> (u8, u8) {
    match active {
        1 => (2, 3),
        2 => (1, 3),
        _ => (1, 2),
    }
}

pub(crate) fn group_enabled_in_weapon_set(group: &SavedSocketGroup, set: u8) -> bool {
    if let Some(mask) = &group.weapon_set_mask {
        return mask
            .get((set.saturating_sub(1)) as usize)
            .copied()
            .unwrap_or(false);
    }
    group.weapon_set.is_none_or(|ws| ws == set)
}

/// Normalizes `enemyIsBoss` and `customMods` in `config_inputs` into dedicated `CalcParams`
/// lanes, matching `web/src/hooks/buildSession/serialization.ts::paramsFromConfigInputs`.
pub(crate) fn normalize_calc_params(params: &mut CalcParams) {
    if let Some(raw_tier) = params
        .config_inputs
        .get("enemyIsBoss")
        .and_then(Value::as_str)
    {
        let lowered = raw_tier.to_ascii_lowercase();
        if matches!(lowered.as_str(), "none" | "boss" | "pinnacle" | "uber") {
            params.config_inputs.remove("enemyIsBoss");
            params.enemy_tier = Some(lowered);
        }
    }
    let legacy_mods: Option<Vec<String>> = params
        .config_inputs
        .get("customMods")
        .and_then(Value::as_str)
        .map(|s| {
            s.lines()
                .filter(|line| !line.trim().is_empty())
                .map(str::to_string)
                .collect()
        });
    if legacy_mods.is_some() {
        params.config_inputs.remove("customMods");
    }
    if params.custom_modifier_blocks.is_some() {
        params.extra_modifiers = None;
        params.config_inputs.remove("customMods");
    } else if let Some(mut legacy) = legacy_mods {
        if let Some(existing) = params.extra_modifiers.take() {
            legacy.extend(existing);
        }
        params.extra_modifiers = Some(legacy);
    }
}

fn parse_decoded_socket_groups(val: &Value) -> Result<Vec<SavedSocketGroup>, CliFailure> {
    let Some(arr) = val.as_array() else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(arr.len());
    for group in arr {
        let gems_val = group
            .get("gems")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut gems = Vec::with_capacity(gems_val.len());
        for gem in gems_val {
            let parsed: SavedGem = serde_json::from_value(gem)
                .map_err(|e| CliFailure::internal(format!("decoded gem: {e}")))?;
            gems.push(parsed);
        }
        out.push(SavedSocketGroup {
            full_dps_enabled: None,
            include_in_full_dps: group.get("include_in_full_dps").and_then(Value::as_bool),
            group_count: group.get("group_count").and_then(Value::as_f64),
            weapon_set: group
                .get("weapon_set")
                .and_then(Value::as_u64)
                .map(|n| n as u8),
            weapon_set_mask: group
                .get("weapon_set_mask")
                .filter(|v| !v.is_null())
                .cloned()
                .map(serde_json::from_value)
                .transpose()
                .map_err(|e| CliFailure::internal(format!("decoded weapon_set_mask: {e}")))?,
            slot: group
                .get("slot")
                .and_then(Value::as_str)
                .map(str::to_string),
            enabled: group
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            main_active_skill: group
                .get("main_active_skill")
                .and_then(Value::as_u64)
                .map(|n| n as usize),
            source: group
                .get("source")
                .and_then(Value::as_str)
                .map(str::to_string),
            gems,
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// BuildWorkspace v1 (matches `web/src/lib/buildWorkspace.ts`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildStage {
    pub id: String,
    pub name: String,
    pub saved: SavedSession,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub drafts: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildBaseline {
    pub saved: SavedSession,
    #[serde(rename = "recordedAt")]
    pub recorded_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalBuild {
    pub id: String,
    pub name: String,
    #[serde(rename = "activeStage")]
    pub active_stage: String,
    pub stages: Vec<BuildStage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline: Option<BuildBaseline>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildWorkspace {
    pub version: u32,
    #[serde(rename = "activeBuild")]
    pub active_build: String,
    pub builds: Vec<LocalBuild>,
    #[serde(
        rename = "restoreEpoch",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub restore_epoch: Option<u64>,
}

/// Standalone single-build export file (`{ format: "pobr-build", version: 1, build }`),
/// preserving all stages, drafts, and baseline across CLI edits.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalBuildFile {
    pub format: String,
    pub version: u32,
    pub build: LocalBuild,
}

impl LocalBuildFile {
    pub fn from_json_value(value: &Value) -> Result<Self, CliFailure> {
        let mut parsed: Self = serde_json::from_value(value.clone())
            .map_err(|e| CliFailure::decode_error(format!("invalid pobr-build: {e}")))?;
        if parsed.format != "pobr-build" {
            return Err(CliFailure::decode_error(format!(
                "unsupported pobr-build format: {:?}",
                parsed.format
            )));
        }
        if parsed.version != 1 {
            return Err(CliFailure::decode_error(format!(
                "unsupported pobr-build version: {} (expected 1)",
                parsed.version
            )));
        }
        for stage in &mut parsed.build.stages {
            normalize_calc_params(&mut stage.saved.state.params);
        }
        parsed.validate()?;
        Ok(parsed)
    }

    pub fn validate(&self) -> Result<(), CliFailure> {
        if self.build.stages.is_empty() {
            return Err(CliFailure::decode_error("pobr-build has no stages"));
        }
        for stage in &self.build.stages {
            stage.saved.validate()?;
        }
        Ok(())
    }

    pub fn active_stage(&self) -> Result<&BuildStage, CliFailure> {
        self.build
            .stages
            .iter()
            .find(|s| s.id == self.build.active_stage)
            .or_else(|| self.build.stages.first())
            .ok_or_else(|| CliFailure::decode_error("pobr-build has no stages"))
    }

    pub fn active_stage_mut(&mut self) -> Result<&mut BuildStage, CliFailure> {
        let active_id = self.build.active_stage.clone();
        let idx = self
            .build
            .stages
            .iter()
            .position(|s| s.id == active_id)
            .unwrap_or(0);
        self.build
            .stages
            .get_mut(idx)
            .ok_or_else(|| CliFailure::decode_error("pobr-build has no stages"))
    }

    pub fn to_pretty_json(&self) -> Result<String, CliFailure> {
        self.validate()?;
        let mut out = serde_json::to_string_pretty(self)?;
        out.push('\n');
        Ok(out)
    }
}

/// Preserves whether an on-disk workspace file is a bare `BuildWorkspace` or a
/// Web `workspaceEnvelope` (`{ ...activeStage.saved, workspace }`).
#[derive(Debug, Clone)]
pub struct WorkspaceFile {
    pub workspace: BuildWorkspace,
    pub envelope: bool,
}

impl WorkspaceFile {
    pub fn parse_json(raw: &str) -> Result<Self, CliFailure> {
        let value: Value = serde_json::from_str(raw)
            .map_err(|e| CliFailure::decode_error(format!("invalid workspace JSON: {e}")))?;
        Self::from_json_value(&value)
    }

    pub fn from_json_value(value: &Value) -> Result<Self, CliFailure> {
        let Some(obj) = value.as_object() else {
            return Err(CliFailure::decode_error("workspace JSON must be an object"));
        };
        let (ws_val, envelope) = if let Some(inner) = obj.get("workspace") {
            (inner.clone(), true)
        } else {
            (value.clone(), false)
        };
        let mut workspace: BuildWorkspace = serde_json::from_value(ws_val)
            .map_err(|e| CliFailure::decode_error(format!("invalid BuildWorkspace: {e}")))?;
        for build in &mut workspace.builds {
            for stage in &mut build.stages {
                normalize_calc_params(&mut stage.saved.state.params);
            }
        }
        workspace.validate()?;
        Ok(Self {
            workspace,
            envelope,
        })
    }

    /// Serializes back to JSON, preserving the original wrapper shape and keeping
    /// the top-level active session fields in sync for `workspaceEnvelope` files.
    pub fn to_json_value(&self) -> Result<Value, CliFailure> {
        if !self.envelope {
            return Ok(serde_json::to_value(&self.workspace)?);
        }
        let active = self.workspace.active_stage()?;
        let mut obj = match serde_json::to_value(&active.saved)? {
            Value::Object(map) => map,
            _ => unreachable!("SavedSession always serializes as object"),
        };
        obj.insert("workspace".into(), serde_json::to_value(&self.workspace)?);
        Ok(Value::Object(obj))
    }

    pub fn to_pretty_json(&self) -> Result<String, CliFailure> {
        let mut out = serde_json::to_string_pretty(&self.to_json_value()?)?;
        out.push('\n');
        Ok(out)
    }
}

impl BuildWorkspace {
    /// Creates a new single-build workspace matching `web/src/lib/buildWorkspace.ts::createWorkspace`.
    pub fn create(name: impl Into<String>, saved: SavedSession) -> Self {
        let stage_id = generate_id();
        let build_id = generate_id();
        Self {
            version: 1,
            active_build: build_id.clone(),
            builds: vec![LocalBuild {
                id: build_id,
                name: name.into().trim().to_string(),
                active_stage: stage_id.clone(),
                stages: vec![BuildStage {
                    id: stage_id,
                    name: String::new(),
                    saved,
                    drafts: BTreeMap::new(),
                }],
                baseline: None,
            }],
            restore_epoch: None,
        }
    }

    pub fn validate(&self) -> Result<(), CliFailure> {
        if self.version != 1 {
            return Err(CliFailure::decode_error(format!(
                "unsupported workspace version {}, expected 1",
                self.version
            )));
        }
        if self.builds.is_empty() {
            return Err(CliFailure::decode_error(
                "workspace must contain at least one build",
            ));
        }
        let mut seen_ids = BTreeSet::new();
        for build in &self.builds {
            if build.id.is_empty() || !seen_ids.insert(build.id.as_str()) {
                return Err(CliFailure::decode_error(format!(
                    "invalid or duplicate build id: {:?}",
                    build.id
                )));
            }
            if build.stages.is_empty() {
                return Err(CliFailure::decode_error(format!(
                    "build {:?} has no stages",
                    build.id
                )));
            }
            for stage in &build.stages {
                if stage.id.is_empty() || !seen_ids.insert(stage.id.as_str()) {
                    return Err(CliFailure::decode_error(format!(
                        "invalid or duplicate stage id: {:?}",
                        stage.id
                    )));
                }
                stage.saved.validate()?;
            }
            if !build.stages.iter().any(|s| s.id == build.active_stage) {
                return Err(CliFailure::decode_error(format!(
                    "build {:?} activeStage {:?} does not match any stage",
                    build.id, build.active_stage
                )));
            }
            if let Some(baseline) = &build.baseline {
                baseline.saved.validate()?;
            }
        }
        if !self.builds.iter().any(|b| b.id == self.active_build) {
            return Err(CliFailure::decode_error(format!(
                "workspace activeBuild {:?} does not match any build",
                self.active_build
            )));
        }
        Ok(())
    }

    pub fn active_build(&self) -> Result<&LocalBuild, CliFailure> {
        self.builds
            .iter()
            .find(|b| b.id == self.active_build)
            .ok_or_else(|| {
                CliFailure::decode_error(format!("active build {:?} not found", self.active_build))
            })
    }

    pub fn active_stage(&self) -> Result<&BuildStage, CliFailure> {
        let build = self.active_build()?;
        build
            .stages
            .iter()
            .find(|s| s.id == build.active_stage)
            .ok_or_else(|| {
                CliFailure::decode_error(format!("active stage {:?} not found", build.active_stage))
            })
    }

    pub fn active_stage_mut(&mut self) -> Result<&mut BuildStage, CliFailure> {
        let active_build_id = self.active_build.clone();
        let build = self
            .builds
            .iter_mut()
            .find(|b| b.id == active_build_id)
            .ok_or_else(|| {
                CliFailure::decode_error(format!("active build {active_build_id:?} not found"))
            })?;
        let active_stage_id = build.active_stage.clone();
        build
            .stages
            .iter_mut()
            .find(|s| s.id == active_stage_id)
            .ok_or_else(|| {
                CliFailure::decode_error(format!("active stage {active_stage_id:?} not found"))
            })
    }

    /// Resolves a build selector by exact ID first, then unique exact name.
    pub fn resolve_build_index(&self, selector: &str) -> Result<usize, CliFailure> {
        if let Some(idx) = self.builds.iter().position(|b| b.id == selector) {
            return Ok(idx);
        }
        let matches: Vec<usize> = self
            .builds
            .iter()
            .enumerate()
            .filter_map(|(i, b)| (b.name == selector).then_some(i))
            .collect();
        match matches.as_slice() {
            [idx] => Ok(*idx),
            [] => Err(CliFailure::bad_request(format!(
                "build {selector:?} not found in workspace"
            ))),
            _ => Err(CliFailure::bad_request(format!(
                "multiple builds named {selector:?}; specify the build id instead"
            ))),
        }
    }

    /// Resolves a stage selector within `build` by exact ID first, then unique exact name.
    pub fn resolve_stage_index(build: &LocalBuild, selector: &str) -> Result<usize, CliFailure> {
        if let Some(idx) = build.stages.iter().position(|s| s.id == selector) {
            return Ok(idx);
        }
        let matches: Vec<usize> = build
            .stages
            .iter()
            .enumerate()
            .filter_map(|(i, s)| (s.name == selector).then_some(i))
            .collect();
        match matches.as_slice() {
            [idx] => Ok(*idx),
            [] => Err(CliFailure::bad_request(format!(
                "stage {selector:?} not found in build {:?}",
                build.id
            ))),
            _ => Err(CliFailure::bad_request(format!(
                "multiple stages named {selector:?}; specify the stage id instead"
            ))),
        }
    }

    pub fn select(
        &mut self,
        build_selector: &str,
        stage_selector: Option<&str>,
    ) -> Result<(String, String), CliFailure> {
        let idx = self.resolve_build_index(build_selector)?;
        let build = &mut self.builds[idx];
        if let Some(stage_sel) = stage_selector {
            let sidx = Self::resolve_stage_index(build, stage_sel)?;
            build.active_stage = build.stages[sidx].id.clone();
        }
        self.active_build = build.id.clone();
        Ok((build.id.clone(), build.active_stage.clone()))
    }

    pub fn add_build(
        &mut self,
        name: &str,
        saved: SavedSession,
    ) -> Result<(String, String), CliFailure> {
        saved.validate()?;
        let stage_id = generate_id();
        let build_id = generate_id();
        self.builds.push(LocalBuild {
            id: build_id.clone(),
            name: name.trim().to_string(),
            active_stage: stage_id.clone(),
            stages: vec![BuildStage {
                id: stage_id.clone(),
                name: String::new(),
                saved,
                drafts: BTreeMap::new(),
            }],
            baseline: None,
        });
        self.active_build = build_id.clone();
        Ok((build_id, stage_id))
    }

    pub fn duplicate_build(
        &mut self,
        selector: Option<&str>,
        name: &str,
    ) -> Result<String, CliFailure> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(CliFailure::bad_request("new build name must not be empty"));
        }
        let idx = match selector {
            Some(sel) => self.resolve_build_index(sel)?,
            None => self.resolve_build_index(&self.active_build)?,
        };
        let source = &self.builds[idx];
        let mut active_stage = String::new();
        let stages: Vec<BuildStage> = source
            .stages
            .iter()
            .map(|stage| {
                let id = generate_id();
                if stage.id == source.active_stage {
                    active_stage = id.clone();
                }
                BuildStage {
                    id,
                    name: stage.name.clone(),
                    saved: stage.saved.clone(),
                    drafts: stage.drafts.clone(),
                }
            })
            .collect();
        let new_id = generate_id();
        self.builds.push(LocalBuild {
            id: new_id.clone(),
            name: trimmed.to_string(),
            active_stage,
            stages,
            baseline: source.baseline.clone(),
        });
        Ok(new_id)
    }

    pub fn duplicate_stage(
        &mut self,
        build_selector: Option<&str>,
        name: &str,
    ) -> Result<(String, String), CliFailure> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(CliFailure::bad_request("new stage name must not be empty"));
        }
        let idx = match build_selector {
            Some(sel) => self.resolve_build_index(sel)?,
            None => self.resolve_build_index(&self.active_build)?,
        };
        let build = &mut self.builds[idx];
        let current = build
            .stages
            .iter()
            .find(|s| s.id == build.active_stage)
            .cloned()
            .ok_or_else(|| CliFailure::decode_error("active stage not found"))?;
        let new_stage_id = generate_id();
        build.stages.push(BuildStage {
            id: new_stage_id.clone(),
            name: trimmed.to_string(),
            saved: current.saved,
            drafts: current.drafts,
        });
        build.active_stage = new_stage_id.clone();
        Ok((build.id.clone(), new_stage_id))
    }

    pub fn rename_build(
        &mut self,
        selector: Option<&str>,
        name: &str,
    ) -> Result<String, CliFailure> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(CliFailure::bad_request("name must not be empty"));
        }
        let idx = match selector {
            Some(sel) => self.resolve_build_index(sel)?,
            None => self.resolve_build_index(&self.active_build)?,
        };
        self.builds[idx].name = trimmed.to_string();
        Ok(self.builds[idx].id.clone())
    }

    pub fn rename_stage(
        &mut self,
        build_selector: Option<&str>,
        stage_selector: Option<&str>,
        name: &str,
    ) -> Result<(String, String), CliFailure> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(CliFailure::bad_request("name must not be empty"));
        }
        let bidx = match build_selector {
            Some(sel) => self.resolve_build_index(sel)?,
            None => self.resolve_build_index(&self.active_build)?,
        };
        let build = &mut self.builds[bidx];
        let sidx = match stage_selector {
            Some(sel) => Self::resolve_stage_index(build, sel)?,
            None => Self::resolve_stage_index(build, &build.active_stage)?,
        };
        build.stages[sidx].name = trimmed.to_string();
        Ok((build.id.clone(), build.stages[sidx].id.clone()))
    }

    pub fn remove_build(&mut self, selector: Option<&str>) -> Result<(String, String), CliFailure> {
        if self.builds.len() < 2 {
            return Err(CliFailure::bad_request(
                "cannot remove the last build in a workspace",
            ));
        }
        let idx = match selector {
            Some(sel) => self.resolve_build_index(sel)?,
            None => self.resolve_build_index(&self.active_build)?,
        };
        let removed_id = self.builds.remove(idx).id;
        if removed_id == self.active_build {
            let next_idx = idx.min(self.builds.len() - 1);
            self.active_build = self.builds[next_idx].id.clone();
        }
        Ok((removed_id, self.active_build.clone()))
    }

    pub fn remove_stage(
        &mut self,
        build_selector: Option<&str>,
        stage_selector: Option<&str>,
    ) -> Result<(String, String, String), CliFailure> {
        let bidx = match build_selector {
            Some(sel) => self.resolve_build_index(sel)?,
            None => self.resolve_build_index(&self.active_build)?,
        };
        let build = &mut self.builds[bidx];
        if build.stages.len() < 2 {
            return Err(CliFailure::bad_request(
                "cannot remove the last stage of a build",
            ));
        }
        let sidx = match stage_selector {
            Some(sel) => Self::resolve_stage_index(build, sel)?,
            None => Self::resolve_stage_index(build, &build.active_stage)?,
        };
        let removed_id = build.stages.remove(sidx).id;
        if removed_id == build.active_stage {
            let next_idx = sidx.min(build.stages.len() - 1);
            build.active_stage = build.stages[next_idx].id.clone();
        }
        Ok((build.id.clone(), removed_id, build.active_stage.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_and_annotations_roundtrip_matches_web() {
        let mut ann = BTreeMap::new();
        ann.insert("item:ring1".to_string(), "Crafted with life".to_string());
        ann.insert("skill:0".to_string(), "Main clear skill".to_string());

        let composed = compose_notes("Build overview\nLine 2", &ann);
        assert!(composed.contains(ANNOTATION_MARKER));
        let (overview, parsed) = split_notes(&composed);
        assert_eq!(overview, "Build overview\nLine 2");
        assert_eq!(parsed, ann);

        let plain = compose_notes("Just notes", &BTreeMap::new());
        assert_eq!(plain, "Just notes");
        let (o2, a2) = split_notes(&plain);
        assert_eq!(o2, "Just notes");
        assert!(a2.is_empty());
    }

    #[test]
    fn saved_session_serializes_exact_web_v1_keys() {
        let session = SavedSession::new_blank(
            "Ranger",
            "Deadeye",
            90,
            Some("1_0".into()),
            Some("1.0.0.5.3".into()),
            "starter",
        )
        .unwrap();
        let json = serde_json::to_value(&session).unwrap();
        assert_eq!(json["version"], 1);
        assert_eq!(json["data_version"], "1.0.0.5.3");
        assert_eq!(json["notes"], "starter");
        assert!(json["state"]["pobCode"].is_null());
        assert_eq!(json["state"]["treeVersion"], "1_0");
        assert_eq!(json["state"]["character"]["class_name"], "Ranger");
        assert_eq!(json["state"]["character"]["ascendancy_name"], "Deadeye");
        assert_eq!(json["state"]["character"]["level"], 90);
        assert!(json["state"]["allocatedNodes"].is_array());
        assert!(json["state"]["attributeChoices"].is_object());
        assert!(json["state"]["socketGroups"].is_array());
        assert!(json["state"]["items"].is_array());
        assert!(json["state"]["flasks"].is_array());
        assert!(json["state"]["limbs"].is_array());
        assert!(json["state"]["jewels"].is_array());
        assert!(json["state"]["annotations"].is_object());
        assert!(json["state"]["params"]["config_inputs"].is_object());

        let parsed = SavedSession::parse_json(&serde_json::to_string(&session).unwrap()).unwrap();
        assert_eq!(parsed.state.character.class_name, "Ranger");
        assert_eq!(parsed.notes, "starter");
    }

    #[test]
    fn workspace_operations_preserve_invariants_and_envelope_format() {
        let s1 = SavedSession::new_blank("Ranger", "", 80, None, None, "one").unwrap();
        let s2 = SavedSession::new_blank("Witch", "", 90, None, None, "two").unwrap();
        let mut ws = BuildWorkspace::create("First", s1);
        let first_id = ws.active_build.clone();

        // Cannot remove last build or last stage
        assert!(ws.remove_build(None).is_err());
        assert!(ws.remove_stage(None, None).is_err());

        // Add second build (becomes active)
        let (second_id, _) = ws.add_build("Second", s2).unwrap();
        assert_eq!(ws.active_build, second_id);

        // Duplicate stage & rename stage
        let (_, dup_stage) = ws.duplicate_stage(None, "Bossing").unwrap();
        ws.rename_stage(None, Some(&dup_stage), "Uber Bossing")
            .unwrap();
        assert_eq!(ws.active_stage().unwrap().name, "Uber Bossing");

        // Duplicate build & rename build
        let dup_build = ws.duplicate_build(Some("First"), "First Copy").unwrap();
        ws.rename_build(Some(&dup_build), "First Renamed").unwrap();
        assert_eq!(
            ws.builds.iter().find(|b| b.id == dup_build).unwrap().name,
            "First Renamed"
        );

        // Select by name
        ws.select("First", None).unwrap();
        assert_eq!(ws.active_build, first_id);

        // Envelope round-trip syncs top-level saved session with active stage
        let file = WorkspaceFile {
            workspace: ws.clone(),
            envelope: true,
        };
        let encoded = file.to_pretty_json().unwrap();
        let val: Value = serde_json::from_str(&encoded).unwrap();
        assert_eq!(val["notes"], "one");
        assert_eq!(val["workspace"]["activeBuild"], first_id);
        let decoded = WorkspaceFile::parse_json(&encoded).unwrap();
        assert!(decoded.envelope);
        assert_eq!(decoded.workspace.builds.len(), 3);

        // Remove active build moves selection to neighbor
        let mut ws = decoded.workspace;
        let (removed, next_active) = ws.remove_build(Some(&first_id)).unwrap();
        assert_eq!(removed, first_id);
        assert_eq!(next_active, second_id);
    }
}
