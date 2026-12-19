//! `pobr item` subcommands: `list`, `get`, `equip`, `unequip`, `flask`,
//! `parse`, `classify`, `normalize`, `augment-info`, `runes`, `reforge-runes`,
//! `unique`, `import-trade`, `fit`, `craft-base`, and `edit-lines`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::rc::Rc;

use pobr_build::api::catalog::{self, CatalystDisplayData};
use pobr_build::api::decode;
use pobr_build::api::item_ops;
use pobr_build::api::planner::{PlanRequest, PlanResponse};
use pobr_build::api::request::{SlotItemInput, UtilitySlotInput, WeaponSwapInput};
use pobr_gamedata::ResolveOptions;
use serde_json::{Value, json};

use crate::ParseItemRequest;
use crate::calc_cmd::CalcOverrides;
use crate::error::CliFailure;
use crate::io::atomic_write;
use crate::output::{CsvBuilder, OutputFormat, render_kv_csv, render_kv_text};
use crate::planner_fmt::{
    canonical_planner_slot, default_fit_slots, pct_delta, run_plan, session_to_typed_calc_request,
};
use crate::runtime::{
    BuildDoc, RuntimeData, apply_limit, canonical_slot_id, finish_mutation, fmt_num, fmt_pct,
    matches_search, read_text_or_file, summarize_item_text,
};

pub(crate) fn extract_item_text(raw: &str) -> Result<String, CliFailure> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CliFailure::bad_request("item input is empty"));
    }
    if trimmed.starts_with('{') {
        let val: Value = serde_json::from_str(trimmed)
            .map_err(|e| CliFailure::bad_request(format!("invalid JSON item draft: {e}")))?;
        if let Some(text) = val.get("text").and_then(Value::as_str) {
            return Ok(text.to_string());
        }
        return Err(CliFailure::bad_request(
            "JSON item draft must contain a string `text` field",
        ));
    }
    Ok(raw.to_string())
}

fn find_slot_item<'a>(
    session: &'a crate::session::SavedSession,
    slot_id: &str,
) -> Option<&'a SlotItemInput> {
    session
        .state
        .items
        .iter()
        .chain(&session.state.limbs)
        .chain(session.state.squire_items.iter().flatten())
        .chain(session.state.equipment_jewels.iter().flatten())
        .find(|i| i.slot.eq_ignore_ascii_case(slot_id))
}

fn find_slot_item_mut<'a>(
    session: &'a mut crate::session::SavedSession,
    slot_id: &str,
) -> Option<&'a mut SlotItemInput> {
    session
        .state
        .items
        .iter_mut()
        .chain(&mut session.state.limbs)
        .chain(session.state.squire_items.iter_mut().flatten())
        .chain(session.state.equipment_jewels.iter_mut().flatten())
        .find(|i| i.slot.eq_ignore_ascii_case(slot_id))
}

// ---------------------------------------------------------------------------
// 1. `pobr item list` & `get`
// ---------------------------------------------------------------------------

