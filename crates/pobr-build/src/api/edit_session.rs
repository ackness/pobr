//! Stateful incremental build edit session shared across `pobr-wasm` and `pobr-cli`.

use std::collections::{BTreeMap, HashMap};

use pobr_data::item::{EquipmentSlot, Item};
use pobr_data::passive_tree::NodeId;
use pobr_gamedata::GameData;
use pobr_rules::ingest::item_text::ItemTextError;
use serde::Deserialize;
use serde_json::Value;

use super::ApiError;
use super::calculate::calculate_retained_build;
use super::request::{
    BuildOverrideIssues, CalculateBuildRequest, EquipmentEntry, SlotIssue, SocketGroupInput,
    apply_build_overrides_with_parser, config_overrides, equipment_slot,
    import_build_from_request_with_classes, json_to_config_value, parse_attribute_choice,
    parse_equipment_with_parser, socket_group_from_input,
};
use crate::build_session::{
    BuildBaseline, BuildPatch, BuildSession, EquipmentTarget, TreeJewelRecord,
};
use crate::{Build, BuildData, WeaponSet, radius_jewel_from_text};

/// Deserialize a present field as `Some(None)` for null and `Some(Some(v))` for
/// a value; combined with `#[serde(default)]`, an absent field stays `None`
/// (unchanged), which plain `Option<Option<T>>` cannot express.
fn tri_state<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Some(Option::<T>::deserialize(deserializer)?))
}

/// The parse outcome of one equipment row, retained so a later wholesale edit
/// can reuse it when the row's text is unchanged: no item text is parsed again,
/// and a row that failed keeps its exact diagnostic.
#[derive(Clone)]
enum RetainedOutcome {
    Parsed(Box<Item>),
    Failed(String),
}

impl RetainedOutcome {
    fn reuse(&self, slot: EquipmentSlot) -> (Option<Item>, EquipmentEntry) {
        match self {
            Self::Parsed(item) => (Some((**item).clone()), EquipmentEntry { slot, issue: None }),
            Self::Failed(message) => (
                None,
                EquipmentEntry {
                    slot,
                    issue: Some(SlotIssue {
                        slot: slot.id().to_owned(),
                        message: message.clone(),
                    }),
                },
            ),
        }
    }

    fn of(item: &Option<Item>, entry: &EquipmentEntry) -> Self {
        match (item, &entry.issue) {
            (Some(item), None) => Self::Parsed(Box::new(item.clone())),
            (_, Some(issue)) => Self::Failed(issue.message.clone()),
            // `parse_equipment_with_parser` always produces an item or an issue;
            // if a row ever ends up with neither, reuse must not invent gear.
            (None, None) => Self::Failed("item text did not parse".to_owned()),
        }
    }
}

/// `(target, slot) -> (raw text, outcome)` for every equipment row the
/// session currently carries. Wholesale edits look rows up here before parsing.
type RetainedEquipment = HashMap<(EquipmentTarget, EquipmentSlot), (String, RetainedOutcome)>;

/// The parsed rows, diagnostic entries and replacement retention of one
/// wholesale equipment section.
type EquipmentSection = (
    Vec<(EquipmentSlot, Option<Item>)>,
    Vec<EquipmentEntry>,
    RetainedEquipment,
);

/// One utility row as the session carries it, in input order. Flask text is
/// never re-parsed; a selection toggle only re-partitions already-parsed items.
#[derive(Clone)]
struct RetainedFlask {
    slot: String,
    item: Option<Item>,
}

