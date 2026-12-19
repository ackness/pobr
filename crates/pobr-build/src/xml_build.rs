//! Parses PoB Build XML into a complete [`Build`].
//!
//! [`crate::xml_serde::parse_build_header`] only reads the `<Build>` header (level /
//! class / ascendancy / view). This module builds on top of that to **reconstruct
//! calculable sources**: the passive tree's allocated nodes, equipment (by slot), and
//! skill gem groups — letting [`crate::calc_orchestrator::calculate_with_data`]
//! calculate end-to-end straight from a PoB Build Code, with no hand-written XML
//! extraction needed from the caller.
//!
//! Parsing coverage:
//! - **Character identity**: reuses [`parse_build_header`] (level / class / ascendancy / `viewMode`).
//! - **Passive tree**: the node id array from the `<Spec nodes="…">` selected by
//!   `<Tree activeSpec>` (takes the `activeSpec` 1-based index when there are multiple
//!   Specs, defaults to the first).
//! - **Equipment**: `<Item id>` text blocks parsed into [`Item`] via
//!   [`parse_pob_xml_item`], then mapped to an [`EquipmentSlot`] via the
//!   `<Slot name itemId>` entries of the `<ItemSet>` selected by `<Items activeItemSet>`
//!   (PoB slot name → enum; slots outside the enum such as Charm/Flask/Ring 3 are ignored).
//! - **Skill gem groups**: each `<Skill>` under the `<SkillSet>` selected by
//!   `<Skills activeSkillSet>` → one [`SocketGroup`] (enabled state from `Skill.enabled`,
//!   gem ids taken from the enabled `<Gem gemId>`s).
//!
//! Robustness: when a single item's text block fails to parse (a structural error),
//! **that item is skipped** rather than aborting the whole import (matching PoB's
//! error-tolerant semantics) and listed in the [`ImportReport`] of [`import_build`];
//! unparseable mod lines themselves are filtered downstream by `calculate_with_data`.
//!
//! Known gaps (noted, not blocking): `masteryEffects` selection, jewels embedded in a
//! JewelSocket, the second weapon set's independent Spec, exact base-type normalization
//! for `<Item>`, etc. are left for later.

use quick_xml::Reader;
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};

use quick_xml::events::{BytesRef, BytesStart, Event};

use crate::build_config::BuildConfig;
use pobr_data::build_config::CustomModifierBlock;
use pobr_data::catalog::tree::PassiveClass;
use pobr_data::item::{EquipmentSlot, Item, LimbSlot, SquireSlot};
use pobr_data::monster::EnemyTier;
use pobr_data::passive_tree::{AttributeChoice, NodeId, PassiveTreeSpec};
use pobr_rules::CampaignProgress;
use pobr_rules::ingest::item_text::parse_pob_xml_item;
use pobr_rules::rules::config_interpreter::{ConfigInputValue, RawConfigInputs};

use crate::build::{
    Build, CharacterIdentity, GemSkillRef, JewelSocket, RadiusJewel, SocketGroup, WeaponSet,
};
use crate::build_code::decode_pob_code;
use crate::error::{BuildError, XmlError};
use crate::import_report::{ImportReport, ImportedBuild, SkippedItem, UnmodelledSlot};
use crate::loadout::{BuildSets, SetRef};
use crate::xml_serde::parse_build_header;

/// The items the active `<ItemSet>` and the tree's sockets hold, by where
/// each sits.
struct ImportedItems {
    equipment: Vec<(EquipmentSlot, Item)>,
    jewels: Vec<(JewelSocket, Item)>,
    flask_charms: Vec<(String, Item)>,
    inactive_flask_charms: Vec<(String, Item)>,
    limbs: Vec<(LimbSlot, Item)>,
    squire_items: Vec<(SquireSlot, Item)>,
}
/// What the active `<ItemSet>` assigns, by item id.
#[derive(Default)]
struct SlotAssignments {
    equipment: Vec<(EquipmentSlot, u32)>,
    /// ItemSet jewel slots, with the kind of socket the slot name says.
    jewels: Vec<(u32, JewelSocket)>,
    equipment_jewels: Vec<(String, u32)>,
    /// Active Flask/Charm slots, by PoB slot name.
    flask_charms: Vec<(String, u32)>,
    inactive_flask_charms: Vec<(String, u32)>,
    /// Transcendent limb slots.
    limbs: Vec<(LimbSlot, u32)>,
    /// Summon Squire equipment slots (`Squire Weapon 1` .. `Squire Boots`).
    squire_items: Vec<(SquireSlot, u32)>,
    /// Slots that hold an item and that the engine has no model for, by PoB
    /// slot name. The inactive weapon pair and inactive flasks are left out
    /// on purpose and are not listed here.
    unmodelled: Vec<(String, u32)>,
}

/// Parses a PoB Build Code directly into a complete [`Build`] (decode → XML → parse).
///
/// Equivalent to `parse_build(&decode_pob_code(code)?)`; the most common one-step entry point for import.
pub fn parse_build_from_code(code: &str) -> Result<Build, BuildError> {
    Ok(import_build_from_code(code)?.build)
}

/// [`parse_build_from_code`] with the [`ImportReport`]. Entry points that show a
/// result to a person use this one, so a rejected item is never silent.
pub fn import_build_from_code(code: &str) -> Result<ImportedBuild, BuildError> {
    let xml = decode_pob_code(code.trim())?;
    Ok(import_build(&xml)?)
}

/// Imports a code and resolves the selected Spec's IDs using the active game's class catalog.
pub fn import_build_from_code_with_classes(
    code: &str,
    classes: &[PassiveClass],
) -> Result<ImportedBuild, BuildError> {
    let xml = decode_pob_code(code.trim())?;
    Ok(import_build_with_classes(&xml, None, classes)?)
}

/// Parses a PoB Build XML into a complete [`Build`] (character + passive tree + equipment + skill gem groups).
pub fn parse_build(xml: &str) -> Result<Build, XmlError> {
    Ok(import_build(xml)?.build)
}

/// [`parse_build`] with the [`ImportReport`].
pub fn import_build(xml: &str) -> Result<ImportedBuild, XmlError> {
    import_build_with_classes(xml, None, &[])
}

/// Parse the original XML while using a final passive allocation to gate tree
/// socket jewels. ItemSet jewels retain their original item identity and state.
pub fn parse_build_with_allocated_nodes(
    xml: &str,
    allocated_nodes: &[u32],
) -> Result<Build, XmlError> {
    Ok(import_build_with_allocated_nodes(xml, allocated_nodes)?.build)
}

/// [`parse_build_with_allocated_nodes`] with the [`ImportReport`].
pub fn import_build_with_allocated_nodes(
    xml: &str,
    allocated_nodes: &[u32],
) -> Result<ImportedBuild, XmlError> {
    import_build_with_classes(xml, Some(allocated_nodes), &[])
}

#[derive(Clone, Copy)]
enum TopSection {
    Build,
    Tree,
    Items,
    Skills,
    Config,
    Party,
    Other,
}

#[derive(Default)]
struct SectionSlices<'a>(Vec<&'a str>);

impl<'a> SectionSlices<'a> {
    fn push(&mut self, slice: &'a str) {
        self.0.push(slice);
    }

    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn as_xml(&self) -> Cow<'a, str> {
        match self.0.as_slice() {
            [] => Cow::Borrowed(""),
            [single] => Cow::Borrowed(single),
            many => Cow::Owned(many.concat()),
        }
    }
}

/// Top-level child section slices extracted in a single pass over `<PathOfBuilding2>`.
#[derive(Default)]
struct TopLevelSections<'a> {
    /// Minimal `<PathOfBuilding2 ...><Build .../></PathOfBuilding2>` snippet for `parse_build_header`.
    header_xml: String,
    build: SectionSlices<'a>,
    tree: SectionSlices<'a>,
    items: SectionSlices<'a>,
    skills: SectionSlices<'a>,
    config: SectionSlices<'a>,
    party: SectionSlices<'a>,
}

fn drain_trailing_markup(reader: &mut Reader<&[u8]>) -> bool {
    loop {
        match reader.read_event() {
            Ok(Event::Eof) => return true,
            Ok(Event::Comment(_)) | Ok(Event::PI(_)) => {}
            Ok(Event::Text(t)) if t.trim().is_empty() => {}
            _ => return false,
        }
    }
}

fn classify_top_section(name: &str) -> TopSection {
    match name {
        "Build" => TopSection::Build,
        "Tree" => TopSection::Tree,
        "Items" => TopSection::Items,
        "Skills" => TopSection::Skills,
        "Config" => TopSection::Config,
        "Party" => TopSection::Party,
        _ => TopSection::Other,
    }
}

/// Scans a `<PathOfBuilding2>` document in a single pass, slicing each direct
/// child section (`<Build>`, `<Tree>`, `<Items>`, `<Skills>`, `<Config>`,
/// `<Party>`) into zero-copy `&str` spans while skipping non-section elements
/// such as `<Notes>`, comments, CDATA, and XML declarations.
///
/// Returns `None` if the document lacks a `<PathOfBuilding2>` root or has
/// malformed/unclosed top-level structure so callers fall back to whole-document
/// parsing and preserve exact error semantics.
fn scan_top_level_sections<'a>(xml: &'a str) -> Option<TopLevelSections<'a>> {
    let xml = xml.strip_prefix('\u{feff}').unwrap_or(xml);
    let mut reader = Reader::from_str(xml);
    // Keep `trim_text(false)` so `buffer_position()` before each Start/Empty
    // event lands directly on that tag's opening `<`.
    reader.config_mut().trim_text(false);

    let root_open: &'a str;
    loop {
        let before = reader.buffer_position() as usize;
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                if e.name().as_ref() != "PathOfBuilding2" {
                    return None;
                }
                let after = reader.buffer_position() as usize;
                let open = xml.get(before..after)?;
                if !open.starts_with('<') {
                    return None;
                }
                root_open = open;
                break;
            }
            Ok(Event::Empty(e)) => {
                if e.name().as_ref() != "PathOfBuilding2" {
                    return None;
                }
                let after = reader.buffer_position() as usize;
                let open = xml.get(before..after)?;
                if !open.starts_with('<') {
                    return None;
                }
                if !drain_trailing_markup(&mut reader) {
                    return None;
                }
                return Some(TopLevelSections {
                    header_xml: open.to_string(),
                    ..Default::default()
                });
            }
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }

    let mut sections = TopLevelSections::default();
    let mut first_build_open: Option<(&'a str, bool)> = None;

    loop {
        let before = reader.buffer_position() as usize;
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let open_end = reader.buffer_position() as usize;
                let section = classify_top_section(e.name().as_ref());
                let end_tag = e.to_end();
                reader.read_to_end(end_tag.name()).ok()?;
                let after = reader.buffer_position() as usize;
                let slice = xml.get(before..after)?;
                if !slice.starts_with('<') {
                    return None;
                }
                match section {
                    TopSection::Build => {
                        if first_build_open.is_none() {
                            first_build_open = Some((xml.get(before..open_end)?, false));
                        }
                        sections.build.push(slice);
                    }
                    TopSection::Tree => sections.tree.push(slice),
                    TopSection::Items => sections.items.push(slice),
                    TopSection::Skills => sections.skills.push(slice),
                    TopSection::Config => sections.config.push(slice),
                    TopSection::Party => sections.party.push(slice),
                    TopSection::Other => {}
                }
            }
            Ok(Event::Empty(e)) => {
                let after = reader.buffer_position() as usize;
                let slice = xml.get(before..after)?;
                if !slice.starts_with('<') {
                    return None;
                }
                match classify_top_section(e.name().as_ref()) {
                    TopSection::Build => {
                        if first_build_open.is_none() {
                            first_build_open = Some((slice, true));
                        }
                        sections.build.push(slice);
                    }
                    TopSection::Tree => sections.tree.push(slice),
                    TopSection::Items => sections.items.push(slice),
                    TopSection::Skills => sections.skills.push(slice),
                    TopSection::Config => sections.config.push(slice),
                    TopSection::Party => sections.party.push(slice),
                    TopSection::Other => {}
                }
            }
            Ok(Event::End(e)) if e.name().as_ref() == "PathOfBuilding2" => {
                if !drain_trailing_markup(&mut reader) {
                    return None;
                }
                break;
            }
            Ok(Event::End(_)) | Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }

    sections.header_xml = match first_build_open {
        Some((open, true)) => format!("{root_open}{open}</PathOfBuilding2>"),
        Some((open, false)) => format!("{root_open}{open}</Build></PathOfBuilding2>"),
        None => format!("{root_open}</PathOfBuilding2>"),
    };
    Some(sections)
}

#[derive(Default)]
struct ReferenceStats {
    player: BTreeMap<String, f64>,
    minion: BTreeMap<String, f64>,
}

/// `<PlayerStat stat value>` and `<MinionStat stat value>` under `<Build>`:
/// the exporting tool's own results. The first value of a repeated stat wins;
/// a value that is not a number is dropped.
fn parse_reference_stats_pair(xml: &str) -> Result<ReferenceStats, XmlError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut stats = ReferenceStats::default();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let target = match e.name().as_ref() {
                    "PlayerStat" => &mut stats.player,
                    "MinionStat" => &mut stats.minion,
                    _ => continue,
                };
                if let (Some(stat), Some(value)) = (
                    attr_value(&e, b"stat"),
                    attr_value(&e, b"value")
                        .and_then(|v| v.parse::<f64>().ok())
                        .filter(|v| !v.is_nan()),
                ) {
                    target.entry(stat).or_insert(value);
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(XmlError::Parse(e.to_string())),
            _ => {}
        }
    }
    Ok(stats)
}

pub(crate) fn import_build_with_classes(
    xml: &str,
    allocation_override: Option<&[u32]>,
    classes: &[PassiveClass],
) -> Result<ImportedBuild, XmlError> {
    if xml.trim_start().starts_with('{') {
        return Err(XmlError::Parse(
            "structured JSON build documents are not a build XML import".into(),
        ));
    }
    let sections = scan_top_level_sections(xml);
    let (header, build_xml, tree_xml, items_xml, skills_xml, config_xml, party_xml) =
        match &sections {
            Some(s) => (
                parse_build_header(&s.header_xml)?,
                s.build.as_xml(),
                s.tree.as_xml(),
                s.items.as_xml(),
                s.skills.as_xml(),
                s.config.as_xml(),
                (!s.party.is_empty()).then(|| s.party.as_xml()),
            ),
            None => (
                parse_build_header(xml)?,
                Cow::Borrowed(xml),
                Cow::Borrowed(xml),
                Cow::Borrowed(xml),
                Cow::Borrowed(xml),
                Cow::Borrowed(xml),
                Some(Cow::Borrowed(xml)),
            ),
        };

    // Parse `<Items>` once into its active ItemSet + raw item blocks.
    let (item_set, raw_items) = if items_xml.is_empty() {
        (ItemSetData::empty(), Vec::new())
    } else {
        parse_items_section_raw(&items_xml)?
    };
    let item_blocks = parse_item_blocks_from_raw(&raw_items);
    let socket_texts: HashMap<u32, String> = raw_items.into_iter().collect();

    // The main skill decides both the equipment and the exclusive passive nodes.
    let main_socket_group = parse_main_socket_group_from_sections(&build_xml, &skills_xml);
    let (active_weapon_set, socket_groups) = resolve_weapon_sets_from_sections(
        &skills_xml,
        &item_set,
        &[],
        Some(&item_blocks),
        main_socket_group,
    )?;
    let active_spec = if tree_xml.is_empty() {
        None
    } else {
        parse_active_spec(&tree_xml)?
    };
    let (imported_nodes, tree_version, spec_identity) = match &active_spec {
        Some(spec) => (
            spec.allocated_for(active_weapon_set.number()),
            spec.tree_version.clone(),
            spec.identity.clone(),
        ),
        None => (Vec::new(), None, SpecIdentity::default()),
    };
    let mut identity = header.identity;
    spec_identity.apply(&mut identity, classes);
    let allocated_nodes = allocation_override
        .map(|nodes| nodes.iter().copied().map(NodeId).collect())
        .unwrap_or(imported_nodes);
    let allocated_set: HashSet<u32> = allocated_nodes.iter().map(|n| n.0).collect();

    let socket_items = if tree_xml.is_empty() {
        Vec::new()
    } else {
        parse_socket_node_items(&tree_xml)?
    };
    let PassiveOverrides {
        attributes: attribute_overrides,
        variants: variant_overrides,
    } = if tree_xml.is_empty() {
        PassiveOverrides::default()
    } else {
        parse_passive_overrides(&tree_xml)?
    };
    let (
        ImportedItems {
            equipment: items,
            jewels,
            flask_charms,
            inactive_flask_charms,
            limbs,
            squire_items,
        },
        mut report,
    ) = assign_imported_items(
        &item_blocks.items,
        item_blocks.rejected,
        &allocated_set,
        item_set.slots_for(active_weapon_set.number()),
        &socket_items,
    );
    if !build_xml.is_empty() {
        let stats = parse_reference_stats_pair(&build_xml)?;
        report.reference_stats = stats.player;
        report.minion_reference_stats = stats.minion;
    }
    let radius_jewels = collect_radius_jewels(&socket_items, &socket_texts, &allocated_set);
    let mut granted_socket_jewels: Vec<_> = socket_items
        .into_iter()
        .filter(|socket| !allocated_set.contains(&socket.node))
        .filter_map(|socket| {
            let text = socket_texts.get(&socket.item)?;
            let item = parse_pob_xml_item(text).ok()?;
            Some((socket.node, item, socket.radius(text)))
        })
        .collect();
    granted_socket_jewels.sort_unstable_by_key(|(node, _, _)| *node);
    // Inactive weapon sets' weapons: a group bound to one of those sets uses them.
    let mut inactive_weapons = BTreeMap::new();
    let mut inactive_weapon_set_nodes = BTreeMap::new();
    for other_set in active_weapon_set.others() {
        let map: HashMap<EquipmentSlot, Item> = item_set
            .slots_for(other_set.number())
            .equipment
            .into_iter()
            .filter(|(slot, _)| matches!(slot, EquipmentSlot::Weapon1 | EquipmentSlot::Weapon2))
            .filter_map(|(slot, id)| Some((slot, item_blocks.items.get(&id)?.clone())))
            .collect();
        if !map.is_empty() {
            inactive_weapons.insert(other_set, map);
        }
        let other_nodes = allocation_override
            .map(|nodes| nodes.iter().copied().map(NodeId).collect())
            .unwrap_or_else(|| {
                active_spec
                    .as_ref()
                    .map(|spec| spec.allocated_for(other_set.number()))
                    .unwrap_or_default()
            });
        inactive_weapon_set_nodes.insert(other_set, other_nodes);
    }
    let mut build = Build::new()
        .with_character(identity)
        .with_view_mode(header.view_mode)
        .with_tree(PassiveTreeSpec {
            allocated_nodes,
            attribute_overrides,
            variant_overrides,
            ..Default::default()
        })
        .with_tree_version(tree_version);
    if let Some(g) = main_socket_group {
        build = build.with_main_socket_group(g);
    }

    for (slot, item) in items {
        build = build.set_item(slot, item);
    }
    build.weapon_set = active_weapon_set;
    build.party = match party_xml {
        Some(party) => crate::party::parse_party(&party)?,
        None => Default::default(),
    };
    build.inactive_weapons = inactive_weapons;
    build.inactive_weapon_set_nodes = inactive_weapon_set_nodes;
    build.granted_socket_jewels = granted_socket_jewels;
    build.jewels = jewels;
    if !radius_jewels.is_empty() {
        build = build.with_radius_jewels(radius_jewels);
    }
    build.inactive_utility_slots = inactive_flask_charms;
    if !flask_charms.is_empty() {
        build = build.with_utility_slots(flask_charms);
    }
    for (slot, limb) in limbs {
        build = build.set_limb(slot, limb);
    }
    for (slot, item) in squire_items {
        build = build.set_squire_item(slot, item);
    }
    build.tattoo_runes = item_set.tattoo_runes;
    build.beast_companion = if build_xml.is_empty() {
        None
    } else {
        parse_beast_companion(&build_xml)?
    };
    for group in socket_groups {
        build = build.add_socket_group(group);
    }

    let (raw_inputs, _) = parse_config_document(&config_xml, Some(&mut build.config));
    build.config.raw_inputs = raw_inputs;

    Ok(ImportedBuild { build, report })
}

