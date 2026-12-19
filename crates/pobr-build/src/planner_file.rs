//! PoE2 Build Planner v1 `.build` files: https://www.pathofexile.com/developer/docs/game#buildplanner
//!
//! The planner format's own grammar (entries, intervals, inventory hints,
//! validation) and the import/export interpretation live here. Inventory
//! entries are hints, never complete item records.
//!
//! Import resolves current node and gem IDs, then applies explicit planner hints.

use std::rc::Rc;

use pobr_gamedata::GameData;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::build::Build;
use crate::build_data::BuildData;
use crate::loadout::{LoadoutDecodeError, SetSelection, decode_selected_build, derive_loadouts};
use crate::xml_build::{
    parse_build_sets, parse_notes, parse_raw_items_view, resolve_spec_identity,
};

/// Errors of the planner interpretation. The variants carry the WASM
/// contract's error classification (`decode_error` / `bad_request` /
/// internal); `Host` wraps whatever the caller's data accessors or planner
/// decode pipeline return, so the adapter's own error type round-trips
/// unchanged.
#[derive(Debug, thiserror::Error)]
pub enum PlannerError<E = std::convert::Infallible> {
    /// Malformed planner input or content that cannot be represented
    /// (the contract's `decode_error`).
    #[error("{0}")]
    Decode(String),
    /// A structurally valid request with an invalid field value
    /// (the contract's `bad_request`).
    #[error("{0}")]
    BadRequest(String),
    /// A game-data load failure needing the caller's version classification.
    #[error(transparent)]
    Load(#[from] pobr_gamedata::LoadError),
    /// Any other serialization or lookup failure (the contract's `internal`).
    #[error("{0}")]
    Internal(String),
    /// The host pipeline's own error (data access).
    #[error("{0}")]
    Host(E),
}

impl<E> From<String> for PlannerError<E> {
    fn from(message: String) -> Self {
        Self::Internal(message)
    }
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum Entry {
    Id(String),
    Object {
        id: String,
        #[serde(default)]
        weapon_set: Option<u8>,
        #[serde(default)]
        additional_text: Option<String>,
        #[serde(default)]
        support_skills: Vec<Entry>,
        #[serde(default)]
        level_interval: Option<Interval>,
    },
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum Interval {
    Level(u32),
    Range([u32; 2]),
}

impl Entry {
    pub(crate) fn id(&self) -> &str {
        match self {
            Self::Id(id) | Self::Object { id, .. } => id,
        }
    }
    pub(crate) fn supports(&self) -> &[Self] {
        match self {
            Self::Object { support_skills, .. } => support_skills,
            Self::Id(_) => &[],
        }
    }
    fn validate(&self) -> bool {
        match self {
            Self::Id(_) => true,
            Self::Object {
                weapon_set,
                level_interval,
                support_skills,
                ..
            } => {
                weapon_set.is_none_or(|s| s <= 3)
                    && level_interval.as_ref().is_none_or(Interval::valid)
                    && support_skills.iter().all(Self::validate)
            }
        }
    }
}
impl Interval {
    fn valid(&self) -> bool {
        let (start, end) = match self {
            Self::Level(level) => (*level, *level),
            Self::Range([start, end]) => (*start, *end),
        };
        start <= end
    }
}

#[derive(Debug, Deserialize)]
struct InventoryHint {
    inventory_id: String,
    #[serde(default)]
    slot_x: u32,
    #[serde(default)]
    slot_y: u32,
    #[serde(default)]
    unique_name: Option<String>,
    #[serde(default)]
    additional_text: Option<String>,
    #[serde(default)]
    level_interval: Option<Interval>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlannerFile {
    pub(crate) name: String,
    author: Option<String>,
    link: Option<String>,
    description: Option<String>,
    pub(crate) ascendancy: Option<String>,
    #[serde(default)]
    pub(crate) passives: Vec<Entry>,
    #[serde(default)]
    pub(crate) skills: Vec<Entry>,
    #[serde(default)]
    inventory_slots: Vec<InventoryHint>,
}

/// Validates a planner document: schema, weapon-set range and level intervals.
pub fn parse_planner_file<E>(value: &Value) -> Result<PlannerFile, PlannerError<E>> {
    let file: PlannerFile = crate::from_json_value(value)
        .map_err(|e| PlannerError::Decode(format!("invalid planner .build: {e}")))?;
    if !file
        .passives
        .iter()
        .chain(&file.skills)
        .all(Entry::validate)
        || file
            .inventory_slots
            .iter()
            .any(|i| i.level_interval.as_ref().is_some_and(|v| !v.valid()))
    {
        return Err(PlannerError::Decode(
            "invalid planner weapon set or level interval".into(),
        ));
    }
    Ok(file)
}

/// Gem base metadata id -> the primary granted effect id (`.build` formats mix
/// both `Gem`/`Gems` prefixes; normalized before looking up the skill_gems table).
pub fn gem_granted_effect_id(data: &BuildData, gem_id: &str) -> Option<String> {
    let lookup = |id: &str| {
        data.skill_gems
            .get(id)
            .and_then(|g| g.granted_effect_id.clone())
    };
    lookup(gem_id)
        .or_else(|| lookup(&gem_id.replace("/Gems/", "/Gem/")))
        .or_else(|| lookup(&gem_id.replace("/Gem/", "/Gems/")))
}

/// Apply hints to the decoded current nodes and skill groups in document order.
pub fn apply_planner_import<E>(
    out: &mut Value,
    file: &PlannerFile,
    source: &Value,
    data: &BuildData,
) -> Result<(), PlannerError<E>> {
    // The overlay rewrites these positions in place; verify the host output's
    // shape up front instead of unwrapping per access (a malformed intermediate
    // output is a host bug — internal — never a panic in the domain).
    for (path, segments, is_array) in [
        (
            "tree.allocated_nodes",
            vec!["tree", "allocated_nodes"],
            true,
        ),
        (
            "tree.attribute_choices",
            vec!["tree", "attribute_choices"],
            false,
        ),
        ("socket_groups", vec!["socket_groups"], true),
    ] {
        let mut current: Option<&Value> = Some(out);
        for segment in segments {
            current = current.and_then(|value| value.get(segment));
        }
        let wrong_shape = match current {
            Some(value) if is_array => !value.is_array(),
            Some(value) => !value.is_object(),
            None => true,
        };
        if wrong_shape {
            return Err(PlannerError::Internal(format!(
                "planner decode output missing {path}"
            )));
        }
    }
    if out["socket_groups"]
        .as_array()
        .is_some_and(|groups| groups.iter().any(|group| !group["gems"].is_array()))
    {
        return Err(PlannerError::Internal(
            "planner decode output missing socket group gems".into(),
        ));
    }
    if out["tree"]["allocated_nodes"]
        .as_array()
        .is_some_and(|ids| ids.iter().any(|id| !id.is_u64()))
    {
        return Err(PlannerError::Internal(
            "planner decode output has non-numeric allocated nodes".into(),
        ));
    }
    // Build a deterministic id -> min skill index once instead of linear-scanning
    // HashMap values per passive entry.
    let mut node_skill_by_id: std::collections::HashMap<&str, u32> =
        std::collections::HashMap::with_capacity(data.passive_nodes.len());
    for node in data.passive_nodes.values() {
        node_skill_by_id
            .entry(node.id.as_str())
            .and_modify(|skill| *skill = (*skill).min(node.skill))
            .or_insert(node.skill);
    }
    let mut exclusive = [Vec::<u32>::new(), Vec::new(), Vec::new()];
    for entry in &file.passives {
        if let Entry::Object {
            weapon_set: Some(set @ 1..=3),
            ..
        } = entry
            && let Some(&skill) = node_skill_by_id.get(entry.id())
        {
            exclusive[usize::from(*set - 1)].push(skill);
        }
    }
    for entry in &file.passives {
        if let Entry::Object {
            additional_text: Some(text),
            ..
        } = entry
            && let Some(choice) = text
                .strip_prefix("Attribute: ")
                .filter(|c| matches!(*c, "str" | "dex" | "int"))
            && let Some(&skill) = node_skill_by_id.get(entry.id())
        {
            out["tree"]["attribute_choices"][skill.to_string()] = json!(choice);
        }
    }
    for nodes in &mut exclusive {
        nodes.sort_unstable();
        nodes.dedup();
    }
    if exclusive[0]
        .iter()
        .any(|id| exclusive[1].contains(id) || exclusive[2].contains(id))
        || exclusive[1].iter().any(|id| exclusive[2].contains(id))
    {
        return Err(PlannerError::Decode(
            "passive appears in multiple exclusive weapon sets".into(),
        ));
    }
    out["tree"]["allocated_nodes"]
        .as_array_mut()
        .expect("validated above")
        .retain(|id| {
            let n = id.as_u64().expect("validated above") as u32;
            !exclusive[1].contains(&n) && !exclusive[2].contains(&n)
        });
    let mut swap = json!({
        "active": 1,
        "alternate_items": [],
        "exclusive_nodes": [&exclusive[0], &exclusive[1]],
    });
    if !exclusive[2].is_empty() {
        swap["third_exclusive_nodes"] = json!(&exclusive[2]);
    }
    out["weapon_swap"] = swap;
    out["character"]["level"] = json!(1);
    // The schema has no gem levels or quality. Recognize only the exact textual
    // hint we export; all other prose remains a hint, with explicit defaults.
    for (group, entry) in out["socket_groups"]
        .as_array_mut()
        .expect("validated above")
        .iter_mut()
        .zip(
            file.skills
                .iter()
                .filter(|e| gem_granted_effect_id(data, e.id()).is_some()),
        )
    {
        group["weapon_set"] = match entry {
            Entry::Object {
                weapon_set: Some(set @ 1..=3),
                ..
            } => json!(*set),
            _ => Value::Null,
        };
        let mut entries = vec![entry];
        if let Entry::Object { support_skills, .. } = entry {
            entries.extend(
                support_skills
                    .iter()
                    .filter(|e| gem_granted_effect_id(data, e.id()).is_some()),
            );
        }
        for (gem, entry) in group["gems"]
            .as_array_mut()
            .expect("validated above")
            .iter_mut()
            .zip(entries)
        {
            let hint = match entry {
                Entry::Object {
                    additional_text, ..
                } => additional_text.as_deref(),
                _ => None,
            };
            let (level, quality) = hint.and_then(parse_gem_hint).unwrap_or((1, 0));
            gem["level"] = json!(level);
            gem["quality"] = json!(quality);
        }
    }
    let mut notes = vec![out["notes"].as_str().unwrap_or_default().to_owned()];
    for text in [
        file.author.clone(),
        file.link.clone(),
        file.description.clone(),
    ]
    .into_iter()
    .flatten()
    {
        notes.push(text);
    }
    notes.push("[import] Planner inventory entries are hints only; equipment, flasks and jewels remain empty. Character level defaults to 1. Gem level/quality default to 1/0 unless an exact Level hint is present. Level intervals and custom text are preserved for export, not evaluated. Choose a class if no ascendancy is specified.".into());
    for hint in &file.inventory_slots {
        notes.push(format!(
            "[{} ({},{})] {} {}",
            hint.inventory_id,
            hint.slot_x,
            hint.slot_y,
            hint.unique_name.as_deref().unwrap_or_default(),
            hint.additional_text.as_deref().unwrap_or_default()
        ));
    }
    out["notes"] = json!(notes.join("\n"));
    out["planner_source"] = json!(source.to_string());
    Ok(())
}

/// The exact `Level <n>[, <q>% Quality]` hint the export writes; any other
/// prose is unrecognized (level/quality default to 1/0 on import).
fn parse_gem_hint(text: &str) -> Option<(u32, u32)> {
    let text = text.strip_prefix("Level ")?;
    let (level, quality) = match text.split_once(", ") {
        Some((level, quality)) => (
            level.parse().ok()?,
            quality.strip_suffix("% Quality")?.parse().ok()?,
        ),
        None => (text.parse().ok()?, 0),
    };
    (level > 0 && level <= 40 && quality <= 100).then_some((level, quality))
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct BuildPlannerExportFile {
    pub content: String,
    pub filename: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct BuildPlannerExport {
    pub files: Vec<BuildPlannerExportFile>,
    pub warnings: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-rs",
    ts(rename = "BuildPlannerExportRequest", optional_fields)
)]
pub struct ExportRequest {
    code: String,
    name: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<bool>", optional))]
    all_loadouts: bool,
    source: Option<String>,
}

/// Exports a build (by PoB build code) into planner `.build` files — one per
/// loadout when `all_loadouts` is set. `data`/`game` are lazy accessors so
/// the request validation and build-code decoding error out before any
/// data requirement, matching the contract's error precedence.
///
/// The response is the serialized `{files, warnings}` JSON object.
pub fn encode_planner_files<E>(
    request: &str,
    data: impl Fn() -> Result<Rc<BuildData>, E>,
    game: impl Fn() -> Result<Rc<GameData>, E>,
) -> Result<String, PlannerError<E>> {
    let req: ExportRequest = serde_json::from_slice(request.as_bytes())
        .map_err(|e| PlannerError::BadRequest(e.to_string()))?;
    let source = req
        .source
        .as_ref()
        .map(|s| serde_json::from_slice::<Value>(s.as_bytes()))
        .transpose()
        .map_err(|e| PlannerError::BadRequest(e.to_string()))?;
    if let Some(source) = &source {
        parse_planner_file(source)?;
    }
    let map_decode_error = |error: LoadoutDecodeError| -> PlannerError<E> {
        match error {
            LoadoutDecodeError::Xml(crate::error::XmlError::UnsupportedTree(_))
            | LoadoutDecodeError::MissingConfig
            | LoadoutDecodeError::MissingSkill => PlannerError::BadRequest(error.to_string()),
            other => PlannerError::Decode(other.to_string()),
        }
    };
    let (_, xml) =
        decode_selected_build(&req.code, &SetSelection::default()).map_err(&map_decode_error)?;
    // The old WASM pipeline validated the decoded XML end-to-end
    // (items/sets/notes views) before consulting game data. These views are
    // infallible for XML that `parse_build` accepted, but keep the validation
    // chain — order and internal messages included — so no future parser
    // strictness can shift the error precedence.
    parse_raw_items_view(&xml).map_err(|e| format!("parse items: {e}"))?;
    let sets = parse_build_sets(&xml).map_err(|e| format!("parse sets: {e}"))?;
    parse_notes(&xml).map_err(|e| format!("parse notes: {e}"))?;
    let selections: Vec<_> = if req.all_loadouts {
        derive_loadouts(&sets)
            .iter()
            .map(|l| {
                (
                    format!("{} - {}", req.name, l.name),
                    SetSelection {
                        tree: Some(l.tree),
                        item: l.item,
                        skill: l.skill,
                        config: None,
                    },
                )
            })
            .collect()
    } else {
        vec![(req.name, SetSelection::default())]
    };
    let mut files = Vec::new();
    let mut warnings = Vec::new();
    for (index, (name, selection)) in selections.into_iter().enumerate() {
        let (mut build, xml) =
            decode_selected_build(&req.code, &selection).map_err(&map_decode_error)?;
        let file = export_build(
            &mut build,
            &xml,
            &name,
            source.as_ref(),
            &mut warnings,
            &data,
            &game,
        )?;
        let safe: String = name
            .chars()
            .map(|c| {
                if c.is_control() || "\\/:*?\"<>|".contains(c) {
                    '-'
                } else {
                    c
                }
            })
            .collect();
        files.push(BuildPlannerExportFile {
            content: serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?,
            filename: format!(
                "{}{}.build",
                if safe.trim().is_empty() {
                    "Unnamed"
                } else {
                    safe.trim()
                },
                if req.all_loadouts {
                    format!(" - {}", index + 1)
                } else {
                    String::new()
                }
            ),
        });
    }
    warnings.sort_unstable();
    warnings.dedup();
    serde_json::to_string(&BuildPlannerExport { files, warnings })
        .map_err(|e| PlannerError::Internal(e.to_string()))
}

fn existing(source: Option<&Value>, collection: &str, id: &str) -> Value {
    source
        .and_then(|s| s[collection].as_array())
        .and_then(|a| {
            a.iter().find(|v| {
                v.as_str()
                    .or_else(|| v["id"].as_str())
                    .is_some_and(|other| {
                        other.replace("/Gems/", "/Gem/") == id.replace("/Gems/", "/Gem/")
                    })
            })
        })
        .filter(|v| v.is_object())
        .cloned()
        .unwrap_or_else(|| json!({"id":id}))
}

fn export_build<E>(
    build: &mut Build,
    xml: &str,
    name: &str,
    source: Option<&Value>,
    warnings: &mut Vec<String>,
    data: &impl Fn() -> Result<Rc<BuildData>, E>,
    game: &impl Fn() -> Result<Rc<GameData>, E>,
) -> Result<Value, PlannerError<E>> {
    let raw = parse_raw_items_view(xml).map_err(|e| format!("parse items: {e}"))?;
    let data = data().map_err(PlannerError::Host)?;
    let game = game().map_err(PlannerError::Host)?;
    let meta = game.passive_tree_meta().map_err(|e| e.to_string())?;
    resolve_spec_identity(xml, &mut build.character, &meta.classes).map_err(|e| e.to_string())?;
    let current = game.tree_version()?;
    if build
        .tree_version
        .as_deref()
        .is_some_and(|v| v != "Default" && v != current)
    {
        return Err(PlannerError::BadRequest(
            "The game planner supports only the current passive tree.".into(),
        ));
    }
    let mut out = json!({"name": name, "passives":[],"skills":[],"inventory_slots":[]});
    for key in ["author", "link", "description"] {
        if let Some(value) = source.and_then(|s| s.get(key)) {
            out[key] = value.clone();
        }
    }
    if let Some(asc) = meta
        .classes
        .iter()
        .find(|c| c.name == build.character.class_name)
        .and_then(|c| {
            c.ascendancies
                .iter()
                .find(|a| a.name == build.character.ascendancy_name)
        })
    {
        out["ascendancy"] = json!(asc.id);
    }
    for (node, effect) in &build.tree.variant_overrides {
        warnings.push(format!(
            "{name}: passive {} variant {effect} was omitted because planner .build cannot encode it.",
            node.0
        ));
    }
    let mut nodes: Vec<u32> = build.tree.allocated_nodes.iter().map(|n| n.0).collect();
    let exclusive: &[Vec<u32>; 3] = &raw.weapon_set_nodes;
    nodes.extend(exclusive.iter().flatten());
    nodes.sort_unstable();
    nodes.dedup();
    for id in nodes {
        let Some(node) = data.passive_nodes.get(&id) else {
            warnings.push(format!(
                "Passive {id} has no current game ID and was omitted."
            ));
            continue;
        };
        let mut entry = existing(source, "passives", &node.id);
        entry["weapon_set"] = json!(
            exclusive
                .iter()
                .position(|n| n.contains(&id))
                .map_or_default(|i| i + 1)
        );
        if let Some(choice) = build
            .tree
            .attribute_overrides
            .get(&pobr_data::passive_tree::NodeId(id))
        {
            entry["additional_text"] = json!(format!("Attribute: {}", choice.as_str()));
        } else if entry
            .get("additional_text")
            .and_then(Value::as_str)
            .is_some_and(|text| {
                text.trim()
                    .strip_prefix("Attribute: ")
                    .is_some_and(|choice| matches!(choice, "str" | "dex" | "int"))
            })
        {
            entry.as_object_mut().unwrap().remove("additional_text");
        }
        out["passives"].as_array_mut().unwrap().push(entry);
    }
    for group in build.socket_groups.iter().filter(|g| g.enabled) {
        let mut gems = Vec::new();
        for gem in group.gem_skills.iter().filter(|g| g.enabled) {
            let base = data
                .skill_gems
                .values()
                .filter(|g| g.granted_effect_id.as_deref() == Some(&gem.skill_id))
                .min_by(|a, b| a.id.cmp(&b.id));
            if let Some(base) = base {
                if base.gem_tags.iter().any(|tag| tag == "meta") {
                    warnings.push(format!(
                        "Meta gem {} is not supported by the game planner and was omitted.",
                        gem.skill_id
                    ));
                    continue;
                }
                gems.push((gem, base));
            } else {
                warnings.push(format!(
                    "Skill {} has no gem base ID and was omitted.",
                    gem.skill_id
                ));
            }
        }
        for (gem, base) in gems.iter().filter(|(_, b)| !b.is_support) {
            let mut entry = existing(source, "skills", &base.id);
            if let Some(mask) = group.weapon_set_mask {
                if mask != [true, true, true] {
                    warnings.push(format!(
                        "Skill {} has a multi-set weapon mask that planner .build cannot encode; exported as all weapon sets.",
                        gem.skill_id
                    ));
                }
                entry["weapon_set"] = json!(0);
            } else {
                entry["weapon_set"] = json!(group.weapon_set.unwrap_or(0));
            }
            if entry
                .get("additional_text")
                .and_then(Value::as_str)
                .is_none_or(|text| parse_gem_hint(text).is_some())
            {
                entry["additional_text"] =
                    json!(format!("Level {}, {}% Quality", gem.gem_level, gem.quality));
            }
            let supports: Vec<_> = gems
                .iter()
                .filter(|(_, b)| b.is_support)
                .map(|(gem, base)| {
                    let mut s = existing(Some(&entry), "support_skills", &base.id);
                    if s.get("additional_text")
                        .and_then(Value::as_str)
                        .is_none_or(|text| parse_gem_hint(text).is_some())
                    {
                        s["additional_text"] =
                            json!(format!("Level {}, {}% Quality", gem.gem_level, gem.quality));
                    }
                    s
                })
                .collect();
            entry["support_skills"] = json!(supports);
            out["skills"].as_array_mut().unwrap().push(entry);
        }
    }
    if let Some(hints) = source.and_then(|s| s.get("inventory_slots")) {
        out["inventory_slots"] = hints.clone();
    }
    let active = crate::build::WeaponSet::from_number(raw.active_weapon_set)
        .unwrap_or(crate::build::WeaponSet::First);
    let [first_other, second_other] = active.others();
    let mut items: Vec<_> = raw
        .equipped
        .iter()
        .map(|(slot, text)| (slot.as_str(), text.as_str(), active.number()))
        .collect();
    items.extend(
        raw.alternate_weapons
            .iter()
            .map(|(slot, text)| (slot.as_str(), text.as_str(), first_other.number())),
    );
    items.extend(
        raw.third_weapons
            .iter()
            .map(|(slot, text)| (slot.as_str(), text.as_str(), second_other.number())),
    );
    for (slot, text, set) in items {
        let inventory = match slot {
            "weapon1" => match set {
                1 => "Weapon1",
                2 => "Weapon2",
                _ => "Weapon3",
            },
            "weapon2" => match set {
                1 => "Offhand1",
                2 => "Offhand2",
                _ => "Offhand3",
            },
            "helmet" => "Helm1",
            "bodyarmour" => "BodyArmour1",
            "gloves" => "Gloves1",
            "boots" => "Boots1",
            "amulet" => "Amulet1",
            "ring1" => "Ring1",
            "ring2" => "Ring2",
            "ring3" => "Ring3",
            "belt" => "Belt1",
            _ => {
                warnings.push(format!(
                    "Equipment slot {slot} has no planner mapping and was omitted."
                ));
                continue;
            }
        };
        let hints = out["inventory_slots"].as_array_mut().unwrap();
        hints.retain(|h| {
            h["inventory_id"] != inventory
                || h["slot_x"].as_u64().unwrap_or(0) != 0
                || h["slot_y"].as_u64().unwrap_or(0) != 0
        });
        hints.push(
            json!({"inventory_id": inventory, "additional_text":text.replace(['{','}'], "")}),
        );
    }
    for (slot, text) in raw.flasks.iter().chain(&raw.inactive_flasks) {
        let x = match slot.as_str() {
            "Flask 1" => 0,
            "Flask 2" => 1,
            "Charm 1" => 2,
            "Charm 2" => 3,
            "Charm 3" => 4,
            _ => {
                warnings.push(format!(
                    "Utility slot {slot} has no verified planner mapping and was omitted."
                ));
                continue;
            }
        };
        let hints = out["inventory_slots"].as_array_mut().unwrap();
        hints.retain(|h| h["inventory_id"] != "Flask1" || h["slot_x"].as_u64().unwrap_or(0) != x);
        hints.push(json!({"inventory_id":"Flask1", "slot_x":x, "additional_text":text.replace(['{','}'], "")}));
    }
    if !raw.socket_jewels.is_empty() || !raw.equipment_jewels.is_empty() || !raw.limbs.is_empty() {
        warnings
            .push("Jewels and limbs have no planner inventory mapping and were omitted.".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pobr_data::catalog::PassiveNodeDef;

    #[test]
    fn duplicate_passive_id_resolves_deterministically_to_lowest_skill() {
        let mut data = BuildData::empty();
        for skill in [500u32, 120, 340] {
            let node: PassiveNodeDef = serde_json::from_value(json!({
                "skill": skill,
                "id": "dup_node",
                "name": "Duplicate",
                "kind": "normal",
            }))
            .unwrap();
            data.passive_nodes.insert(skill, node);
        }
        let source = json!({
            "name": "Dup test",
            "passives": [
                { "id": "dup_node", "weapon_set": 2, "additional_text": "Attribute: dex" }
            ],
            "skills": []
        });
        let file = parse_planner_file::<std::convert::Infallible>(&source).unwrap();
        let mut out = json!({
            "character": { "level": 1, "class_name": "Witch", "ascendancy_name": "" },
            "tree": { "allocated_nodes": [120], "attribute_choices": {} },
            "socket_groups": []
        });
        apply_planner_import::<std::convert::Infallible>(&mut out, &file, &source, &data).unwrap();
        assert_eq!(out["weapon_swap"]["exclusive_nodes"], json!([[], [120]]));
        assert_eq!(out["tree"]["attribute_choices"]["120"], json!("dex"));
        assert!(
            out["tree"]["allocated_nodes"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
}