/// Retained build edit session holding the materialized [`BuildSession`],
/// calculation options, and per-slot parse retention.
pub struct EditSession {
    revision: u32,
    build: BuildSession,
    request: CalculateBuildRequest,
    imported_issues: Vec<SlotIssue>,
    override_issues: BuildOverrideIssues,
    equipment: RetainedEquipment,
    /// `Some` when the session carries an explicit flask list (materialized
    /// editor requests always do); selection toggles reuse these records.
    flasks: Option<Vec<RetainedFlask>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct PatchSlotItem {
    pub slot: String,
    /// Omitted (or null) reuses the retained text and outcome of this slot;
    /// present text parses only when it differs from what the session retains.
    #[serde(default)]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub text: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct FlaskActiveEntry {
    pub slot: String,
    pub active: bool,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-rs",
    ts(rename = "BuildPatch", tag = "op", rename_all = "snake_case")
)]
pub enum BuildPatchInput {
    /// Several edits committed atomically: one calculation, one rollback.
    Compound { patches: Vec<BuildPatchInput> },
    // `Value` requires the field to be present; explicit null removes the override.
    ConfigInput {
        key: String,
        #[cfg_attr(
            feature = "ts-rs",
            ts(as = "Option<pobr_data::build_config::ConfigInputJson>")
        )]
        value: Value,
    },
    EquipmentSlot {
        target: EquipmentTarget,
        slot: String,
        #[cfg_attr(feature = "ts-rs", ts(type = "string | null"))]
        text: Value,
        // Request order is observable in item_errors. Omitted on removal.
        #[cfg_attr(feature = "ts-rs", ts(optional))]
        index: Option<usize>,
    },
    /// Multi-slot equipment edit, optionally with the weapon-set swap and the
    /// passive allocation it implies. Every present list is wholesale.
    Equipment {
        #[cfg_attr(feature = "ts-rs", ts(optional))]
        items: Option<Vec<PatchSlotItem>>,
        #[cfg_attr(feature = "ts-rs", ts(optional))]
        alternate_items: Option<Vec<PatchSlotItem>>,
        #[cfg_attr(feature = "ts-rs", ts(optional))]
        third_items: Option<Vec<PatchSlotItem>>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "1 | 2 | 3"))]
        active: Option<u8>,
        #[cfg_attr(feature = "ts-rs", ts(optional))]
        exclusive_nodes: Option<[Vec<u32>; 2]>,
        #[cfg_attr(feature = "ts-rs", ts(optional))]
        third_exclusive_nodes: Option<Vec<u32>>,
        #[cfg_attr(feature = "ts-rs", ts(optional))]
        allocated_nodes: Option<Vec<u32>>,
        #[cfg_attr(feature = "ts-rs", ts(optional))]
        attribute_choices: Option<BTreeMap<String, String>>,
    },
    /// Passive-tree edit: allocated nodes and/or attribute small-node choices.
    Tree {
        #[cfg_attr(feature = "ts-rs", ts(optional))]
        allocated_nodes: Option<Vec<u32>>,
        #[cfg_attr(feature = "ts-rs", ts(optional))]
        attribute_choices: Option<BTreeMap<String, String>>,
    },
    /// Skill edit. `main_socket_group` is 0-based; explicit null restores the
    /// imported build's own selection. `full_dps` retoggles the roll-up.
    Skills {
        #[cfg_attr(feature = "ts-rs", ts(optional))]
        socket_groups: Option<Vec<SocketGroupInput>>,
        #[serde(default, deserialize_with = "tri_state")]
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "number | null"))]
        main_socket_group: Option<Option<usize>>,
        #[cfg_attr(feature = "ts-rs", ts(optional))]
        full_dps: Option<bool>,
    },
    /// Partial character identity. Omitted fields stay unchanged; explicit null
    /// restores the imported baseline value.
    Character {
        #[serde(default, deserialize_with = "tri_state")]
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "number | null"))]
        level: Option<Option<u32>>,
        #[serde(default, deserialize_with = "tri_state")]
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "string | null"))]
        class_name: Option<Option<String>>,
        #[serde(default, deserialize_with = "tri_state")]
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "string | null"))]
        ascendancy_name: Option<Option<String>>,
    },
    /// `null` restores the imported inputs; an array wholesale replaces them.
    CustomModifierBlocks {
        #[cfg_attr(
            feature = "ts-rs",
            ts(as = "Option<Vec<pobr_data::build_config::CustomModifierBlock>>")
        )]
        blocks: Value,
    },
    /// Calculation options. Explicit null resets a field to the default (`None`).
    CalcOptions {
        #[serde(default, deserialize_with = "tri_state")]
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "boolean | null"))]
        mode_effective: Option<Option<bool>>,
        #[serde(default, deserialize_with = "tri_state")]
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "string | null"))]
        enemy_tier: Option<Option<String>>,
    },
    /// Re-select already-parsed utility slots. Wholesale: slots missing from
    /// the list are unequipped; every listed slot must still carry its item.
    FlaskActive { slots: Vec<FlaskActiveEntry> },
}