/// A mapping table for boolean config options that PoB2's `ConfigOptions.lua` sets
/// `defaultState = true` for: `(XML <Input name>, calc-side condition variable name)`.
///
/// PoB2 semantics: when an `<Input>` is **omitted** from a build's XML, its value takes
/// `defaultState` rather than defaulting to false uniformly. Most boolean conditions
/// default to false (matching PoBR's all-false fallback), but the entries below default
/// to **true**, so the default must be filled in at the import layer (finding 01-06).
///
/// These entries' XML `name`s don't all carry a `condition` prefix, so they can't go
/// through the generic `strip_prefix("condition")` path — each is mapped individually to
/// the `Condition:` variable name PoB2's `apply` function actually sets. The CD-bypass
/// entries (`*BypassCD`) have no `Condition:` set by PoB2 either, and PoBR's calc side
/// doesn't consume them yet, so they're stored under their original var name to preserve
/// the semantics.
///
/// Source: vendor `src/Modules/ConfigOptions.lua`'s `defaultState = true` entries
///   (targetBrandedEnemy:277, ConcPathBypassCD:309, inDemonForm:345,
///    FlickerStrikeBypassCD:387, VigilantStrikeBypassCD:700,
///    companionInPresence:1012, conditionChampionIntimidate:1403).
const DEFAULT_TRUE_CONDITIONS: &[(&str, &str)] = &[
    ("targetBrandedEnemy", "TargetingBrandedEnemy"),
    ("inDemonForm", "DemonForm"),
    ("companionInPresence", "CompanionInPresence"),
    ("conditionChampionIntimidate", "ChampionIntimidate"),
    ("ConcPathBypassCD", "ConcPathBypassCD"),
    ("FlickerStrikeBypassCD", "FlickerStrikeBypassCD"),
    ("VigilantStrikeBypassCD", "VigilantStrikeBypassCD"),
];

/// The **condition-type** `<Input>` keys that default to true when omitted from XML.
/// Without a config catalog, the direct-request path does not inject these defaults,
/// so the encode side pins absent keys to `boolean="false"` for that legacy path.
/// With a catalog, both paths use the interpreter's defaults; export preserves absence.
/// Quest Stat rewards aren't in this list — the direct-request path already implements
/// the same defaultState=true semantics via [`default_quest_stat_reward_texts`], so
/// omission is already consistent between both paths and needs no false-pinning.
pub fn default_true_condition_keys() -> impl Iterator<Item = &'static str> {
    DEFAULT_TRUE_CONDITIONS
        .iter()
        .map(|(k, _)| *k)
        .filter(|k| *k != "companionInPresence")
}

/// Stat-type quest reward injection for the direct-request path (no XML), matching the
/// same PoB2 defaultState=true semantics as the XML path: `explicit(key)` gets the
/// request's explicit checkbox value for that quest key; `None` (omitted) is treated as
/// claimed, `Some(false)` as explicitly declined. Returns the mod-text lines that should
/// be injected globally. Adding a new reward in a future version only needs
/// [`DEFAULT_QUEST_STAT_REWARDS`] extended; both paths pick it up at once.
pub fn default_quest_stat_reward_texts(
    mut explicit: impl FnMut(&str) -> Option<bool>,
) -> Vec<String> {
    let mut out = Vec::new();
    for (key, stat) in DEFAULT_QUEST_STAT_REWARDS {
        if explicit(key).unwrap_or(true) {
            push_quest_lines(&mut out, stat);
        }
    }
    out
}

/// Extracts every `<Config>` `<Input name bool|number|string>` into typed raw
/// key-values (this function does **no semantic interpretation** — interpretation
/// goes uniformly through `pobr_rules::rules::config_interpreter::interpret` +
/// `ConfigCatalog`).
///
/// Walks every `Input` element in the selected `<ConfigSet>` (or directly under
/// `<Config>`). On a duplicate name, the later write wins. The three-type check
/// order is boolean → number → string; an `<Input>` with none of these payload
/// attributes is skipped.
///
/// `<Placeholder>` elements (placeholder values PoB2's ConfigTab saves, the
/// `setInputAndPlaceholder` sibling in SkillsTab.lua) land in a separate `placeholders`
/// table — vendor only consumes it for a handful of scalars as an "Input missing →
/// Placeholder fallback" (e.g. `enemyLevel`, ConfigTab.lua:872-877); the interpreter's
/// main flow doesn't read this table.
pub fn parse_config_inputs(xml: &str) -> RawConfigInputs {
    parse_config_document(xml, None).0
}

/// Returns the selected ConfigSet's editable custom modifier groups. Legacy
/// `customMods` Input text is migrated to a Default group as PoB2 does.
pub fn parse_custom_modifier_blocks(xml: &str) -> Vec<CustomModifierBlock> {
    parse_config_document(xml, None).1
}

/// Scan Inputs and custom groups together so calculation and editing share
/// the same selected-set, XML entity, and legacy migration semantics.
/// Returns the 0-based ordinal of the selected `<ConfigSet>` under `<Config>`,
/// matching `<Config activeConfigSet="...">` (default `"1"`) by `id`, or falling
/// back to the first `<ConfigSet>` (`Some(0)`) when the target ID is absent.
/// Returns `None` for legacy flat `<Config>` elements with no `<ConfigSet>`.
fn active_config_set_index(xml: &str) -> Option<usize> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut in_config = false;
    let mut active_set = String::from("1");
    let mut set_ids: Vec<Option<String>> = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if element_name(&e) == "Config" => {
                in_config = true;
                active_set = attr_value(&e, b"activeConfigSet").unwrap_or_else(|| "1".into());
            }
            Ok(Event::Start(e)) | Ok(Event::Empty(e))
                if in_config && element_name(&e) == "ConfigSet" =>
            {
                set_ids.push(attr_value(&e, b"id"));
            }
            Ok(Event::End(e)) if element_name_end(&e) == "Config" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    if set_ids.is_empty() {
        return None;
    }
    Some(
        set_ids
            .iter()
            .position(|id| id.as_deref() == Some(active_set.as_str()))
            .unwrap_or(0),
    )
}

fn parse_config_document(
    xml: &str,
    mut fallback: Option<&mut BuildConfig>,
) -> (RawConfigInputs, Vec<CustomModifierBlock>) {
    let target_set_index = active_config_set_index(xml);
    let mut inputs = RawConfigInputs::new();
    let mut seen_inputs = HashSet::new();
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut in_config = false;
    let mut in_set = false;
    let mut set_ordinal = 0usize;
    let mut selected_set = false;
    let mut current_block: Option<CustomModifierBlock> = None;
    let mut blocks = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if element_name(&e) == "Config" => {
                in_config = true;
            }
            Ok(Event::Start(e)) if in_config && element_name(&e) == "ConfigSet" => {
                in_set = true;
                selected_set = target_set_index == Some(set_ordinal);
                set_ordinal += 1;
            }
            Ok(Event::Empty(e)) if in_config && element_name(&e) == "ConfigSet" => {
                set_ordinal += 1;
            }
            Ok(Event::Start(e)) if in_config && element_name(&e) == "CustomModifierBlock" => {
                if !in_set || selected_set {
                    current_block = Some(CustomModifierBlock {
                        title: attr_value(&e, b"title").unwrap_or_else(|| "Default".into()),
                        enabled: attr_value(&e, b"enabled").as_deref() != Some("false"),
                        text: String::new(),
                    });
                }
            }
            Ok(Event::Empty(e)) if in_config && element_name(&e) == "CustomModifierBlock" => {
                if !in_set || selected_set {
                    blocks.push(CustomModifierBlock {
                        title: attr_value(&e, b"title").unwrap_or_else(|| "Default".into()),
                        enabled: attr_value(&e, b"enabled").as_deref() != Some("false"),
                        text: String::new(),
                    });
                }
            }
            Ok(Event::Text(text)) if let Some(block) = current_block.as_mut() => {
                block.text.push_str(&text);
            }
            Ok(Event::GeneralRef(reference)) if let Some(block) = current_block.as_mut() => {
                append_general_ref(&mut block.text, &reference);
            }
            Ok(Event::CData(text)) if let Some(block) = current_block.as_mut() => {
                block.text.push_str(&text);
            }
            Ok(Event::End(e))
                if element_name_end(&e) == "CustomModifierBlock"
                    && let Some(block) = current_block.take() =>
            {
                blocks.push(block);
            }
            Ok(Event::End(e)) if element_name_end(&e) == "ConfigSet" => {
                in_set = false;
                selected_set = false;
            }
            Ok(Event::End(e)) if element_name_end(&e) == "Config" => in_config = false,
            Ok(Event::Start(e)) | Ok(Event::Empty(e))
                if in_config
                    && (!in_set || selected_set)
                    && matches!(element_name(&e).as_str(), "Input" | "Placeholder") =>
            {
                let Some(name) = attr_value(&e, b"name") else {
                    continue;
                };
                let is_input = element_name(&e) == "Input";
                if is_input && let Some(config) = fallback.as_deref_mut() {
                    apply_fallback_config_input(config, &name, &e);
                    seen_inputs.insert(name.clone());
                }
                let value = if let Some(b) = attr_value(&e, b"boolean") {
                    ConfigInputValue::Bool(b == "true")
                } else if let Some(n) = attr_value(&e, b"number")
                    .and_then(|v| v.parse::<f64>().ok())
                    .filter(|v| v.is_finite())
                {
                    ConfigInputValue::Number(n)
                } else if let Some(s) = attr_value(&e, b"string") {
                    ConfigInputValue::Text(s)
                } else {
                    continue;
                };
                if is_input {
                    inputs.values.insert(name, value);
                } else {
                    inputs.placeholders.insert(name, value);
                }
            }
            Ok(Event::Eof) | Err(_) => {
                // Permissive scan: stop on malformed XML while keeping already collected inputs.
                break;
            }
            _ => {}
        }
    }
    // PoB2 migrates legacy customMods into a block, then removes the Input.
    // Only the selected ConfigSet's enabled blocks contribute. One canonical
    // customMods value feeds the existing interpreter and avoids double use.
    let legacy = inputs.values.remove("customMods");
    let legacy_text = match legacy {
        Some(ConfigInputValue::Text(text)) if !text.is_empty() => Some(text),
        _ => None,
    };
    if let Some(text) = legacy_text
        && (blocks.is_empty() || (blocks.len() == 1 && blocks[0].text.is_empty()))
    {
        blocks = vec![CustomModifierBlock {
            title: "Default".into(),
            enabled: true,
            text,
        }];
    }
    let active_blocks: Vec<&str> = blocks
        .iter()
        .filter(|block| block.enabled && !block.text.trim().is_empty())
        .map(|block| block.text.as_str())
        .collect();
    if !active_blocks.is_empty() {
        inputs.values.insert(
            "customMods".into(),
            ConfigInputValue::Text(active_blocks.join("\n")),
        );
    }
    if let Some(config) = fallback {
        apply_omitted_config_defaults(config, &seen_inputs);
    }
    (inputs, blocks)
}

fn apply_fallback_config_input(config: &mut BuildConfig, name: &str, element: &BytesStart<'_>) {
    if let Some(var) = name.strip_prefix("condition")
        && let Some(value) = attr_value(element, b"boolean")
    {
        config.conditions.insert(var.to_string(), value == "true");
    } else if let Some(charge_cond) = use_charge_condition(name)
        && let Some(value) = attr_value(element, b"boolean")
    {
        config
            .conditions
            .insert(charge_cond.to_string(), value == "true");
    } else if let Some((_, cond_var)) = DEFAULT_TRUE_CONDITIONS.iter().find(|(key, _)| *key == name)
        && let Some(value) = attr_value(element, b"boolean")
    {
        config
            .conditions
            .insert((*cond_var).to_string(), value == "true");
    } else if let Some(var) = name.strip_prefix("multiplier")
        && let Some(value) = attr_value(element, b"number")
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|v| v.is_finite())
    {
        config.multipliers.insert(var.to_string(), value);
    } else if name == "enemyIsBoss" {
        config.enemy_tier =
            attr_value(element, b"string").and_then(|value| EnemyTier::from_pob_str(&value));
    } else if name == "resistancePenalty" {
        config.campaign_progress = attr_value(element, b"number")
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .and_then(CampaignProgress::from_resistance_penalty);
    } else if name.starts_with("quest") {
        if let Some(text) = attr_value(element, b"string") {
            push_quest_lines(&mut config.global_modifier_texts, &text);
        } else if attr_bool(element, b"boolean")
            && let Some((_, text)) = DEFAULT_QUEST_STAT_REWARDS
                .iter()
                .find(|(key, _)| *key == name)
        {
            push_quest_lines(&mut config.global_modifier_texts, text);
        }
    }
}

fn apply_omitted_config_defaults(config: &mut BuildConfig, seen_inputs: &HashSet<String>) {
    // PoB2 `defaultState = true`: fill in true for entries the XML omits (doesn't override explicit entries).
    for (xml_name, cond_var) in DEFAULT_TRUE_CONDITIONS {
        // Skill-dependent default, resolved after the enabled skills are known.
        if *xml_name == "companionInPresence" {
            continue;
        }
        if !seen_inputs.contains(*xml_name) {
            config
                .conditions
                .entry((*cond_var).to_string())
                .or_insert(true);
        }
    }

    // Stat-type quest reward defaultState=true: a key the XML omits is treated as
    // claimed, so the default reward is backfilled; explicit false declines it.
    config
        .global_modifier_texts
        .extend(default_quest_stat_reward_texts(|key| {
            seen_inputs.contains(key).then_some(false)
        }));
}

/// The default table for Stat-type (checkbox) quest rewards from PoB2's
/// `QuestRewards.lua`: `(XML <Input name> key, reward mod text)`. Only covers
/// `useConfig=true` single-item `Stat` rewards (Options-type rewards go through the
/// string path, default Nothing; entries like `+2 Weapon Set Passive Skill Points` have
/// useConfig=false and don't participate in the calculation).
const DEFAULT_QUEST_STAT_REWARDS: &[(&str, &str)] = &[
    ("questAct 1ClearfellBeira", "+10% to Cold Resistance"),
    ("questAct 1FreythornKing In The Mists", "+30 to Spirit"),
    ("questAct 1Ogham ManorCandlemass", "+20 to maximum Life"),
    (
        "questAct 2Spires of DesharSisters of Garukhan Shrine",
        "+10% to Lightning Resistance",
    ),
    ("questAct 3Azak BogIgnagduk", "+30 to Spirit"),
    (
        "questAct 3Jiquani's MachinariumBlackjaw",
        "+10% to Fire Resistance",
    ),
    (
        "questAct 4Eye of HinekoraSilent Hall",
        "5% increased Maximum Mana",
    ),
    (
        "questInterlude 2Khari CrossingMolten Shrine",
        "5% increased maximum Life",
    ),
    ("questInterlude 3Kriar VillageLythara", "+40 to Spirit"),
];

/// The modifier lines of a quest reward. An option with several rewards chains
/// them with `\n\t` (Tribal Medicine); `None` is the option for taking no
/// reward and is not a line.
pub fn quest_reward_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && *line != "None")
}

fn push_quest_lines(out: &mut Vec<String>, text: &str) {
    out.extend(quest_reward_lines(text).map(String::from));
}

/// PoB2's charge-usage checkboxes (`use{Power,Frenzy,Endurance}Charges`) → the calc-side
/// condition variable name. On a match, sets the corresponding `UseXCharges` condition
/// in build config (gates the full-stack charge default).
fn use_charge_condition(name: &str) -> Option<&'static str> {
    match name {
        "usePowerCharges" => Some("UsePowerCharges"),
        "useFrenzyCharges" => Some("UseFrenzyCharges"),
        "useEnduranceCharges" => Some("UseEnduranceCharges"),
        _ => None,
    }
}

/// Resolves the active weapon set (1, 2, or 3) and each socket group's
/// weapon-set binding/mask from the sliced `<Skills>` section and already-parsed
/// items without projecting away a third set.
fn resolve_weapon_sets_from_sections(
    skills_xml: &str,
    items: &ItemSetData,
    raw_items: &[(u32, String)],
    precomputed_blocks: Option<&ItemBlocks>,
    main_socket_group: Option<usize>,
) -> Result<(WeaponSet, Vec<SocketGroup>), XmlError> {
    let held = items.held;
    if skills_xml.is_empty() {
        let active = WeaponSet::from_number(held).unwrap_or(WeaponSet::First);
        return Ok((active, Vec::new()));
    }
    let (mut groups, mut masks) = parse_socket_groups(skills_xml, held)?;
    // An unbound Moonbeam listing without an exported Item: group would
    // otherwise follow the held weapon even when only another set grants
    // the skill. Resolve it before selecting equipment and passive nodes.
    if let Some((index, level)) = groups.iter().enumerate().find_map(|(i, group)| {
        let level = crate::calc_orchestrator::listed_moonbeam_level(group)?;
        group_weapon_set(&groups, i).is_none().then_some((i, level))
    }) {
        let owned_blocks;
        let blocks = match precomputed_blocks {
            Some(blocks) => blocks,
            None => {
                owned_blocks = parse_item_blocks_from_raw(raw_items);
                &owned_blocks
            }
        };
        let mut sources = items.slots.iter().filter_map(|(slot, id, _)| {
            let (set, _) = weapon_slot(slot)?;
            let item = blocks.items.get(id)?;
            item.implicit_texts
                .iter()
                .chain(&item.modifier_texts)
                .chain(&item.enchant_texts)
                .filter_map(|line| crate::calc_orchestrator::parse_grants_skill(line))
                .any(|(name, n)| {
                    matches!(name.as_str(), "moonbeam" | "moonbeams") && n == Some(level)
                })
                .then_some(set)
        });
        if let Some(set) = sources.next()
            && sources.next().is_none()
            && masks[index][usize::from(set - 1)]
        {
            groups[index].weapon_set = Some(set);
            masks[index] = [1, 2, 3].map(|n| n == set);
        }
    }
    let selected = main_socket_group
        .and_then(|n| group_weapon_set(&groups, n.checked_sub(1)?))
        .unwrap_or(held);
    let active = WeaponSet::from_number(selected).unwrap_or(WeaponSet::First);
    let bindings: Vec<_> = (0..groups.len())
        .map(|i| group_weapon_set(&groups, i))
        .collect();
    for ((group, mask), bound) in groups.iter_mut().zip(masks).zip(bindings) {
        let (weapon_set, weapon_set_mask) = match mask {
            [true, false, false] => (Some(1), None),
            [false, true, false] => (Some(2), None),
            [false, false, true] => (Some(3), None),
            // Keep the XML-declared availability mask alongside the calc-time
            // `held` projection so export writes the original `set1`/`set2`/`set3`
            // flags instead of permanently locking unbound/multi-set skills.
            [true, true, true] if selected != held => {
                (Some(bound.unwrap_or(held)), Some([true, true, true]))
            }
            [true, true, true] => (None, None),
            other
                if selected != held
                    && other[usize::from(selected - 1)]
                    && other[usize::from(held - 1)] =>
            {
                (Some(bound.unwrap_or(held)), Some(other))
            }
            other => (None, Some(other)),
        };
        group.weapon_set = weapon_set;
        group.weapon_set_mask = weapon_set_mask;
    }
    Ok((active, groups))
}

