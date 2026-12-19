//! `pobr build` editing additions: `patch`, `set-character`, and `loadout`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::rc::Rc;

use pobr_build::api::decode;
use pobr_build::api::edit_session::{BuildPatchInput, EditSession, PatchSlotItem};
use pobr_build::api::encode;
use pobr_build::api::request::{SlotItemInput, SocketGroupInput, WeaponSwapInput};
use pobr_build::build_session::EquipmentTarget;
use pobr_gamedata::ResolveOptions;
use pobr_rules::ingest::item_text::parse_pob_xml_item;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::CliFailure;
use crate::output::{CsvBuilder, OutputFormat, render_kv_csv, render_kv_text};
use crate::runtime::{BuildDoc, RuntimeData, finish_mutation, read_text_or_file};
use crate::session::{SavedGem, SavedSession, SavedSocketGroup};

// ---------------------------------------------------------------------------
// 1. `pobr build patch`
// ---------------------------------------------------------------------------

pub struct BuildPatchOpts {
    pub build_source: String,
    pub patch_inline: Option<String>,
    pub patch_file: Option<String>,
    pub out: Option<PathBuf>,
    pub dry_run: bool,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn build_patch(
    opts: &BuildPatchOpts,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    let raw_patch = read_text_or_file(opts.patch_file.as_deref(), opts.patch_inline.as_deref())?;
    let trimmed = raw_patch.trim();
    if trimmed.is_empty() {
        return Err(CliFailure::bad_request("patch JSON input is empty"));
    }

    // Parse twice: once for `EditSession` validation/recalculation and once for
    // mutating `.pobr.json` (`BuildPatchInput` is intentionally non-Clone).
    let engine_patch: BuildPatchInput = serde_json::from_str(trimmed)
        .map_err(|e| CliFailure::bad_request(format!("invalid BuildPatchInput JSON: {e}")))?;
    let state_patch: BuildPatchInput = serde_json::from_str(trimmed)
        .map_err(|e| CliFailure::bad_request(format!("invalid BuildPatchInput JSON: {e}")))?;

    let mut doc = BuildDoc::open_editable(&opts.build_source)?;
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;

    // Validate and run patch atomically through the shared `EditSession` engine.
    let initial_req = doc.session()?.to_encode_request_json().to_string();
    let localize = |text: &str| rt.localize_input(text);
    let (mut edit_session, _, _) = EditSession::start(
        &initial_req,
        &rt.data,
        || Ok(Rc::clone(&rt.game)),
        env!("CARGO_PKG_VERSION"),
        localize,
        parse_pob_xml_item,
        || Ok(1),
    )?;
    let (revision, calc_json) = edit_session.apply_patch(
        engine_patch,
        &rt.data,
        || Ok(Rc::clone(&rt.game)),
        env!("CARGO_PKG_VERSION"),
        localize,
        parse_pob_xml_item,
        || Ok(2),
    )?;

    // Mirror the validated patch onto the persisted `SavedSession` using the pre-patch
    // session as the reset baseline (matching `EditSession::start`).
    let baseline = doc.session()?.clone();
    apply_patch_to_session(doc.session_mut()?, state_patch, Some(&baseline))?;
    crate::session::normalize_calc_params(&mut doc.session_mut()?.state.params);
    doc.session()?.validate()?;

    let (dest, serialized) = doc.persist(opts.out.as_deref(), opts.dry_run)?;
    let calc_val: Value = serde_json::from_str(&calc_json)?;
    let dps = crate::calc_cmd::stat_val(&calc_val, "TotalDPS");
    let life = crate::calc_cmd::stat_val(&calc_val, "Life");
    let ehp = crate::calc_cmd::stat_val(&calc_val, "TotalEHP");

    if let Some(path) = dest {
        let receipt = json!({
            "ok": true,
            "op": "patch",
            "revision": revision,
            "dry_run": opts.dry_run,
            "path": path.display().to_string(),
            "dps": dps,
            "life": life,
            "ehp": ehp,
        });
        let rows = vec![
            ("status", "ok".to_string()),
            (
                "action",
                if opts.dry_run { "dry_run" } else { "patched" }.to_string(),
            ),
            ("path", path.display().to_string()),
            ("revision", revision.to_string()),
            ("dps", crate::runtime::fmt_num(dps)),
            ("life", crate::runtime::fmt_num(life)),
            ("ehp", crate::runtime::fmt_num(ehp)),
        ];
        return match format {
            OutputFormat::JsonPretty | OutputFormat::JsonCompact => format.format_json(&receipt),
            OutputFormat::Csv => Ok(render_kv_csv(rows)),
            OutputFormat::Auto | OutputFormat::Text => Ok(render_kv_text(rows)),
        };
    }

    let val: Value = serde_json::from_str(&serialized)?;
    format.format_json_document(&val, is_tty)
}

fn socket_group_input_to_saved(input: SocketGroupInput) -> SavedSocketGroup {
    SavedSocketGroup {
        full_dps_enabled: input.full_dps_enabled,
        include_in_full_dps: Some(input.include_in_full_dps),
        group_count: input.group_count,
        weapon_set: input.weapon_set,
        weapon_set_mask: input.weapon_set_mask,
        slot: input.slot,
        enabled: input.enabled,
        main_active_skill: input.main_active_skill,
        source: input.source,
        gems: input
            .gems
            .into_iter()
            .map(|g| SavedGem {
                enabled: g.enabled,
                count: g.count,
                enable_global_1: g.enable_global_1,
                enable_global_2: g.enable_global_2,
                skill_id: g.skill_id,
                level: g.level,
                quality: g.quality,
                stat_set_index: g.stat_set_index,
                stat_set_indexes: g.stat_set_indexes,
                name_spec: g.name_spec,
                corrupted: g.corrupted,
                minion: g.minion,
                minion_skill: g.minion_skill,
            })
            .collect(),
    }
}

fn merge_patch_slot_items(
    rows: Vec<PatchSlotItem>,
    existing: &[SlotItemInput],
) -> Result<Vec<SlotItemInput>, CliFailure> {
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let text = match row.text {
            Some(t) => t,
            None => existing
                .iter()
                .find(|item| item.slot == row.slot)
                .map(|item| item.text.clone())
                .ok_or_else(|| {
                    CliFailure::bad_request(format!(
                        "equipment row for slot {:?} omits text and has no retained item",
                        row.slot
                    ))
                })?,
        };
        out.push(SlotItemInput {
            slot: row.slot,
            text,
        });
    }
    Ok(out)
}

