//! One bounded editor session per runtime. One-shot API calls do not mutate it.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};

use pobr_build::build_session::{
    BuildBaseline, BuildPatch, BuildSession, EquipmentTarget, TreeJewelRecord,
};
use pobr_build::{WeaponSet, radius_jewel_from_text};
use pobr_data::item::{EquipmentSlot, Item};
use pobr_data::passive_tree::NodeId;
use serde::Deserialize;
use serde_json::Value;

use super::calculate::calculate_retained_build;
use super::request::{
    BuildOverrideIssues, CalculateBuildRequest, EquipmentEntry, SlotIssue, SocketGroupInput,
    apply_build_overrides, config_overrides, equipment_slot, import_build_from_request,
    json_to_config_value, parse_attribute_choice, parse_equipment, socket_group_from_input,
};
use super::{ApiError, localize_input_text};
use crate::state;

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
            // `parse_equipment` always produces an item or an issue; if a row
            // ever ends up with neither, reuse must not invent gear.
            (None, None) => Self::Failed("item text did not parse".to_owned()),
        }
    }
}

/// `(is_alternate, slot) -> (raw text, outcome)` for every equipment row the
/// session currently carries. Wholesale edits look rows up here before parsing.
type RetainedEquipment = HashMap<(bool, EquipmentSlot), (String, RetainedOutcome)>;

/// The parsed rows, diagnostic entries and replacement retention of one
/// wholesale equipment section.
type EquipmentSection = (
    Vec<(EquipmentSlot, Option<Item>)>,
    Vec<EquipmentEntry>,
    RetainedEquipment,
);

/// `(key, Some((text, outcome)))` retains a row; `(key, None)` drops it.
type RetentionUpdate = ((bool, EquipmentSlot), Option<(String, RetainedOutcome)>);

/// One utility row as the session carries it, in input order. Flask text is
/// never re-parsed; a selection toggle only re-partitions already-parsed items.
struct RetainedFlask {
    slot: String,
    item: Option<Item>,
}