pub fn item_list(
    build_source: &str,
    resolve_opts: &ResolveOptions,
    lang: Option<&str>,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(resolve_opts, lang).ok();
    let session = BuildDoc::load_readonly(build_source, rt.as_ref())?;
    let all_items: Vec<&SlotItemInput> = session
        .state
        .items
        .iter()
        .chain(&session.state.limbs)
        .chain(session.state.squire_items.iter().flatten())
        .collect();

    if format.is_json() {
        let out: Vec<Value> = all_items
            .iter()
            .map(|item| {
                let (rarity, name, base, ilvl, runes) = summarize_item_text(&item.text);
                json!({
                    "slot": item.slot,
                    "rarity": rarity,
                    "name": name,
                    "base": base,
                    "ilvl": ilvl,
                    "runes": runes,
                    "text": item.text,
                })
            })
            .collect();
        return format.format_json(&out);
    }

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["slot", "rarity", "name", "base", "ilvl", "runes"]);
            for item in &all_items {
                let (rarity, name, base, ilvl, runes) = summarize_item_text(&item.text);
                csv.row([
                    item.slot.as_str(),
                    rarity.as_str(),
                    name.as_str(),
                    base.as_str(),
                    ilvl.as_str(),
                    &runes.to_string(),
                ]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            for item in &all_items {
                let (rarity, name, base, ilvl, runes) = summarize_item_text(&item.text);
                let title = if name.is_empty() {
                    base.clone()
                } else {
                    format!("{name} ({base})")
                };
                let _ = writeln!(
                    s,
                    "{}: [{rarity}] {title} ilvl={ilvl} runes={runes}",
                    item.slot
                );
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

pub fn item_get(
    build_source: &str,
    slot_raw: &str,
    resolve_opts: &ResolveOptions,
    lang: Option<&str>,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let slot_id = canonical_slot_id(slot_raw)?;
    let rt = RuntimeData::load(resolve_opts, lang).ok();
    let session = BuildDoc::load_readonly(build_source, rt.as_ref())?;
    let item = find_slot_item(&session, &slot_id).ok_or_else(|| {
        CliFailure::bad_request(format!("no item equipped in slot {slot_id}")).with_slot(&slot_id)
    })?;
    let (rarity, name, base, ilvl, runes) = summarize_item_text(&item.text);
    if format.is_json() {
        let parsed = rt
            .as_ref()
            .and_then(|r| {
                crate::parse_item_json_with_game_data(
                    &ParseItemRequest {
                        text: item.text.clone(),
                    },
                    &r.game,
                    r.locale.as_ref(),
                )
                .ok()
            })
            .and_then(|s| serde_json::from_str::<Value>(&s).ok());
        return format.format_json(&json!({
            "slot": item.slot,
            "rarity": rarity,
            "name": name,
            "base": base,
            "ilvl": ilvl,
            "runes": runes,
            "text": item.text,
            "parsed": parsed,
        }));
    }
    if format.is_csv() {
        return Ok(render_kv_csv(vec![
            ("slot", item.slot.clone()),
            ("rarity", rarity),
            ("name", name),
            ("base", base),
            ("ilvl", ilvl),
            ("runes", runes.to_string()),
            ("text", item.text.clone()),
        ]));
    }
    let mut s = String::new();
    let _ = writeln!(s, "slot: {}", item.slot);
    let _ = writeln!(s, "rarity: {rarity}");
    if !name.is_empty() {
        let _ = writeln!(s, "name: {name}");
    }
    let _ = writeln!(s, "base: {base}");
    if !ilvl.is_empty() {
        let _ = writeln!(s, "ilvl: {ilvl}");
    }
    let _ = writeln!(s, "runes: {runes}");
    let _ = writeln!(s, "---");
    s.push_str(item.text.trim());
    s.push('\n');
    Ok(s)
}

// ---------------------------------------------------------------------------
// 2. `pobr item equip` & `unequip`
// ---------------------------------------------------------------------------

pub struct ItemEquipOpts {
    pub build_source: String,
    pub slot: String,
    pub file_or_dash: Option<String>,
    pub text: Option<String>,
    pub weapon_set: Option<u8>,
    pub raw_skip_normalize: bool,
    pub out: Option<PathBuf>,
    pub dry_run: bool,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn item_equip(
    opts: &ItemEquipOpts,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    let slot_id = canonical_slot_id(&opts.slot)?;
    let raw = read_text_or_file(opts.file_or_dash.as_deref(), opts.text.as_deref())?;
    let mut item_text = extract_item_text(&raw)?;

    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    if !opts.raw_skip_normalize {
        item_text = crate::runtime::normalize_or_validate_item_text(
            &item_text,
            &rt,
            Some(slot_id.as_str()),
        )?;
    }

    if let Some(ws) = opts.weapon_set {
        if !matches!(ws, 1..=3) {
            return Err(CliFailure::bad_request(format!(
                "--set must be 1, 2, or 3, got {ws}"
            )));
        }
        if !matches!(slot_id.as_str(), "weapon1" | "weapon2") {
            return Err(
                CliFailure::bad_request("--set is only valid for weapon1 or weapon2")
                    .with_slot(&slot_id),
            );
        }
    }

    let mut doc = BuildDoc::open_editable(&opts.build_source)?;
    let session = doc.session_mut()?;
    let target_list: &mut Vec<SlotItemInput> =
        if pobr_build::api::limb_slot_from_id(&slot_id).is_ok() {
            &mut session.state.limbs
        } else if pobr_build::api::squire_slot_from_id(&slot_id).is_ok() {
            session.state.squire_items.get_or_insert_with(Vec::new)
        } else if let Some(ws) = opts.weapon_set
            && ws != session.active_weapon_set()
        {
            let swap = session
                .state
                .weapon_swap
                .get_or_insert_with(|| WeaponSwapInput {
                    active: 1,
                    alternate_items: Vec::new(),
                    third_items: None,
                    exclusive_nodes: [Vec::new(), Vec::new()],
                    third_exclusive_nodes: None,
                });
            let (alt_set, _) = crate::session::other_weapon_sets(swap.active);
            if ws == alt_set {
                &mut swap.alternate_items
            } else {
                swap.third_items.get_or_insert_with(Vec::new)
            }
        } else {
            &mut session.state.items
        };

    if let Some(existing) = target_list
        .iter_mut()
        .find(|i| i.slot.eq_ignore_ascii_case(&slot_id))
    {
        existing.slot = slot_id.clone();
        existing.text = item_text;
    } else {
        target_list.push(SlotItemInput {
            slot: slot_id.clone(),
            text: item_text,
        });
    }

    finish_mutation(
        &doc,
        "item-equip",
        Some(format!("equipped {slot_id}")),
        opts.out.as_deref(),
        opts.dry_run,
        format,
        is_tty,
    )
}

pub fn item_unequip(
    build_source: &str,
    slot_raw: &str,
    weapon_set: Option<u8>,
    out: Option<&std::path::Path>,
    dry_run: bool,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    let slot_id = canonical_slot_id(slot_raw)?;
    if let Some(ws) = weapon_set {
        if !matches!(ws, 1..=3) {
            return Err(CliFailure::bad_request(format!(
                "--set must be 1, 2, or 3, got {ws}"
            )));
        }
        if !matches!(slot_id.as_str(), "weapon1" | "weapon2") {
            return Err(
                CliFailure::bad_request("--set is only valid for weapon1 or weapon2")
                    .with_slot(&slot_id),
            );
        }
    }
    let mut doc = BuildDoc::open_editable(build_source)?;
    let session = doc.session_mut()?;

    let removed = if pobr_build::api::limb_slot_from_id(&slot_id).is_ok() {
        let n = session.state.limbs.len();
        session
            .state
            .limbs
            .retain(|i| !i.slot.eq_ignore_ascii_case(&slot_id));
        session.state.limbs.len() != n
    } else if pobr_build::api::squire_slot_from_id(&slot_id).is_ok() {
        session.state.squire_items.as_mut().is_some_and(|list| {
            let n = list.len();
            list.retain(|i| !i.slot.eq_ignore_ascii_case(&slot_id));
            list.len() != n
        })
    } else if let Some(ws) = weapon_set
        && ws != session.active_weapon_set()
    {
        session.state.weapon_swap.as_mut().is_some_and(|swap| {
            let (alt_set, _) = crate::session::other_weapon_sets(swap.active);
            let list = if ws == alt_set {
                &mut swap.alternate_items
            } else {
                swap.third_items.get_or_insert_with(Vec::new)
            };
            let n = list.len();
            list.retain(|i| !i.slot.eq_ignore_ascii_case(&slot_id));
            list.len() != n
        })
    } else {
        let n = session.state.items.len();
        session
            .state
            .items
            .retain(|i| !i.slot.eq_ignore_ascii_case(&slot_id));
        session.state.items.len() != n
    };

    if !removed {
        return Err(
            CliFailure::bad_request(format!("slot {slot_id} has no equipped item"))
                .with_slot(&slot_id),
        );
    }

    finish_mutation(
        &doc,
        "item-unequip",
        Some(format!("unequipped {slot_id}")),
        out,
        dry_run,
        format,
        is_tty,
    )
}

// ---------------------------------------------------------------------------
// 3. `pobr item flask` (`list`, `toggle`, `equip`, `unequip`)
// ---------------------------------------------------------------------------

pub enum FlaskOp {
    List,
    Toggle {
        target: String,
        active: Option<bool>,
    },
    Equip {
        slot: String,
        file_or_dash: Option<String>,
        text: Option<String>,
        inactive: bool,
    },
    Unequip {
        target: String,
    },
}

pub struct FlaskOpts {
    pub build_source: String,
    pub op: FlaskOp,
    pub out: Option<PathBuf>,
    pub dry_run: bool,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

fn canonical_utility_slot(raw: &str) -> Result<String, CliFailure> {
    let trimmed = raw.trim();
    if matches!(
        trimmed,
        "Flask 1"
            | "Flask 2"
            | "Charm 1"
            | "Charm 2"
            | "Charm 3"
            | "Charm 4"
            | "Charm 5"
            | "Charm 6"
    ) {
        return Ok(trimmed.to_string());
    }
    let lower = trimmed.to_ascii_lowercase().replace(['_', '-'], " ");
    match lower.as_str() {
        "1" | "flask 1" | "flask1" => Ok("Flask 1".to_string()),
        "2" | "flask 2" | "flask2" => Ok("Flask 2".to_string()),
        "charm 1" | "charm1" => Ok("Charm 1".to_string()),
        "charm 2" | "charm2" => Ok("Charm 2".to_string()),
        "charm 3" | "charm3" => Ok("Charm 3".to_string()),
        "charm 4" | "charm4" => Ok("Charm 4".to_string()),
        "charm 5" | "charm5" => Ok("Charm 5".to_string()),
        "charm 6" | "charm6" => Ok("Charm 6".to_string()),
        _ => Err(CliFailure::bad_request(format!(
            "unknown flask/charm slot: {raw}; expected Flask 1..2 or Charm 1..6"
        ))
        .with_slot(trimmed)),
    }
}

fn resolve_flask_index(flasks: &[UtilitySlotInput], target: &str) -> Result<usize, CliFailure> {
    let trimmed = target.trim();
    if let Ok(idx) = trimmed.parse::<usize>() {
        if idx >= 1 && idx <= flasks.len() {
            return Ok(idx - 1);
        }
        return Err(CliFailure::bad_request(format!(
            "flask/charm index {idx} out of range (build has {} equipped)",
            flasks.len()
        )));
    }
    if let Ok(slot_name) = canonical_utility_slot(trimmed)
        && let Some(pos) = flasks
            .iter()
            .position(|f| f.slot.eq_ignore_ascii_case(&slot_name))
    {
        return Ok(pos);
    }
    Err(CliFailure::bad_request(format!(
        "flask/charm {target:?} not found in build"
    )))
}

pub fn item_flask(
    opts: &FlaskOpts,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    match &opts.op {
        FlaskOp::List => {
            let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref()).ok();
            let session = BuildDoc::load_readonly(&opts.build_source, rt.as_ref())?;
            if format.is_json() {
                return format.format_json(&session.state.flasks);
            }
            match format {
                OutputFormat::Auto | OutputFormat::Csv => {
                    let mut csv = CsvBuilder::new(&["index", "active", "name", "base"]);
                    for (i, f) in session.state.flasks.iter().enumerate() {
                        let idx_str = (i + 1).to_string();
                        let (_, name, base, _, _) = summarize_item_text(&f.text);
                        let label_name = if name.is_empty() {
                            f.slot.clone()
                        } else {
                            name
                        };
                        csv.row([
                            idx_str.as_str(),
                            if f.active { "true" } else { "false" },
                            label_name.as_str(),
                            base.as_str(),
                        ]);
                    }
                    Ok(csv.finish())
                }
                OutputFormat::Text => {
                    let mut s = String::new();
                    for (i, f) in session.state.flasks.iter().enumerate() {
                        let (_, name, base, _, _) = summarize_item_text(&f.text);
                        let state = if f.active { "on" } else { "off" };
                        let _ = writeln!(s, "[{}] {} ({state}) {name} ({base})", i + 1, f.slot);
                    }
                    Ok(s)
                }
                OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
            }
        }
        FlaskOp::Toggle { target, active } => {
            let mut doc = BuildDoc::open_editable(&opts.build_source)?;
            let flasks = &mut doc.session_mut()?.state.flasks;
            let idx = resolve_flask_index(flasks, target)?;
            let next = active.unwrap_or(!flasks[idx].active);
            flasks[idx].active = next;
            let slot = flasks[idx].slot.clone();
            finish_mutation(
                &doc,
                "flask-toggle",
                Some(format!("{slot} active={next}")),
                opts.out.as_deref(),
                opts.dry_run,
                format,
                is_tty,
            )
        }
        FlaskOp::Equip {
            slot,
            file_or_dash,
            text,
            inactive,
        } => {
            let slot_name = canonical_utility_slot(slot)?;
            let raw = read_text_or_file(file_or_dash.as_deref(), text.as_deref())?;
            let extracted = extract_item_text(&raw)?;
            let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
            let item_text = crate::runtime::normalize_or_validate_item_text(
                &extracted,
                &rt,
                Some(slot_name.as_str()),
            )?;
            let mut doc = BuildDoc::open_editable(&opts.build_source)?;
            let flasks = &mut doc.session_mut()?.state.flasks;
            if let Some(existing) = flasks
                .iter_mut()
                .find(|f| f.slot.eq_ignore_ascii_case(&slot_name))
            {
                existing.slot = slot_name.clone();
                existing.text = item_text;
                existing.active = !inactive;
            } else {
                flasks.push(UtilitySlotInput {
                    slot: slot_name.clone(),
                    text: item_text,
                    active: !inactive,
                });
            }
            finish_mutation(
                &doc,
                "flask-equip",
                Some(format!("equipped {slot_name} (active={})", !inactive)),
                opts.out.as_deref(),
                opts.dry_run,
                format,
                is_tty,
            )
        }
        FlaskOp::Unequip { target } => {
            let mut doc = BuildDoc::open_editable(&opts.build_source)?;
            let flasks = &mut doc.session_mut()?.state.flasks;
            let idx = resolve_flask_index(flasks, target)?;
            let slot = flasks.remove(idx).slot;
            finish_mutation(
                &doc,
                "flask-unequip",
                Some(format!("unequipped {slot}")),
                opts.out.as_deref(),
                opts.dry_run,
                format,
                is_tty,
            )
        }
    }
}

// ---------------------------------------------------------------------------
// 4. `pobr item parse` / `classify` / `normalize`
// ---------------------------------------------------------------------------

pub fn item_parse(
    file_or_dash: Option<&str>,
    text: Option<&str>,
    resolve_opts: &ResolveOptions,
    lang: Option<&str>,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let raw = read_text_or_file(file_or_dash, text)?;
    let item_text = extract_item_text(&raw)?;
    let rt = RuntimeData::load(resolve_opts, lang)?;
    let parsed_json = crate::parse_item_json_with_game_data(
        &ParseItemRequest { text: item_text },
        &rt.game,
        rt.locale.as_ref(),
    )?;
    let val: Value = serde_json::from_str(&parsed_json)?;
    if format.is_json() {
        return format.format_json(&val);
    }
    if format.is_csv() {
        let mut csv = CsvBuilder::new(&["section", "line", "status"]);
        if let Some(mods) = val.get("modifiers").and_then(Value::as_array) {
            for m in mods {
                let section = m.get("section").and_then(Value::as_str).unwrap_or("");
                let name = m.get("name").and_then(Value::as_str).unwrap_or("");
                let mod_type = m.get("mod_type").and_then(Value::as_str).unwrap_or("");
                let desc = match m.get("value").and_then(Value::as_f64) {
                    Some(v) => format!("{name} ({mod_type} {})", fmt_num(v)),
                    None => format!("{name} ({mod_type})"),
                };
                csv.row([section, desc.as_str(), "parsed"]);
            }
        }
        if let Some(unsup) = val.get("unsupported").and_then(Value::as_array) {
            for line in unsup {
                if let Some(txt) = line.as_str() {
                    csv.row(["unsupported", txt, "unsupported"]);
                }
            }
        }
        return Ok(csv.finish());
    }
    let base = val.get("base").and_then(Value::as_str).unwrap_or("");
    let rarity = val.get("rarity").and_then(Value::as_str).unwrap_or("");
    let quality = val.get("quality").and_then(Value::as_u64).unwrap_or(0);
    let mod_count = val
        .get("modifiers")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let unsupported = val
        .get("unsupported")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    Ok(render_kv_text(vec![
        ("rarity", rarity.to_string()),
        ("base", base.to_string()),
        ("quality", quality.to_string()),
        ("modifiers", mod_count.to_string()),
        ("unsupported", unsupported.to_string()),
    ]))
}

pub fn item_classify(
    file_or_dash: Option<&str>,
    text: Option<&str>,
    resolve_opts: &ResolveOptions,
    lang: Option<&str>,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let raw = read_text_or_file(file_or_dash, text)?;
    let item_text = extract_item_text(&raw)?;
    let rt = RuntimeData::load(resolve_opts, lang)?;

    let normalized = {
        let mut session = rt.locale_session.borrow_mut();
        session.normalize_input(&item_text)
    };
    let text_in = normalized.text.as_str();
    let spans = Some(normalized.line_spans.as_slice());

    let tier_index: Option<catalog::TierIndex> = (|| {
        let mods = rt.game.mods().ok()?;
        let descriptions = rt.game.stat_descriptions().ok().flatten()?;
        let idx = catalog::TierIndex::build(&mods, &descriptions);
        (!idx.is_empty()).then_some(idx)
    })();

    let catalyst_data: Option<Rc<CatalystDisplayData>> = (|| {
        Some(Rc::new((
            rt.game.catalysts().ok().flatten()?,
            rt.game.mod_scalability().ok().flatten()?,
        )))
    })();
    let classified_json = catalog::classify_item_lines_json(
        text_in,
        spans,
        || tier_index.as_ref(),
        |base_name| {
            let def = rt.data.base_items.get(base_name)?;
            Some((def.tags.clone(), def.mod_domain))
        },
        |base_name| -> Result<BTreeMap<String, BTreeSet<String>>, String> {
            let pools = rt
                .game
                .special_affix_pools()
                .map_err(|e| format!("load special affix pools: {e}"))?;
            Ok(pools.get(base_name).cloned().unwrap_or_default())
        },
        || catalyst_data,
    )?;

    let lines: Vec<Value> = serde_json::from_str(&classified_json)?;
    if format.is_json() {
        return format.format_json(&lines);
    }

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["line", "kind", "sources", "affix", "tier", "text"]);
            for (idx, line) in lines.iter().enumerate() {
                let kind = line.get("kind").and_then(Value::as_str).unwrap_or("");
                let sources = line
                    .get("modifier_sources")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(";")
                    })
                    .unwrap_or_default();
                let affix = line.get("affix").and_then(Value::as_str).unwrap_or("");
                let tier = line
                    .get("tier")
                    .and_then(Value::as_u64)
                    .map(|t| format!("T{t}"))
                    .unwrap_or_default();
                let txt = line.get("text").and_then(Value::as_str).unwrap_or("");
                csv.row([
                    &(idx + 1).to_string(),
                    kind,
                    sources.as_str(),
                    affix,
                    tier.as_str(),
                    txt,
                ]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            for line in &lines {
                let kind = line.get("kind").and_then(Value::as_str).unwrap_or("");
                let txt = line.get("text").and_then(Value::as_str).unwrap_or("");
                let _ = writeln!(s, "[{kind}] {txt}");
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

pub fn item_normalize(
    file_or_dash: Option<&str>,
    text: Option<&str>,
    resolve_opts: &ResolveOptions,
    lang: Option<&str>,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let raw = read_text_or_file(file_or_dash, text)?;
    let item_text = extract_item_text(&raw)?;
    let rt = RuntimeData::load(resolve_opts, lang)?;
    let norm_json = item_ops::normalize_item_draft_json(
        &item_text,
        |t| rt.localize_input(t),
        || Ok(Rc::clone(&rt.data)),
    )?;
    let val: Value = serde_json::from_str(&norm_json)?;
    if format.is_json() {
        return format.format_json(&val);
    }
    let text_out = val.get("text").and_then(Value::as_str).unwrap_or("");
    if format.is_csv() {
        let mut csv = CsvBuilder::new(&["text"]);
        csv.row([text_out]);
        return Ok(csv.finish());
    }
    Ok(text_out.to_string())
}

// ---------------------------------------------------------------------------
// 5. `pobr item augment-info` / `runes` / `reforge-runes`
// ---------------------------------------------------------------------------

fn resolve_slot_or_file_item_text(
    slot_or_file: Option<&str>,
    inline_text: Option<&str>,
    build_target: Option<&str>,
    rt: &RuntimeData,
) -> Result<String, CliFailure> {
    if let Some(txt) = inline_text {
        return extract_item_text(txt);
    }
    if let Some(arg) = slot_or_file {
        if arg != "-"
            && !std::path::Path::new(arg).is_file()
            && let Ok(slot_id) = canonical_slot_id(arg)
            && let Some(build_src) = build_target
        {
            let session = BuildDoc::load_readonly(build_src, Some(rt))?;
            if let Some(item) = find_slot_item(&session, &slot_id) {
                return Ok(item.text.clone());
            }
            return Err(
                CliFailure::bad_request(format!("no item equipped in slot {slot_id}"))
                    .with_slot(&slot_id),
            );
        }
        return extract_item_text(&read_text_or_file(Some(arg), None)?);
    }
    extract_item_text(&read_text_or_file(None, None)?)
}

pub fn item_augment_info(
    slot_or_file: Option<&str>,
    inline_text: Option<&str>,
    build_target: Option<&str>,
    resolve_opts: &ResolveOptions,
    lang: Option<&str>,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(resolve_opts, lang)?;
    let item_text = resolve_slot_or_file_item_text(slot_or_file, inline_text, build_target, &rt)?;
    let raw =
        item_ops::item_augment_info_json(&item_text, |t| rt.localize_input(t), &rt.data, &rt.game)?;
    let val: Value = serde_json::from_str(&raw)?;
    if format.is_json() {
        return format.format_json(&val);
    }
    if format.is_csv() {
        let mut csv = CsvBuilder::new(&["name", "kind", "required_level", "lines"]);
        if let Some(opts) = val.get("options").and_then(Value::as_array) {
            for opt in opts {
                let name = opt.get("name").and_then(Value::as_str).unwrap_or("");
                let kind = opt.get("kind").and_then(Value::as_str).unwrap_or("");
                let req_lvl = opt
                    .get("required_level")
                    .and_then(Value::as_u64)
                    .map(|n| n.to_string())
                    .unwrap_or_default();
                let lines = opt
                    .get("lines")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join("; ")
                    })
                    .unwrap_or_default();
                csv.row([name, kind, req_lvl.as_str(), lines.as_str()]);
            }
        }
        return Ok(csv.finish());
    }
    let sockets = val.get("sockets").and_then(Value::as_u64).unwrap_or(0);
    let max_sockets = val.get("max_sockets").and_then(Value::as_u64).unwrap_or(0);
    let editable = val
        .get("editable")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let reason = val.get("reason").and_then(Value::as_str).unwrap_or("");
    let runes = val
        .get("runes")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let options_count = val
        .get("options")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let mut kv = vec![
        ("editable", editable.to_string()),
        ("sockets", format!("{sockets}/{max_sockets}")),
        (
            "runes",
            if runes.is_empty() {
                "-".to_string()
            } else {
                runes
            },
        ),
        ("applicable_options", options_count.to_string()),
    ];
    if !reason.is_empty() {
        kv.push(("reason", reason.to_string()));
    }
    Ok(render_kv_text(kv))
}

pub fn item_runes(
    item_arg: Option<&str>,
    build_target: Option<&str>,
    search: Option<&str>,
    limit: usize,
    resolve_opts: &ResolveOptions,
    lang: Option<&str>,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(resolve_opts, lang)?;
    let item_text = match item_arg {
        Some(arg) => resolve_slot_or_file_item_text(Some(arg), None, build_target, &rt)?,
        None => String::new(),
    };
    let raw =
        item_ops::rune_catalog_json(&item_text, |t| rt.localize_input(t), &rt.data, &rt.game)?;
    let entries: Vec<Value> = serde_json::from_str(&raw)?;
    let filtered = apply_limit(
        entries
            .into_iter()
            .filter(|e| {
                let name = e.get("name").and_then(Value::as_str).unwrap_or("");
                let zh_cn = e.get("name_zh_cn").and_then(Value::as_str).unwrap_or("");
                let kind = e.get("kind").and_then(Value::as_str).unwrap_or("");
                let lines = e
                    .get("lines")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join("; ")
                    })
                    .unwrap_or_default();
                matches_search(search, &[name, zh_cn, kind, &lines])
            })
            .collect(),
        limit,
    );
    if format.is_json() {
        return format.format_json(&filtered);
    }
    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["name", "kind", "required_level", "lines"]);
            for e in &filtered {
                let name = e.get("name").and_then(Value::as_str).unwrap_or("");
                let kind = e.get("kind").and_then(Value::as_str).unwrap_or("");
                let req_lvl = e
                    .get("required_level")
                    .and_then(Value::as_u64)
                    .map(|n| n.to_string())
                    .unwrap_or_default();
                let lines = e
                    .get("lines")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join("; ")
                    })
                    .unwrap_or_default();
                csv.row([name, kind, req_lvl.as_str(), lines.as_str()]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            for e in &filtered {
                let name = e.get("name").and_then(Value::as_str).unwrap_or("");
                let kind = e.get("kind").and_then(Value::as_str).unwrap_or("");
                let lines = e
                    .get("lines")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join("; ")
                    })
                    .unwrap_or_default();
                let _ = writeln!(s, "{name} [{kind}]: {lines}");
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