// The production path embeds already-serialized calculation JSON. ts-rs
// describes the envelope without parsing or re-serializing that response.
#[cfg(feature = "ts-rs")]
#[derive(ts_rs::TS)]
#[allow(dead_code)]
pub struct BuildSessionResponse {
    revision: u32,
    response: super::calculate::CalculateBuildResponse<'static>,
}

/// Pair every tree-jewel input with its already-parsed item, in input order.
/// Order matters: re-partitioning after a tree edit must reproduce the full
/// override path exactly, and that path appends active jewels in input order.
fn extract_tree_jewels(
    build: &Build,
    request: &CalculateBuildRequest,
    localize: impl Fn(&str) -> String + Copy,
) -> Vec<TreeJewelRecord> {
    let mut records = Vec::new();
    if let Some(jewels) = &request.jewels {
        for jewel in jewels {
            let active = build
                .jewels
                .iter()
                .find(|(socket, _)| *socket == crate::build::JewelSocket::Node(jewel.socket_node));
            let granted = build
                .granted_socket_jewels
                .iter()
                .find(|(node, _, _)| *node == jewel.socket_node);
            let item = active
                .map(|(_, item)| item)
                .or(granted.map(|(_, item, _)| item));
            let Some(item) = item else {
                // The text failed to parse; the override path dropped it and
                // recorded the diagnostic, so there is nothing to re-partition.
                continue;
            };
            let text = localize(&jewel.text);
            let mut radius = radius_jewel_from_text(jewel.socket_node, &text);
            if let Some(radius) = &mut radius {
                radius.timeless_choices.clone_from(&jewel.timeless_choices);
            }
            records.push(TreeJewelRecord {
                socket_node: jewel.socket_node,
                item: item.clone(),
                radius,
            });
        }
        return records;
    }
    // Imported tree jewels (no override): the exact input order is lost inside
    // the import, so active sockets are reconstructed first and granted sockets
    // after. Re-partitioning is exact while no socket's activation flips; the
    // editor rebases instead of relying on this order when one does.
    for (socket, item) in &build.jewels {
        if let crate::build::JewelSocket::Node(node) = socket {
            let radius = build
                .radius_jewels
                .iter()
                .find(|radius| radius.socket_node == *node)
                .cloned();
            records.push(TreeJewelRecord {
                socket_node: *node,
                item: item.clone(),
                radius,
            });
        }
    }
    for (node, item, radius) in &build.granted_socket_jewels {
        records.push(TreeJewelRecord {
            socket_node: *node,
            item: item.clone(),
            radius: radius.clone(),
        });
    }
    records
}

fn parse_choices(
    choices: &BTreeMap<String, String>,
) -> Result<Vec<(NodeId, pobr_data::passive_tree::AttributeChoice)>, ApiError> {
    choices
        .iter()
        .map(|(node, choice)| {
            let node = node
                .parse::<u32>()
                .map_err(|_| ApiError::bad_request(format!("invalid attribute node: {node}")))?;
            Ok((
                NodeId(node),
                parse_attribute_choice(choice).map_err(ApiError::bad_request)?,
            ))
        })
        .collect()
}