struct EditSession {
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

thread_local! {
    static ACTIVE: RefCell<Option<EditSession>> = const { RefCell::new(None) };
    // Never reset on data replacement: a stale patch cannot match a new session.
    static REVISION: Cell<u32> = const { Cell::new(0) };
}

pub(crate) fn clear_edit_session() {
    ACTIVE.with_borrow_mut(|active| *active = None);
}

fn next_revision() -> Result<u32, ApiError> {
    REVISION.with(|revision| {
        let next = revision
            .get()
            .checked_add(1)
            .ok_or_else(|| ApiError::from("edit revision exhausted".to_owned()))?;
        revision.set(next);
        Ok(next)
    })
}

/// Pair every tree-jewel input with its already-parsed item, in input order.
/// Order matters: re-partitioning after a tree edit must reproduce the full
/// override path exactly, and that path appends active jewels in input order.
fn extract_tree_jewels(
    build: &pobr_build::Build,
    request: &CalculateBuildRequest,
) -> Vec<TreeJewelRecord> {
    let mut records = Vec::new();
    if let Some(jewels) = &request.jewels {
        for jewel in jewels {
            let active = build.jewels.iter().find(|(socket, _)| {
                *socket == pobr_build::build::JewelSocket::Node(jewel.socket_node)
            });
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
            let text = localize_input_text(&jewel.text);
            records.push(TreeJewelRecord {
                socket_node: jewel.socket_node,
                item: item.clone(),
                radius: radius_jewel_from_text(jewel.socket_node, &text),
            });
        }
        return records;
    }
    // Imported tree jewels (no override): the exact input order is lost inside
    // the import, so active sockets are reconstructed first and granted sockets
    // after. Re-partitioning is exact while no socket's activation flips; the
    // editor rebases instead of relying on this order when one does.
    for (socket, item) in &build.jewels {
        if let pobr_build::build::JewelSocket::Node(node) = socket {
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

/// Returns the normal calculation JSON and an opaque revision token. Parsing the
/// initial request is the only time this session needs the bulk equipment text.
fn start(request_json: &str) -> Result<(u32, String), ApiError> {
    let mut request: CalculateBuildRequest = serde_json::from_str(request_json)
        .map_err(|e| ApiError::bad_request(format!("invalid request json: {e}")))?;
    let data = state::build_data().map_err(ApiError::not_initialized)?;
    let (mut build, imported_issues) = import_build_from_request(&request)?;
    let baseline = BuildBaseline {
        character: build.character.clone(),
        main_socket_group: build.main_socket_group,
        allocation_drives_other_set_nodes: !request.pob_code.trim().is_empty(),
    };
    let weapon_swap = request.weapon_swap.as_ref().map(|swap| {
        (
            WeaponSet::from_number(swap.active).unwrap_or_default(),
            swap.exclusive_nodes.clone(),
        )
    });
    let override_issues = apply_build_overrides(&mut build, &request, &data)?;
    let tree_jewels = extract_tree_jewels(&build, &request);

    let mut equipment = RetainedEquipment::new();
    if let (Some(rows), Some(entries)) = (&request.items, &override_issues.items) {
        for (row, entry) in rows.iter().zip(entries) {
            if let Ok(slot) = equipment_slot(&row.slot, EquipmentTarget::Active) {
                let item = build.items.get(&slot).cloned();
                equipment.insert(
                    (false, slot),
                    (row.text.clone(), RetainedOutcome::of(&item, entry)),
                );
            }
        }
    }
    if let (Some(swap), Some(entries)) = (&request.weapon_swap, &override_issues.alternate_items) {
        for (row, entry) in swap.alternate_items.iter().zip(entries) {
            if let Ok(slot) = equipment_slot(&row.slot, EquipmentTarget::Alternate) {
                let item = build.other_weapons.get(&slot).cloned();
                equipment.insert(
                    (true, slot),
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
        localize_input_text,
    );
    let item_errors = override_issues.with_imported(imported_issues.clone());
    let response = calculate_retained_build(build.build(), &data, &request, &item_errors)?;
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
    ACTIVE.with_borrow_mut(|active| {
        *active = Some(EditSession {
            revision,
            build,
            request,
            imported_issues,
            override_issues,
            equipment,
            flasks,
        });
    });
    Ok((revision, response))
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub(super) struct PatchSlotItem {
    slot: String,
    /// Omitted (or null) reuses the retained text and outcome of this slot;
    /// present text parses only when it differs from what the session retains.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    text: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub(super) struct FlaskActiveEntry {
    slot: String,
    active: bool,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "BuildPatch", tag = "op", rename_all = "snake_case"))]
pub(super) enum BuildPatchInput {
    /// Several edits committed atomically: one calculation, one rollback.
    Compound { patches: Vec<BuildPatchInput> },
    // `Value` requires the field to be present; explicit null removes the override.
    ConfigInput {
        key: String,
        #[cfg_attr(test, ts(as = "Option<pobr_data::build_config::ConfigInputJson>"))]
        value: Value,
    },
    EquipmentSlot {
        target: EquipmentTarget,
        slot: String,
        #[cfg_attr(test, ts(type = "string | null"))]
        text: Value,
        // Request order is observable in item_errors. Omitted on removal.
        #[cfg_attr(test, ts(optional))]
        index: Option<usize>,
    },
    /// Multi-slot equipment edit, optionally with the weapon-set swap and the
    /// passive allocation it implies. Every present list is wholesale.
    Equipment {
        #[cfg_attr(test, ts(optional))]
        items: Option<Vec<PatchSlotItem>>,
        #[cfg_attr(test, ts(optional))]
        alternate_items: Option<Vec<PatchSlotItem>>,
        #[cfg_attr(test, ts(optional, type = "1 | 2"))]
        active: Option<u8>,
        #[cfg_attr(test, ts(optional))]
        exclusive_nodes: Option<[Vec<u32>; 2]>,
        #[cfg_attr(test, ts(optional))]
        allocated_nodes: Option<Vec<u32>>,
        #[cfg_attr(test, ts(optional))]
        attribute_choices: Option<BTreeMap<String, String>>,
    },
    /// Passive-tree edit: allocated nodes and/or attribute small-node choices.
    Tree {
        #[cfg_attr(test, ts(optional))]
        allocated_nodes: Option<Vec<u32>>,
        #[cfg_attr(test, ts(optional))]
        attribute_choices: Option<BTreeMap<String, String>>,
    },
    /// Skill edit. `main_socket_group` is 0-based; explicit null restores the
    /// imported build's own selection. `full_dps` retoggles the roll-up.
    Skills {
        #[cfg_attr(test, ts(optional))]
        socket_groups: Option<Vec<SocketGroupInput>>,
        #[serde(default, deserialize_with = "tri_state")]
        #[cfg_attr(test, ts(optional, type = "number | null"))]
        main_socket_group: Option<Option<usize>>,
        #[cfg_attr(test, ts(optional))]
        full_dps: Option<bool>,
    },
    /// Character identity. An explicit null field restores the imported value,
    /// matching a request that omits it.
    Character {
        #[serde(default, deserialize_with = "tri_state")]
        #[cfg_attr(test, ts(optional, type = "number | null"))]
        level: Option<Option<u32>>,
        #[serde(default, deserialize_with = "tri_state")]
        #[cfg_attr(test, ts(optional, type = "string | null"))]
        class_name: Option<Option<String>>,
        #[serde(default, deserialize_with = "tri_state")]
        #[cfg_attr(test, ts(optional, type = "string | null"))]
        ascendancy_name: Option<Option<String>>,
    },
    /// `null` restores the imported inputs; an array wholesale replaces them.
    CustomModifierBlocks {
        #[cfg_attr(
            test,
            ts(as = "Option<Vec<pobr_data::build_config::CustomModifierBlock>>")
        )]
        blocks: Value,
    },
    /// Calculation options. Explicit null resets a field to the default (`None`).
    CalcOptions {
        #[serde(default, deserialize_with = "tri_state")]
        #[cfg_attr(test, ts(optional, type = "boolean | null"))]
        mode_effective: Option<Option<bool>>,
        #[serde(default, deserialize_with = "tri_state")]
        #[cfg_attr(test, ts(optional, type = "string | null"))]
        enemy_tier: Option<Option<String>>,
    },
    /// Re-select already-parsed utility slots. Wholesale: slots missing from
    /// the list are unequipped; every listed slot must still carry its item.
    FlaskActive { slots: Vec<FlaskActiveEntry> },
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
) -> Result<EquipmentSection, ApiError> {
    let is_alternate = matches!(target, EquipmentTarget::Alternate);
    let mut parsed = Vec::with_capacity(rows.len());
    let mut entries = Vec::with_capacity(rows.len());
    let mut retention = RetainedEquipment::with_capacity(rows.len());
    for row in rows {
        let slot = equipment_slot(&row.slot, target)?;
        let reuse = retained
            .get(&(is_alternate, slot))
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
            let (item, entry) = parse_equipment(slot, &text);
            let outcome = RetainedOutcome::of(&item, &entry);
            (item, entry, text, outcome)
        };
        entries.push(entry);
        parsed.push((slot, item));
        retention.insert((is_alternate, slot), (text, outcome));
    }
    Ok((parsed, entries, retention))
}

fn patch(revision: u32, patch_json: &str) -> Result<(u32, String), ApiError> {
    let input: BuildPatchInput = serde_json::from_str(patch_json)
        .map_err(|e| ApiError::bad_request(format!("invalid build patch: {e}")))?;
    ACTIVE.with_borrow_mut(|active| {
        let edit = active
            .as_mut()
            .filter(|edit| edit.revision == revision)
            .ok_or_else(|| ApiError::bad_request("stale build session revision"))?;
        let data = state::build_data().map_err(ApiError::not_initialized)?;
        // The calculation reads request fields the patch mutates in place;
        // restore them all if it fails. The build session rolls itself back.
        let request_snapshot = edit.request.clone();

        // Phase 1: prepare the build mutation and everything the commit needs,
        // without touching session state. Parsing happens here, exactly once per
        // row whose text changed.
        let mut new_issues: Option<BuildOverrideIssues> = None;
        // `(key, Some((text, outcome)))` retains a row; `(key, None)` drops it.
        let mut equipment_retention: Vec<RetentionUpdate> = Vec::new();
        let mut equipment_sections: Vec<RetainedEquipment> = Vec::new();
        let mut request_socket_groups: Option<Vec<SocketGroupInput>> = None;
        let patch = prepare(
            input,
            edit,
            &data,
            &mut new_issues,
            &mut equipment_retention,
            &mut equipment_sections,
            &mut request_socket_groups,
        )?;

        // Phase 2: calculate. A failure restores the request fields and the
        // build session's own rollback restores everything the mutation touched.
        let next = next_revision()?;
        let errors = new_issues
            .as_ref()
            .unwrap_or(&edit.override_issues)
            .with_imported(edit.imported_issues.clone());
        let result = edit.build.apply_patch(patch, localize_input_text, |build| {
            calculate_retained_build(build, &data, &edit.request, &errors)
        });
        let response = match result {
            Ok(response) => response,
            Err(error) => {
                edit.request = request_snapshot;
                return Err(error);
            }
        };
        // Phase 3: commit. The calculation rendered the mutated state, so the
        // diagnostics, retentions and request inputs now match it.
        if let Some(issues) = new_issues {
            edit.override_issues = issues;
        }
        for (key, value) in equipment_retention {
            match value {
                Some(value) => {
                    edit.equipment.insert(key, value);
                }
                None => {
                    edit.equipment.remove(&key);
                }
            }
        }
        for section in equipment_sections {
            for (key, value) in section {
                edit.equipment.insert(key, value);
            }
        }
        if let Some(groups) = request_socket_groups {
            edit.request.socket_groups = Some(groups);
        }
        edit.revision = next;
        Ok((next, response))
    })
}

/// Translate one patch input into the engine mutation, filling the commit
/// accumulators. Compound patches prepare their children in order: disjoint
/// edit groups never interact, and a repeated section is wholesale either way.
fn prepare(
    input: BuildPatchInput,
    edit: &mut EditSession,
    data: &std::rc::Rc<pobr_build::BuildData>,
    new_issues: &mut Option<BuildOverrideIssues>,
    equipment_retention: &mut Vec<RetentionUpdate>,
    equipment_sections: &mut Vec<RetainedEquipment>,
    request_socket_groups: &mut Option<Vec<SocketGroupInput>>,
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
                        new_issues,
                        equipment_retention,
                        equipment_sections,
                        request_socket_groups,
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
                    serde_json::from_value(blocks)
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
            let mut issues = edit.override_issues.clone();
            let entries = match target {
                EquipmentTarget::Active => &mut issues.items,
                EquipmentTarget::Alternate => &mut issues.alternate_items,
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
            let is_alternate = matches!(target, EquipmentTarget::Alternate);
            let key = (is_alternate, slot);
            let item = match (text, index) {
                (Value::Null, None) => {
                    equipment_retention.push((key, None));
                    None
                }
                (Value::String(text), Some(index)) if index <= entries.len() => {
                    let retained = edit
                        .equipment
                        .get(&key)
                        .filter(|(retained, _)| retained == &text);
                    let (item, entry, outcome) = if let Some((_, outcome)) = retained {
                        let (item, entry) = outcome.reuse(slot);
                        (item, entry, outcome.clone())
                    } else {
                        let (item, entry) = parse_equipment(slot, &text);
                        let outcome = RetainedOutcome::of(&item, &entry);
                        (item, entry, outcome)
                    };
                    entries.insert(index, entry);
                    equipment_retention.push((key, Some((text, outcome))));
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
            active,
            exclusive_nodes,
            allocated_nodes,
            attribute_choices,
        } => {
            let mut issues = edit.override_issues.clone();
            let weapon_set = active
                .map(|number| {
                    WeaponSet::from_number(number).ok_or_else(|| {
                        ApiError::bad_request(format!(
                            "weapon_swap.active must be 1 or 2, got {number}"
                        ))
                    })
                })
                .transpose()?;
            let active_rows = match &items {
                Some(rows) => {
                    let (parsed, entries, retention) =
                        parse_equipment_rows(rows, EquipmentTarget::Active, &edit.equipment)?;
                    issues.items = Some(entries);
                    equipment_sections.push(retention);
                    Some(parsed)
                }
                None => None,
            };
            let alternate_rows = match &alternate_items {
                Some(rows) => {
                    let (parsed, entries, retention) =
                        parse_equipment_rows(rows, EquipmentTarget::Alternate, &edit.equipment)?;
                    issues.alternate_items = Some(entries);
                    equipment_sections.push(retention);
                    Some(parsed)
                }
                None => None,
            };
            if items.is_some() || alternate_items.is_some() {
                *new_issues = Some(issues);
            }
            let attribute_choices = attribute_choices.as_ref().map(parse_choices).transpose()?;
            BuildPatch::Equipment {
                active: active_rows,
                alternate: alternate_rows,
                weapon_set,
                exclusive_nodes,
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
            let groups = socket_groups.as_ref().map(|inputs| {
                inputs
                    .iter()
                    .map(|group| socket_group_from_input(group, data))
                    .collect::<Vec<_>>()
            });
            if let Some(inputs) = socket_groups {
                *request_socket_groups = Some(inputs);
            }
            if let Some(full) = full_dps {
                edit.request.full_dps = full;
            }
            BuildPatch::Skills {
                socket_groups: groups,
                main_socket_group: main_socket_group
                    .map(|selection| selection.map(|index| index + 1)),
            }
        }
        BuildPatchInput::Character {
            level,
            class_name,
            ascendancy_name,
        } => BuildPatch::Character {
            level: level.flatten(),
            class_name: class_name.flatten(),
            ascendancy_name: ascendancy_name.flatten(),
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
            let flasks = edit.flasks.as_ref().ok_or_else(|| {
                ApiError::bad_request("flask selection patch requires an explicit flask list")
            })?;
            let mut ordered = Vec::with_capacity(slots.len());
            for entry in &slots {
                let item = flasks
                    .iter()
                    .find(|flask| flask.slot == entry.slot)
                    .and_then(|flask| flask.item.as_ref());
                if item.is_none() {
                    return Err(ApiError::bad_request(
                        "flask selection patch requires every slot's parsed item",
                    ));
                }
                ordered.push((entry.slot.clone(), entry.active));
            }
            BuildPatch::FlaskActive(ordered)
        }
    })
}

// The production path embeds already-serialized calculation JSON. ts-rs
// describes the envelope without parsing or re-serializing that response.
#[cfg(test)]
#[derive(ts_rs::TS)]
#[allow(dead_code)]
pub(super) struct BuildSessionResponse {
    revision: u32,
    response: super::calculate::CalculateBuildResponse<'static>,
}

fn envelope(result: Result<(u32, String), ApiError>) -> Result<String, String> {
    let (revision, response) = result.map_err(ApiError::into_json)?;
    // `response` is already serialized by the shared calculation renderer.
    Ok(format!(
        r#"{{"revision":{revision},"response":{response}}}"#
    ))
}

pub fn start_build_session_json(request_json: &str) -> Result<String, String> {
    envelope(start(request_json))
}

pub fn apply_build_patch_json(revision: u32, patch_json: &str) -> Result<String, String> {
    envelope(patch(revision, patch_json))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::build_api::{calculate_build_json, request::ITEM_PARSE_CALLS};

    const RING: &str = "Rarity: RARE\nTest Ring\nSapphire Ring\nImplicits: 0\n+50 to maximum Life";
    const BOW: &str =
        "Rarity: RARE\nTest Bow\nCrude Bow\nImplicits: 0\nAdds 10 to 20 Physical Damage";
    const LOCALIZED_RING: &str =
        "Rarity: MAGIC\n奇异戒指\n蓝玉戒指\n+50 生命上限\n生命上限提高 10%";
    const JEWEL: &str = "Rarity: MAGIC\nTest Jewel\nRuby\nImplicits: 0\n+10 to maximum Life";

    fn init() {
        state::init_data_from_dir(pobr_gamedata::current_data_dir().to_str().unwrap()).unwrap();
    }

    fn full(request: &Value) -> Value {
        serde_json::from_str::<Value>(&calculate_build_json(&request.to_string()).unwrap()).unwrap()
    }

    fn parsed(response: &str) -> Value {
        serde_json::from_str(response).unwrap()
    }

    /// `skill` ids of the first `count` nodes of a kind, then more normal nodes.
    fn tree_nodes() -> (Vec<u32>, Vec<u32>) {
        let text = std::fs::read_to_string(
            pobr_gamedata::current_data_dir().join("base/passive_tree.json"),
        )
        .unwrap();
        let nodes: Vec<Value> = serde_json::from_str(&text).unwrap();
        let sockets: Vec<u32> = nodes
            .iter()
            .filter(|node| node["kind"] == "jewel_socket")
            .filter_map(|node| node["skill"].as_u64().map(|id| id as u32))
            .take(2)
            .collect();
        let normal: Vec<u32> = nodes
            .iter()
            .filter(|node| node["kind"] == "normal")
            .filter_map(|node| node["skill"].as_u64().map(|id| id as u32))
            .take(4)
            .collect();
        assert_eq!(sockets.len(), 2);
        assert_eq!(normal.len(), 4);
        (normal, sockets)
    }

    #[test]
    fn equipment_edits_parse_only_the_changed_slot_and_preserve_issue_order() {
        init();
        let mut request = json!({
            "character": {"level": 70, "class_name": "Witch"},
            "items": [
                {"slot":"weapon1","text":""}, {"slot":"ring1","text": RING},
                {"slot":"ring2","text":""}, {"slot":"amulet","text":""}
            ],
            "weapon_swap": {"active":1, "alternate_items":[{"slot":"weapon1","text":""}], "exclusive_nodes":[[],[]]},
            "flasks": [{"slot":"Flask 1","text":""}],
            "breakdowns": []
        });
        let (mut revision, initial) = start(&request.to_string()).unwrap();
        assert_eq!(parsed(&initial), full(&request));
        for (target, slot, text, index) in [
            ("active", "ring1", Some(""), Some(3)),
            ("active", "ring1", Some(LOCALIZED_RING), Some(1)),
            ("active", "weapon1", None, None),
            ("alternate", "weapon1", Some(BOW), Some(0)),
            ("alternate", "weapon1", None, None),
        ] {
            let mut input =
                json!({"op":"equipment_slot", "target":target, "slot":slot, "text":text});
            let items = if target == "alternate" {
                &mut request["weapon_swap"]["alternate_items"]
            } else {
                &mut request["items"]
            }
            .as_array_mut()
            .unwrap();
            items.retain(|entry| entry["slot"] != slot);
            if let Some(index) = index {
                input["index"] = json!(index);
                items.insert(index, json!({"slot":slot, "text":text}));
            }
            let before = ITEM_PARSE_CALLS.get();
            let (next, response) = patch(revision, &input.to_string()).unwrap();
            assert_ne!(next, revision);
            revision = next;
            assert_eq!(ITEM_PARSE_CALLS.get() - before, usize::from(text.is_some()));
            assert_eq!(parsed(&response), full(&request));
        }
        // Restoring an unchanged text reuses the retained parse outcome.
        let before = ITEM_PARSE_CALLS.get();
        let mut input = json!({"op":"equipment_slot", "target":"alternate", "slot":"weapon1", "text":BOW, "index":0});
        let items = request["weapon_swap"]["alternate_items"]
            .as_array_mut()
            .unwrap();
        items.insert(0, json!({"slot":"weapon1","text":BOW}));
        input["index"] = json!(0);
        let (next, response) = patch(revision, &input.to_string()).unwrap();
        revision = next;
        // BOW was never retained for this position (the row was removed): it parses once.
        assert_eq!(ITEM_PARSE_CALLS.get() - before, 1);
        assert_eq!(parsed(&response), full(&request));
        // The identical patch again is free: the text now matches retention.
        let before = ITEM_PARSE_CALLS.get();
        let (next, response) = patch(revision, &input.to_string()).unwrap();
        revision = next;
        assert_eq!(ITEM_PARSE_CALLS.get() - before, 0);
        assert_eq!(parsed(&response), full(&request));

        let before = ITEM_PARSE_CALLS.get();
        for input in [
            json!({"op":"equipment_slot", "target":"alternate", "slot":"ring1", "text":null}),
            json!({"op":"equipment_slot", "target":"active", "slot":"not-a-slot", "text":null}),
            json!({"op":"equipment_slot", "target":"active", "slot":"ring1", "text":RING, "index":99}),
            json!({"op":"equipment_slot", "target":"active", "slot":"ring1", "index":0}),
        ] {
            assert!(patch(revision, &input.to_string()).is_err());
        }
        assert_eq!(ITEM_PARSE_CALLS.get(), before);
        let (_, after) = patch(
            revision,
            r#"{"op":"config_input","key":"conditionMoving","value":null}"#,
        )
        .unwrap();
        assert_eq!(parsed(&after), full(&request));
    }

    #[test]
    fn failed_equipment_render_restores_the_item_diagnostics_and_revision() {
        init();
        let request = json!({
            "character": {"level": 70, "class_name": "Witch"},
            "items": [{"slot":"ring1","text":"Rarity: RARE\nMinion Ring\nSapphire Ring\nImplicits: 0\nGrants Skill: Level 10 Raise Zombie"}],
            "breakdowns": ["Life"], "breakdown_actor": {"kind":"minion","index":0}
        });
        let (revision, initial) = start(&request.to_string()).unwrap();
        let before = ITEM_PARSE_CALLS.get();
        let invalid =
            json!({"op":"equipment_slot", "target":"active", "slot":"ring1", "text":"", "index":0});
        let error = apply_build_patch_json(revision, &invalid.to_string()).unwrap_err();
        assert!(
            error.contains("unknown breakdown actor: minion 0"),
            "{error}"
        );
        assert_eq!(ITEM_PARSE_CALLS.get() - before, 1);
        // Same revision and no new item parse; the prior minion and diagnostics survived.
        let (_, after) = patch(
            revision,
            r#"{"op":"config_input","key":"conditionMoving","value":null}"#,
        )
        .unwrap();
        assert_eq!(ITEM_PARSE_CALLS.get() - before, 1);
        assert_eq!(parsed(&after), parsed(&initial));
    }

    #[test]
    fn config_edits_retain_parsed_items_and_imported_defaults() {
        init();
        let key = "questAct 1Ogham ManorCandlemass";
        let code = pobr_build::encode_pob_code(&format!(
            r#"<PathOfBuilding2><Build level="70" className="Witch"/><Config><Input name="{key}" boolean="false"/></Config></PathOfBuilding2>"#
        ))
        .unwrap();
        let mut request = json!({
            "pob_code": code,
            "items": [
                {"slot":"ring1","text":"Rarity: RARE\nTest Ring\nSapphire Ring\nImplicits: 0\n+50 to maximum Life"},
                {"slot":"ring2","text":""}
            ],
            "config_inputs": { (key): true },
            "config_context": true,
            "breakdowns": []
        });
        let start = ITEM_PARSE_CALLS.get();
        let (mut revision, initial) = super::start(&request.to_string()).unwrap();
        let after_start = ITEM_PARSE_CALLS.get();
        assert_eq!(after_start - start, 2);
        let initial: Value = serde_json::from_str(&initial).unwrap();
        assert_eq!(initial["item_errors"].as_array().unwrap().len(), 1);
        let mut compared = Vec::new();
        for value in [Value::Null, json!(true), json!(false), Value::Null] {
            let patch = json!({ "op": "config_input", "key": key, "value": value });
            let (next, response) = super::patch(revision, &patch.to_string()).unwrap();
            assert_ne!(next, revision);
            revision = next;
            if value.is_null() {
                request["config_inputs"]
                    .as_object_mut()
                    .unwrap()
                    .remove(key);
            } else {
                request["config_inputs"][key] = value;
            }
            compared.push((
                request.to_string(),
                serde_json::from_str::<Value>(&response).unwrap(),
            ));
        }
        assert_eq!(
            ITEM_PARSE_CALLS.get(),
            after_start,
            "no item text is parsed during edits"
        );
        let life = |response: &Value| {
            response["stats"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["id"] == "Life")
                .unwrap()["value"]
                .as_f64()
                .unwrap()
        };
        assert!(life(&initial) > life(&compared[0].1));
        assert_eq!(compared[0].1, compared[3].1);
        for (request, response) in compared {
            assert_eq!(
                response,
                serde_json::from_str::<Value>(&calculate_build_json(&request).unwrap()).unwrap()
            );
            assert_eq!(response["item_errors"], initial["item_errors"]);
        }
    }

    #[test]
    fn tree_edits_repartition_jewels_and_weapon_set_nodes_without_reparsing() {
        init();
        let (normal, sockets) = tree_nodes();
        let (n1, n2) = (normal[0], normal[1]);
        let (s1, s2) = (sockets[0], sockets[1]);
        let jewel = |node: u32| json!({"socket_node": node, "text": JEWEL});
        let mut request = json!({
            "character": {"level": 70, "class_name": "Witch"},
            "allocated_nodes": [n1, n2, s1],
            "attribute_choices": { (n1.to_string()): "str" },
            "items": [{"slot":"ring1","text": RING}],
            "jewels": [jewel(s1), jewel(s2)],
            "weapon_swap": {"active":1, "alternate_items":[], "exclusive_nodes":[[n1],[]]},
            "socket_groups": [],
            "breakdowns": []
        });
        let after_start = {
            let (revision, initial) = start(&request.to_string()).unwrap();
            assert_eq!(parsed(&initial), full(&request));
            revision
        };
        let mut revision = after_start;
        let _after_start = ITEM_PARSE_CALLS.get();

        // Drop the active socket s1 (its jewel deactivates), pick up s2 (its
        // jewel activates), in the same patch as the allocation change.
        let nodes = [n2, s2];
        let input = json!({"op":"tree", "allocated_nodes": nodes});
        let before = ITEM_PARSE_CALLS.get();
        let (next, response) = patch(revision, &input.to_string()).unwrap();
        assert_ne!(next, revision);
        revision = next;
        assert_eq!(
            ITEM_PARSE_CALLS.get() - before,
            0,
            "tree edits parse no items"
        );
        request["allocated_nodes"] = json!(nodes);
        assert_eq!(parsed(&response), full(&request));

        // Attribute choices alone.
        let input = json!({"op":"tree", "attribute_choices": { (n2.to_string()): "dex" }});
        let before = ITEM_PARSE_CALLS.get();
        let (next, response) = patch(revision, &input.to_string()).unwrap();
        revision = next;
        assert_eq!(ITEM_PARSE_CALLS.get() - before, 0);
        request["attribute_choices"] = json!({ (n2.to_string()): "dex" });
        assert_eq!(parsed(&response), full(&request));

        // Both together.
        let nodes = [n1, n2, s1, s2];
        let input = json!({"op":"tree", "allocated_nodes": nodes, "attribute_choices": {}});
        let before = ITEM_PARSE_CALLS.get();
        let (_, response) = patch(revision, &input.to_string()).unwrap();
        assert_eq!(ITEM_PARSE_CALLS.get() - before, 0);
        request["allocated_nodes"] = json!(nodes);
        request["attribute_choices"] = json!({});
        assert_eq!(parsed(&response), full(&request));
    }

    #[test]
    fn skill_edits_update_groups_main_selection_and_full_dps_atomically() {
        init();
        let source = r#"<PathOfBuilding2><Build level="70" className="Witch" mainSocketGroup="2"/><Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" quality="0" enabled="true"/></Skill><Skill enabled="true"><Gem skillId="IceShotPlayer" level="20" quality="0" enabled="true"/></Skill></Skills><Items activeItemSet="1"><ItemSet id="1"/></Items></PathOfBuilding2>"#;
        let code = pobr_build::encode_pob_code(source).unwrap();
        let fireball =
            json!({"enabled": true, "skill_id": "FireballPlayer", "level": 20, "quality": 0});
        let ice_shot =
            json!({"enabled": true, "skill_id": "IceShotPlayer", "level": 20, "quality": 0});
        let mut request = json!({
            "pob_code": code,
            "full_dps": true,
            "breakdowns": []
        });
        let after_start = {
            let (revision, initial) = start(&request.to_string()).unwrap();
            assert_eq!(parsed(&initial), full(&request));
            revision
        };
        let mut revision = after_start;
        let _after_start = ITEM_PARSE_CALLS.get();

        // Wholesale skill replacement with a main-group selection.
        let groups = json!([
            {"enabled": true, "gems": [ice_shot]},
            {"enabled": true, "include_in_full_dps": true, "gems": [fireball]},
        ]);
        let input = json!({"op":"skills", "socket_groups": groups, "main_socket_group": 1});
        let before = ITEM_PARSE_CALLS.get();
        let (next, response) = patch(revision, &input.to_string()).unwrap();
        revision = next;
        assert_eq!(ITEM_PARSE_CALLS.get() - before, 0);
        request["socket_groups"] = groups;
        request["main_socket_group"] = json!(1);
        assert_eq!(parsed(&response), full(&request));

        // Null restores the imported build's selection (mainSocketGroup="2").
        let input = json!({"op":"skills", "main_socket_group": null});
        let before = ITEM_PARSE_CALLS.get();
        let (next, response) = patch(revision, &input.to_string()).unwrap();
        revision = next;
        assert_eq!(ITEM_PARSE_CALLS.get() - before, 0);
        request.as_object_mut().unwrap().remove("main_socket_group");
        assert_eq!(parsed(&response), full(&request));

        // Dropping the Full DPS roll-up through the same patch lane.
        let input = json!({"op":"skills", "full_dps": false});
        let before = ITEM_PARSE_CALLS.get();
        let (_, response) = patch(revision, &input.to_string()).unwrap();
        assert_eq!(ITEM_PARSE_CALLS.get() - before, 0);
        request["full_dps"] = json!(false);
        assert_eq!(parsed(&response), full(&request));
    }

    #[test]
    fn multi_slot_equipment_and_weapon_swap_parse_only_changed_rows() {
        init();
        let bow_a = "Rarity: RARE\nBow A\nCrude Bow\nImplicits: 0\nAdds 10 to 20 Physical Damage";
        let bow_b = "Rarity: RARE\nBow B\nCrude Bow\nImplicits: 0\nAdds 30 to 60 Physical Damage";
        let ring = |text: &str| json!({"slot":"ring1","text": text});
        let weapon = |text: &str| json!({"slot":"weapon1","text": text});
        let mut request = json!({
            "character": {"level": 70, "class_name": "Ranger"},
            "items": [weapon(bow_a), ring(RING), {"slot":"ring2","text":""}],
            "weapon_swap": {"active":1, "alternate_items":[weapon(bow_b)], "exclusive_nodes":[[],[]]},
            "breakdowns": []
        });
        let after_start = {
            let (revision, initial) = start(&request.to_string()).unwrap();
            assert_eq!(parsed(&initial), full(&request));
            revision
        };
        let mut revision = after_start;
        let _after_start = ITEM_PARSE_CALLS.get();

        // Switch weapon sets: the two bows cross positions (each text changed in
        // place), the ring rows carry over unchanged and parse zero times.
        let swap_items = json!([weapon(bow_b), ring(RING), {"slot":"ring2","text":""}]);
        let swap_alternate = json!([weapon(bow_a)]);
        let input = json!({
            "op":"equipment", "active": 2,
            "items": swap_items,
            "alternate_items": swap_alternate,
            "exclusive_nodes": [[],[]]
        });
        let before = ITEM_PARSE_CALLS.get();
        let (next, response) = patch(revision, &input.to_string()).unwrap();
        revision = next;
        assert_eq!(
            ITEM_PARSE_CALLS.get() - before,
            2,
            "only the two crossed weapon rows parse again"
        );
        request["items"] = swap_items;
        request["weapon_swap"]["active"] = json!(2);
        request["weapon_swap"]["alternate_items"] = swap_alternate;
        assert_eq!(parsed(&response), full(&request));

        // Editing one ring among several rows parses exactly one item.
        let heavier =
            "Rarity: RARE\nHeavier Ring\nSapphire Ring\nImplicits: 0\n+90 to maximum Life";
        let edited_items = json!([weapon(bow_b), ring(heavier), {"slot":"ring2","text":""}]);
        let input = json!({"op":"equipment", "items": edited_items});
        let before = ITEM_PARSE_CALLS.get();
        let (next, response) = patch(revision, &input.to_string()).unwrap();
        revision = next;
        assert_eq!(ITEM_PARSE_CALLS.get() - before, 1);
        request["items"] = edited_items;
        assert_eq!(parsed(&response), full(&request));

        // Rows with omitted text reuse retention; a pure reorder parses nothing.
        let reordered = json!([
            {"slot":"ring2"}, {"slot":"ring1"}, {"slot":"weapon1"}
        ]);
        let input = json!({"op":"equipment", "items": reordered});
        let before = ITEM_PARSE_CALLS.get();
        let (next, response) = patch(revision, &input.to_string()).unwrap();
        revision = next;
        assert_eq!(ITEM_PARSE_CALLS.get() - before, 0);
        request["items"] = json!([
            {"slot":"ring2","text":""}, ring(heavier), weapon(bow_b)
        ]);
        assert_eq!(parsed(&response), full(&request));

        // A row without text and without retention is a client bug.
        let bad = json!({"op":"equipment", "items": [{"slot":"amulet"}]});
        assert!(patch(revision, &bad.to_string()).is_err());
        // An out-of-range weapon swap active is rejected before any mutation.
        let bad = json!({"op":"equipment", "active": 3});
        assert!(patch(revision, &bad.to_string()).is_err());
    }

    #[test]
    fn character_custom_mods_and_calc_options_restore_defaults() {
        init();
        let source = r#"<PathOfBuilding2><Build level="70" className="Witch" ascendClassName="Infernalist"/><Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" quality="0" enabled="true"/></Skill></Skills><Items activeItemSet="1"><ItemSet id="1"/></Items></PathOfBuilding2>"#;
        let code = pobr_build::encode_pob_code(source).unwrap();
        let mut request = json!({
            "pob_code": code,
            "breakdowns": []
        });
        let (mut revision, initial) = start(&request.to_string()).unwrap();
        assert_eq!(parsed(&initial), full(&request));
        let _after_start = ITEM_PARSE_CALLS.get();
        let zero_parse = |revision: &mut u32, input: Value, request: &mut Value| -> Value {
            let before = ITEM_PARSE_CALLS.get();
            let (next, response) = patch(*revision, &input.to_string()).unwrap();
            *revision = next;
            assert_eq!(ITEM_PARSE_CALLS.get() - before, 0);
            assert_eq!(parsed(&response), full(request));
            parsed(&response)
        };

        // Level only: the class inherits the imported baseline. Then an all-null
        // patch restores the imported identity entirely.
        let mut leveled = request.clone();
        leveled["character"] = json!({"level": 90});
        zero_parse(
            &mut revision,
            json!({"op":"character", "level": 90}),
            &mut leveled,
        );
        zero_parse(&mut revision, json!({"op":"character"}), &mut request);
        zero_parse(
            &mut revision,
            json!({"op":"character", "level": null, "class_name": null, "ascendancy_name": null}),
            &mut request,
        );

        // Custom modifier blocks replace, then null restores the imported inputs.
        let blocks = json!([{"title": "test", "enabled": true, "text": "+200 to maximum Life"}]);
        let mut with_blocks = request.clone();
        with_blocks["custom_modifier_blocks"] = blocks.clone();
        zero_parse(
            &mut revision,
            json!({"op":"custom_modifier_blocks", "blocks": blocks}),
            &mut with_blocks,
        );
        zero_parse(
            &mut revision,
            json!({"op":"custom_modifier_blocks", "blocks": null}),
            &mut request,
        );

        // Calculation options reset to defaults on explicit null.
        let mut effective = request.clone();
        effective["mode_effective"] = json!(false);
        zero_parse(
            &mut revision,
            json!({"op":"calc_options", "mode_effective": false}),
            &mut effective,
        );
        zero_parse(
            &mut revision,
            json!({"op":"calc_options", "mode_effective": null}),
            &mut request,
        );
        let mut tiered = request.clone();
        tiered["enemy_tier"] = json!("pinnacle");
        zero_parse(
            &mut revision,
            json!({"op":"calc_options", "enemy_tier": "pinnacle"}),
            &mut tiered,
        );
        zero_parse(
            &mut revision,
            json!({"op":"calc_options", "enemy_tier": null}),
            &mut request,
        );
    }

    #[test]
    fn flask_active_toggles_repartition_in_input_order_without_reparsing() {
        init();
        let life_flask = "Rarity: NORMAL\nUltimate Life Flask\nImplicits: 0\n+40% to Fire Resistance during effect";
        let mana_flask = "Rarity: NORMAL\nUltimate Mana Flask\nImplicits: 0";
        let charm = "Rarity: NORMAL\nRuby Charm\nImplicits: 0";
        let flasks = json!([
            {"slot":"Flask 1","text": life_flask, "active": false},
            {"slot":"Flask 2","text": mana_flask, "active": true},
            {"slot":"Charm 1","text": charm, "active": true},
        ]);
        let mut request = json!({
            "character": {"level": 80, "class_name": "Huntress"},
            "items": [],
            "flasks": flasks,
            "breakdowns": []
        });
        let (mut revision, initial) = start(&request.to_string()).unwrap();
        assert_eq!(parsed(&initial), full(&request));
        let initial_parsed = parsed(&initial);

        // Toggle Flask 1 on and Charm 1 off; the input order is the flask list's.
        let input = json!({"op":"flask_active", "slots": [
            {"slot":"Flask 1","active": true},
            {"slot":"Flask 2","active": true},
            {"slot":"Charm 1","active": false},
        ]});
        let before = ITEM_PARSE_CALLS.get();
        let (next, response) = patch(revision, &input.to_string()).unwrap();
        revision = next;
        assert_eq!(ITEM_PARSE_CALLS.get() - before, 0);
        for flask in request["flasks"].as_array_mut().unwrap() {
            let active = flask["slot"] != "Charm 1";
            flask["active"] = json!(active);
        }
        let expected = full(&request);
        assert_eq!(parsed(&response), expected);
        // The toggle actually changes the outcome for at least one stat row.
        assert_ne!(parsed(&response), initial_parsed);

        // An unknown or unparsed slot is rejected before mutating anything.
        let bad = json!({"op":"flask_active", "slots": [{"slot":"Flask 3","active": true}]});
        assert!(patch(revision, &bad.to_string()).is_err());
    }

    #[test]
    fn failed_calc_options_render_rolls_back_request_inputs_and_revision() {
        init();
        let request = json!({
            "character": {"level": 70, "class_name": "Witch"},
            "items": [{"slot":"ring1","text": RING}],
            "full_dps": true,
            "breakdowns": []
        });
        let (revision, initial) = start(&request.to_string()).unwrap();
        let initial = parsed(&initial);
        // An unknown enemy tier fails inside the calculation options: the patch
        // must not commit the request mutation or the revision.
        let bad = json!({"op":"calc_options", "enemy_tier": "demigod"});
        let error = patch(revision, &bad.to_string()).unwrap_err();
        assert!(
            format!("{error:?}").contains("unknown enemy_tier"),
            "{error:?}"
        );
        let (next, after) = patch(
            revision,
            r#"{"op":"config_input","key":"conditionMoving","value":null}"#,
        )
        .unwrap();
        assert_eq!(parsed(&after), initial);
        // A valid calc-options patch still commits on the same revision chain.
        let mut tiered = request.clone();
        tiered["enemy_tier"] = json!("pinnacle");
        let (_, after) = patch(
            next,
            &json!({"op":"calc_options", "enemy_tier": "pinnacle"}).to_string(),
        )
        .unwrap();
        assert_eq!(parsed(&after), full(&tiered));
    }
}