pub struct ReforgeRunesOpts {
    pub build_source: String,
    pub slot: String,
    pub runes: Vec<String>,
    pub sockets: Option<u32>,
    pub out: Option<PathBuf>,
    pub dry_run: bool,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn item_reforge_runes(
    opts: &ReforgeRunesOpts,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    let slot_id = canonical_slot_id(&opts.slot)?;
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let mut doc = BuildDoc::open_editable(&opts.build_source)?;
    let current_text = find_slot_item(doc.session()?, &slot_id)
        .ok_or_else(|| {
            CliFailure::bad_request(format!("no item equipped in slot {slot_id}"))
                .with_slot(&slot_id)
        })?
        .text
        .clone();

    let req = json!({
        "text": current_text,
        "runes": opts.runes,
        "sockets": opts.sockets,
    });
    let resp_json = item_ops::reforge_runes_json(
        &req.to_string(),
        |t| rt.localize_input(t),
        || Ok(Rc::clone(&rt.game)),
        || Ok(Rc::clone(&rt.data)),
    )?;
    let resp: Value = serde_json::from_str(&resp_json)?;
    let rewritten = resp
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(|| CliFailure::internal("reforge_runes returned no text"))?
        .to_string();

    let session = doc.session_mut()?;
    let target = find_slot_item_mut(session, &slot_id).ok_or_else(|| {
        CliFailure::bad_request(format!("no item equipped in slot {slot_id}")).with_slot(&slot_id)
    })?;
    target.text = rewritten;

    finish_mutation(
        &doc,
        "item-reforge-runes",
        Some(format!(
            "reforged {} rune(s) on {slot_id}",
            opts.runes.len()
        )),
        opts.out.as_deref(),
        opts.dry_run,
        format,
        is_tty,
    )
}

// ---------------------------------------------------------------------------
// 6. `pobr item unique list|draft`
// ---------------------------------------------------------------------------

pub fn item_unique_list(
    search: Option<&str>,
    limit: usize,
    resolve_opts: &ResolveOptions,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(resolve_opts, None)?;
    let raw = item_ops::unique_catalog_json(&rt.data, &rt.game)?;
    let entries: Vec<Value> = serde_json::from_str(&raw)?;
    let filtered = apply_limit(
        entries
            .into_iter()
            .filter(|e| {
                let name = e.get("name").and_then(Value::as_str).unwrap_or("");
                let cat = e.get("item_type").and_then(Value::as_str).unwrap_or("");
                let bases = e
                    .get("bases")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|b| b.get("name").and_then(Value::as_str))
                            .collect::<Vec<_>>()
                            .join("; ")
                    })
                    .unwrap_or_default();
                matches_search(search, &[name, &bases, cat])
            })
            .collect(),
        limit,
    );
    if format.is_json() {
        return format.format_json(&filtered);
    }
    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["name", "base", "category"]);
            for e in &filtered {
                let name = e.get("name").and_then(Value::as_str).unwrap_or("");
                let cat = e.get("item_type").and_then(Value::as_str).unwrap_or("");
                let base = e
                    .get("bases")
                    .and_then(Value::as_array)
                    .and_then(|a| a.first())
                    .and_then(|b| b.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                csv.row([name, base, cat]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            for e in &filtered {
                let id = e.get("id").and_then(Value::as_u64).unwrap_or(0);
                let name = e.get("name").and_then(Value::as_str).unwrap_or("");
                let cat = e.get("item_type").and_then(Value::as_str).unwrap_or("");
                let _ = writeln!(s, "[{id}] {name} ({cat})");
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

pub struct UniqueDraftOpts {
    pub name_or_id: String,
    pub variant: Option<u32>,
    pub version: Option<u32>,
    pub alts: Vec<u32>,
    pub rolls: Vec<String>,
    pub resolve_opts: ResolveOptions,
}

pub fn item_unique_draft(
    opts: &UniqueDraftOpts,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, None)?;
    let cat_raw = item_ops::unique_catalog_json(&rt.data, &rt.game)?;
    let entries: Vec<Value> = serde_json::from_str(&cat_raw)?;

    let trimmed = opts.name_or_id.trim();
    if trimmed.is_empty() {
        return Err(CliFailure::bad_request(
            "unique item name or id must not be empty",
        ));
    }
    let id = if let Ok(num) = trimmed.parse::<usize>() {
        num
    } else {
        let needle = trimmed.to_ascii_lowercase();
        let exact = entries.iter().find(|e| {
            e.get("name")
                .and_then(Value::as_str)
                .is_some_and(|n| n.to_ascii_lowercase() == needle)
        });
        let found = if let Some(hit) = exact {
            Some(hit)
        } else {
            let partials: Vec<&Value> = entries
                .iter()
                .filter(|e| {
                    e.get("name")
                        .and_then(Value::as_str)
                        .is_some_and(|n| n.to_ascii_lowercase().contains(&needle))
                })
                .collect();
            if partials.len() > 1 {
                let preview: Vec<&str> = partials
                    .iter()
                    .take(6)
                    .filter_map(|e| e.get("name").and_then(Value::as_str))
                    .collect();
                return Err(CliFailure::bad_request(format!(
                    "ambiguous unique item {:?}; matches: {}",
                    opts.name_or_id,
                    preview.join(", ")
                )));
            }
            partials.into_iter().next()
        };
        found
            .and_then(|e| e.get("id"))
            .and_then(Value::as_u64)
            .map(|n| n as usize)
            .ok_or_else(|| {
                CliFailure::bad_request(format!("unknown unique item: {:?}", opts.name_or_id))
            })?
    };

    let mut rolls_map: BTreeMap<usize, f64> = BTreeMap::new();
    for entry in &opts.rolls {
        let (k, v) = entry.split_once('=').ok_or_else(|| {
            CliFailure::bad_request(format!("invalid --roll {entry:?}; expected LINE=0..1"))
        })?;
        let line_idx: usize = k
            .trim()
            .parse()
            .map_err(|_| CliFailure::bad_request(format!("invalid roll line index: {k:?}")))?;
        let roll: f64 = v
            .trim()
            .parse()
            .map_err(|_| CliFailure::bad_request(format!("invalid roll value: {v:?}")))?;
        rolls_map.insert(line_idx, roll);
    }

    let req = json!({
        "id": id,
        "variant": opts.variant,
        "alts": opts.alts,
        "version": opts.version,
        "rolls": rolls_map,
    });
    let raw = item_ops::unique_item_draft_json(
        &req.to_string(),
        || Ok(Rc::clone(&rt.game)),
        || Ok(Rc::clone(&rt.data)),
    )?;
    let val: Value = serde_json::from_str(&raw)?;
    if format.is_json() {
        return format.format_json(&val);
    }
    let text = val.get("text").and_then(Value::as_str).unwrap_or("");
    if format.is_csv() {
        let base = val.get("base").and_then(Value::as_str).unwrap_or("");
        let mut csv = CsvBuilder::new(&["base", "text"]);
        csv.row([base, text]);
        return Ok(csv.finish());
    }
    Ok(text.to_string())
}

// ---------------------------------------------------------------------------
// 7. `pobr item import-trade` (pure offline JSON -> PoB item drafts/text)
// ---------------------------------------------------------------------------

pub fn item_import_trade(
    file_or_dash: Option<&str>,
    inline_text: Option<&str>,
    resolve_opts: &ResolveOptions,
    lang: Option<&str>,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let raw = read_text_or_file(file_or_dash, inline_text)?;
    let parsed_in: Value = serde_json::from_str(raw.trim())
        .map_err(|e| CliFailure::bad_request(format!("invalid trade JSON: {e}")))?;

    // Accept an array of item JSON objects, a single item object, or a trade fetch wrapper `{"result":[{"item":...}]}`.
    let items_array: Value = match parsed_in {
        Value::Array(arr) => Value::Array(arr),
        Value::Object(mut obj) => {
            if let Some(Value::Array(results)) = obj.remove("result") {
                let extracted: Vec<Value> = results
                    .into_iter()
                    .map(|entry| entry.get("item").cloned().unwrap_or(entry))
                    .collect();
                Value::Array(extracted)
            } else if let Some(item) = obj.remove("item") {
                Value::Array(vec![item])
            } else {
                Value::Array(vec![Value::Object(obj)])
            }
        }
        _ => {
            return Err(CliFailure::bad_request(
                "trade JSON must be an item object or array of item objects",
            ));
        }
    };

    let rt = RuntimeData::load(resolve_opts, lang)?;
    let out_json = decode::import_trade_items_json(
        &items_array.to_string(),
        || Some(Rc::clone(&rt.game)),
        |line| rt.translate_wegame_line(line),
    )?;
    let results: Vec<Value> = serde_json::from_str(&out_json)?;
    if format.is_json() {
        return format.format_json(&results);
    }
    if format.is_csv() {
        let mut csv = CsvBuilder::new(&["index", "status", "warnings", "text"]);
        for (i, res) in results.iter().enumerate() {
            if let Some(err) = res.get("error").and_then(Value::as_str) {
                csv.row([&(i + 1).to_string(), "error", err, ""]);
            } else {
                let text = res.get("text").and_then(Value::as_str).unwrap_or("");
                let warns = res
                    .get("warnings")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join("; ")
                    })
                    .unwrap_or_default();
                csv.row([&(i + 1).to_string(), "ok", warns.as_str(), text]);
            }
        }
        return Ok(csv.finish());
    }
    let mut s = String::new();
    for (i, res) in results.iter().enumerate() {
        if i > 0 {
            let _ = writeln!(s, "\n===");
        }
        if let Some(err) = res.get("error").and_then(Value::as_str) {
            let _ = writeln!(s, "error: {err}");
        } else if let Some(text) = res.get("text").and_then(Value::as_str) {
            s.push_str(text.trim());
            s.push('\n');
        }
    }
    Ok(s)
}

// ---------------------------------------------------------------------------
// 8. `pobr item fit` (`FitEquipment`)
// ---------------------------------------------------------------------------

pub struct ItemFitOpts {
    pub build_source: String,
    pub file_or_dash: Option<String>,
    pub inline_text: Option<String>,
    pub slots: Vec<String>,
    pub overrides: CalcOverrides,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

fn fit_stat_lookup(stats: &[pobr_build::planner::equipment::FitStatValue], id: &str) -> f64 {
    stats
        .iter()
        .find(|s| s.id == id)
        .and_then(|s| s.value)
        .unwrap_or(0.0)
}

pub fn item_fit(opts: &ItemFitOpts, format: OutputFormat) -> Result<String, CliFailure> {
    let raw = read_text_or_file(opts.file_or_dash.as_deref(), opts.inline_text.as_deref())?;
    let item_text = extract_item_text(&raw)?;
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;
    let calc_req = session_to_typed_calc_request(&session, &opts.overrides, &rt)?;
    let slots = if opts.slots.is_empty() {
        default_fit_slots(&session, &calc_req, &rt)
    } else {
        opts.slots
            .iter()
            .map(|s| canonical_planner_slot(s))
            .collect::<Result<Vec<_>, _>>()?
    };

    let resp = run_plan(
        &rt,
        &PlanRequest::FitEquipment {
            request: calc_req,
            raw: item_text,
            slots,
            before: None,
            catalog: None,
        },
    )?;
    if format.is_json() {
        return format.format_json(&resp);
    }
    let PlanResponse::FitEquipment(res) = resp else {
        return Err(CliFailure::internal("unexpected plan response kind"));
    };

    let dps_key = if fit_stat_lookup(&res.before, "TotalDPS") <= 0.0
        && fit_stat_lookup(&res.before, "MainMinionDPS") > 0.0
    {
        "MainMinionDPS"
    } else {
        "TotalDPS"
    };
    let before_dps = fit_stat_lookup(&res.before, dps_key);
    let before_ehp = fit_stat_lookup(&res.before, "TotalEHP");

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["slot", "fits", "dps_pct", "ehp_pct", "reason"]);
            for pos in &res.positions {
                let after_dps = fit_stat_lookup(&pos.after, dps_key);
                let after_ehp = fit_stat_lookup(&pos.after, "TotalEHP");
                let mut notes = Vec::new();
                if pos.limit_warning == Some(true) {
                    notes.push("augment_limit_warning".to_string());
                }
                if pos.unchecked == Some(true) {
                    notes.push("inactive_slot".to_string());
                }
                if pos.outside_pack == Some(true) {
                    notes.push("outside_charm_cap".to_string());
                }
                if let Some(lim) = pos.charm_limit {
                    notes.push(format!("charm_limit={lim}"));
                }
                if !pos.unsupported.is_empty() {
                    notes.push(format!("unsupported={}", pos.unsupported.len()));
                }
                let reason = notes.join("; ");
                csv.row([
                    pos.slot.as_str(),
                    "true",
                    &fmt_num(pct_delta(after_dps, before_dps)),
                    &fmt_num(pct_delta(after_ehp, before_ehp)),
                    reason.as_str(),
                ]);
            }
            for rej in &res.rejected {
                csv.row([rej.slot.as_str(), "false", "", "", rej.reason.as_str()]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            let _ = writeln!(
                s,
                "baseline: dps={} ehp={}",
                fmt_num(before_dps),
                fmt_num(before_ehp)
            );
            for pos in &res.positions {
                let after_dps = fit_stat_lookup(&pos.after, dps_key);
                let after_ehp = fit_stat_lookup(&pos.after, "TotalEHP");
                let _ = writeln!(
                    s,
                    "  [fits] {}: dps={} ehp={}",
                    pos.slot,
                    fmt_pct(pct_delta(after_dps, before_dps)),
                    fmt_pct(pct_delta(after_ehp, before_ehp)),
                );
            }
            for rej in &res.rejected {
                let _ = writeln!(s, "  [rejected] {}: {}", rej.slot, rej.reason);
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

// ---------------------------------------------------------------------------
// 9. `pobr item craft-base` (`CraftBaseText`)
// ---------------------------------------------------------------------------

pub struct CraftBaseOpts {
    pub base_type: String,
    pub rarity: String,
    pub item_level: i32,
    pub quality: i32,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn item_craft_base(opts: &CraftBaseOpts, format: OutputFormat) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let resp = run_plan(
        &rt,
        &PlanRequest::CraftBaseText {
            base: None,
            base_name: Some(opts.base_type.clone()),
            rarity: opts.rarity.clone(),
            item_level: opts.item_level,
            quality: opts.quality,
            catalog: None,
        },
    )?;
    if format.is_json() {
        return format.format_json(&resp);
    }
    let PlanResponse::CraftBaseText { text } = resp else {
        return Err(CliFailure::internal("unexpected plan response kind"));
    };
    if format.is_csv() {
        let mut csv = CsvBuilder::new(&["text"]);
        csv.row([text.as_str()]);
        return Ok(csv.finish());
    }
    Ok(text)
}

// ---------------------------------------------------------------------------
// 10. `pobr item edit-lines` (`EditItemLines`)
// ---------------------------------------------------------------------------

pub struct EditItemLinesOpts {
    pub slot_or_file: Option<String>,
    pub inline_text: Option<String>,
    pub build_source: Option<String>,
    pub sets: Vec<String>,
    pub deletes: Vec<usize>,
    pub adds: Vec<String>,
    pub edits_json: Option<String>,
    pub out: Option<PathBuf>,
    pub dry_run: bool,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

struct ParsedLineEdits {
    edits: BTreeMap<usize, Option<String>>,
    added: Vec<String>,
}

fn parse_line_edits(
    sets: &[String],
    deletes: &[usize],
    adds: &[String],
    edits_json: Option<&str>,
) -> Result<ParsedLineEdits, CliFailure> {
    let mut edits: BTreeMap<usize, Option<String>> = BTreeMap::new();
    let mut added: Vec<String> = Vec::new();

    if let Some(raw_json) = edits_json {
        let val: Value = serde_json::from_str(raw_json.trim())
            .map_err(|e| CliFailure::bad_request(format!("invalid --edits-json: {e}")))?;
        let obj = val.as_object().ok_or_else(|| {
            CliFailure::bad_request(
                "--edits-json must be a JSON object with `edits` and/or `added`",
            )
        })?;
        for key in obj.keys() {
            if !matches!(key.as_str(), "edits" | "added") {
                return Err(CliFailure::bad_request(format!(
                    "unknown key {key:?} in --edits-json; expected `edits` and/or `added`"
                )));
            }
        }
        if let Some(edits_val) = obj.get("edits") {
            let map = edits_val.as_object().ok_or_else(|| {
                CliFailure::bad_request("`edits` in --edits-json must be a JSON object")
            })?;
            for (k, v) in map {
                let idx: usize = k.parse().map_err(|_| {
                    CliFailure::bad_request(format!("invalid line index in --edits-json: {k:?}"))
                })?;
                match v {
                    Value::Null => {
                        edits.insert(idx, None);
                    }
                    Value::String(s) => {
                        edits.insert(idx, Some(s.clone()));
                    }
                    _ => {
                        return Err(CliFailure::bad_request(format!(
                            "edit value for line {idx} must be a string or null"
                        )));
                    }
                }
            }
        }
        if let Some(added_val) = obj.get("added") {
            let arr = added_val.as_array().ok_or_else(|| {
                CliFailure::bad_request("`added` in --edits-json must be a JSON array")
            })?;
            for item in arr {
                let line = item.as_str().ok_or_else(|| {
                    CliFailure::bad_request("`added` entries in --edits-json must be strings")
                })?;
                added.push(line.to_string());
            }
        }
    }

    for entry in sets {
        let (k, v) = entry.split_once('=').ok_or_else(|| {
            CliFailure::bad_request(format!("invalid --set {entry:?}; expected INDEX=TEXT"))
        })?;
        let idx: usize = k
            .trim()
            .parse()
            .map_err(|_| CliFailure::bad_request(format!("invalid line index in --set: {k:?}")))?;
        edits.insert(idx, Some(v.to_string()));
    }
    for &idx in deletes {
        edits.insert(idx, None);
    }
    added.extend(adds.iter().cloned());

    Ok(ParsedLineEdits { edits, added })
}

fn render_edit_rows_csv(rows: &[pobr_build::planner::item_text::ItemEditRow]) -> String {
    let mut csv = CsvBuilder::new(&["index", "end", "kind", "text"]);
    for row in rows {
        let kind = row.line.as_ref().map(|l| l.kind.as_str()).unwrap_or("raw");
        csv.row([
            &row.start.to_string(),
            &row.end.to_string(),
            kind,
            row.text.as_str(),
        ]);
    }
    csv.finish()
}

pub fn item_edit_lines(
    opts: &EditItemLinesOpts,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    let ParsedLineEdits { edits, added } = parse_line_edits(
        &opts.sets,
        &opts.deletes,
        &opts.adds,
        opts.edits_json.as_deref(),
    )?;
    let has_mutations = !edits.is_empty() || !added.is_empty();
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;

    // Check if target refers to an equipped build slot.
    let target_slot: Option<String> = if opts.inline_text.is_none()
        && let Some(arg) = opts.slot_or_file.as_deref()
        && arg != "-"
        && !std::path::Path::new(arg).is_file()
        && opts.build_source.is_some()
        && let Ok(slot_id) = canonical_slot_id(arg)
    {
        Some(slot_id)
    } else {
        None
    };

    if let (Some(slot_id), Some(build_src)) = (target_slot.as_deref(), opts.build_source.as_deref())
        && has_mutations
    {
        let mut doc = BuildDoc::open_editable(build_src)?;
        let current_text = find_slot_item(doc.session()?, slot_id)
            .ok_or_else(|| {
                CliFailure::bad_request(format!("no item equipped in slot {slot_id}"))
                    .with_slot(slot_id)
            })?
            .text
            .clone();
        let line_count = current_text.split('\n').count();
        for &idx in edits.keys() {
            if idx >= line_count {
                return Err(CliFailure::bad_request(format!(
                    "line index {idx} out of range (item has {line_count} lines)"
                )));
            }
        }
        let resp = run_plan(
            &rt,
            &PlanRequest::EditItemLines {
                text: current_text,
                rows: None,
                edits,
                added,
            },
        )?;
        let PlanResponse::EditItemLines {
            text: next_text, ..
        } = resp
        else {
            return Err(CliFailure::internal("unexpected plan response kind"));
        };
        let session = doc.session_mut()?;
        let target = find_slot_item_mut(session, slot_id).ok_or_else(|| {
            CliFailure::bad_request(format!("no item equipped in slot {slot_id}"))
                .with_slot(slot_id)
        })?;
        target.text = next_text;

        return finish_mutation(
            &doc,
            "item-edit-lines",
            Some(format!("edited lines on {slot_id}")),
            opts.out.as_deref(),
            opts.dry_run,
            format,
            is_tty,
        );
    }

    let item_text = resolve_slot_or_file_item_text(
        opts.slot_or_file.as_deref(),
        opts.inline_text.as_deref(),
        opts.build_source.as_deref(),
        &rt,
    )?;
    let line_count = item_text.split('\n').count();
    for &idx in edits.keys() {
        if idx >= line_count {
            return Err(CliFailure::bad_request(format!(
                "line index {idx} out of range (item has {line_count} lines)"
            )));
        }
    }
    let resp = run_plan(
        &rt,
        &PlanRequest::EditItemLines {
            text: item_text,
            rows: None,
            edits,
            added,
        },
    )?;

    if has_mutations
        && let Some(out_path) = opts.out.as_deref()
        && !opts.dry_run
        && let PlanResponse::EditItemLines { ref text, .. } = resp
    {
        atomic_write(out_path, text.as_bytes())
            .map_err(|e| CliFailure::internal(format!("write {}: {e}", out_path.display())))?;
    }

    if format.is_json() {
        return format.format_json(&resp);
    }
    let PlanResponse::EditItemLines { text, rows } = resp else {
        return Err(CliFailure::internal("unexpected plan response kind"));
    };

    if !has_mutations {
        return match format {
            OutputFormat::Auto | OutputFormat::Csv => Ok(render_edit_rows_csv(&rows)),
            OutputFormat::Text => {
                let mut s = String::new();
                for row in &rows {
                    let kind = row.line.as_ref().map(|l| l.kind.as_str()).unwrap_or("raw");
                    let _ = writeln!(s, "[{}] ({kind}) {}", row.start, row.text);
                }
                Ok(s)
            }
            OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
        };
    }

    if format.is_csv() {
        return Ok(render_edit_rows_csv(&rows));
    }
    Ok(text)
}