/// The weapon set a group is used in: its own, or, for the ordinary group a
/// character exported from the game lists a weapon's granted skill in (the
/// first one listing the skill at the granted level, with no quality and
/// uncorrupted, as `mark_item_granted_skills` claims it), the weapon's.
fn group_weapon_set(groups: &[SocketGroup], index: usize) -> Option<u8> {
    let group = groups.get(index)?;
    if group.weapon_set.is_some() || !group.from_gem() {
        return group.weapon_set;
    }
    let plain = |gem: &GemSkillRef| gem.quality == 0 && !gem.corrupted;
    let gem = group.gem_skills.first().filter(|gem| plain(gem))?;
    let same =
        |other: &GemSkillRef| other.skill_id == gem.skill_id && other.gem_level == gem.gem_level;
    let first_listed = groups.iter().position(|other| {
        other.from_gem()
            && other
                .gem_skills
                .first()
                .is_some_and(|f| plain(f) && same(f))
    });
    if first_listed != Some(index) {
        return None;
    }
    groups
        .iter()
        .filter(|weapon| {
            weapon
                .source
                .as_deref()
                .is_some_and(|s| s.starts_with("Item:"))
        })
        .find(|weapon| weapon.gem_skills.first().is_some_and(same))?
        .weapon_set
}

fn parse_main_socket_group_from_sections(build_xml: &str, skills_xml: &str) -> Option<usize> {
    if !skills_xml.is_empty() {
        let active = crate::loadout::read_tag_attr(skills_xml, "<Skills", "activeSkillSet")
            .or_else(|| crate::loadout::read_tag_attr(skills_xml, "<SkillSet", "id"))
            .unwrap_or(1)
            .to_string();
        let mut reader = Reader::from_str(skills_xml);
        reader.config_mut().trim_text(true);
        loop {
            match reader.read_event() {
                Ok(Event::Start(e)) | Ok(Event::Empty(e))
                    if e.name().as_ref() == "SkillSet"
                        && attr_value(&e, b"id").as_deref() == Some(active.as_str())
                        && let Some(main) = attr_value(&e, b"mainSocketGroup")
                            .and_then(|v| v.parse::<usize>().ok()) =>
                {
                    return (main > 0).then_some(main);
                }
                Ok(Event::Eof) | Err(_) => break,
                _ => {}
            }
        }
    }
    if build_xml.is_empty() {
        return None;
    }
    let mut reader = Reader::from_str(build_xml);
    reader.config_mut().trim_text(true);
    let mut header = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) if e.name().as_ref() == "Build" => {
                header = attr_value(&e, b"mainSocketGroup").and_then(|v| v.parse::<usize>().ok());
            }
            Ok(Event::Eof) | Err(_) => return header,
            _ => {}
        }
    }
}

// Passive tree

/// Shared and weapon-exclusive allocations in the selected passive spec.
#[derive(Default)]
struct SpecNodes {
    nodes: Vec<NodeId>,
    weapon_set: [Vec<NodeId>; 3],
    /// `<Spec treeVersion>` (e.g. `"1_0"`) — the PoB passive tree version annotation, used for gap B reconciliation.
    tree_version: Option<String>,
    identity: SpecIdentity,
}

impl SpecNodes {
    fn allocated_for(&self, weapon_set: u8) -> Vec<NodeId> {
        let current = usize::from(weapon_set - 1);
        let inactive: HashSet<_> = self
            .weapon_set
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != current)
            .flat_map(|(_, nodes)| nodes.iter().copied())
            .filter(|id| !self.weapon_set[current].contains(id))
            .collect();
        self.nodes
            .iter()
            .copied()
            .filter(|n| !inactive.contains(n))
            .collect()
    }
}

#[derive(Default, Clone)]
struct SpecIdentity {
    class_id: Option<String>,
    ascendancy_id: Option<String>,
}

impl SpecIdentity {
    fn apply(self, identity: &mut CharacterIdentity, classes: &[PassiveClass]) {
        let Self {
            class_id,
            ascendancy_id,
        } = self;
        if class_id.is_none() && ascendancy_id.is_none() {
            return;
        }
        let class = match class_id.as_deref().filter(|id| !id.is_empty()) {
            Some(id) => {
                let numeric = id.parse::<u32>().ok();
                classes.iter().find(|class| match numeric {
                    Some(n) => class.integer_id == Some(n),
                    None => class.name == id,
                })
            }
            None => classes
                .iter()
                .find(|class| {
                    class
                        .ascendancies
                        .iter()
                        .any(|a| Some(a.id.as_str()) == ascendancy_id.as_deref())
                })
                .or_else(|| {
                    classes
                        .iter()
                        .find(|class| class.name == identity.class_name)
                }),
        };
        let Some(class) = class else { return };
        let changed_class = identity.class_name != class.name;
        identity.class_name.clone_from(&class.name);
        match ascendancy_id.as_deref() {
            Some("" | "None") => identity.ascendancy_name.clear(),
            Some(id) if let Some(ascendancy) = class.ascendancies.iter().find(|a| a.id == id) => {
                identity.ascendancy_name.clone_from(&ascendancy.name);
            }
            _ if changed_class => identity.ascendancy_name.clear(),
            _ => {}
        }
    }
}

/// Resolves active Spec identity for callers that obtain game data lazily after XML validation.
pub(crate) fn resolve_spec_identity(
    xml: &str,
    character: &mut CharacterIdentity,
    classes: &[PassiveClass],
) -> Result<(), XmlError> {
    if let Some(spec) = parse_active_spec(xml)? {
        spec.identity.apply(character, classes);
    }
    Ok(())
}

/// Also validate inactive specs before reusing original XML for a merge or edit.
pub(crate) fn check_build_trees(xml: &str) -> Result<(), XmlError> {
    parse_active_spec(xml).map(|_| ())
}

fn parse_active_spec(xml: &str) -> Result<Option<SpecNodes>, XmlError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut active_spec: usize = 1;
    let mut specs: Vec<SpecNodes> = Vec::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let name = element_name(&e);
                if name == "Tree" {
                    if let Some(v) = attr_value(&e, b"activeSpec")
                        && let Ok(n) = v.parse::<usize>()
                        && n >= 1
                    {
                        active_spec = n;
                    }
                } else if name == "Spec" {
                    let nodes = attr_value(&e, b"nodes")
                        .map(|v| parse_node_csv(&v))
                        .unwrap_or_default();
                    let tree_version = attr_value(&e, b"treeVersion");
                    if let Some(v) = &tree_version
                        && !pobr_gamedata::supported_build_tree(v)
                    {
                        return Err(XmlError::UnsupportedTree(v.clone()));
                    }
                    specs.push(SpecNodes {
                        nodes,
                        tree_version,
                        identity: SpecIdentity {
                            class_id: attr_value(&e, b"classInternalId"),
                            ascendancy_id: attr_value(&e, b"ascendancyInternalId"),
                        },
                        ..Default::default()
                    });
                } else if let Some(set_idx) = match name.as_str() {
                    "WeaponSet1" => Some(0),
                    "WeaponSet2" => Some(1),
                    "WeaponSet3" => Some(2),
                    _ => None,
                } {
                    // `<WeaponSetN>` is a child of `<Spec>`, so it belongs to the most recent Spec.
                    if let (Some(spec), Some(v)) = (specs.last_mut(), attr_value(&e, b"nodes")) {
                        spec.weapon_set[set_idx] = parse_node_csv(&v);
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(XmlError::Parse(e.to_string())),
            _ => {}
        }
    }

    if specs.is_empty() {
        return Ok(None);
    }
    let idx = active_spec.saturating_sub(1).min(specs.len() - 1);
    Ok(Some(specs.swap_remove(idx)))
}

/// Parses `nodes="65091,58814,…"` CSV into [`NodeId`]s, skipping non-numeric fragments.
fn parse_node_csv(value: &str) -> Vec<NodeId> {
    value
        .split(',')
        .filter_map(|s| s.trim().parse::<u32>().ok())
        .map(NodeId)
        .collect()
}

#[derive(Default)]
pub(crate) struct PassiveOverrides {
    pub(crate) attributes: BTreeMap<NodeId, AttributeChoice>,
    pub(crate) variants: BTreeMap<NodeId, u32>,
}

/// Reads choices from the active Spec, using the same index as [`parse_passive_nodes`].
pub(crate) fn parse_passive_overrides(xml: &str) -> Result<PassiveOverrides, XmlError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    reader.config_mut().expand_empty_elements = true;

    let mut active_spec: usize = 1;
    let mut specs: Vec<PassiveOverrides> = Vec::new();
    let mut parents = Vec::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = element_name(&e);
                match name.as_str() {
                    "Tree"
                        if let Some(v) = attr_value(&e, b"activeSpec")
                            && let Ok(n) = v.parse::<usize>()
                            && n >= 1 =>
                    {
                        active_spec = n;
                    }
                    "Spec" => specs.push(PassiveOverrides::default()),
                    "AttributeOverride" if let Some(current) = specs.last_mut() => {
                        for (attr, choice) in [
                            (b"strNodes".as_slice(), AttributeChoice::Strength),
                            (b"dexNodes".as_slice(), AttributeChoice::Dexterity),
                            (b"intNodes".as_slice(), AttributeChoice::Intelligence),
                        ] {
                            if let Some(v) = attr_value(&e, attr) {
                                for node in parse_node_csv(&v) {
                                    current.attributes.insert(node, choice);
                                }
                            }
                        }
                    }
                    "VariantOverride"
                        if parents.iter().rev().take(3).map(String::as_str).eq([
                            "Overrides",
                            "Spec",
                            "Tree",
                        ]) && let Some(current) = specs.last_mut()
                            && let Some(node) =
                                attr_value(&e, b"nodeId").and_then(|v| v.parse().ok())
                            && let Some(effect) =
                                attr_value(&e, b"effectId").and_then(|v| v.parse().ok()) =>
                    {
                        current.variants.insert(NodeId(node), effect);
                    }
                    _ => {}
                }
                parents.push(name);
            }
            Ok(Event::End(_)) => {
                parents.pop();
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(XmlError::Parse(e.to_string())),
            _ => {}
        }
    }

    if specs.is_empty() {
        return Ok(PassiveOverrides::default());
    }
    let idx = active_spec.saturating_sub(1).min(specs.len() - 1);
    Ok(specs.swap_remove(idx))
}

// Equipment + slot mapping

/// Maps parsed `<Item id>` blocks to slots via the `<ItemSet>` selected
/// by `<Items activeItemSet>`, returning a `(EquipmentSlot, Item)` list (sorted by slot
/// id, deterministic).
///
/// Tree socket jewels are gated by `allocated` (the allocated node set, after weapon-set
/// filtering): in PoB2 a jewel's mods only enter the calculation through the modList of
/// an **allocated** socket node (CalcSetup.lua:175-244 only walks `spec.allocNodes`;
/// PassiveSpec hangs a jewel's modList off its socket node) — a jewel in an unallocated
/// socket is entirely inactive. The ItemSet-side `Jewel*`/`*Socket*` slot-name path is
/// kept as-is (PoE2 build XML routes tree jewels through `<Sockets><Socket>`; ItemSet
/// only holds a `<SocketIdURL>` with no itemId, and doesn't go through this path).
fn assign_imported_items(
    items: &HashMap<u32, Item>,
    rejected: Vec<(u32, String, String)>,
    allocated: &HashSet<u32>,
    slots: SlotAssignments,
    socket_items: &[SocketItem],
) -> (ImportedItems, ImportReport) {
    let SlotAssignments {
        equipment: slot_assignments,
        jewels: jewel_ids,
        flask_charms: flask_charm_ids,
        inactive_flask_charms: inactive_flask_charm_ids,
        limbs: limb_ids,
        squire_items: squire_ids,
        unmodelled,
        equipment_jewels: _,
    } = slots;

    // Where each item id is used, to say what a rejected block leaves empty.
    let mut used_in: HashMap<u32, Vec<String>> = HashMap::new();
    for (slot, item_id) in &slot_assignments {
        used_in.entry(*item_id).or_default().push(slot.id().into());
    }
    for (item_id, _) in &jewel_ids {
        used_in.entry(*item_id).or_default().push("jewel".into());
    }
    for (slot, item_id) in flask_charm_ids.iter().chain(&inactive_flask_charm_ids) {
        used_in.entry(*item_id).or_default().push(slot.clone());
    }
    for (slot, item_id) in &limb_ids {
        used_in.entry(*item_id).or_default().push(slot.id().into());
    }
    for (slot, item_id) in &squire_ids {
        used_in.entry(*item_id).or_default().push(slot.id().into());
    }

    let mut out: Vec<(EquipmentSlot, Item)> = Vec::new();
    for (slot, item_id) in slot_assignments {
        if let Some(item) = items.get(&item_id) {
            out.push((slot, item.clone()));
        }
    }
    out.sort_unstable_by_key(|(slot, _)| slot.id());

    // Tree jewels live in `<Tree><Spec><Sockets><Socket nodeId itemId/>` (not ItemSet),
    // collected per allocated passive socket (matching PoB2 `CalcSetup.lua` and
    // `parse_raw_items_view`: distinct sockets sharing a template `itemId` each count).
    // Equipment jewels stay deduplicated by item id before tree jewels; an item
    // referenced by both an equipment slot and an allocated tree socket counts as the tree's.
    let mut tree_sockets: BTreeMap<u32, u32> = BTreeMap::new();
    let mut tree_item_ids: HashSet<u32> = HashSet::new();
    for SocketItem {
        node,
        item: item_id,
        ..
    } in socket_items
    {
        if allocated.contains(node) {
            used_in
                .entry(*item_id)
                .or_default()
                .push(format!("socket:{node}"));
            tree_sockets.insert(*node, *item_id);
            tree_item_ids.insert(*item_id);
        }
    }

    let equipment_jewels: BTreeMap<u32, JewelSocket> = jewel_ids
        .into_iter()
        .filter(|(id, _)| !tree_item_ids.contains(id))
        .collect();
    let mut jewels: Vec<(JewelSocket, Item)> = equipment_jewels
        .into_iter()
        .filter_map(|(id, socket)| Some((socket, items.get(&id).cloned()?)))
        .collect();
    jewels.extend(
        tree_sockets
            .into_iter()
            .filter_map(|(node, id)| Some((JewelSocket::Node(node), items.get(&id).cloned()?))),
    );
    let flask_charms: Vec<(String, Item)> = flask_charm_ids
        .iter()
        .filter_map(|(slot, id)| Some((slot.clone(), items.get(id).cloned()?)))
        .collect();
    let inactive_flask_charms: Vec<(String, Item)> = inactive_flask_charm_ids
        .iter()
        .filter_map(|(slot, id)| Some((slot.clone(), items.get(id).cloned()?)))
        .collect();
    let limbs: Vec<(LimbSlot, Item)> = limb_ids
        .iter()
        .filter_map(|(slot, id)| Some((*slot, items.get(id).cloned()?)))
        .collect();
    let squire_items: Vec<(SquireSlot, Item)> = squire_ids
        .iter()
        .filter_map(|(slot, id)| Some((*slot, items.get(id).cloned()?)))
        .collect();
    let skipped = rejected
        .into_iter()
        .map(|(item_id, name, reason)| SkippedItem {
            item_id,
            used_in: used_in.remove(&item_id).unwrap_or_default(),
            name,
            reason,
        })
        .collect();
    let unmodelled_slots = unmodelled
        .into_iter()
        .map(|(slot, item_id)| UnmodelledSlot {
            name: items.get(&item_id).map_or_default(item_name),
            slot,
            item_id,
        })
        .collect();
    (
        ImportedItems {
            equipment: out,
            jewels,
            flask_charms,
            inactive_flask_charms,
            limbs,
            squire_items,
        },
        ImportReport {
            skipped_items: skipped,
            unmodelled_slots,
            reference_stats: BTreeMap::new(),
            minion_reference_stats: BTreeMap::new(),
        },
    )
}

/// A parsed item's display name: its base, which is all a calculation item keeps.
fn item_name(item: &Item) -> String {
    item.base.to_string()
}

#[derive(Debug, PartialEq, Eq)]
struct SocketItem {
    node: u32,
    item: u32,
    timeless_choices: BTreeMap<u32, String>,
}

impl SocketItem {
    fn radius(&self, text: &str) -> Option<RadiusJewel> {
        let mut radius = radius_jewel_from_text(self.node, text)?;
        radius.timeless_choices.clone_from(&self.timeless_choices);
        Some(radius)
    }
}

/// Read socket-local extensions only for the selected Spec.
fn parse_socket_node_items(xml: &str) -> Result<Vec<SocketItem>, XmlError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut out = Vec::new();
    let mut specs: Vec<Vec<_>> = Vec::new();
    let mut active_spec: usize = 1;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) if element_name(&e) == "Tree" => {
                if let Some(index) = attr_value(&e, b"activeSpec").and_then(|s| s.parse().ok()) {
                    active_spec = index;
                }
            }
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) if element_name(&e) == "Spec" => {
                specs.push(Vec::new());
            }
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) if element_name(&e) == "Socket" => {
                let node = attr_value(&e, b"nodeId").and_then(|v| v.parse::<u32>().ok());
                let item = attr_value(&e, b"itemId").and_then(|v| v.parse::<u32>().ok());
                if let (Some(node), Some(item)) = (node, item)
                    && item != 0
                {
                    specs.last_mut().unwrap_or(&mut out).push((
                        node,
                        item,
                        attr_value(&e, b"pobrTimeless"),
                    ));
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(XmlError::Parse(e.to_string())),
            _ => {}
        }
    }
    if !specs.is_empty() {
        // Match passive-node and attribute-override selection, including its clamp.
        let index = active_spec.saturating_sub(1).min(specs.len() - 1);
        out = specs.swap_remove(index);
    }
    out.into_iter()
        .map(|(node, item, choices)| {
            let timeless_choices = choices
                .as_deref()
                .map(|s| serde_json::from_slice(s.as_bytes()))
                .transpose()
                .map_err(|e| XmlError::Parse(format!("Jewel@{node}: invalid pobrTimeless: {e}")))?
                .unwrap_or_default();
            Ok(SocketItem {
                node,
                item,
                timeless_choices,
            })
        })
        .collect()
}