/// Parse one wholesale equipment section, reusing the retained outcome of any
/// row whose text is unchanged (or omitted). Returns the parsed rows for the
/// build mutation, the diagnostic entries in request order, and the section's
/// replacement retention.
fn parse_equipment_rows(
    rows: &[PatchSlotItem],
    target: EquipmentTarget,
    retained: &RetainedEquipment,
    localize: impl Fn(&str) -> String + Copy,
    parse_item: impl Fn(&str) -> Result<Item, ItemTextError> + Copy,
) -> Result<EquipmentSection, ApiError> {
    let mut parsed = Vec::with_capacity(rows.len());
    let mut entries = Vec::with_capacity(rows.len());
    let mut retention = RetainedEquipment::with_capacity(rows.len());
    for row in rows {
        let slot = equipment_slot(&row.slot, target)?;
        let reuse = retained
            .get(&(target, slot))
            .filter(|(text, _)| row.text.as_deref() == Some(text.as_str()) || row.text.is_none());
        let (item, entry, text, outcome) = if let Some((text, outcome)) = reuse {
            let (item, entry) = outcome.reuse(slot);
            (item, entry, text.clone(), outcome.clone())
        } else {
            let Some(text) = row.text.clone() else {
                return Err(ApiError::bad_request(
                    "equipment row without text has no retained item",
                ));
            };
            let (item, entry) = parse_equipment_with_parser(slot, &text, localize, parse_item);
            let outcome = RetainedOutcome::of(&item, &entry);
            (item, entry, text, outcome)
        };
        entries.push(entry);
        parsed.push((slot, item));
        retention.insert((target, slot), (text, outcome));
    }
    Ok((parsed, entries, retention))
}

impl EditSession {
    /// Revision token of the currently committed session state.
    pub fn revision(&self) -> u32 {
        self.revision
    }