fn parse_attr_map(raw: BTreeMap<String, String>) -> Result<BTreeMap<u32, String>, CliFailure> {
    raw.into_iter()
        .map(|(k, v)| {
            let id = k
                .parse::<u32>()
                .map_err(|_| CliFailure::bad_request(format!("invalid attribute node id: {k}")))?;
            Ok((id, v))
        })
        .collect()
}

fn apply_patch_to_session(
    session: &mut SavedSession,
    patch: BuildPatchInput,
    baseline: Option<&SavedSession>,
) -> Result<(), CliFailure> {
    let st = &mut session.state;
    match patch {
        BuildPatchInput::Compound { patches } => {
            for p in patches {
                apply_patch_to_session(session, p, baseline)?;
            }
        }
        BuildPatchInput::ConfigInput { key, value } => {
            if value.is_null() {
                st.params.config_inputs.remove(&key);
            } else {
                st.params.config_inputs.insert(key, value);
            }
        }
        BuildPatchInput::EquipmentSlot {
            target,
            slot,
            text,
            index,
        } => {
            let list = match target {
                EquipmentTarget::Active => &mut st.items,
                EquipmentTarget::Alternate => {
                    &mut st
                        .weapon_swap
                        .get_or_insert_with(|| WeaponSwapInput {
                            active: 1,
                            alternate_items: Vec::new(),
                            third_items: None,
                            exclusive_nodes: [Vec::new(), Vec::new()],
                            third_exclusive_nodes: None,
                        })
                        .alternate_items
                }
                EquipmentTarget::Third => st
                    .weapon_swap
                    .get_or_insert_with(|| WeaponSwapInput {
                        active: 1,
                        alternate_items: Vec::new(),
                        third_items: Some(Vec::new()),
                        exclusive_nodes: [Vec::new(), Vec::new()],
                        third_exclusive_nodes: None,
                    })
                    .third_items
                    .get_or_insert_with(Vec::new),
            };
            list.retain(|item| item.slot != slot);
            if let Value::String(t) = text {
                let pos = index.unwrap_or(list.len()).min(list.len());
                list.insert(pos, SlotItemInput { slot, text: t });
            }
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
            if let Some(rows) = items {
                st.items = merge_patch_slot_items(rows, &st.items)?;
            }
            if alternate_items.is_some()
                || third_items.is_some()
                || active.is_some()
                || exclusive_nodes.is_some()
                || third_exclusive_nodes.is_some()
            {
                let swap = st.weapon_swap.get_or_insert_with(|| WeaponSwapInput {
                    active: 1,
                    alternate_items: Vec::new(),
                    third_items: None,
                    exclusive_nodes: [Vec::new(), Vec::new()],
                    third_exclusive_nodes: None,
                });
                if let Some(a) = active {
                    swap.active = a;
                }
                if let Some(rows) = alternate_items {
                    swap.alternate_items = merge_patch_slot_items(rows, &swap.alternate_items)?;
                }
                if let Some(rows) = third_items {
                    let prev = swap.third_items.as_deref().unwrap_or(&[]);
                    swap.third_items = Some(merge_patch_slot_items(rows, prev)?);
                }
                if let Some(excl) = exclusive_nodes {
                    swap.exclusive_nodes = excl;
                }
                if let Some(third_excl) = third_exclusive_nodes {
                    swap.third_exclusive_nodes = Some(third_excl);
                }
            }
            if let Some(nodes) = allocated_nodes {
                st.allocated_nodes = nodes;
            }
            if let Some(choices) = attribute_choices {
                st.attribute_choices = parse_attr_map(choices)?;
            }
        }
        BuildPatchInput::Tree {
            allocated_nodes,
            attribute_choices,
        } => {
            if let Some(nodes) = allocated_nodes {
                st.allocated_nodes = nodes;
            }
            if let Some(choices) = attribute_choices {
                st.attribute_choices = parse_attr_map(choices)?;
            }
        }
        BuildPatchInput::Skills {
            socket_groups,
            main_socket_group,
            full_dps: _,
        } => {
            if let Some(groups) = socket_groups {
                st.socket_groups = groups
                    .into_iter()
                    .map(socket_group_input_to_saved)
                    .collect();
            }
            if let Some(main) = main_socket_group {
                st.params.main_socket_group =
                    main.or_else(|| baseline.and_then(|b| b.state.params.main_socket_group));
            }
        }
        BuildPatchInput::Character {
            level,
            class_name,
            ascendancy_name,
        } => {
            if let Some(lvl) = level {
                st.character.level = lvl
                    .or_else(|| baseline.map(|b| b.state.character.level))
                    .unwrap_or(st.character.level);
            }
            if let Some(cls) = class_name {
                st.character.class_name = cls
                    .or_else(|| baseline.map(|b| b.state.character.class_name.clone()))
                    .unwrap_or_else(|| st.character.class_name.clone());
            }
            if let Some(asc) = ascendancy_name {
                st.character.ascendancy_name = asc
                    .or_else(|| baseline.map(|b| b.state.character.ascendancy_name.clone()))
                    .unwrap_or_default();
            }
        }
        BuildPatchInput::CustomModifierBlocks { blocks } => {
            if blocks.is_null() {
                st.params.custom_modifier_blocks = None;
            } else {
                st.params.custom_modifier_blocks = Some(
                    serde_json::from_value(blocks)
                        .map_err(|e| CliFailure::bad_request(format!("invalid blocks: {e}")))?,
                );
                st.params.extra_modifiers = None;
            }
        }
        BuildPatchInput::CalcOptions {
            mode_effective: _,
            enemy_tier,
        } => {
            if let Some(tier) = enemy_tier {
                st.params.enemy_tier = tier;
            }
        }
        BuildPatchInput::FlaskActive { slots } => {
            let mut next = Vec::with_capacity(slots.len());
            for entry in slots {
                let mut found = st
                    .flasks
                    .iter()
                    .find(|f| f.slot == entry.slot)
                    .cloned()
                    .ok_or_else(|| {
                        CliFailure::bad_request(format!(
                            "flask slot {:?} is not equipped in build",
                            entry.slot
                        ))
                        .with_slot(&entry.slot)
                    })?;
                found.active = entry.active;
                next.push(found);
            }
            st.flasks = next;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 2. `pobr build set-character`
// ---------------------------------------------------------------------------

pub struct SetCharacterOpts {
    pub build_source: String,
    pub level: Option<u32>,
    pub class_name: Option<String>,
    pub ascendancy_name: Option<String>,
    pub out: Option<PathBuf>,
    pub dry_run: bool,
    pub resolve_opts: ResolveOptions,
}

pub fn build_set_character(
    opts: &SetCharacterOpts,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    if opts.level.is_none() && opts.class_name.is_none() && opts.ascendancy_name.is_none() {
        return Err(CliFailure::bad_request(
            "specify at least one of --level, --class, or --ascendancy",
        ));
    }

    let mut doc = BuildDoc::open_editable(&opts.build_source)?;
    let game = match pobr_gamedata::resolve_data_location(&opts.resolve_opts) {
        Ok(loc) => Some(loc.load()?),
        Err(_) if opts.resolve_opts.data_dir.is_none() && opts.resolve_opts.data_pack.is_none() => {
            None
        }
        Err(err) => return Err(err.into()),
    };

    let session = doc.session_mut()?;
    if let Some(level) = opts.level {
        if !(1..=100).contains(&level) {
            return Err(CliFailure::bad_request(format!(
                "character level must be between 1 and 100, got {level}"
            )));
        }
        session.state.character.level = level;
    }

    let requested_class = opts
        .class_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let requested_asc = opts.ascendancy_name.as_deref().map(str::trim);

    if let Some(game) = &game
        && (requested_class.is_some() || requested_asc.is_some())
    {
        let meta = game.passive_tree_meta()?;
        let effective_class_name = requested_class.unwrap_or(&session.state.character.class_name);
        let class_def = meta
            .classes
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(effective_class_name))
            .ok_or_else(|| {
                let valid: Vec<&str> = meta.classes.iter().map(|c| c.name.as_str()).collect();
                CliFailure::bad_request(format!(
                    "unknown class {effective_class_name:?}; available: {}",
                    valid.join(", ")
                ))
            })?;
        if requested_class.is_some() {
            session.state.character.class_name = class_def.name.clone();
            // Clear ascendancy if it no longer belongs to the newly selected class and none was passed.
            if requested_asc.is_none()
                && !session.state.character.ascendancy_name.is_empty()
                && !class_def
                    .ascendancies
                    .iter()
                    .any(|a| a.name == session.state.character.ascendancy_name)
            {
                session.state.character.ascendancy_name.clear();
            }
        }
        if let Some(asc) = requested_asc {
            if asc.is_empty() || asc.eq_ignore_ascii_case("none") {
                session.state.character.ascendancy_name.clear();
            } else {
                let found = class_def
                    .ascendancies
                    .iter()
                    .find(|a| a.name.eq_ignore_ascii_case(asc) || a.id.eq_ignore_ascii_case(asc))
                    .ok_or_else(|| {
                        let valid: Vec<&str> = class_def
                            .ascendancies
                            .iter()
                            .map(|a| a.name.as_str())
                            .collect();
                        CliFailure::bad_request(format!(
                            "unknown ascendancy {asc:?} for class {}; available: {}",
                            class_def.name,
                            valid.join(", ")
                        ))
                    })?;
                session.state.character.ascendancy_name = found.name.clone();
            }
        }
    } else {
        if let Some(cls) = requested_class {
            session.state.character.class_name = cls.to_string();
        }
        if let Some(asc) = requested_asc {
            if asc.is_empty() || asc.eq_ignore_ascii_case("none") {
                session.state.character.ascendancy_name.clear();
            } else {
                session.state.character.ascendancy_name = asc.to_string();
            }
        }
    }

    let detail = {
        let ch = &doc.session()?.state.character;
        let asc = if ch.ascendancy_name.is_empty() {
            "Unascended"
        } else {
            ch.ascendancy_name.as_str()
        };
        format!("Lv{} {} ({asc})", ch.level, ch.class_name)
    };
    finish_mutation(
        &doc,
        "set-character",
        Some(detail),
        opts.out.as_deref(),
        opts.dry_run,
        format,
        is_tty,
    )
}

// ---------------------------------------------------------------------------
// 3. `pobr build loadout`
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoadoutEntry {
    pub index: usize,
    pub name: String,
    pub active: bool,
    pub tree: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skill: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LoadoutListReport {
    pub loadouts: Vec<LoadoutEntry>,
    pub active_loadout: Option<usize>,
}

pub enum LoadoutOp {
    List,
    Switch {
        target: String,
        tree: Option<usize>,
        item: Option<usize>,
        skill: Option<usize>,
        config: Option<usize>,
    },
    Copy {
        name: String,
        from: Option<String>,
        kind: Option<String>,
    },
    Rename {
        name: String,
        target: Option<String>,
        kind: Option<String>,
    },
    Delete {
        target: Option<String>,
        kind: Option<String>,
    },
}

pub struct LoadoutOpts {
    pub build_source: String,
    pub op: LoadoutOp,
    pub out: Option<PathBuf>,
    pub dry_run: bool,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

/// Encodes the live session (preserving multi-set XML via `base_code`) so local edits
/// are never lost before loadout switching or management.
fn ensure_pob_code(session: &SavedSession, rt: &RuntimeData) -> Result<String, CliFailure> {
    let req_json = session.to_encode_request_json().to_string();
    let code = encode::encode_build_json(
        &req_json,
        || Ok(Rc::clone(&rt.data)),
        || Ok(Rc::clone(&rt.game)),
        |text| rt.localize_input(text),
    )?;
    Ok(code)
}

#[derive(Debug, Clone)]
struct NamedSetEntry {
    id: usize,
    title: String,
    active: bool,
}

fn decode_named_sets_from_code(
    code: &str,
    classes: &[pobr_data::catalog::tree::PassiveClass],
    kind: &str,
) -> Result<Vec<NamedSetEntry>, CliFailure> {
    let (sets_key, active_key) = match kind {
        "config" => ("config_sets", "active_config_set"),
        "skill" => ("skill_sets", "active_skill_set"),
        other => {
            return Err(CliFailure::bad_request(format!(
                "unknown set kind {other:?}; expected `config` or `skill`"
            )));
        }
    };
    let raw = decode::decode_build_json_with_classes(code, classes)?;
    let val: Value = serde_json::from_str(&raw)?;
    let active_id = val.get(active_key).and_then(Value::as_u64).unwrap_or(1) as usize;
    let raw_sets = val
        .get(sets_key)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut sets = Vec::with_capacity(raw_sets.len().max(1));
    for item in raw_sets {
        let id = item.get("id").and_then(Value::as_u64).unwrap_or(1) as usize;
        let title = item
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("Default")
            .to_string();
        sets.push(NamedSetEntry {
            id,
            title,
            active: id == active_id,
        });
    }
    if sets.is_empty() {
        sets.push(NamedSetEntry {
            id: 1,
            title: "Default".to_string(),
            active: true,
        });
    }
    Ok(sets)
}

fn resolve_named_set<'a>(
    sets: &'a [NamedSetEntry],
    selector: &str,
    kind: &str,
) -> Result<&'a NamedSetEntry, CliFailure> {
    let trimmed = selector.trim();
    if let Some(found) = sets.iter().find(|s| s.title.eq_ignore_ascii_case(trimmed)) {
        return Ok(found);
    }
    if let Ok(num) = trimmed.parse::<usize>() {
        if let Some(found) = sets.iter().find(|s| s.id == num) {
            return Ok(found);
        }
        if let Some(found) = sets.get(num) {
            return Ok(found);
        }
    }
    let names: Vec<String> = sets
        .iter()
        .map(|s| format!("{}:{}", s.id, s.title))
        .collect();
    Err(CliFailure::bad_request(format!(
        "{kind} set {selector:?} not found; available: {}",
        names.join(", ")
    )))
}

fn decode_loadouts_from_code(
    code: &str,
    classes: &[pobr_data::catalog::tree::PassiveClass],
) -> Result<LoadoutListReport, CliFailure> {
    let raw = decode::decode_build_json_with_classes(code, classes)?;
    let val: Value = serde_json::from_str(&raw)?;
    let active_loadout = val
        .get("active_loadout")
        .and_then(Value::as_u64)
        .map(|n| n as usize);
    let raw_loadouts = val
        .get("loadouts")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut loadouts = Vec::with_capacity(raw_loadouts.len().max(1));
    if raw_loadouts.is_empty() {
        loadouts.push(LoadoutEntry {
            index: 0,
            name: "Default".to_string(),
            active: true,
            tree: 1,
            item: Some(1),
            skill: Some(1),
            config: Some(1),
        });
    } else {
        for (idx, item) in raw_loadouts.into_iter().enumerate() {
            loadouts.push(LoadoutEntry {
                index: idx,
                name: item
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("Default")
                    .to_string(),
                active: active_loadout == Some(idx),
                tree: item.get("tree").and_then(Value::as_u64).unwrap_or(1) as usize,
                item: item.get("item").and_then(Value::as_u64).map(|n| n as usize),
                skill: item
                    .get("skill")
                    .and_then(Value::as_u64)
                    .map(|n| n as usize),
                config: item
                    .get("config")
                    .and_then(Value::as_u64)
                    .map(|n| n as usize),
            });
        }
    }
    Ok(LoadoutListReport {
        loadouts,
        active_loadout,
    })
}

fn resolve_loadout<'a>(
    list: &'a [LoadoutEntry],
    selector: &str,
) -> Result<&'a LoadoutEntry, CliFailure> {
    if let Ok(idx) = selector.trim().parse::<usize>()
        && let Some(entry) = list.get(idx)
    {
        return Ok(entry);
    }
    list.iter()
        .find(|e| e.name.eq_ignore_ascii_case(selector.trim()))
        .ok_or_else(|| {
            let names: Vec<String> = list
                .iter()
                .map(|e| format!("{}:{}", e.index, e.name))
                .collect();
            CliFailure::bad_request(format!(
                "loadout {selector:?} not found; available: {}",
                names.join(", ")
            ))
        })
}