/// Parses the **raw text** of every `<Item id="N">…</Item>` into `id -> text block`
/// (preserving line structure).
#[cfg(test)]
fn parse_raw_item_texts(xml: &str) -> Result<HashMap<u32, String>, XmlError> {
    Ok(parse_items_section_raw(xml)?.1.into_iter().collect())
}

/// Read past the current Item, keeping exactly the text the editor sees.
/// Child tags such as ModRange are metadata, not part of the item text.
pub(crate) fn read_raw_item_text(reader: &mut Reader<&[u8]>) -> Result<Option<String>, XmlError> {
    let mut text = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Text(t)) => text.push_str(&t),
            Ok(Event::GeneralRef(r)) => append_general_ref(&mut text, &r),
            Ok(Event::End(e)) if element_name_end(&e) == "Item" => return Ok(Some(text)),
            Ok(Event::Eof) => return Ok(None),
            Err(e) => return Err(XmlError::Parse(e.to_string())),
            _ => {}
        }
    }
}

/// A view of equipment/jewels/flasks as **raw text blocks** (for the web contract
/// layer's display, doesn't participate in the calculation).
///
/// Complements [`parse_build`]'s structured [`Item`] path: this keeps PoB's raw text
/// (including `Rarity:` / `Radius:` / brace-tagged lines) for the frontend to color and
/// render directly, PoB2-style.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawItemsView {
    /// The active ItemSet's equipment: `(slot's stable id, raw text block)`, sorted by slot id.
    pub equipped: Vec<(String, String)>,
    /// Tree socket jewels' raw text (not filtered by allocation state — the display view collects all of them).
    pub jewels: Vec<String>,
    /// Editable socket text and choices, including unallocated sockets.
    pub socket_jewels: Vec<crate::build_file::DecodedSocketJewel>,
    /// Equipment-socket jewels, retaining the exact PoB ItemSet slot name.
    pub equipment_jewels: Vec<(String, String)>,
    /// Active Flask/Charm: `(slot name, raw text block)`.
    pub flasks: Vec<(String, String)>,
    /// Equipped but unselected Flask/Charm, retaining the original text.
    pub inactive_flasks: Vec<(String, String)>,
    /// Transcendent limbs: `(slot's stable id, raw text block)`, in slot order.
    pub limbs: Vec<(String, String)>,
    /// Summon Squire equipment: `(slot's stable id, raw text block)`, in slot order.
    pub squire_items: Vec<(String, String)>,
    /// The first inactive weapon pair (`active.others()[0]`), kept separately from shared equipment.
    pub alternate_weapons: Vec<(String, String)>,
    /// The second inactive weapon pair (`active.others()[1]`), empty when unused.
    pub third_weapons: Vec<(String, String)>,
    /// The weapon set in use (1, 2, or 3): the one the main skill is used with
    /// (a skill a weapon grants is used holding it), otherwise the item set's own.
    pub active_weapon_set: u8,
    /// Weapon-set-exclusive passive node IDs for Sets 1, 2, and 3 respectively.
    pub weapon_set_nodes: [Vec<u32>; 3],
}

/// Parses the free-text `<Notes>` in the build XML (PoB's notes page; returns `None` when the section is absent).
pub fn parse_notes(xml: &str) -> Result<Option<String>, XmlError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut in_notes = false;
    let mut text = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if element_name(&e) == "Notes" => in_notes = true,
            Ok(Event::Text(t)) if in_notes => text.push_str(&t),
            Ok(Event::GeneralRef(r)) if in_notes => append_general_ref(&mut text, &r),
            Ok(Event::End(e)) if element_name_end(&e) == "Notes" => break,
            Ok(Event::Eof) => break,
            Err(e) => return Err(XmlError::Parse(e.to_string())),
            _ => {}
        }
    }
    let trimmed = text.trim();
    Ok((!trimmed.is_empty()).then(|| trimmed.to_string()))
}

/// Extracts the list of sets of each category in the build XML (`<Spec>` /
/// `<ItemSet>` / `<SkillSet>`), for [`crate::loadout::derive_loadouts`] to derive
/// grouped switching.
///
/// Tree and item references use 1-based document order. Skill and config sets
/// use their XML `id`, which may have gaps or differ from document order.
/// Missing titles default to `"Default"`.
pub fn parse_build_sets(xml: &str) -> Result<BuildSets, XmlError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut sets = BuildSets::default();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let bucket = match element_name(&e).as_str() {
                    "Spec" => &mut sets.trees,
                    "ItemSet" => &mut sets.items,
                    "SkillSet" => &mut sets.skills,
                    "ConfigSet" => &mut sets.configs,
                    _ => continue,
                };
                let title = attr_value(&e, b"title")
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or_else(|| "Default".to_string());
                bucket.push(SetRef {
                    id: if matches!(
                        element_name(&e).as_str(),
                        "ItemSet" | "ConfigSet" | "SkillSet"
                    ) {
                        attr_value(&e, b"id")
                            .and_then(|id| id.parse().ok())
                            .unwrap_or(bucket.len() + 1)
                    } else {
                        bucket.len() + 1
                    },
                    title,
                });
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(XmlError::Parse(e.to_string())),
            _ => {}
        }
    }
    Ok(sets)
}

/// Parses the raw item text view of the build XML (see [`RawItemsView`]).
pub fn parse_raw_items_view(xml: &str) -> Result<RawItemsView, XmlError> {
    let sections = scan_top_level_sections(xml);
    let (build_xml, tree_xml, items_xml, skills_xml) = match &sections {
        Some(s) => (
            s.build.as_xml(),
            s.tree.as_xml(),
            s.items.as_xml(),
            s.skills.as_xml(),
        ),
        None => (
            Cow::Borrowed(xml),
            Cow::Borrowed(xml),
            Cow::Borrowed(xml),
            Cow::Borrowed(xml),
        ),
    };
    let (item_set, raw_items) = if items_xml.is_empty() {
        (ItemSetData::empty(), Vec::new())
    } else {
        parse_items_section_raw(&items_xml)?
    };
    let main_socket_group = parse_main_socket_group_from_sections(&build_xml, &skills_xml);
    let (active_weapon_set, _) = resolve_weapon_sets_from_sections(
        &skills_xml,
        &item_set,
        &raw_items,
        None,
        main_socket_group,
    )?;
    let texts: HashMap<u32, String> = raw_items.into_iter().collect();
    let SlotAssignments {
        equipment: slot_assignments,
        jewels: jewel_ids,
        equipment_jewels: equipment_jewel_ids,
        flask_charms: flask_charm_ids,
        inactive_flask_charms: inactive_flask_charm_ids,
        limbs: mut limb_ids,
        squire_items: mut squire_ids,
        ..
    } = item_set.slots_for(active_weapon_set.number());
    let [first_other, second_other] = active_weapon_set.others();
    let weapons_for = |set: WeaponSet| -> Vec<(String, String)> {
        item_set
            .slots_for(set.number())
            .equipment
            .into_iter()
            .filter(|(slot, _)| matches!(slot, EquipmentSlot::Weapon1 | EquipmentSlot::Weapon2))
            .filter_map(|(slot, id)| Some((slot.id().to_string(), texts.get(&id)?.clone())))
            .collect()
    };
    let alternate_weapons = weapons_for(first_other);
    let third_weapons = weapons_for(second_other);
    let active_spec = if tree_xml.is_empty() {
        None
    } else {
        parse_active_spec(&tree_xml)?
    };
    let node_sets = match &active_spec {
        Some(spec) => [
            spec.allocated_for(1),
            spec.allocated_for(2),
            spec.allocated_for(3),
        ],
        None => [Vec::new(), Vec::new(), Vec::new()],
    };
    let shared: HashSet<NodeId> = node_sets[0]
        .iter()
        .copied()
        .filter(|node| node_sets[1].contains(node) && node_sets[2].contains(node))
        .collect();
    let weapon_set_nodes = std::array::from_fn(|index| {
        node_sets[index]
            .iter()
            .filter(|node| !shared.contains(node))
            .map(|node| node.0)
            .collect()
    });
    let mut equipped: Vec<(String, String)> = slot_assignments
        .into_iter()
        .filter_map(|(slot, id)| Some((slot.id().to_string(), texts.get(&id)?.clone())))
        .collect();
    equipped.sort();
    let socket_items = if tree_xml.is_empty() {
        Vec::new()
    } else {
        parse_socket_node_items(&tree_xml)?
    };
    let mut socket_jewels: Vec<_> = socket_items
        .iter()
        .filter_map(|socket| {
            Some(crate::build_file::DecodedSocketJewel {
                socket_node: socket.node,
                text: texts.get(&socket.item)?.clone(),
                timeless_choices: socket.timeless_choices.clone(),
            })
        })
        .collect();
    socket_jewels.sort_by_key(|jewel| jewel.socket_node);
    let allocated = &node_sets[active_weapon_set.index()];
    let tree_items: std::collections::HashSet<u32> = socket_items
        .iter()
        .filter(|socket| allocated.contains(&NodeId(socket.node)))
        .map(|socket| socket.item)
        .collect();
    // Match direct import's item-id deduplication and allocated-tree precedence.
    let equipment_jewels = equipment_jewel_ids
        .into_iter()
        .map(|(slot, id)| (id, slot))
        .collect::<BTreeMap<_, _>>()
        .into_iter()
        .filter(|(id, _)| !tree_items.contains(id))
        .filter_map(|(id, slot)| Some((slot, texts.get(&id)?.clone())))
        .collect();
    let mut jewel_item_ids: Vec<u32> = jewel_ids.into_iter().map(|(id, _)| id).collect();
    jewel_item_ids.extend(socket_items.into_iter().map(|socket| socket.item));
    jewel_item_ids.sort_unstable();
    jewel_item_ids.dedup();
    let jewels = jewel_item_ids
        .iter()
        .filter_map(|id| texts.get(id).cloned())
        .collect();
    let flasks = flask_charm_ids
        .into_iter()
        .filter_map(|(slot, id)| Some((slot, texts.get(&id)?.clone())))
        .collect();
    let inactive_flasks = inactive_flask_charm_ids
        .into_iter()
        .filter_map(|(slot, id)| Some((slot, texts.get(&id)?.clone())))
        .collect();
    limb_ids.sort();
    let limbs = limb_ids
        .into_iter()
        .filter_map(|(slot, id)| Some((slot.id().to_string(), texts.get(&id)?.clone())))
        .collect();
    squire_ids.sort();
    let squire_items = squire_ids
        .into_iter()
        .filter_map(|(slot, id)| Some((slot.id().to_string(), texts.get(&id)?.clone())))
        .collect();
    Ok(RawItemsView {
        equipped,
        jewels,
        socket_jewels,
        equipment_jewels,
        flasks,
        inactive_flasks,
        limbs,
        squire_items,
        alternate_weapons,
        third_weapons,
        active_weapon_set: active_weapon_set.number(),
        weapon_set_nodes,
    })
}

/// The second line of a stat whose game text wraps, as an item's text keeps
/// it: From Nothing's "Passives in Radius of <Keystone> can be Allocated" /
/// "without being connected to your tree"
/// (`local_unique_jewel_disconnected_passives_can_be_allocated_around_keystone_hash`).
pub(crate) const WRAPPED_CONTINUATIONS: &[&str] = &["without being connected to your tree"];

/// `lines` with each wrapped continuation ([`WRAPPED_CONTINUATIONS`]) joined
/// to the line before it, so a stat reads as one line.
fn join_wrapped_lines(lines: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut joined: Vec<String> = Vec::new();
    for line in lines {
        let continues = WRAPPED_CONTINUATIONS
            .iter()
            .any(|continuation| line.trim().eq_ignore_ascii_case(continuation));
        match joined.last_mut() {
            Some(previous) if continues => {
                previous.push(' ');
                previous.push_str(line.trim());
            }
            _ => joined.push(line),
        }
    }
    joined
}

/// Extracts radius effects and allocation/transform directives from the selected
/// item variant. Shared by XML import and manually entered jewels; raw text remains
/// available separately for editing and export.
pub fn radius_jewel_from_text(socket_node: u32, text: &str) -> Option<RadiusJewel> {
    let item = parse_pob_xml_item(text).ok()?;
    let (rarity, corrupted) = (item.rarity, item.corrupted);
    let tree_texts: Vec<String> = join_wrapped_lines(
        item.implicit_texts
            .into_iter()
            .chain(item.modifier_texts)
            .chain(item.enchant_texts),
    );
    let grant_lines: Vec<String> = tree_texts
        .iter()
        .map(String::as_str)
        .filter(|l| l.contains("in Radius also grant"))
        .map(strip_brace_tags)
        .collect();
    let effect = |kind: &str| -> i32 {
        let mut increased = 0;
        let mut reduced = 0;
        for line in &tree_texts {
            if let Some((value, is_reduced)) = radius_passive_effect(line, kind) {
                if is_reduced {
                    reduced = value;
                } else {
                    increased = value;
                }
            }
        }
        increased - reduced
    };
    let notable_effect_inc = effect("Notable");
    let small_effect_inc = effect("Small");
    let lines: Vec<_> = text.lines().map(str::trim).map(strip_brace_tags).collect();
    let radius_label = tree_texts
        .iter()
        .filter_map(|line| line.strip_prefix("Upgrades Radius to "))
        .next_back()
        .or_else(|| lines.iter().find_map(|line| line.strip_prefix("Radius:")))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            // These canonical bases all carry JewelRadiusImplicit (1000 units).
            // Clipboard/profile imports can omit the PoB Radius metadata.
            match item.base.to_string().as_str() {
                "Time-Lost Ruby" | "Time-Lost Emerald" | "Time-Lost Sapphire"
                | "Time-Lost Diamond" => Some("Small"),
                // The Abyssal and Kalguur alternate-tree mods both grant 1500 units.
                "Timeless Jewel"
                    if tree_texts.iter().any(|line| {
                        line.eq_ignore_ascii_case(
                            "Passives in radius are Conquered by the Abyssals",
                        ) || line
                            .eq_ignore_ascii_case("Passives in radius are Conquered by the Kalguur")
                    }) =>
                {
                    Some("Very Large")
                }
                // The ring directive supplies the actual band in passive_jewel_state;
                // From Nothing ("Passives in Radius of <Keystone>...") always uses Small radius.
                "Diamond"
                    if tree_texts.iter().any(|line| {
                        let line = line.to_ascii_lowercase();
                        line.starts_with("only affects passives in ") && line.ends_with(" ring")
                    }) =>
                {
                    Some("Variable")
                }
                "Diamond"
                    if tree_texts.iter().any(|line| {
                        line.to_ascii_lowercase().contains("passives in radius of ")
                    }) =>
                {
                    Some("Small")
                }
                _ => None,
            }
        })
        .map(str::to_string);
    if grant_lines.is_empty()
        && notable_effect_inc == 0
        && small_effect_inc == 0
        && radius_label.is_none()
        && !tree_texts.iter().any(|line| {
            line.to_ascii_lowercase()
                .starts_with("can allocate passive")
        })
    {
        return None;
    }
    Some(RadiusJewel {
        socket_node,
        radius_label,
        grant_lines,
        notable_effect_inc,
        small_effect_inc,
        tree_texts,
        timeless_choices: BTreeMap::new(),
        rarity,
        corrupted,
        // The allocated passive's socket until the calculation finds the
        // socket is one an item grants (`resolve_granted_socket_jewels`).
        socket: JewelSocket::Node(socket_node),
    })
}

pub(crate) fn radius_passive_effect(line: &str, kind: &str) -> Option<(i32, bool)> {
    let (value, effect) = line.split_once("% ")?;
    let (direction, target) = effect.split_once(" Effect of ")?;
    if target.strip_suffix(" Passive Skills in Radius")? != kind {
        return None;
    }
    let reduced = match direction {
        "increased" => false,
        "reduced" => true,
        _ => return None,
    };
    let value = value.trim().parse::<i32>().ok()?;
    (value >= 0).then_some((value, reduced))
}

/// Collects radius jewels from already-parsed tree sockets (`<Socket nodeId itemId>`)
/// and raw item texts, keeping jewels that carry radius or alternate-start directives.
///
/// Global modifiers still enter through the ordinary jewel path, without duplication.
fn collect_radius_jewels(
    socket_items: &[SocketItem],
    raw_texts: &HashMap<u32, String>,
    allocated: &HashSet<u32>,
) -> Vec<RadiusJewel> {
    let mut out = Vec::new();
    for socket in socket_items {
        // A jewel in an unallocated socket is entirely inactive (the same gate as assign_imported_items).
        if !allocated.contains(&socket.node) {
            continue;
        }
        let Some(text) = raw_texts.get(&socket.item) else {
            continue;
        };
        if let Some(jewel) = socket.radius(text) {
            out.push(jewel);
        }
    }
    // Deterministic: sorted by socket node, then by lines.
    out.sort_by(|a, b| {
        a.socket_node
            .cmp(&b.socket_node)
            .then_with(|| a.grant_lines.cmp(&b.grant_lines))
    });
    out
}

/// Strips a PoB mod line's brace-tag prefixes such as `{crafted}` / `{desecrated}`.
fn strip_brace_tags(line: &str) -> String {
    let mut s = line.trim();
    while let Some(rest) = s.strip_prefix('{') {
        if let Some(end) = rest.find('}') {
            s = rest[end + 1..].trim_start();
        } else {
            break;
        }
    }
    s.to_string()
}

/// `id -> Item` for every `<Item>` block that parsed, and the blocks that did not.
#[derive(Default)]
struct ItemBlocks {
    items: std::collections::HashMap<u32, Item>,
    /// `(item id, name lines, reason)`, in document order.
    rejected: Vec<(u32, String, String)>,
}