    /// Parse the initial request, calculate it once, and return the retained
    /// session plus `(revision, calculation_json)`.
    #[allow(clippy::too_many_arguments)]
    pub fn start<G>(
        request_json: &str,
        data: &BuildData,
        get_game: impl FnOnce() -> Result<G, ApiError>,
        engine_version: &str,
        localize: impl Fn(&str) -> String + Copy,
        parse_item: impl Fn(&str) -> Result<Item, ItemTextError> + Copy,
        next_revision: impl FnOnce() -> Result<u32, ApiError>,
    ) -> Result<(Self, u32, String), ApiError>
    where
        G: std::ops::Deref<Target = GameData>,
    {
        let mut request: CalculateBuildRequest = serde_json::from_slice(request_json.as_bytes())
            .map_err(|e| ApiError::bad_request(format!("invalid request json: {e}")))?;
        let (mut build, imported_issues) =
            import_build_from_request_with_classes(&request, &data.passive_classes)?;
        let baseline = BuildBaseline {
            character: build.character.clone(),
            main_socket_group: build.main_socket_group,
            allocation_drives_other_set_nodes: !request.pob_code.trim().is_empty(),
        };
        let weapon_swap = request.weapon_swap.as_ref().map(|swap| {
            (
                WeaponSet::from_number(swap.active).unwrap_or_default(),
                swap.all_exclusive_nodes(),
            )
        });
        let override_issues =
            apply_build_overrides_with_parser(&mut build, &request, data, localize, parse_item)?;
        let tree_jewels = extract_tree_jewels(&build, &request, localize);

        let mut equipment = RetainedEquipment::new();
        if let (Some(rows), Some(entries)) = (&request.items, &override_issues.items) {
            for (row, entry) in rows.iter().zip(entries) {
                if let Ok(slot) = equipment_slot(&row.slot, EquipmentTarget::Active) {
                    let item = build.items.get(&slot).cloned();
                    equipment.insert(
                        (EquipmentTarget::Active, slot),
                        (row.text.clone(), RetainedOutcome::of(&item, entry)),
                    );
                }
            }
        }
        let [alt_set, third_set] = build.weapon_set.others();
        if let (Some(swap), Some(entries)) =
            (&request.weapon_swap, &override_issues.alternate_items)
        {
            for (row, entry) in swap.alternate_items.iter().zip(entries) {
                if let Ok(slot) = equipment_slot(&row.slot, EquipmentTarget::Alternate) {
                    let item = build
                        .inactive_weapons
                        .get(&alt_set)
                        .and_then(|weapons| weapons.get(&slot))
                        .cloned();
                    equipment.insert(
                        (EquipmentTarget::Alternate, slot),
                        (row.text.clone(), RetainedOutcome::of(&item, entry)),
                    );
                }
            }
        }
        if let (Some(swap), Some(entries)) = (&request.weapon_swap, &override_issues.third_items)
            && let Some(rows) = &swap.third_items
        {
            for (row, entry) in rows.iter().zip(entries) {
                if let Ok(slot) = equipment_slot(&row.slot, EquipmentTarget::Third) {
                    let item = build
                        .inactive_weapons
                        .get(&third_set)
                        .and_then(|weapons| weapons.get(&slot))
                        .cloned();
                    equipment.insert(
                        (EquipmentTarget::Third, slot),
                        (row.text.clone(), RetainedOutcome::of(&item, entry)),
                    );
                }
            }
        }
        let flasks = request.flasks.as_ref().map(|rows| {
            rows.iter()
                .map(|row| {
                    let item = build
                        .utility_slots
                        .iter()
                        .chain(&build.inactive_utility_slots)
                        .find(|(slot, _)| slot == &row.slot)
                        .map(|(_, item)| item.clone());
                    RetainedFlask {
                        slot: row.slot.clone(),
                        item,
                    }
                })
                .collect()
        });

        let build = BuildSession::new(
            build,
            config_overrides(&request)?,
            baseline,
            weapon_swap,
            tree_jewels,
            localize,
        );
        let item_errors = override_issues.with_imported(imported_issues.clone());
        let response = calculate_retained_build(
            build.build(),
            data,
            get_game,
            &request,
            &item_errors,
            engine_version,
            localize,
        )?;
        // Keep only calculation/presentation options; the materialized build owns the
        // inputs. `socket_groups` stays retained regardless of `full_dps` so a later
        // toggle zips the same inputs the one-shot path would read.
        request = CalculateBuildRequest {
            breakdowns: request.breakdowns,
            breakdown_actor: request.breakdown_actor,
            include_descriptors: request.include_descriptors,
            config_context: request.config_context,
            full_dps: request.full_dps,
            socket_groups: request.socket_groups.take(),
            mode_effective: request.mode_effective,
            enemy_tier: request.enemy_tier,
            extra_modifiers: request.extra_modifiers,
            ..Default::default()
        };
        let revision = next_revision()?;
        let session = Self {
            revision,
            build,
            request,
            imported_issues,
            override_issues,
            equipment,
            flasks,
        };
        Ok((session, revision, response))
    }