pub fn build_loadout(
    opts: &LoadoutOpts,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    match &opts.op {
        LoadoutOp::List => {
            let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref()).ok();
            let session = BuildDoc::load_readonly(&opts.build_source, rt.as_ref())?;
            let report = if let Some(code) = session
                .state
                .pob_code
                .as_deref()
                .map(str::trim)
                .filter(|c| !c.is_empty())
            {
                let classes = rt
                    .as_ref()
                    .map(|r| r.data.passive_classes.as_slice())
                    .unwrap_or(&[]);
                decode_loadouts_from_code(code, classes)?
            } else {
                LoadoutListReport {
                    loadouts: vec![LoadoutEntry {
                        index: 0,
                        name: "Default".to_string(),
                        active: true,
                        tree: 1,
                        item: Some(1),
                        skill: Some(1),
                        config: Some(1),
                    }],
                    active_loadout: Some(0),
                }
            };
            match format {
                OutputFormat::JsonPretty | OutputFormat::JsonCompact => format.format_json(&report),
                OutputFormat::Auto | OutputFormat::Csv => {
                    let mut csv = CsvBuilder::new(&["index", "name", "active"]);
                    for l in &report.loadouts {
                        let idx_str = l.index.to_string();
                        csv.row([
                            idx_str.as_str(),
                            l.name.as_str(),
                            if l.active { "true" } else { "false" },
                        ]);
                    }
                    Ok(csv.finish())
                }
                OutputFormat::Text => {
                    let mut s = String::new();
                    for l in &report.loadouts {
                        let mark = if l.active { "*" } else { " " };
                        let _ = writeln!(s, "{mark}[{}] {}", l.index, l.name);
                    }
                    Ok(s)
                }
            }
        }
        LoadoutOp::Switch {
            target,
            tree,
            item,
            skill,
            config,
        } => {
            let mut doc = BuildDoc::open_editable(&opts.build_source)?;
            let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
            let code = ensure_pob_code(doc.session()?, &rt)?;
            let report = decode_loadouts_from_code(&code, &rt.data.passive_classes)?;
            let chosen = resolve_loadout(&report.loadouts, target)?;
            let req = json!({
                "code": code,
                "tree": tree.unwrap_or(chosen.tree),
                "item": item.or(chosen.item),
                "skill": skill.or(chosen.skill),
                "config": config.or(chosen.config),
            });
            let selected_raw = decode::decode_build_loadout_json_with_classes(
                &req.to_string(),
                &rt.data.passive_classes,
            )?;
            let selected_val: Value = serde_json::from_str(&selected_raw)?;
            let new_code = selected_val
                .get("code")
                .and_then(Value::as_str)
                .map(str::to_string);
            let data_ver = doc
                .session()?
                .data_version
                .clone()
                .or_else(|| rt.data_version());
            let (switched, _) = SavedSession::from_decoded_json(&selected_raw, new_code, data_ver)?;
            *doc.session_mut()? = switched;
            finish_mutation(
                &doc,
                "loadout-switch",
                Some(format!(
                    "switched to loadout [{}] {}",
                    chosen.index, chosen.name
                )),
                opts.out.as_deref(),
                opts.dry_run,
                format,
                is_tty,
            )
        }
        LoadoutOp::Copy { name, from, kind }
        | LoadoutOp::Rename {
            name,
            target: from,
            kind,
        } => {
            let is_copy = matches!(opts.op, LoadoutOp::Copy { .. });
            let (op_name, receipt_op, detail) = if is_copy {
                (
                    "duplicate",
                    "loadout-copy",
                    format!("copied loadout as {name:?}"),
                )
            } else {
                (
                    "rename",
                    "loadout-rename",
                    format!("renamed loadout to {name:?}"),
                )
            };
            let mut doc = BuildDoc::open_editable(&opts.build_source)?;
            let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
            let code = ensure_pob_code(doc.session()?, &rt)?;
            let req = if let Some(kind_str) = kind.as_deref() {
                let sets = decode_named_sets_from_code(&code, &rt.data.passive_classes, kind_str)?;
                let chosen = match from.as_deref() {
                    Some(sel) => Some(resolve_named_set(&sets, sel, kind_str)?),
                    None => sets.iter().find(|s| s.active).or_else(|| sets.first()),
                };
                json!({
                    "kind": kind_str,
                    "code": code,
                    "op": op_name,
                    "name": name,
                    "skill": (kind_str == "skill").then(|| chosen.map(|c| c.id)).flatten(),
                    "config": (kind_str == "config").then(|| chosen.map(|c| c.id)).flatten(),
                })
            } else {
                let report = decode_loadouts_from_code(&code, &rt.data.passive_classes)?;
                let chosen = match from.as_deref() {
                    Some(sel) => Some(resolve_loadout(&report.loadouts, sel)?),
                    None => report.loadouts.iter().find(|l| l.active),
                };
                json!({
                    "kind": kind,
                    "code": code,
                    "op": op_name,
                    "name": name,
                    "tree": chosen.map(|c| c.tree),
                    "item": chosen.and_then(|c| c.item),
                    "skill": chosen.and_then(|c| c.skill),
                    "config": chosen.and_then(|c| c.config),
                })
            };
            let new_code_json = decode::manage_loadout_json(&req.to_string())?;
            let new_code: String = serde_json::from_str(&new_code_json)?;
            refresh_session_from_pob_code(&mut doc, new_code, &rt)?;
            finish_mutation(
                &doc,
                receipt_op,
                Some(detail),
                opts.out.as_deref(),
                opts.dry_run,
                format,
                is_tty,
            )
        }
        LoadoutOp::Delete { target, kind } => {
            let mut doc = BuildDoc::open_editable(&opts.build_source)?;
            let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
            let code = ensure_pob_code(doc.session()?, &rt)?;
            let (req, detail) = if let Some(kind_str) = kind.as_deref() {
                let sets = decode_named_sets_from_code(&code, &rt.data.passive_classes, kind_str)?;
                if sets.len() < 2 {
                    return Err(CliFailure::bad_request(format!(
                        "cannot delete the only remaining {kind_str} set"
                    )));
                }
                let chosen = match target.as_deref() {
                    Some(sel) => resolve_named_set(&sets, sel, kind_str)?,
                    None => sets
                        .iter()
                        .find(|s| s.active)
                        .or_else(|| sets.first())
                        .ok_or_else(|| {
                            CliFailure::bad_request(format!(
                                "no {kind_str} sets available to delete"
                            ))
                        })?,
                };
                (
                    json!({
                        "kind": kind_str,
                        "code": code,
                        "op": "remove",
                        "skill": (kind_str == "skill").then_some(chosen.id),
                        "config": (kind_str == "config").then_some(chosen.id),
                    }),
                    format!("deleted {kind_str} set [{}] {}", chosen.id, chosen.title),
                )
            } else {
                let report = decode_loadouts_from_code(&code, &rt.data.passive_classes)?;
                if report.loadouts.len() < 2 {
                    return Err(CliFailure::bad_request(
                        "cannot delete the only remaining loadout",
                    ));
                }
                let chosen = match target.as_deref() {
                    Some(sel) => resolve_loadout(&report.loadouts, sel)?,
                    None => report
                        .loadouts
                        .iter()
                        .find(|l| l.active)
                        .or_else(|| report.loadouts.first())
                        .ok_or_else(|| {
                            CliFailure::bad_request("no loadouts available to delete")
                        })?,
                };
                (
                    json!({
                        "kind": kind,
                        "code": code,
                        "op": "remove",
                        "tree": chosen.tree,
                        "item": chosen.item,
                        "skill": chosen.skill,
                        "config": chosen.config,
                    }),
                    format!("deleted loadout [{}] {}", chosen.index, chosen.name),
                )
            };
            let new_code_json = decode::manage_loadout_json(&req.to_string())?;
            let new_code: String = serde_json::from_str(&new_code_json)?;
            refresh_session_from_pob_code(&mut doc, new_code, &rt)?;
            finish_mutation(
                &doc,
                "loadout-delete",
                Some(detail),
                opts.out.as_deref(),
                opts.dry_run,
                format,
                is_tty,
            )
        }
    }
}

/// Synchronizes `doc`'s active session state with an updated multi-set PoB code
/// so active skills/config/tree/items match the set selected by `manage_loadout_json`.
fn refresh_session_from_pob_code(
    doc: &mut BuildDoc,
    new_code: String,
    rt: &RuntimeData,
) -> Result<(), CliFailure> {
    let decoded = decode::decode_build_json_with_classes(&new_code, &rt.data.passive_classes)?;
    let (data_ver, prev_annotations) = {
        let prev = doc.session()?;
        (
            prev.data_version.clone().or_else(|| rt.data_version()),
            prev.state.annotations.clone(),
        )
    };
    let (mut updated, _) = SavedSession::from_decoded_json(&decoded, Some(new_code), data_ver)?;
    if updated.state.annotations.is_empty() && !prev_annotations.is_empty() {
        updated.state.annotations = prev_annotations;
    }
    *doc.session_mut()? = updated;
    Ok(())
}