/// The lines between `Rarity:` and the first `Key: value` line of an item block.
fn item_block_name(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .skip_while(|line| line.starts_with("Rarity:"))
        .take_while(|line| !line.contains(": "))
        .take(2)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Parses raw `(item_id, text)` blocks (in document order) into `ItemBlocks`.
///
/// A block that fails to parse is skipped (error tolerant), without aborting the
/// rest of the parse, and listed in `rejected`.
fn parse_item_blocks_from_raw(raw_items: &[(u32, String)]) -> ItemBlocks {
    let mut result = ItemBlocks::default();
    for (id, text) in raw_items {
        match parse_pob_xml_item(text) {
            Ok(item) => {
                result.items.insert(*id, item);
            }
            // A structural parse failure still skips this item (preserving
            // PoB's error-tolerant semantics, without aborting the whole
            // import). The caller reports it: a build silently calculated
            // without one of its items gives numbers nobody can trust.
            Err(error) => result
                .rejected
                .push((*id, item_block_name(text), error.to_string())),
        }
    }
    result
}

/// Accumulates a `<ItemSet>`'s slot mapping, tattoo rune slots, and weapon-set flag.
struct ItemSetData {
    id: String,
    held: u8,
    /// `(slot name, item_id, active)` — `active` only matters for Flask/Charm slots
    /// (PoB's `<Slot active="true">` marks a flask/charm's enabled state).
    slots: Vec<(String, u32, bool)>,
    /// Tattooed Rune slots (`<RuneSlot slotName="..." runeName="..."/>`), omitting `"None"`.
    tattoo_runes: BTreeMap<String, String>,
}

impl ItemSetData {
    fn empty() -> Self {
        Self {
            id: String::new(),
            held: 1,
            slots: Vec::new(),
            tattoo_runes: BTreeMap::new(),
        }
    }
}

/// Numeric weaponSet supersedes the older useSecondWeaponSet flag.
fn item_set_data(e: &BytesStart<'_>) -> ItemSetData {
    ItemSetData {
        id: attr_value(e, b"id").unwrap_or_default(),
        held: attr_value(e, b"weaponSet")
            .and_then(|v| v.parse::<u8>().ok())
            .filter(|n| (1..=3).contains(n))
            .unwrap_or_else(|| {
                if attr_bool(e, b"useSecondWeaponSet") {
                    2
                } else {
                    1
                }
            }),
        slots: Vec::new(),
        tattoo_runes: BTreeMap::new(),
    }
}

pub(crate) fn parse_active_tattoo_runes(xml: &str) -> Result<BTreeMap<String, String>, XmlError> {
    let sections = scan_top_level_sections(xml);
    let items_xml = match &sections {
        Some(s) => s.items.as_xml(),
        None => Cow::Borrowed(xml),
    };
    if items_xml.is_empty() {
        return Ok(BTreeMap::new());
    }
    Ok(parse_items_section_raw(&items_xml)?.0.tattoo_runes)
}

pub(crate) fn parse_beast_companion(xml: &str) -> Result<Option<String>, XmlError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut in_build = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if element_name(&e) == "Build" => in_build = true,
            Ok(Event::End(e)) if element_name_end(&e) == "Build" => in_build = false,
            Ok(Event::Start(e)) | Ok(Event::Empty(e))
                if in_build && element_name(&e) == "BeastCompanion" =>
            {
                if let Some(id) = attr_value(&e, b"id").filter(|id| !id.trim().is_empty()) {
                    return Ok(Some(id));
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(XmlError::Parse(e.to_string())),
            _ => {}
        }
    }
    Ok(None)
}

fn record_rune_slot(cur: &mut ItemSetData, e: &BytesStart<'_>) {
    if let (Some(slot_name), Some(rune_name)) =
        (attr_value(e, b"slotName"), attr_value(e, b"runeName"))
    {
        let slot = slot_name.trim();
        let rune = rune_name.trim();
        if !slot.is_empty() && !rune.is_empty() && !rune.eq_ignore_ascii_case("None") {
            cur.tattoo_runes.insert(slot.to_string(), rune.to_string());
        }
    }
}