    /// Apply a single [`BuildPatchInput`] atomically, rolling back build state,
    /// overrides, and request options on any calculation error.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_patch<G>(
        &mut self,
        input: BuildPatchInput,
        data: &BuildData,
        get_game: impl FnOnce() -> Result<G, ApiError>,
        engine_version: &str,
        localize: impl Fn(&str) -> String + Copy,
        parse_item: impl Fn(&str) -> Result<Item, ItemTextError> + Copy,
        next_revision: impl FnOnce() -> Result<u32, ApiError>,
    ) -> Result<(u32, String), ApiError>
    where
        G: std::ops::Deref<Target = GameData>,
    {
        // The calculation reads request fields the patch mutates in place;
        // restore them all if it fails. The build session rolls itself back.
        let request_snapshot = self.request.clone();

        // Phase 1: prepare the build mutation and everything the commit needs,
        // without touching session state. Parsing happens here, exactly once per
        // row whose text changed.
        let mut new_issues: Option<BuildOverrideIssues> = None;
        let mut new_equipment: Option<RetainedEquipment> = None;
        let mut new_flasks: Option<Vec<RetainedFlask>> = None;
        let patch = match prepare(
            input,
            self,
            data,
            localize,
            parse_item,
            &mut new_issues,
            &mut new_equipment,
            &mut new_flasks,
        ) {
            Ok(patch) => patch,
            Err(error) => {
                self.request = request_snapshot;
                return Err(error);
            }
        };

        // Phase 2: calculate. A failure restores the request fields and the
        // build session's own rollback restores everything the mutation touched.
        let next = match next_revision() {
            Ok(next) => next,
            Err(error) => {
                self.request = request_snapshot;
                return Err(error);
            }
        };
        let errors = new_issues
            .as_ref()
            .unwrap_or(&self.override_issues)
            .with_imported(self.imported_issues.clone());
        let result = self.build.apply_patch(patch, localize, |build| {
            calculate_retained_build(
                build,
                data,
                get_game,
                &self.request,
                &errors,
                engine_version,
                localize,
            )
        });
        let response = match result {
            Ok(response) => response,
            Err(error) => {
                self.request = request_snapshot;
                return Err(error);
            }
        };
        // Phase 3: commit. The calculation rendered the mutated state, so the
        // diagnostics, retentions and request inputs now match it.
        if let Some(issues) = new_issues {
            self.override_issues = issues;
        }
        if let Some(equipment) = new_equipment {
            self.equipment = equipment;
        }
        if let Some(flasks) = new_flasks {
            self.flasks = Some(flasks);
        }
        self.revision = next;
        Ok((next, response))
    }
}