/// Scans `<Items>` in a single pass, collecting both the selected `<ItemSet>`
/// and every raw `<Item id="N">…</Item>` text block in document order.
fn parse_items_section_raw(xml: &str) -> Result<(ItemSetData, Vec<(u32, String)>), XmlError> {
    let mut reader = Reader::from_str(xml);
    // Preserve original newlines / indentation: item text blocks are parsed line by line.
    reader.config_mut().trim_text(false);

    let mut active_item_set: Option<String> = None;
    let mut sets: Vec<ItemSetData> = Vec::new();
    let mut current: Option<ItemSetData> = None;
    let mut raw_items: Vec<(u32, String)> = Vec::new();

    loop {
        match reader.read_event() {
            // `<Items>` / `<ItemSet>` / `<Item>` have child elements or body text.
            Ok(Event::Start(e)) => match element_name(&e).as_str() {
                "Items" => active_item_set = attr_value(&e, b"activeItemSet"),
                "Item" => {
                    let id = attr_value(&e, b"id")
                        .and_then(|v| v.parse::<u32>().ok())
                        .unwrap_or(0);
                    if let Some(text) = read_raw_item_text(&mut reader)?
                        && id > 0
                    {
                        raw_items.push((id, text));
                    }
                }
                "ItemSet" => current = Some(item_set_data(&e)),
                "RuneSlot" if let Some(cur) = current.as_mut() => record_rune_slot(cur, &e),
                _ => {}
            },
            // `<Slot/>` is always self-closing; `<ItemSet/>` (with no slots) can be too.
            Ok(Event::Empty(e)) => match element_name(&e).as_str() {
                "Items" => active_item_set = attr_value(&e, b"activeItemSet"),
                "ItemSet" => sets.push(item_set_data(&e)),
                "Slot"
                    if let Some(cur) = current.as_mut()
                        && let (Some(slot_name), Some(item_id)) = (
                            attr_value(&e, b"name"),
                            attr_value(&e, b"itemId").and_then(|v| v.parse::<u32>().ok()),
                        ) =>
                {
                    cur.slots
                        .push((slot_name, item_id, attr_bool(&e, b"active")));
                }
                "RuneSlot" if let Some(cur) = current.as_mut() => record_rune_slot(cur, &e),
                _ => {}
            },
            Ok(Event::End(e)) if element_name_end(&e) == "ItemSet" => {
                if let Some(data) = current.take() {
                    sets.push(data);
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(XmlError::Parse(e.to_string())),
            _ => {}
        }
    }

    let active_set = if sets.is_empty() {
        ItemSetData::empty()
    } else {
        let index = active_item_set
            .and_then(|id| sets.iter().position(|s| s.id == id))
            .unwrap_or(0);
        sets.swap_remove(index)
    };
    Ok((active_set, raw_items))
}

impl ItemSetData {
    fn slots_for(&self, set: u8) -> SlotAssignments {
        let mut out = SlotAssignments::default();
        for (slot_name, item_id, active) in &self.slots {
            if *item_id == 0 {
                continue;
            }
            if let Some((source, hand)) = weapon_slot(slot_name) {
                if source == set {
                    out.equipment.push((hand, *item_id));
                }
            } else if let Some(slot) = slot_from_pob_name(slot_name) {
                out.equipment.push((slot, *item_id));
            } else if is_jewel_slot(slot_name) {
                out.jewels
                    .push((*item_id, item_set_jewel_socket(slot_name)));
                if is_equipment_jewel_slot(slot_name) {
                    out.equipment_jewels.push((slot_name.clone(), *item_id));
                }
            } else if is_flask_charm_slot(slot_name) {
                // Active items enter the effect pool; unticked items retain only
                // their per-use duration, recovery and charge properties.
                // The slot name is kept too (for `SourceId(Flask, "flask.<slot>")` attribution + flask/charm classification).
                if *active {
                    out.flask_charms.push((slot_name.clone(), *item_id));
                } else {
                    out.inactive_flask_charms
                        .push((slot_name.clone(), *item_id));
                }
            } else if let Some(slot) = LimbSlot::from_pob_name(slot_name) {
                out.limbs.push((slot, *item_id));
            } else if let Some(slot) = SquireSlot::from_pob_name(slot_name) {
                out.squire_items.push((slot, *item_id));
            } else if !slot_name.starts_with("Weapon ") {
                // Not the inactive weapon pair: a slot this engine does not know.
                out.unmodelled.push((slot_name.clone(), *item_id));
            }
        }
        out
    }
}

/// PoB flask/charm slot names (`Flask 1`/`Flask 2`/`Charm 1..6`).
fn is_flask_charm_slot(name: &str) -> bool {
    name.starts_with("Flask ") || name.starts_with("Charm ")
}

/// PoB jewel/abyss slot names (`Jewel 12345` / `… Abyssal Socket N` / `… Socket N`) → collected into the jewel list.
fn is_jewel_slot(name: &str) -> bool {
    name.starts_with("Jewel") || name.contains("Socket")
}

/// Whether a PoB ItemSet slot names an equipment socket rather than a tree jewel.
pub fn is_equipment_jewel_slot(name: &str) -> bool {
    is_jewel_slot(name) && !name.starts_with("Jewel")
}

/// `Jewel <node>` names a tree socket; every other jewel slot of an ItemSet
/// (`Gloves Jewel Socket 1`, `… Abyssal Socket N`) is a socket on equipment.
fn item_set_jewel_socket(name: &str) -> JewelSocket {
    if name.starts_with("Jewel") {
        JewelSocket::Tree
    } else {
        JewelSocket::Equipment
    }
}

pub(crate) fn weapon_slot(name: &str) -> Option<(u8, EquipmentSlot)> {
    let (base, set) = if let Some(base) = name.strip_suffix(" Set 3") {
        (base, 3)
    } else if let Some(base) = name.strip_suffix(" Swap") {
        (base, 2)
    } else {
        (name, 1)
    };
    match base {
        "Weapon 1" => Some((set, EquipmentSlot::Weapon1)),
        "Weapon 2" => Some((set, EquipmentSlot::Weapon2)),
        _ => None,
    }
}

fn slot_from_pob_name(name: &str) -> Option<EquipmentSlot> {
    match name {
        "Helmet" => Some(EquipmentSlot::Helmet),
        "Body Armour" => Some(EquipmentSlot::BodyArmour),
        "Gloves" => Some(EquipmentSlot::Gloves),
        "Boots" => Some(EquipmentSlot::Boots),
        "Amulet" => Some(EquipmentSlot::Amulet),
        "Ring 1" => Some(EquipmentSlot::Ring1),
        "Ring 2" => Some(EquipmentSlot::Ring2),
        // The third ring slot (the Ritualist ascendancy's "Unfurled Finger"); whether it
        // participates in the calculation is gated by the orchestrator based on
        // AdditionalRingSlot allocation state (PoB2 CalcSetup.lua:821).
        "Ring 3" => Some(EquipmentSlot::Ring3),
        "Belt" => Some(EquipmentSlot::Belt),
        "Prospero's Coin 1" => Some(EquipmentSlot::Coin1),
        "Prospero's Coin 2" => Some(EquipmentSlot::Coin2),
        _ => None,
    }
}

// Skill gem groups

/// Parses each `<Skill>` under the `<SkillSet>` selected by `<Skills activeSkillSet>`
/// into a [`SocketGroup`] (enabled state from `Skill.enabled`, gem ids taken from the
/// enabled `<Gem gemId>`s).
fn parse_socket_groups(
    xml: &str,
    held: u8,
) -> Result<(Vec<SocketGroup>, Vec<[bool; 3]>), XmlError> {
    let mut masks = Vec::new();
    let mut allowed = [true; 3];
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let active_skill_set = active_skill_set_id(xml)?;

    let mut in_target_set = active_skill_set.is_none(); // Collects the first set encountered when there's no active marker
    let mut first_set_consumed = false;
    let mut groups: Vec<SocketGroup> = Vec::new();
    let mut current: Option<SocketGroup> = None;

    loop {
        match reader.read_event() {
            Ok(event @ (Event::Start(_) | Event::Empty(_))) => {
                let is_empty = matches!(event, Event::Empty(_));
                let (Event::Start(e) | Event::Empty(e)) = event else {
                    unreachable!();
                };
                let name = element_name(&e);
                match name.as_str() {
                    "SkillSet" => {
                        let set_id = attr_value(&e, b"id");
                        let matched = match active_skill_set.as_deref() {
                            Some(target) => set_id.as_deref() == Some(target),
                            None => !first_set_consumed,
                        };
                        if is_empty {
                            if matched {
                                first_set_consumed = true;
                            }
                            in_target_set = false;
                        } else {
                            in_target_set = matched;
                        }
                    }
                    "Skill" if in_target_set => {
                        let enabled = attr_bool_default_true(&e, b"enabled");
                        let mut group = SocketGroup::new().with_enabled(enabled);
                        group.include_in_full_dps =
                            attr_value(&e, b"includeInFullDPS").is_some_and(|v| v == "true");
                        group.group_count = attr_value(&e, b"groupCount")
                            .and_then(|v| v.parse::<f64>().ok())
                            .filter(|v| v.is_finite());
                        if let Some(source) = attr_value(&e, b"source") {
                            group = group.with_source(source);
                        }
                        if let Some(slot) = attr_value(&e, b"slot") {
                            group = group.with_slot(slot);
                        }
                        // PoB `mainActiveSkill` (1-based, indexing this group's
                        // non-support skill list): marks the designated main skill in a
                        // group with multiple active skills (e.g. Cast on Crit +
                        // Comet); the actual "skip support, pick by display ordinal"
                        // determination happens in resolve_main_skill (which has
                        // granted_effect data available).
                        if let Some(n) =
                            attr_value(&e, b"mainActiveSkill").and_then(|v| v.parse::<usize>().ok())
                        {
                            group = group.with_main_active_skill(n);
                        }
                        allowed = skill_weapon_mask(&e);
                        if !allowed[usize::from(held - 1)]
                            || allowed.iter().filter(|v| **v).count() == 1
                        {
                            group.weapon_set =
                                [1, 2, 3].into_iter().find(|&n| allowed[usize::from(n - 1)]);
                        }
                        current = Some(group);
                    }
                    "Gem" if in_target_set && let Some(cur) = current.as_mut() => {
                        let enabled = attr_bool_default_true(&e, b"enabled");
                        let gem_id = attr_value(&e, b"gemId").filter(|v| !v.is_empty());
                        let skill_id = attr_value(&e, b"skillId").filter(|v| !v.is_empty());
                        // Keep gemId and nameSpec as fallbacks when skillId is absent.
                        let name_spec = attr_value(&e, b"nameSpec").filter(|v| !v.is_empty());
                        // Captures skillId + level + quality for every gem
                        // (both active and support). A missing/invalid quality
                        // attribute defaults to 0 (no quality), matching PoB2
                        // SkillsTab.lua's `quality` attribute read (default 0).
                        if skill_id.is_some() || gem_id.is_some() || name_spec.is_some() {
                            // The gem's own level plus its "+N Level from
                            // Corruption" (`corruptLevel`, ±1; PoB2 writes the
                            // literal "nil" for none; vendor CalcSetup.lua:2297-2299).
                            // A gem without one keeps the level as written.
                            let own_level = attr_value(&e, b"level")
                                .and_then(|v| v.parse::<u32>().ok())
                                .unwrap_or(1);
                            let level = match attr_value(&e, b"corruptLevel")
                                .and_then(|v| v.parse::<i64>().ok())
                            {
                                Some(corrupt_level) if corrupt_level != 0 => u32::try_from(
                                    i64::from(own_level).saturating_add(corrupt_level).max(1),
                                )
                                .unwrap_or(own_level),
                                _ => own_level,
                            };
                            let quality = attr_value(&e, b"quality")
                                .and_then(|v| v.parse::<u32>().ok())
                                .unwrap_or(0);
                            // statSet form selection (T5.4, PoB2 SkillsTab.lua:354
                            // reads / :489 writes): invalid/missing/the literal
                            // "nil" (PoB2's default serialization) → None (default
                            // primary set). `statSetIndexCalcs` (a separate
                            // selection on the calcs page) is not handled, and ignored.
                            let stat_set_index =
                                attr_value(&e, b"statSetIndex").and_then(|v| v.parse::<u32>().ok());
                            let corrupted =
                                attr_value(&e, b"corrupted").is_some_and(|v| v == "true");
                            let minion = attr_value(&e, b"skillMinion")
                                .filter(|v| !v.is_empty() && v.as_str() != "nil");
                            let minion_skill = attr_value(&e, b"skillMinionSkill")
                                .and_then(|v| v.parse::<u32>().ok());
                            // Seed the active skill until calculation data is available
                            // to resolve and classify the entries.
                            if let Some(skill_id) = &skill_id
                                && enabled
                                && cur.active_skill_id.is_none()
                            {
                                cur.active_skill_id = Some(skill_id.clone());
                                cur.active_gem_level = Some(level);
                                cur.active_gem_quality = Some(quality);
                            }
                            let effect_pending = skill_id.is_none();
                            let event_source = skill_id.as_deref().is_some_and(|id| {
                                crate::calc_orchestrator::BuildEventKind::from_export(
                                    cur.source.as_deref(),
                                    id,
                                )
                                .is_some()
                            });
                            cur.gem_requirement_levels.push(own_level);
                            cur.gem_skills.push(crate::build::GemSkillRef {
                                enabled,
                                count: attr_value(&e, b"count")
                                    .and_then(|v| v.parse::<f64>().ok())
                                    .filter(|v| v.is_finite()),
                                enable_global_1: attr_value(&e, b"enableGlobal1")
                                    .map(|v| v == "true"),
                                enable_global_2: attr_value(&e, b"enableGlobal2")
                                    .map(|v| v == "true"),
                                skill_id: skill_id.unwrap_or_default(),
                                gem_level: level,
                                global_level_bonus: None,
                                quality,
                                stat_set_index,
                                stat_set_indexes: std::collections::BTreeMap::new(),
                                base_gem_id: if effect_pending || event_source {
                                    gem_id.clone()
                                } else {
                                    None
                                },
                                name_spec: if effect_pending { name_spec } else { None },
                                corrupted,
                                minion,
                                minion_skill,
                            });
                        }
                        if let Some(gem_id) = gem_id {
                            cur.gem_ids.push(gem_id);
                        }
                    }
                    "StatSetIndex"
                        if in_target_set
                            && let Some(cur) = current.as_mut()
                            && let Some(effect) = attr_value(&e, b"grantedEffect")
                            && let Some(idx) =
                                attr_value(&e, b"index").and_then(|v| v.parse::<u32>().ok())
                            && let Some(gem) = cur.gem_skills.last_mut() =>
                    {
                        // PoB2's newer statSet serialization (vendor SkillsTab.lua:375 reads /
                        // :508 writes): per-grantedEffect child elements
                        // `<StatSetIndex grantedEffect="X" index="N"/>`, while the Gem's
                        // `statSetIndex` attribute may be `"nil"` and `grantedEffect` can name
                        // an additional effect rather than `gem.skill_id` (e.g.
                        // `ShockburstRoundsAmmoPlayer` carrying `grantedEffect="ShockburstRoundsPlayer"`).
                        gem.stat_set_indexes.entry(effect.clone()).or_insert(idx);
                        if gem.skill_id == effect && gem.stat_set_index.is_none() {
                            gem.stat_set_index = Some(idx);
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::End(e)) => match element_name_end(&e).as_str() {
                "Skill" if in_target_set => {
                    if let Some(group) = current.take()
                        && (!group.gem_ids.is_empty() || !group.gem_skills.is_empty())
                    {
                        groups.push(group);
                        masks.push(allowed);
                    }
                }
                "SkillSet" if in_target_set => {
                    first_set_consumed = true;
                    in_target_set = false;
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(e) => return Err(XmlError::Parse(e.to_string())),
            _ => {}
        }
    }

    Ok((groups, masks))
}

pub(crate) fn skill_weapon_mask(e: &BytesStart<'_>) -> [bool; 3] {
    if attr_value(e, b"source").is_some_and(|source| source.starts_with("Item:"))
        && let Some((set, _)) = attr_value(e, b"slot").as_deref().and_then(weapon_slot)
    {
        return [1, 2, 3].map(|n| n == set);
    }
    let first = attr_bool_default_true(e, b"set1");
    let second = attr_bool_default_true(e, b"set2");
    let third = attr_value(e, b"set3").map_or(first && second, |v| v == "true");
    if !first && !second && !third {
        return [true; 3]; // Legacy unbound group.
    }
    [first, second, third]
}

/// Reads the target SkillSet id from `<Skills activeSkillSet>` (returns `None` when missing).
fn active_skill_set_id(xml: &str) -> Result<Option<String>, XmlError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) if element_name(&e) == "Skills" => {
                return Ok(attr_value(&e, b"activeSkillSet"));
            }
            Ok(Event::Eof) => return Ok(None),
            Err(e) => return Err(XmlError::Parse(e.to_string())),
            _ => {}
        }
    }
}

// quick-xml helpers

fn element_name(e: &BytesStart<'_>) -> String {
    e.name().as_ref().to_owned()
}

fn element_name_end(e: &quick_xml::events::BytesEnd<'_>) -> String {
    e.name().as_ref().to_owned()
}

pub(crate) fn attr_value(e: &BytesStart<'_>, key: &[u8]) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| a.key.as_ref().as_bytes() == key)
        .and_then(|a| {
            // Deliberately avoid normalized_value: whitespace normalization collapses
            // literal newlines into spaces, but PoB stores multi-line mod text in
            // attributes (<Input string="a\nb">), where the newline is a line separator.
            quick_xml::escape::unescape(&a.value)
                .ok()
                .map(|v| v.into_owned())
        })
}

/// quick-xml 0.38+ splits `&ref;` out of `Text` events into a separate `GeneralRef`
/// event; this restores the old `unescape` behavior: character references and
/// predefined entities decode into the text, unknown entities are kept verbatim
/// (rather than dropped — item text is parsed line by line, and dropping a character
/// would silently truncate a mod line).
fn append_general_ref(buf: &mut String, r: &BytesRef<'_>) {
    if let Ok(Some(ch)) = r.resolve_char_ref() {
        buf.push(ch);
        return;
    }
    match &**r {
        "amp" => buf.push('&'),
        "lt" => buf.push('<'),
        "gt" => buf.push('>'),
        "apos" => buf.push('\''),
        "quot" => buf.push('"'),
        name => {
            buf.push('&');
            buf.push_str(name);
            buf.push(';');
        }
    }
}

/// Boolean attribute: missing or anything other than `"true"` counts as `false`.
fn attr_bool(e: &BytesStart<'_>, key: &[u8]) -> bool {
    attr_value(e, key).as_deref() == Some("true")
}

/// Boolean attribute: missing counts as `true` (matching PoB's default-enabled `enabled`
/// semantics); only an explicit `"false"` turns it off.
fn attr_bool_default_true(e: &BytesStart<'_>, key: &[u8]) -> bool {
    attr_value(e, key).as_deref() != Some("false")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn third_set_skill_selects_its_own_items_and_nodes_in_both_import_views() {
        // Master at Arms can allocate a third set. The stored item set may
        // still point at an earlier pair when the selected skill uses it.
        let xml = r#"<PathOfBuilding2>
<Build level="80" className="Duelist" ascendClassName="Master at Arms" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes="10,20,30,40">
  <WeaponSet1 nodes="20"/><WeaponSet2 nodes="30"/><WeaponSet3 nodes="40"/>
</Spec></Tree>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill set1="false" set2="false" set3="true"><Gem skillId="WolfPouncePlayer" level="6"/></Skill>
  <Skill set1="true" set2="false" set3="false"><Gem skillId="BoneshatterPlayer" level="8"/></Skill>
  <Skill set1="false" set2="true" set3="false"><Gem skillId="IceShotPlayer" level="8"/></Skill>
</SkillSet></Skills>
<Items activeItemSet="1">
<Item id="1">Rarity: NORMAL
Wooden Club</Item>
<Item id="2">Rarity: NORMAL
Crude Bow</Item>
<Item id="3">Rarity: NORMAL
Changeling Talisman</Item>
<ItemSet id="1" weaponSet="1">
  <Slot name="Weapon 1" itemId="1"/><Slot name="Weapon 1 Swap" itemId="2"/>
  <Slot name="Weapon 1 Set 3" itemId="3"/>
</ItemSet></Items></PathOfBuilding2>"#;
        for held in [1, 2, 3] {
            let xml = xml.replace("weaponSet=\"1\"", &format!("weaponSet=\"{held}\""));
            let ImportedBuild { build, report } = import_build(&xml).unwrap();
            let raw = parse_raw_items_view(&xml).unwrap();
            assert_eq!(build.weapon_set, WeaponSet::Third);
            assert_eq!(
                build.items[&EquipmentSlot::Weapon1].base.to_string(),
                "Changeling Talisman"
            );
            assert_eq!(
                build.inactive_weapons[&WeaponSet::First][&EquipmentSlot::Weapon1]
                    .base
                    .to_string(),
                "Wooden Club"
            );
            assert_eq!(
                build.inactive_weapons[&WeaponSet::Second][&EquipmentSlot::Weapon1]
                    .base
                    .to_string(),
                "Crude Bow"
            );
            assert_eq!(build.tree.allocated_nodes, [NodeId(10), NodeId(40)]);
            assert_eq!(
                build.inactive_weapon_set_nodes[&WeaponSet::First],
                [NodeId(10), NodeId(20)]
            );
            assert_eq!(
                build.inactive_weapon_set_nodes[&WeaponSet::Second],
                [NodeId(10), NodeId(30)]
            );
            assert_eq!(raw.active_weapon_set, 3);
            assert!(raw.equipped[0].1.contains("Changeling Talisman"));
            assert!(raw.alternate_weapons[0].1.contains("Wooden Club"));
            assert!(raw.third_weapons[0].1.contains("Crude Bow"));
            assert_eq!(raw.weapon_set_nodes, [vec![20], vec![30], vec![40]]);
            assert_eq!(build.socket_groups[0].weapon_set, Some(3));
            assert_eq!(build.socket_groups[1].weapon_set, Some(1));
            assert_eq!(build.socket_groups[2].weapon_set, Some(2));
            assert!(build.socket_groups.iter().all(|g| g.enabled));
            assert!(report.unmodelled_slots.is_empty());

            // Switching across all three sets on Build preserves every weapon and passive set.
            let set1 = build.with_weapon_set(WeaponSet::First);
            assert_eq!(
                set1.items[&EquipmentSlot::Weapon1].base.to_string(),
                "Wooden Club"
            );
            assert_eq!(set1.tree.allocated_nodes, [NodeId(10), NodeId(20)]);
            let set2 = set1.with_weapon_set(WeaponSet::Second);
            assert_eq!(
                set2.items[&EquipmentSlot::Weapon1].base.to_string(),
                "Crude Bow"
            );
            assert_eq!(set2.tree.allocated_nodes, [NodeId(10), NodeId(30)]);
            let back3 = set2.with_weapon_set(WeaponSet::Third);
            assert_eq!(
                back3.items[&EquipmentSlot::Weapon1].base.to_string(),
                "Changeling Talisman"
            );
            assert_eq!(back3.tree.allocated_nodes, [NodeId(10), NodeId(40)]);
        }
    }

    #[test]
    fn numeric_weapon_set_selects_the_held_pair_for_shared_skills() {
        let xml = r#"<PathOfBuilding2><Build level="80" className="Ranger" mainSocketGroup="1"/>
<Skills><Skill><Gem skillId="FireballPlayer" level="20"/></Skill></Skills>
<Items><ItemSet id="1" weaponSet="2" useSecondWeaponSet="false"/></Items></PathOfBuilding2>"#;
        assert_eq!(parse_build(xml).unwrap().weapon_set, WeaponSet::Second);
        assert_eq!(parse_raw_items_view(xml).unwrap().active_weapon_set, 2);
    }

    const SAMPLE: &str = r#"<?xml version="1.0"?>
<PathOfBuilding2>
    <Build level="92" className="Ranger" ascendClassName="Deadeye" viewMode="TREE"/>
    <Tree activeSpec="1">
        <Spec nodes="100,200,300" treeVersion="1_0"/>
    </Tree>
    <Skills activeSkillSet="1">
        <SkillSet id="1">
            <Skill enabled="true" source="Item:2:Dragon Wand" slot="Weapon 1">
                <Gem gemId="Metadata/Items/Gem/Active" skillId="FireballPlayer" level="18" enabled="true"/>
                <Gem gemId="Metadata/Items/Gems/Support" enabled="true"/>
                <Gem gemId="Metadata/Items/Gems/Disabled" enabled="false"/>
            </Skill>
            <Skill enabled="false">
                <Gem gemId="Metadata/Items/Gem/Other" enabled="true"/>
            </Skill>
        </SkillSet>
    </Skills>
    <Items activeItemSet="1" useSecondWeaponSet="false">
        <Item id="1">
Rarity: RARE
Dragon Hold
Topaz Ring
Item Level: 80
Implicits: 1
+30% to Lightning Resistance
+50 to maximum Life
        </Item>
        <Item id="2">
Rarity: RARE
Plague Core
Siege Crossbow
Item Level: 81
Implicits: 0
Adds 47 to 86 Physical Damage
        </Item>
        <ItemSet useSecondWeaponSet="false" title="Default" id="1">
            <Slot name="Ring 1" itemId="1"/>
            <Slot name="Weapon 1" itemId="2"/>
            <Slot name="Ring 2" itemId="0"/>
            <Slot name="Charm 1" itemId="9"/>
        </ItemSet>
    </Items>
</PathOfBuilding2>"#;

    /// quick-xml 0.38+ splits entity references into GeneralRef events; pins down the
    /// text-collection path's restoration behavior for predefined entities / character
    /// references / unknown entities (dropping a character = silently truncating a mod line).
    #[test]
    fn text_collection_resolves_entity_references() {
        let xml = r#"<PathOfBuilding2>
    <Items activeItemSet="1">
        <Item id="1">
Rarity: UNIQUE
Fury &amp; Wrath
Item Level: 80
+1 to &#65; &unknown; marker
        </Item>
    </Items>
    <Notes>DPS &gt; EHP &amp; life</Notes>
</PathOfBuilding2>"#;
        let texts = parse_raw_item_texts(xml).expect("parse items");
        let item = &texts[&1];
        assert!(item.contains("Fury & Wrath"), "amp entity: {item}");
        assert!(
            item.contains("+1 to A &unknown; marker"),
            "char ref + unknown entity kept verbatim: {item}"
        );
        let notes = parse_notes(xml).expect("parse notes").expect("has notes");
        assert_eq!(notes, "DPS > EHP & life");
    }

    /// PoB uses literal newlines in attribute values to separate multi-line mod text
    /// (custom mods / timeless jewel lines); attribute decoding must preserve whitespace
    /// verbatim (standard XML attribute normalization collapses newlines into spaces,
    /// which would run mod lines together).
    #[test]
    fn attr_value_preserves_literal_newlines() {
        let mut reader = Reader::from_str("<X v=\"line one\nline two &amp; more\"/>");
        loop {
            match reader.read_event() {
                Ok(Event::Empty(e)) => {
                    assert_eq!(
                        attr_value(&e, b"v").as_deref(),
                        Some("line one\nline two & more")
                    );
                    return;
                }
                Ok(Event::Eof) => panic!("no element parsed"),
                _ => {}
            }
        }
    }

    #[test]
    fn socket_items_follow_active_spec_without_merging_loadouts() {
        let xml = r#"<Tree activeSpec="2">
          <Spec><Sockets><Socket nodeId="10" itemId="1"/></Sockets></Spec>
          <Spec><Sockets><Socket nodeId="10" itemId="2"/></Sockets></Spec>
          <Spec/>
        </Tree>"#;
        assert_eq!(
            parse_socket_node_items(xml).unwrap(),
            [SocketItem {
                node: 10,
                item: 2,
                timeless_choices: BTreeMap::new()
            }]
        );
        assert_eq!(
            parse_socket_node_items(&xml.replace("activeSpec=\"2\"", "activeSpec=\"1\"")).unwrap(),
            [SocketItem {
                node: 10,
                item: 1,
                timeless_choices: BTreeMap::new()
            }]
        );
        assert!(
            parse_socket_node_items(&xml.replace("activeSpec=\"2\"", "activeSpec=\"3\""))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn parses_full_build_identity() {
        let build = parse_build(SAMPLE).expect("parse");
        assert_eq!(build.character.level, 92);
        assert_eq!(build.character.class_name, "Ranger");
        assert_eq!(build.character.ascendancy_name, "Deadeye");
    }

    #[test]
    fn parses_active_spec_nodes() {
        let build = parse_build(SAMPLE).expect("parse");
        let nodes: Vec<u32> = build.tree.allocated_nodes.iter().map(|n| n.0).collect();
        assert_eq!(nodes, vec![100, 200, 300]);
    }

    /// Weapon-set-exclusive point filtering (PoB2 CalcSetup.lua:209-233/:791-792 +
    /// PassiveSpec.lua:104-144): with `useSecondWeaponSet=false`, WeaponSet2-exclusive
    /// points are inactive; WeaponSet1 and shared points are kept.
    #[test]
    fn weapon_set_nodes_filtered_by_active_set() {
        let xml = r#"<?xml version="1.0"?>
<PathOfBuilding2>
    <Build level="92" className="Ranger" ascendClassName="Deadeye" viewMode="TREE"/>
    <Tree activeSpec="1">
        <Spec nodes="100,200,300,400,500" treeVersion="1_0">
            <WeaponSet1 nodes="200"/>
            <WeaponSet2 nodes="400,500"/>
        </Spec>
    </Tree>
    <Items activeItemSet="1">
        <ItemSet useSecondWeaponSet="false" title="Default" id="1"/>
    </Items>
</PathOfBuilding2>"#;
        let build = parse_build(xml).expect("parse");
        let nodes: Vec<u32> = build.tree.allocated_nodes.iter().map(|n| n.0).collect();
        assert_eq!(nodes, vec![100, 200, 300]);
    }

    /// With `useSecondWeaponSet=true`, WeaponSet1-exclusive points are stripped instead.
    #[test]
    fn weapon_set_nodes_filtered_when_second_set_active() {
        let xml = r#"<?xml version="1.0"?>
<PathOfBuilding2>
    <Build level="92" className="Ranger" ascendClassName="Deadeye" viewMode="TREE"/>
    <Tree activeSpec="1">
        <Spec nodes="100,200,300,400,500" treeVersion="1_0">
            <WeaponSet1 nodes="200"/>
            <WeaponSet2 nodes="400,500"/>
        </Spec>
    </Tree>
    <Items activeItemSet="1">
        <ItemSet useSecondWeaponSet="true" title="Default" id="1"/>
    </Items>
</PathOfBuilding2>"#;
        let build = parse_build(xml).expect("parse");
        let nodes: Vec<u32> = build.tree.allocated_nodes.iter().map(|n| n.0).collect();
        assert_eq!(nodes, vec![100, 300, 400, 500]);
    }

    #[test]
    fn parses_attribute_overrides_from_active_spec() {
        let xml = r#"<?xml version="1.0"?>
<PathOfBuilding2>
    <Build level="92" className="Ranger" ascendClassName="Deadeye" viewMode="TREE"/>
    <Tree activeSpec="1">
        <Spec nodes="100,200,300" treeVersion="1_0">
            <Overrides>
                <AttributeOverride dexNodes="100,200" intNodes="300" strNodes=""/>
            </Overrides>
        </Spec>
    </Tree>
</PathOfBuilding2>"#;
        let build = parse_build(xml).expect("parse");
        let ov = &build.tree.attribute_overrides;
        assert_eq!(ov.get(&NodeId(100)), Some(&AttributeChoice::Dexterity));
        assert_eq!(ov.get(&NodeId(200)), Some(&AttributeChoice::Dexterity));
        assert_eq!(ov.get(&NodeId(300)), Some(&AttributeChoice::Intelligence));
        assert_eq!(ov.len(), 2 + 1);
    }

    #[test]
    fn attribute_overrides_default_empty_without_overrides_element() {
        let build = parse_build(SAMPLE).expect("parse");
        assert!(build.tree.attribute_overrides.is_empty());
    }

    #[test]
    fn quest_stat_rewards_default_to_claimed_when_absent() {
        // SAMPLE has no <Input name="quest…"> at all → every Stat-type reward is backfilled per defaultState=true.
        let build = parse_build(SAMPLE).expect("parse");
        let texts = &build.config.global_modifier_texts;
        assert!(texts.iter().any(|t| t == "+10% to Fire Resistance"));
        assert!(texts.iter().any(|t| t == "+20 to maximum Life"));
        assert!(texts.iter().any(|t| t == "5% increased maximum Life"));
    }

    #[test]
    fn quest_stat_reward_skipped_when_explicitly_unchecked() {
        let xml = r#"<?xml version="1.0"?>
<PathOfBuilding2>
    <Build level="92" className="Ranger" ascendClassName="Deadeye" viewMode="TREE"/>
    <Config>
        <Input name="questAct 3Jiquani's MachinariumBlackjaw" boolean="false"/>
        <Input name="questAct 4Halls Of The DeadNgamahu's Test" string="+5% to Fire Resistance"/>
    </Config>
</PathOfBuilding2>"#;
        let build = parse_build(xml).expect("parse");
        let texts = &build.config.global_modifier_texts;
        // An explicitly-declined check-type reward isn't injected; every other default entry is backfilled as usual.
        assert!(!texts.iter().any(|t| t == "+10% to Fire Resistance"));
        // An Options-type reward is injected per the selected string.
        assert!(texts.iter().any(|t| t == "+5% to Fire Resistance"));
        // Default entries not mentioned are still there.
        assert!(texts.iter().any(|t| t == "+10% to Cold Resistance"));
    }

    #[test]
    fn explicit_untyped_inputs_do_not_receive_omission_defaults() {
        let xml = r#"<PathOfBuilding2>
    <Build level="92" className="Ranger" ascendClassName="Deadeye" viewMode="TREE"/>
    <Config activeConfigSet="2">
        <ConfigSet id="1">
            <Input name="questAct 3Jiquani's MachinariumBlackjaw" boolean="false"/>
        </ConfigSet>
        <ConfigSet id="2">
            <Input name="questAct 1ClearfellBeira"/>
            <Input name="targetBrandedEnemy" number="invalid"/>
            <Input name="questAct 1Ogham ManorCandlemass" boolean="true" string="+1 to maximum Life"/>
        </ConfigSet>
    </Config>
</PathOfBuilding2>"#;
        let build = parse_build(xml).expect("parse");
        let config = &build.config;
        assert!(
            !config
                .raw_inputs
                .values
                .contains_key("questAct 1ClearfellBeira")
        );
        assert!(!config.conditions.contains_key("TargetingBrandedEnemy"));
        assert!(
            !config
                .global_modifier_texts
                .iter()
                .any(|text| text == "+10% to Cold Resistance")
        );
        assert!(
            !config
                .global_modifier_texts
                .iter()
                .any(|text| text == "+20 to maximum Life")
        );
        assert!(
            config
                .global_modifier_texts
                .iter()
                .any(|text| text == "+1 to maximum Life")
        );
        assert!(
            config
                .global_modifier_texts
                .iter()
                .any(|text| text == "+10% to Fire Resistance")
        );
    }

    #[test]
    fn a_quest_reward_left_untaken_adds_no_line() {
        let xml = r#"<?xml version="1.0"?>
<PathOfBuilding2>
    <Build level="92" className="Ranger" ascendClassName="Deadeye" viewMode="TREE"/>
    <Config>
        <Input name="questAct 3Venom CryptsVenom Draught" string="None"/>
        <Input name="questAct 2Valley of the TitansMedallion" string="30% increased Charm Charges Gained
	+1 Charm Slot"/>
    </Config>
</PathOfBuilding2>"#;
        let build = parse_build(xml).expect("parse");
        let texts = &build.config.global_modifier_texts;
        assert!(!texts.iter().any(|t| t == "None"), "{texts:?}");
        // An option with several rewards gives a line each.
        assert!(
            texts
                .iter()
                .any(|t| t == "30% increased Charm Charges Gained")
        );
        assert!(texts.iter().any(|t| t == "+1 Charm Slot"));
    }

    // Config resistancePenalty → CampaignProgress (19-G5 wiring)

    #[test]
    fn resistance_penalty_number_maps_to_campaign_progress() {
        let xml = r#"<?xml version="1.0"?>
<PathOfBuilding2>
    <Build level="40" className="Witch"/>
    <Config>
        <Input name="resistancePenalty" number="-10"/>
    </Config>
</PathOfBuilding2>"#;
        let build = parse_build(xml).expect("parse");
        assert_eq!(build.config.campaign_progress, Some(CampaignProgress::Act2));
    }

    #[test]
    fn resistance_penalty_omitted_leaves_progress_unset() {
        // SAMPLE has no resistancePenalty → None (calc side falls back to PoB2's default Endgame -60).
        let build = parse_build(SAMPLE).expect("parse");
        assert_eq!(build.config.campaign_progress, None);
    }

    #[test]
    fn resistance_penalty_unknown_value_falls_back_to_unset() {
        // A value outside PoB2's seven-tier table (which theoretically never happens) isn't force-mapped, and stays None.
        let xml = r#"<?xml version="1.0"?>
<PathOfBuilding2>
    <Build level="40" className="Witch"/>
    <Config>
        <Input name="resistancePenalty" number="-15"/>
    </Config>
</PathOfBuilding2>"#;
        let build = parse_build(xml).expect("parse");
        assert_eq!(build.config.campaign_progress, None);
    }

    // Config enemyIsBoss → EnemyTier (19-G3 wiring)

    #[test]
    fn enemy_is_boss_string_maps_to_enemy_tier() {
        for (raw, expected) in [
            ("None", EnemyTier::None),
            ("Boss", EnemyTier::Boss),
            ("Pinnacle", EnemyTier::Pinnacle),
            ("Uber", EnemyTier::Uber),
        ] {
            let xml = format!(
                r#"<?xml version="1.0"?>
<PathOfBuilding2>
    <Build level="90" className="Witch"/>
    <Config>
        <Input name="enemyIsBoss" string="{raw}"/>
    </Config>
</PathOfBuilding2>"#
            );
            let build = parse_build(&xml).expect("parse");
            assert_eq!(build.config.enemy_tier, Some(expected), "string={raw}");
        }
    }

    #[test]
    fn enemy_is_boss_omitted_or_unknown_leaves_tier_unset() {
        // SAMPLE has no enemyIsBoss → None (calc side falls back to the orchestrator option, default Pinnacle).
        let build = parse_build(SAMPLE).expect("parse");
        assert_eq!(build.config.enemy_tier, None);

        // A string outside the table isn't force-mapped (a Placeholder element likewise isn't read).
        let xml = r#"<?xml version="1.0"?>
<PathOfBuilding2>
    <Build level="90" className="Witch"/>
    <Config>
        <Input name="enemyIsBoss" string="SuperUber"/>
        <Placeholder name="enemyLevel" number="82"/>
    </Config>
</PathOfBuilding2>"#;
        let build = parse_build(xml).expect("parse");
        assert_eq!(build.config.enemy_tier, None);
        // `<Placeholder>` lands in raw_inputs.placeholders (not mixed into values — the
        // interpreter's activation semantics only recognize Input); enemyLevel's
        // consumer reads it as an "Input missing → Placeholder fallback" (vendor
        // ConfigTab.lua:872-877).
        assert!(!build.config.raw_inputs.values.contains_key("enemyLevel"));
        assert_eq!(
            build.config.raw_inputs.placeholders.get("enemyLevel"),
            Some(&pobr_rules::rules::config_interpreter::ConfigInputValue::Number(82.0))
        );
    }

    #[test]
    fn assigns_items_to_mapped_slots_only() {
        let build = parse_build(SAMPLE).expect("parse");
        // Ring 1 (item 1) and Weapon 1 (item 2) are mapped; Ring 2 (itemId 0) is an empty slot; Charm 1 is outside the enum.
        let slots: Vec<EquipmentSlot> =
            build.equipped_items().into_iter().map(|(s, _)| s).collect();
        assert!(slots.contains(&EquipmentSlot::Ring1));
        assert!(slots.contains(&EquipmentSlot::Weapon1));
        assert!(
            !slots.contains(&EquipmentSlot::Ring2),
            "an empty slot should not be assigned"
        );
        assert_eq!(
            slots.len(),
            2,
            "slots outside the enum, like Charm, are ignored"
        );
    }

    /// Flask/Charm slot round trip — only slots with `active="true"` enter
    /// `utility_slots` (slot name + item).
    #[test]
    fn utility_slots_keep_slot_names_for_active_flask_charm() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<PathOfBuilding2>
    <Build level="90" className="Ranger" ascendClassName="Pathfinder"/>
    <Items activeItemSet="1">
        <Item id="1">
Rarity: MAGIC
Sapphire Charm of Lightning
Implicits: 1
Used when you take Cold damage from a Hit
+15% to Lightning Resistance
        </Item>
        <Item id="2">
Rarity: MAGIC
Undiluted Ultimate Life Flask
Implicits: 0
69% increased Recovery rate
        </Item>
        <ItemSet id="1">
            <Slot name="Charm 1" itemId="1" active="true"/>
            <Slot name="Flask 1" itemId="2" active="true"/>
            <Slot name="Flask 2" itemId="2"/>
            <Slot name="Charm 2" itemId="0" active="true"/>
        </ItemSet>
    </Items>
</PathOfBuilding2>"#;
        let build = parse_build(xml).expect("parse");
        assert_eq!(build.inactive_utility_slots.len(), 1);
        assert_eq!(build.inactive_utility_slots[0].0, "Flask 2");
        let raw = parse_raw_items_view(xml).expect("raw utility view");
        assert_eq!(raw.flasks.len(), 2);
        assert_eq!(raw.inactive_flasks.len(), 1);
        assert_eq!(raw.inactive_flasks[0].0, "Flask 2");
        assert_eq!(raw.inactive_flasks[0].1, raw.flasks[1].1);
        let names: Vec<(String, String)> = build
            .utility_slots
            .iter()
            .map(|(slot, item)| (slot.clone(), item.base.to_string()))
            .collect();
        assert_eq!(
            names,
            vec![
                (
                    "Charm 1".to_string(),
                    "Sapphire Charm of Lightning".to_string()
                ),
                (
                    "Flask 1".to_string(),
                    "Undiluted Ultimate Life Flask".to_string()
                ),
            ],
            "only active, non-empty slots are included; inactive Flask 2 and empty Charm 2 are ignored"
        );
    }

    /// The arms and legs are a set of their own: imported by slot, not
    /// listed as slots the engine has no model for.
    #[test]
    fn limbs_are_imported_into_their_own_slots() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<PathOfBuilding2>
    <Build level="90" className="Ranger" ascendClassName="Pathfinder"/>
    <Items activeItemSet="1">
        <Item id="1">
Rarity: NORMAL
Combat Arm
Implicits: 1
6% increased Attack Speed
        </Item>
        <Item id="2">
Rarity: NORMAL
Evasive Leg
Implicits: 1
25% increased Evasion Rating
        </Item>
        <Item id="3">
Rarity: NORMAL
Iron Ring
        </Item>
        <ItemSet id="1">
            <Slot name="Arm 1" itemId="1"/>
            <Slot name="Leg 2" itemId="2"/>
            <Slot name="Arm 2" itemId="0"/>
            <Slot name="Graft 1" itemId="3"/>
        </ItemSet>
    </Items>
</PathOfBuilding2>"#;
        let ImportedBuild { build, report } = import_build(xml).expect("parse");
        let limbs: Vec<(LimbSlot, String, Vec<String>)> = build
            .limbs
            .iter()
            .map(|(slot, item)| (*slot, item.base.to_string(), item.implicit_texts.clone()))
            .collect();
        assert_eq!(
            limbs,
            vec![
                (
                    LimbSlot::Arm1,
                    "Combat Arm".to_string(),
                    vec!["6% increased Attack Speed".to_string()]
                ),
                (
                    LimbSlot::Leg2,
                    "Evasive Leg".to_string(),
                    vec!["25% increased Evasion Rating".to_string()]
                ),
            ],
            "the empty Arm 2 holds nothing"
        );
        assert!(build.equipped_items().is_empty());
        let unmodelled: Vec<&str> = report
            .unmodelled_slots
            .iter()
            .map(|slot| slot.slot.as_str())
            .collect();
        assert_eq!(
            unmodelled,
            ["Graft 1"],
            "only a slot with no model is listed"
        );

        let view = parse_raw_items_view(xml).expect("items view");
        let slots: Vec<&str> = view.limbs.iter().map(|(slot, _)| slot.as_str()).collect();
        assert_eq!(slots, ["arm1", "leg2"]);
        assert!(view.limbs[0].1.contains("Combat Arm"));
    }

    #[test]
    fn item_text_parsed_into_segments() {
        let build = parse_build(SAMPLE).expect("parse");
        let (_, ring) = build
            .equipped_items()
            .into_iter()
            .find(|(s, _)| *s == EquipmentSlot::Ring1)
            .expect("ring present");
        assert!(
            ring.modifier_texts
                .iter()
                .any(|t| t == "+50 to maximum Life"),
            "the ring's explicit mod should parse: {:?}",
            ring.modifier_texts
        );
        assert_eq!(ring.implicit_texts, vec!["+30% to Lightning Resistance"]);
    }

    #[test]
    fn parses_socket_groups_respecting_enabled() {
        let build = parse_build(SAMPLE).expect("parse");
        // Two Skills: the first is enabled (2 enabled gems, 1 disabled gem retained), the second is disabled.
        assert_eq!(build.socket_groups.len(), 2);
        let enabled: Vec<&SocketGroup> = build.enabled_socket_groups().collect();
        assert_eq!(enabled.len(), 1, "only the first Skill is enabled");
        assert_eq!(
            enabled[0].gem_ids,
            vec![
                "Metadata/Items/Gem/Active".to_string(),
                "Metadata/Items/Gems/Support".to_string(),
                "Metadata/Items/Gems/Disabled".to_string()
            ],
            "disabled gems remain editable"
        );
        // The first enabled gem's skillId + level is captured as the active skill (the key for resolving per-level parameters).
        assert_eq!(
            enabled[0].active_skill_id.as_deref(),
            Some("FireballPlayer")
        );
        assert_eq!(enabled[0].active_gem_level, Some(18));
        assert_eq!(
            enabled[0].source.as_deref(),
            Some("Item:2:Dragon Wand"),
            "the grant source must be preserved, for precise de-duplication of item-granted skill groups"
        );
        assert_eq!(enabled[0].slot.as_deref(), Some("Weapon 1"));
    }

    /// A corrupted gem's level includes its "+1 Level from Corruption". The
    /// attribute used to be ignored, so every such skill ran one level low.
    #[test]
    fn gem_level_includes_the_level_from_corruption() {
        let gem_level = |attributes: &str| {
            let xml = format!(
                r#"<?xml version="1.0"?>
<PathOfBuilding2><Build level="90" className="Ranger" ascendClassName="Deadeye"/>
<Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true">
<Gem skillId="IceShotPlayer" gemId="Metadata/Items/Gem/IceShot" enabled="true" {attributes}/>
</Skill></SkillSet></Skills></PathOfBuilding2>"#
            );
            let build = parse_build(&xml).expect("parse");
            let group = &build.socket_groups[0];
            assert_eq!(group.active_gem_level, Some(group.gem_skills[0].gem_level));
            group.gem_skills[0].gem_level
        };
        assert_eq!(gem_level(r#"level="20" corruptLevel="1""#), 21);
        assert_eq!(gem_level(r#"level="20" corruptLevel="-1""#), 19);
        assert_eq!(gem_level(r#"level="20" corruptLevel="0""#), 20);
        assert_eq!(gem_level(r#"level="20" corruptLevel="nil""#), 20);
        assert_eq!(gem_level(r#"level="20""#), 20);
        assert_eq!(gem_level(r#"level="1" corruptLevel="-1""#), 1);
    }

    /// T5.4: `<Gem statSetIndex>` parsing — a number → Some(n); PoB2's default
    /// serialized literal `"nil"` / missing → None (default primary set);
    /// `statSetIndexCalcs` is ignored.
    #[test]
    fn parses_gem_stat_set_index() {
        let xml = r#"<?xml version="1.0"?>
<PathOfBuilding2>
    <Build level="1" className="Witch"/>
    <Skills activeSkillSet="1">
        <SkillSet id="1">
            <Skill enabled="true">
                <Gem gemId="g1" skillId="IceNovaPlayer" level="20" statSetIndex="2" statSetIndexCalcs="3" enabled="true"/>
                <Gem gemId="g2" skillId="ArcPlayer" level="20" statSetIndex="nil" statSetIndexCalcs="nil" enabled="true"/>
                <Gem gemId="g3" skillId="SparkPlayer" level="20" enabled="true"/>
            </Skill>
        </SkillSet>
    </Skills>
</PathOfBuilding2>"#;
        let build = parse_build(xml).expect("parse");
        let gems = &build.socket_groups[0].gem_skills;
        assert_eq!(
            gems[0].stat_set_index,
            Some(2),
            "a numeric attribute parses as Some"
        );
        assert_eq!(
            gems[1].stat_set_index, None,
            "the literal nil normalizes to None"
        );
        assert_eq!(gems[2].stat_set_index, None, "a missing attribute is None");
    }

    #[test]
    fn parses_child_stat_set_index_for_secondary_granted_effect() {
        let xml = r#"<?xml version="1.0"?>
<PathOfBuilding2>
    <Build level="1" className="Mercenary"/>
    <Skills activeSkillSet="1">
        <SkillSet id="1">
            <Skill enabled="true">
                <Gem gemId="g1" skillId="ShockburstRoundsAmmoPlayer" level="20" statSetIndex="nil" enabled="true">
                    <StatSetIndex grantedEffect="ShockburstRoundsPlayer" index="2"/>
                </Gem>
            </Skill>
        </SkillSet>
    </Skills>
</PathOfBuilding2>"#;
        let build = parse_build(xml).expect("parse");
        let gem = &build.socket_groups[0].gem_skills[0];
        assert_eq!(gem.stat_set_index, None);
        assert_eq!(
            gem.stat_set_indexes.get("ShockburstRoundsPlayer").copied(),
            Some(2)
        );
        assert_eq!(
            gem.stat_set_index_for_exact("ShockburstRoundsPlayer"),
            Some(2)
        );
        assert_eq!(
            gem.stat_set_index_for_exact("ShockburstRoundsAmmoPlayer"),
            None
        );
    }

    #[test]
    fn poe1_root_rejected() {
        // PoE2-only: the PoE1 `PathOfBuilding` root is no longer accepted.
        let xml = r#"<PathOfBuilding><Build level="1" className="Witch"/></PathOfBuilding>"#;
        std::assert_matches!(parse_build(xml), Err(XmlError::NotPobRoot(_)));
    }

    #[test]
    fn rejects_non_pob_root() {
        std::assert_matches!(
            parse_build("<NotPoB><Build/></NotPoB>"),
            Err(XmlError::NotPobRoot(_))
        );
    }

    // Config defaultState import (finding 01-06)

    #[test]
    fn omitted_default_true_conditions_fill_to_true() {
        // Unconditional defaults apply at import. The companion default
        // waits for enabled skill resolution during calculation.
        let build = parse_build(SAMPLE).expect("parse");
        for (_, cond_var) in DEFAULT_TRUE_CONDITIONS {
            assert_eq!(
                build.config.conditions.get(*cond_var).copied(),
                if *cond_var == "CompanionInPresence" {
                    None
                } else {
                    Some(true)
                },
                "an omitted defaultState=true condition {cond_var} should be backfilled true"
            );
        }
    }

    #[test]
    fn explicit_false_overrides_default_true() {
        // XML explicitly gives inDemonForm=false → shouldn't be overridden by the default true.
        let xml = r#"<?xml version="1.0"?>
<PathOfBuilding2>
    <Build level="1" className="Witch"/>
    <Config>
        <Input name="inDemonForm" boolean="false"/>
        <Input name="conditionChampionIntimidate" boolean="false"/>
    </Config>
</PathOfBuilding2>"#;
        let build = parse_build(xml).expect("parse");
        assert_eq!(
            build.config.conditions.get("DemonForm").copied(),
            Some(false)
        );
        assert_eq!(
            build.config.conditions.get("ChampionIntimidate").copied(),
            Some(false)
        );
        // Ordinary defaults remain true, but companion Presence is resolved
        // later from the selected build's enabled companion skills.
        assert_eq!(
            build
                .config
                .conditions
                .get("TargetingBrandedEnemy")
                .copied(),
            Some(true)
        );
        assert!(!build.config.conditions.contains_key("CompanionInPresence"));
    }

    #[test]
    fn explicit_true_default_condition_maps_to_calc_var() {
        // Explicit targetBrandedEnemy=true → the calc-side condition name TargetingBrandedEnemy=true.
        let xml = r#"<?xml version="1.0"?>
<PathOfBuilding2>
    <Build level="1" className="Witch"/>
    <Config>
        <Input name="targetBrandedEnemy" boolean="true"/>
    </Config>
</PathOfBuilding2>"#;
        let build = parse_build(xml).expect("parse");
        assert_eq!(
            build
                .config
                .conditions
                .get("TargetingBrandedEnemy")
                .copied(),
            Some(true)
        );
    }

    #[test]
    fn ordinary_omitted_conditions_remain_unset() {
        // An ordinary condition without defaultState=true still doesn't enter the table when omitted (calc side falls back to false).
        let build = parse_build(SAMPLE).expect("parse");
        assert!(
            !build.config.conditions.contains_key("EnemyChilled"),
            "an ordinary condition should not be backfilled with a default when omitted"
        );
    }

    #[test]
    fn jewel_order_places_equipment_before_node_sorted_tree_jewels() {
        // Pool itemId order (1 -> node 54127, 2 -> equipment, 3 -> node 23788) differs
        // from passive node order. Direct import must match materialized requests:
        // equipment jewels first, then tree jewels sorted by ascending socket nodeId.
        let xml = r#"<?xml version="1.0"?>
<PathOfBuilding2>
    <Build level="90" className="Mercenary"/>
    <Tree activeSpec="1">
        <Spec nodes="15438,23788,54127">
            <Sockets>
                <Socket nodeId="54127" itemId="1"/>
                <Socket nodeId="23788" itemId="3"/>
                <Socket nodeId="15438" itemId="3"/>
                <Socket nodeId="46882" itemId="4"/>
                <Socket nodeId="2491" itemId="5"/>
            </Sockets>
        </Spec>
    </Tree>
    <Items activeItemSet="1">
        <Item id="1">Rarity: MAGIC
Late Socket Jewel
Ruby
Implicits: 0
+10 to maximum Life</Item>
        <Item id="2">Rarity: MAGIC
Equipment Socket Jewel
Ruby
Implicits: 0
+11 to maximum Life</Item>
        <Item id="3">Rarity: MAGIC
Early Socket Jewel
Ruby
Implicits: 0
+12 to maximum Life</Item>
        <Item id="4">Rarity: MAGIC
Unallocated Late Jewel
Ruby
Implicits: 0
+13 to maximum Life</Item>
        <Item id="5">Rarity: MAGIC
Unallocated Early Jewel
Ruby
Implicits: 0
+14 to maximum Life</Item>
        <ItemSet id="1">
            <Slot name="Belt Abyssal Socket 1" itemId="2"/>
        </ItemSet>
    </Items>
</PathOfBuilding2>"#;
        let build = parse_build(xml).expect("parse");
        let sockets: Vec<JewelSocket> = build.jewels.iter().map(|(s, _)| *s).collect();
        assert_eq!(
            sockets,
            vec![
                JewelSocket::Equipment,
                JewelSocket::Node(15438),
                JewelSocket::Node(23788),
                JewelSocket::Node(54127),
            ]
        );
        let granted_nodes: Vec<u32> = build
            .granted_socket_jewels
            .iter()
            .map(|(node, _, _)| *node)
            .collect();
        assert_eq!(granted_nodes, vec![2491, 46882]);
    }

    #[test]
    fn rejects_non_finite_floats_in_xml_inputs_counts_and_reference_stats() {
        let xml = r#"<PathOfBuilding2>
<Build level="80" className="Witch">
  <PlayerStat stat="Life" value="NaN"/>
  <PlayerStat stat="ChaosMaxHit" value="inf"/>
  <PlayerStat stat="EnergyShield" value="500"/>
</Build>
<Config activeConfigSet="1"><ConfigSet id="1">
  <Input name="multiplierPowerCharges" number="NaN"/>
  <Input name="multiplierRage" number="inf"/>
  <Input name="multiplierEnduranceCharges" number="3"/>
</ConfigSet></Config>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" groupCount="NaN">
    <Gem skillId="FireballPlayer" level="20" count="inf" enabled="true"/>
  </Skill>
</SkillSet></Skills>
</PathOfBuilding2>"#;
        let imported = import_build(xml).expect("parse");
        let raw = &imported.build.config.raw_inputs.values;
        assert!(!raw.contains_key("multiplierPowerCharges"));
        assert!(!raw.contains_key("multiplierRage"));
        assert_eq!(
            raw.get("multiplierEnduranceCharges"),
            Some(&ConfigInputValue::Number(3.0))
        );
        assert!(
            !imported
                .build
                .config
                .multipliers
                .contains_key("PowerCharges")
        );
        assert!(!imported.build.config.multipliers.contains_key("Rage"));
        assert_eq!(
            imported.build.config.multipliers.get("EnduranceCharges"),
            Some(&3.0)
        );
        assert_eq!(imported.build.socket_groups[0].group_count, None);
        assert_eq!(imported.build.socket_groups[0].gem_skills[0].count, None);
        assert!(!imported.report.reference_stats.contains_key("Life"));
        assert_eq!(
            imported.report.reference_stats.get("ChaosMaxHit"),
            Some(&f64::INFINITY)
        );
        assert_eq!(
            imported.report.reference_stats.get("EnergyShield"),
            Some(&500.0)
        );
    }

    #[test]
    fn parse_build_sets_reads_explicit_item_set_ids() {
        let xml = r#"<PathOfBuilding2><Items activeItemSet="5"><ItemSet id="2" title="Early"/><ItemSet id="5" title="Late"/></Items></PathOfBuilding2>"#;
        let sets = parse_build_sets(xml).expect("parse sets");
        let ids: Vec<(usize, &str)> = sets
            .items
            .iter()
            .map(|s| (s.id, s.title.as_str()))
            .collect();
        assert_eq!(ids, vec![(2, "Early"), (5, "Late")]);
    }

    #[test]
    fn empty_self_closing_first_skill_set_does_not_leak_second_set() {
        let xml = r#"<PathOfBuilding2>
<Build level="70" className="Witch"/>
<Skills>
  <SkillSet id="1"/>
  <SkillSet id="2"><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></SkillSet>
</Skills>
</PathOfBuilding2>"#;
        let build = parse_build(xml).expect("parse");
        assert!(
            build.socket_groups.is_empty(),
            "empty first SkillSet must not absorb SkillSet 2's groups: {:?}",
            build.socket_groups
        );
    }

    #[test]
    fn missing_active_config_set_id_falls_back_to_first_config_set() {
        let xml = r#"<PathOfBuilding2>
<Build level="70" className="Witch"/>
<Config activeConfigSet="99">
  <ConfigSet id="2"><Input name="conditionMoving" boolean="true"/></ConfigSet>
  <ConfigSet id="5"><Input name="conditionMoving" boolean="false"/></ConfigSet>
</Config>
</PathOfBuilding2>"#;
        let build = parse_build(xml).expect("parse");
        assert_eq!(
            build.config.raw_inputs.values.get("conditionMoving"),
            Some(&ConfigInputValue::Bool(true))
        );
    }

    #[test]
    fn extreme_corrupt_level_saturates_without_overflow_panic() {
        let xml = format!(
            r#"<PathOfBuilding2><Build level="70" className="Witch"/><Skills>
  <Skill enabled="true">
    <Gem skillId="FireballPlayer" level="20" corruptLevel="{}" enabled="true"/>
    <Gem skillId="SparkPlayer" level="20" corruptLevel="{}" enabled="true"/>
  </Skill>
</Skills></PathOfBuilding2>"#,
            i64::MAX,
            i64::MIN,
        );
        let build = parse_build(&xml).expect("parse");
        let gems = &build.socket_groups[0].gem_skills;
        assert_eq!(gems[0].gem_level, 20);
        assert_eq!(gems[1].gem_level, 1);
    }

    #[test]
    fn single_pass_reordered_sections_match_canonical_and_individual_parsers() {
        let build_sec = r#"<Build level="88" className="Ranger" ascendClassName="Deadeye" mainSocketGroup="1">
  <PlayerStat stat="Life" value="2345"/>
  <MinionStat stat="TotalDPS" value="999.5"/>
  <BeastCompanion id="Metadata/Monsters/Quadrilla/QuadrillaBossMinion1"/>
</Build>"#;
        let tree_sec = r#"<Tree activeSpec="1">
  <Spec nodes="10,20,30,40" treeVersion="1_0">
    <WeaponSet1 nodes="20"/>
    <WeaponSet2 nodes="30"/>
    <Overrides>
      <AttributeOverride dexNodes="10" intNodes="20"/>
      <VariantOverride nodeId="40" effectId="7"/>
    </Overrides>
    <Sockets>
      <Socket nodeId="40" itemId="3"/>
    </Sockets>
  </Spec>
</Tree>"#;
        let items_sec = r#"<Items activeItemSet="1">
  <Item id="1">Rarity: NORMAL
Wooden Club</Item>
  <Item id="2">Rarity: NORMAL
Crude Bow</Item>
  <Item id="3">Rarity: MAGIC
Test Jewel
Ruby
Implicits: 0
+12 to maximum Life</Item>
  <ItemSet id="1" weaponSet="1">
    <Slot name="Weapon 1" itemId="1"/>
    <Slot name="Weapon 1 Swap" itemId="2"/>
    <RuneSlot slotName="Helmet" runeName="Desert Rune"/>
  </ItemSet>
</Items>"#;
        let skills_sec = r#"<Skills activeSkillSet="1">
  <SkillSet id="1" mainSocketGroup="1">
    <Skill enabled="true" includeInFullDPS="true">
      <Gem skillId="FireballPlayer" level="20" enabled="true"/>
    </Skill>
  </SkillSet>
</Skills>"#;
        let config_sec = r#"<Config activeConfigSet="1">
  <ConfigSet id="1">
    <Input name="conditionMoving" boolean="true"/>
    <Input name="multiplierRage" number="15"/>
    <Placeholder name="enemyLevel" number="82"/>
    <CustomModifierBlock title="Test">25% increased Spell Damage</CustomModifierBlock>
  </ConfigSet>
</Config>"#;
        let party_sec = r#"<Party>
  <PoBRMember id="1" name="AuraBot" enabled="true">
    <ImportedBuffs name="Aura">Purity of Fire 20 0</ImportedBuffs>
  </PoBRMember>
</Party>"#;
        let notes_sec = "<Notes>Canonical build notes</Notes>";

        let canonical = format!(
            "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- leading comment -->\n<PathOfBuilding2 viewMode=\"CALCS\">\n{build_sec}\n{tree_sec}\n{items_sec}\n{skills_sec}\n{config_sec}\n{party_sec}\n{notes_sec}\n</PathOfBuilding2>\n<!-- trailing comment -->"
        );
        let reordered = format!(
            "<?xml version=\"1.0\"?>\n<PathOfBuilding2 viewMode=\"CALCS\">\n{notes_sec}\n{party_sec}\n{config_sec}\n{skills_sec}\n{items_sec}\n{tree_sec}\n{build_sec}\n</PathOfBuilding2>"
        );

        assert!(scan_top_level_sections(&canonical).is_some());
        assert!(scan_top_level_sections(&reordered).is_some());

        let canon = import_build_with_classes(&canonical, None, &[]).expect("canonical import");
        let reord = import_build_with_classes(&reordered, None, &[]).expect("reordered import");

        assert_eq!(reord.build.character, canon.build.character);
        assert_eq!(reord.build.view_mode, canon.build.view_mode);
        assert_eq!(reord.build.weapon_set, canon.build.weapon_set);
        assert_eq!(reord.build.main_socket_group, canon.build.main_socket_group);
        assert_eq!(
            reord.build.tree.allocated_nodes,
            canon.build.tree.allocated_nodes
        );
        assert_eq!(
            reord.build.tree.attribute_overrides,
            canon.build.tree.attribute_overrides
        );
        assert_eq!(
            reord.build.tree.variant_overrides,
            canon.build.tree.variant_overrides
        );
        assert_eq!(reord.build.tree_version, canon.build.tree_version);
        let item_summary = |item: &Item| {
            (
                item.base.to_string(),
                item.implicit_texts.clone(),
                item.modifier_texts.clone(),
                item.enchant_texts.clone(),
            )
        };
        let eq_items = |map: &HashMap<EquipmentSlot, Item>| -> BTreeMap<String, _> {
            map.iter()
                .map(|(slot, item)| (slot.id().to_string(), item_summary(item)))
                .collect()
        };
        assert_eq!(eq_items(&reord.build.items), eq_items(&canon.build.items));
        let eq_inactive =
            |map: &BTreeMap<WeaponSet, HashMap<EquipmentSlot, Item>>| -> BTreeMap<_, _> {
                map.iter()
                    .map(|(set, items)| (*set, eq_items(items)))
                    .collect()
            };
        assert_eq!(
            eq_inactive(&reord.build.inactive_weapons),
            eq_inactive(&canon.build.inactive_weapons)
        );
        assert_eq!(
            reord.build.inactive_weapon_set_nodes,
            canon.build.inactive_weapon_set_nodes
        );
        let eq_jewels = |jewels: &[(JewelSocket, Item)]| -> Vec<_> {
            jewels
                .iter()
                .map(|(sock, item)| (*sock, item_summary(item)))
                .collect()
        };
        assert_eq!(
            eq_jewels(&reord.build.jewels),
            eq_jewels(&canon.build.jewels)
        );
        assert_eq!(reord.build.tattoo_runes, canon.build.tattoo_runes);
        assert_eq!(reord.build.beast_companion, canon.build.beast_companion);
        assert_eq!(reord.build.socket_groups, canon.build.socket_groups);
        assert_eq!(reord.build.party, canon.build.party);
        assert_eq!(reord.build.config.raw_inputs, canon.build.config.raw_inputs);
        assert_eq!(reord.build.config.conditions, canon.build.config.conditions);
        assert_eq!(
            reord.build.config.multipliers,
            canon.build.config.multipliers
        );
        assert_eq!(
            reord.build.config.global_modifier_texts,
            canon.build.config.global_modifier_texts
        );
        assert_eq!(reord.report.reference_stats, canon.report.reference_stats);
        assert_eq!(
            reord.report.minion_reference_stats,
            canon.report.minion_reference_stats
        );

        // Parity with individual `parse_*` helpers on both section orderings.
        for doc in [&canonical, &reordered] {
            let header = parse_build_header(doc).expect("header");
            assert_eq!(header.identity, canon.build.character);
            assert_eq!(header.view_mode, canon.build.view_mode);
            assert_eq!(parse_config_inputs(doc), canon.build.config.raw_inputs);
            assert_eq!(parse_custom_modifier_blocks(doc).len(), 1);
            let overrides = parse_passive_overrides(doc).expect("overrides");
            assert_eq!(overrides.attributes, canon.build.tree.attribute_overrides);
            assert_eq!(overrides.variants, canon.build.tree.variant_overrides);
            assert_eq!(
                parse_active_tattoo_runes(doc).expect("runes"),
                canon.build.tattoo_runes
            );
            assert_eq!(
                parse_beast_companion(doc).expect("beast"),
                canon.build.beast_companion
            );
            assert_eq!(
                crate::party::parse_party(doc).expect("party"),
                canon.build.party
            );
            assert_eq!(
                parse_notes(doc).expect("notes").as_deref(),
                Some("Canonical build notes")
            );
            let raw = parse_raw_items_view(doc).expect("raw items view");
            assert_eq!(raw.equipped.len(), 1);
            assert_eq!(raw.alternate_weapons.len(), 1);
            assert_eq!(raw.socket_jewels.len(), 1);
        }
    }

    #[test]
    fn single_pass_handles_missing_empty_and_self_closing_sections() {
        for xml in [
            r#"<PathOfBuilding2 viewMode="TREE"/>"#,
            r#"<PathOfBuilding2><Build level="70" className="Witch"/></PathOfBuilding2>"#,
            r#"<PathOfBuilding2><Build level="70" className="Witch"/><Tree/><Items/><Skills/><Config/><Party/><Notes/></PathOfBuilding2>"#,
            r#"<PathOfBuilding2><Build level="70" className="Witch"></Build><Tree></Tree><Items></Items><Skills></Skills><Config></Config><Party></Party><Notes></Notes></PathOfBuilding2>"#,
        ] {
            assert!(
                scan_top_level_sections(xml).is_some(),
                "expected single-pass scan to succeed for: {xml}"
            );
            let imported = import_build_with_classes(xml, None, &[]).expect("import succeeds");
            assert_eq!(imported.build.weapon_set, WeaponSet::First);
            assert!(imported.build.items.is_empty());
            assert!(imported.build.socket_groups.is_empty());
            assert!(imported.build.tree.allocated_nodes.is_empty());
            assert!(imported.build.party.members.is_empty());
            // Omitted config defaults must still apply when `<Config>` is missing or empty.
            assert_eq!(
                imported.build.config.conditions.get("DemonForm").copied(),
                Some(true)
            );
        }
    }

    #[test]
    fn single_pass_ignores_fake_sections_inside_notes_and_comments() {
        let xml = r#"<PathOfBuilding2>
<!-- <Build level="99" className="Fake"/><Items activeItemSet="9"><Item id="9">Rarity: NORMAL
Comment Ring</Item><ItemSet id="9"><Slot name="Ring 1" itemId="9"/></ItemSet></Items> -->
<Notes>
  &lt;Items activeItemSet="8"&gt;&lt;Item id="8"&gt;Rarity: NORMAL
Escaped Ring&lt;/Item&gt;&lt;/Items&gt;
  <![CDATA[<Config><Input name="conditionMoving" boolean="true"/></Config><Items activeItemSet="7"><Item id="7">Rarity: NORMAL
CData Ring</Item><ItemSet id="7"><Slot name="Ring 1" itemId="7"/></ItemSet></Items>]]>
  <Items activeItemSet="6">
    <Item id="6">Rarity: NORMAL
Nested Note Ring</Item>
    <ItemSet id="6"><Slot name="Ring 1" itemId="6"/></ItemSet>
  </Items>
  <Config><Input name="conditionMoving" boolean="true"/></Config>
  <Build level="99" className="NoteFake"/>
</Notes>
<Build level="85" className="Ranger">
  <PlayerStat stat="Life" value="1500"/>
</Build>
<Items activeItemSet="1">
  <Item id="1">Rarity: NORMAL
Real Iron Ring</Item>
  <ItemSet id="1"><Slot name="Ring 1" itemId="1"/></ItemSet>
</Items>
<Config activeConfigSet="1">
  <ConfigSet id="1">
    <Input name="conditionMoving" boolean="false"/>
  </ConfigSet>
</Config>
</PathOfBuilding2>"#;

        assert!(scan_top_level_sections(xml).is_some());
        let imported = import_build_with_classes(xml, None, &[]).expect("import succeeds");
        assert_eq!(imported.build.character.level, 85);
        assert_eq!(imported.build.character.class_name, "Ranger");
        assert_eq!(
            imported.build.items[&EquipmentSlot::Ring1].base.to_string(),
            "Real Iron Ring"
        );
        assert_eq!(
            imported
                .build
                .config
                .raw_inputs
                .values
                .get("conditionMoving"),
            Some(&ConfigInputValue::Bool(false))
        );
        assert_eq!(imported.report.reference_stats.get("Life"), Some(&1500.0));
    }

    #[test]
    fn single_pass_handles_repeated_sections_and_unclosed_root_fallback() {
        let repeated = r#"<PathOfBuilding2>
<Build level="80" className="Witch"><PlayerStat stat="Life" value="1100"/></Build>
<Build level="50"><PlayerStat stat="Mana" value="400"/></Build>
<Items activeItemSet="1">
  <Item id="1">Rarity: NORMAL
Iron Ring</Item>
</Items>
<Items activeItemSet="1">
  <ItemSet id="1"><Slot name="Ring 1" itemId="1"/></ItemSet>
</Items>
</PathOfBuilding2>"#;
        assert!(scan_top_level_sections(repeated).is_some());
        let imported = import_build_with_classes(repeated, None, &[]).expect("repeated sections");
        assert_eq!(imported.build.character.level, 80);
        assert_eq!(imported.build.character.class_name, "Witch");
        assert_eq!(imported.report.reference_stats.get("Life"), Some(&1100.0));
        assert_eq!(imported.report.reference_stats.get("Mana"), Some(&400.0));
        assert_eq!(
            imported.build.items[&EquipmentSlot::Ring1].base.to_string(),
            "Iron Ring"
        );

        // Missing closing `</PathOfBuilding2>` falls back cleanly to whole-document scanning.
        let unclosed = r#"<PathOfBuilding2>
<Build level="72" className="Witch"/>
<Config><Input name="conditionMoving" boolean="true"/></Config>"#;
        assert!(scan_top_level_sections(unclosed).is_none());
        let fallback = import_build_with_classes(unclosed, None, &[]).expect("fallback import");
        assert_eq!(fallback.build.character.level, 72);
        assert_eq!(
            fallback
                .build
                .config
                .raw_inputs
                .values
                .get("conditionMoving"),
            Some(&ConfigInputValue::Bool(true))
        );
    }
}