/// Translate one patch input into the engine mutation, filling the commit
/// accumulators. Compound patches prepare their children in order, accumulating
/// staged issues, equipment retention, and flask retention across sub-patches.
#[allow(clippy::too_many_arguments)]
fn prepare(
    input: BuildPatchInput,
    edit: &mut EditSession,
    data: &BuildData,
    localize: impl Fn(&str) -> String + Copy,
    parse_item: impl Fn(&str) -> Result<Item, ItemTextError> + Copy,
    new_issues: &mut Option<BuildOverrideIssues>,
    new_equipment: &mut Option<RetainedEquipment>,
    new_flasks: &mut Option<Vec<RetainedFlask>>,
) -> Result<BuildPatch, ApiError> {
    Ok(match input {
        BuildPatchInput::Compound { patches } => {
            let patches = patches
                .into_iter()
                .map(|patch| {
                    prepare(
                        patch,
                        edit,
                        data,
                        localize,
                        parse_item,
                        new_issues,
                        new_equipment,
                        new_flasks,
                    )
                })
                .collect::<Result<Vec<_>, _>>()?;
            BuildPatch::Compound(patches)
        }
        BuildPatchInput::ConfigInput { key, value } => {
            let value = (!value.is_null())
                .then(|| json_to_config_value(&value))
                .transpose()
                .map_err(ApiError::bad_request)?;
            BuildPatch::ConfigInput { key, value }
        }
        BuildPatchInput::CustomModifierBlocks { blocks } => {
            let blocks = if blocks.is_null() {
                None
            } else {
                Some(
                    crate::from_json_value(&blocks)
                        .map_err(|e| ApiError::bad_request(format!("invalid blocks: {e}")))?,
                )
            };
            BuildPatch::CustomModifierBlocks(blocks)
        }
        BuildPatchInput::EquipmentSlot {
            target,
            slot,
            text,
            index,
        } => {
            let slot = equipment_slot(&slot, target)?;
            let mut issues = new_issues.as_ref().unwrap_or(&edit.override_issues).clone();
            let entries = match target {
                EquipmentTarget::Active => &mut issues.items,
                EquipmentTarget::Alternate => &mut issues.alternate_items,
                EquipmentTarget::Third => &mut issues.third_items,
            };
            let entries = entries.as_mut().ok_or_else(|| {
                ApiError::bad_request("equipment patch requires an explicit slot list")
            })?;
            let mut matching = entries
                .iter()
                .enumerate()
                .filter(|(_, row)| row.slot == slot);
            let previous_index = matching.next().map(|(i, _)| i);
            if matching.next().is_some() {
                return Err(ApiError::bad_request(
                    "cannot patch a duplicate equipment slot",
                ));
            }
            if let Some(i) = previous_index {
                entries.remove(i);
            }
            let key = (target, slot);
            let item = match (text, index) {
                (Value::Null, None) => {
                    new_equipment
                        .get_or_insert_with(|| edit.equipment.clone())
                        .remove(&key);
                    None
                }
                (Value::String(text), Some(index)) if index <= entries.len() => {
                    let retained = new_equipment
                        .as_ref()
                        .unwrap_or(&edit.equipment)
                        .get(&key)
                        .filter(|(retained, _)| retained == &text);
                    let (item, entry, outcome) = if let Some((_, outcome)) = retained {
                        let (item, entry) = outcome.reuse(slot);
                        (item, entry, outcome.clone())
                    } else {
                        let (item, entry) =
                            parse_equipment_with_parser(slot, &text, localize, parse_item);
                        let outcome = RetainedOutcome::of(&item, &entry);
                        (item, entry, outcome)
                    };
                    entries.insert(index, entry);
                    new_equipment
                        .get_or_insert_with(|| edit.equipment.clone())
                        .insert(key, (text, outcome));
                    item
                }
                _ => {
                    return Err(ApiError::bad_request(
                        "invalid equipment patch text or index",
                    ));
                }
            };
            *new_issues = Some(issues);
            BuildPatch::EquipmentSlot { target, slot, item }
        }
        BuildPatchInput::Equipment {
            items,
            alternate_items,
            third_items,
            active,
            exclusive_nodes,
            third_exclusive_nodes,
            allocated_nodes,
            attribute_choices,
        } => {
            let mut issues = new_issues.as_ref().unwrap_or(&edit.override_issues).clone();
            let weapon_set = active
                .map(|number| {
                    WeaponSet::from_number(number).ok_or_else(|| {
                        ApiError::bad_request(format!(
                            "weapon_swap.active must be 1, 2, or 3, got {number}"
                        ))
                    })
                })
                .transpose()?;
            type ParsedEquipmentSection = (Vec<(EquipmentSlot, Option<Item>)>, Vec<EquipmentEntry>);
            let mut replace_section = |rows: &[PatchSlotItem],
                                       target: EquipmentTarget|
             -> Result<ParsedEquipmentSection, ApiError> {
                let current = new_equipment.as_ref().unwrap_or(&edit.equipment);
                let (parsed, entries, retention) =
                    parse_equipment_rows(rows, target, current, localize, parse_item)?;
                let staged = new_equipment.get_or_insert_with(|| edit.equipment.clone());
                staged.retain(|(existing_target, _), _| *existing_target != target);
                staged.extend(retention);
                Ok((parsed, entries))
            };
            let active_rows = match &items {
                Some(rows) => {
                    let (parsed, entries) = replace_section(rows, EquipmentTarget::Active)?;
                    issues.items = Some(entries);
                    Some(parsed)
                }
                None => None,
            };
            let alternate_rows = match &alternate_items {
                Some(rows) => {
                    let (parsed, entries) = replace_section(rows, EquipmentTarget::Alternate)?;
                    issues.alternate_items = Some(entries);
                    Some(parsed)
                }
                None => None,
            };
            let third_rows = match &third_items {
                Some(rows) => {
                    let (parsed, entries) = replace_section(rows, EquipmentTarget::Third)?;
                    issues.third_items = Some(entries);
                    Some(parsed)
                }
                None => None,
            };
            if items.is_some() || alternate_items.is_some() || third_items.is_some() {
                *new_issues = Some(issues);
            }
            let attribute_choices = attribute_choices.as_ref().map(parse_choices).transpose()?;
            BuildPatch::Equipment {
                active: active_rows,
                alternate: alternate_rows,
                third: third_rows,
                weapon_set,
                exclusive_nodes,
                third_exclusive_nodes,
                allocated_nodes: allocated_nodes
                    .map(|nodes| nodes.into_iter().map(NodeId).collect()),
                attribute_choices,
            }
        }
        BuildPatchInput::Tree {
            allocated_nodes,
            attribute_choices,
        } => {
            let attribute_choices = attribute_choices.as_ref().map(parse_choices).transpose()?;
            BuildPatch::Tree {
                allocated_nodes: allocated_nodes
                    .map(|nodes| nodes.into_iter().map(NodeId).collect()),
                attribute_choices,
            }
        }
        BuildPatchInput::Skills {
            socket_groups,
            main_socket_group,
            full_dps,
        } => {
            let main_socket_group = main_socket_group
                .map(|selection| {
                    selection
                        .map(|index| {
                            index
                                .checked_add(1)
                                .ok_or_else(|| ApiError::bad_request("main_socket_group overflow"))
                        })
                        .transpose()
                })
                .transpose()?;
            let groups = socket_groups.as_ref().map(|inputs| {
                inputs
                    .iter()
                    .map(|group| socket_group_from_input(group, data))
                    .collect::<Vec<_>>()
            });
            if let Some(inputs) = socket_groups {
                edit.request.socket_groups = Some(inputs);
            }
            if let Some(full) = full_dps {
                edit.request.full_dps = full;
            }
            BuildPatch::Skills {
                socket_groups: groups,
                main_socket_group,
            }
        }
        BuildPatchInput::Character {
            level,
            class_name,
            ascendancy_name,
        } => BuildPatch::Character {
            level,
            class_name,
            ascendancy_name,
        },
        BuildPatchInput::CalcOptions {
            mode_effective,
            enemy_tier,
        } => {
            if let Some(value) = mode_effective {
                edit.request.mode_effective = value;
            }
            if let Some(value) = enemy_tier {
                edit.request.enemy_tier = value;
            }
            BuildPatch::CalcOptions
        }
        BuildPatchInput::FlaskActive { slots } => {
            let flasks = new_flasks
                .as_ref()
                .or(edit.flasks.as_ref())
                .ok_or_else(|| {
                    ApiError::bad_request("flask selection patch requires an explicit flask list")
                })?;
            let mut seen = std::collections::HashSet::with_capacity(slots.len());
            let mut ordered = Vec::with_capacity(slots.len());
            let mut retained = Vec::with_capacity(slots.len());
            for entry in &slots {
                if !seen.insert(entry.slot.as_str()) {
                    return Err(ApiError::bad_request(format!(
                        "duplicate flask/charm slot: {}",
                        entry.slot
                    ))
                    .with_slot(entry.slot.as_str()));
                }
                let flask = flasks
                    .iter()
                    .find(|flask| flask.slot == entry.slot && flask.item.is_some());
                let Some(flask) = flask else {
                    return Err(ApiError::bad_request(
                        "flask selection patch requires every slot's parsed item",
                    ));
                };
                ordered.push((entry.slot.clone(), entry.active));
                retained.push(flask.clone());
            }
            *new_flasks = Some(retained);
            BuildPatch::FlaskActive(ordered)
        }
    })
}

/// Format `(revision, calculation_json)` as the outward session envelope.
pub fn envelope(result: Result<(u32, String), ApiError>) -> Result<String, String> {
    let (revision, response) = result.map_err(ApiError::into_json)?;
    // `response` is already serialized by the shared calculation renderer.
    Ok(format!(
        r#"{{"revision":{revision},"response":{response}}}"#
    ))
}
