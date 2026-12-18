//! `pobr tree` subcommands: `show`, `search`, `preview`, `allocate`,
//! `deallocate`, `set-attr`, `connectivity`, `jewel`, and `power`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::rc::Rc;

use pobr_build::api::analysis;
use pobr_build::api::request::{CalculateBuildRequest, WeaponSwapInput};
use pobr_build::api::tree as api_tree;
use pobr_build::api::web_data;
use pobr_gamedata::ResolveOptions;
use serde_json::{Value, json};

use crate::calc_cmd::{CalcOverrides, session_to_calc_request};
use crate::error::CliFailure;
use crate::output::{CsvBuilder, OutputFormat, render_kv_csv, render_kv_text};
use crate::runtime::{
    BuildDoc, RuntimeData, apply_limit, finish_mutation, fmt_num, fmt_pct, matches_search,
    read_text_or_file,
};
use crate::session::{SavedJewel, SavedSession};

/// Computes `(class_start_root, allocation_grants)` for the current session using the engine's
/// authoritative `passive_jewel_state`.
fn tree_root_and_grants(
    session: &SavedSession,
    rt: &RuntimeData,
) -> Result<(Option<u32>, Vec<Value>), CliFailure> {
    let calc_req_val = session_to_calc_request(session, &CalcOverrides::default(), rt)?;
    let calc_req: CalculateBuildRequest = serde_json::from_value(calc_req_val)
        .map_err(|e| CliFailure::bad_request(format!("build request: {e}")))?;
    let build = rt.build_from_request(&calc_req)?;
    let effects = pobr_build::calc_orchestrator::passive_jewel_state(&build, &rt.data);
    let root = effects
        .class_starts
        .get(&build.character.class_name.to_lowercase())
        .copied();
    let grants: Vec<Value> = effects
        .allocation_grants
        .iter()
        .map(|g| {
            json!({
                "source": g.source,
                "nodes": g.nodes,
                "roots": g.roots,
            })
        })
        .collect();
    Ok((root, grants))
}

fn check_session_connectivity(
    session: &SavedSession,
    rt: &RuntimeData,
) -> Result<Value, CliFailure> {
    let (root, grants) = tree_root_and_grants(session, rt)?;
    let req = json!({
        "tree_version": session.state.tree_version,
        "allocated": session.state.allocated_nodes,
        "exclusive_nodes": session.state.weapon_swap.as_ref().map(|w| &w.exclusive_nodes),
        "third_exclusive_nodes": session.state.weapon_swap.as_ref().and_then(|w| w.third_exclusive_nodes.as_ref()),
        "root": root,
        "grants": grants,
    });
    let raw = web_data::check_tree_connectivity_json(&req.to_string(), || Ok(Rc::clone(&rt.data)))?;
    Ok(serde_json::from_str(&raw)?)
}

fn apply_allocation_json(session: &mut SavedSession, allocation: &Value) {
    let shared: BTreeSet<u32> = allocation
        .get("shared")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_u64)
        .map(|n| n as u32)
        .collect();
    let excl_arr = allocation.get("exclusive").and_then(Value::as_array);
    let excl1: Vec<u32> = excl_arr
        .and_then(|a| a.first())
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_u64)
        .map(|n| n as u32)
        .collect();
    let excl2: Vec<u32> = excl_arr
        .and_then(|a| a.get(1))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_u64)
        .map(|n| n as u32)
        .collect();
    let excl3: Vec<u32> = allocation
        .get("exclusive_third")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_u64)
        .map(|n| n as u32)
        .collect();

    let active_set = session
        .state
        .weapon_swap
        .as_ref()
        .map_or(1usize, |w| w.active as usize);
    let mut active_nodes = shared;
    match active_set {
        1 => active_nodes.extend(&excl1),
        2 => active_nodes.extend(&excl2),
        3 => active_nodes.extend(&excl3),
        _ => active_nodes.extend(&excl1),
    }
    session.state.allocated_nodes = active_nodes.iter().copied().collect();

    if !excl1.is_empty()
        || !excl2.is_empty()
        || !excl3.is_empty()
        || session.state.weapon_swap.is_some()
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
        swap.exclusive_nodes = [excl1, excl2];
        if !excl3.is_empty() || swap.third_exclusive_nodes.is_some() {
            swap.third_exclusive_nodes = Some(excl3);
        }
    }
}

// ---------------------------------------------------------------------------
// 1. `pobr tree show`
// ---------------------------------------------------------------------------

pub fn tree_show(
    build_source: &str,
    resolve_opts: &ResolveOptions,
    lang: Option<&str>,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(resolve_opts, lang)?;
    let session = BuildDoc::load_readonly(build_source, Some(&rt))?;
    let st = &session.state;

    let nodes: Vec<(u32, String, String)> = st
        .allocated_nodes
        .iter()
        .map(|&id| {
            if let Some(def) = rt.data.passive_nodes.get(&id) {
                (
                    id,
                    def.name.clone().unwrap_or_else(|| def.id.clone()),
                    format!("{:?}", def.kind),
                )
            } else {
                (id, "<unknown>".to_string(), "Unknown".to_string())
            }
        })
        .collect();

    let conn = check_session_connectivity(&session, &rt).ok();
    let disconnected = conn
        .as_ref()
        .and_then(|c| c.get("disconnected"))
        .and_then(Value::as_bool)
        .unwrap_or(false);

    match format {
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => {
            let out = json!({
                "tree_version": st.tree_version,
                "class_name": st.character.class_name,
                "ascendancy_name": st.character.ascendancy_name,
                "allocated_count": st.allocated_nodes.len(),
                "attribute_choices": st.attribute_choices,
                "jewels": st.jewels,
                "connected": !disconnected,
                "nodes": nodes.iter().map(|(id, name, kind)| json!({
                    "id": id,
                    "name": name,
                    "kind": kind,
                })).collect::<Vec<_>>(),
            });
            format.format_json(&out)
        }
        OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["id", "name", "kind"]);
            for (id, name, kind) in &nodes {
                csv.row([&id.to_string(), name.as_str(), kind.as_str()]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Auto | OutputFormat::Text => {
            let asc = if st.character.ascendancy_name.is_empty() {
                "Unascended"
            } else {
                st.character.ascendancy_name.as_str()
            };
            let kv = vec![
                (
                    "tree_version",
                    st.tree_version.clone().unwrap_or_else(|| "-".to_string()),
                ),
                (
                    "character",
                    format!(
                        "Lv{} {} ({asc})",
                        st.character.level, st.character.class_name
                    ),
                ),
                ("allocated", st.allocated_nodes.len().to_string()),
                ("attribute_choices", st.attribute_choices.len().to_string()),
                ("jewels", st.jewels.len().to_string()),
                ("connected", (!disconnected).to_string()),
            ];
            Ok(render_kv_text(kv))
        }
    }
}

// ---------------------------------------------------------------------------
// 2. `pobr tree search`
// ---------------------------------------------------------------------------

pub fn tree_search(
    query: &str,
    limit: usize,
    kind_filter: Option<&str>,
    tree_version: Option<&str>,
    resolve_opts: &ResolveOptions,
    lang: Option<&str>,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(resolve_opts, lang)?;
    let raw = web_data::passive_tree_json(&rt.game, &rt.data, tree_version.unwrap_or(""))?;
    let all_nodes: Vec<Value> = serde_json::from_str(&raw)?;
    let kind_needle = kind_filter.map(|k| k.trim().to_ascii_lowercase());

    let mut matched: Vec<Value> = all_nodes
        .into_iter()
        .filter(|node| {
            let id_str = node
                .get("skill")
                .and_then(Value::as_u64)
                .map(|n| n.to_string())
                .unwrap_or_default();
            let name = node.get("name").and_then(Value::as_str).unwrap_or("");
            let kind = node.get("kind").and_then(Value::as_str).unwrap_or("");
            if let Some(ref want_kind) = kind_needle
                && !kind.to_ascii_lowercase().contains(want_kind.as_str())
            {
                return false;
            }
            let stats_joined = node
                .get("stats")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join("; ")
                })
                .unwrap_or_default();
            matches_search(Some(query), &[&id_str, name, kind, &stats_joined])
        })
        .collect();
    matched = apply_limit(matched, limit);

    match format {
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => format.format_json(&matched),
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["id", "name", "kind", "stats"]);
            for node in &matched {
                let id = node
                    .get("skill")
                    .and_then(Value::as_u64)
                    .map(|n| n.to_string())
                    .unwrap_or_default();
                let name = node.get("name").and_then(Value::as_str).unwrap_or("");
                let kind = node.get("kind").and_then(Value::as_str).unwrap_or("");
                let stats = node
                    .get("stats")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join("; ")
                    })
                    .unwrap_or_default();
                csv.row([id.as_str(), name, kind, stats.as_str()]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            for node in &matched {
                let id = node.get("skill").and_then(Value::as_u64).unwrap_or(0);
                let name = node.get("name").and_then(Value::as_str).unwrap_or("");
                let kind = node.get("kind").and_then(Value::as_str).unwrap_or("");
                let stats = node
                    .get("stats")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join("; ")
                    })
                    .unwrap_or_default();
                let _ = writeln!(s, "{id} [{kind}] {name} — {stats}");
            }
            Ok(s)
        }
    }
}

// ---------------------------------------------------------------------------
// 3. `pobr tree preview` / `allocate` / `deallocate`
// ---------------------------------------------------------------------------

pub struct TreeEditOpts {
    pub build_source: String,
    pub add: Vec<u32>,
    pub remove: Vec<u32>,
    pub mode: u8,
    pub quest_points: u32,
    pub force: bool,
    pub out: Option<PathBuf>,
    pub dry_run: bool,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

struct PreviewSummary {
    valid: bool,
    reason: Option<String>,
    added: Vec<u32>,
    removed: Vec<u32>,
    points_before: u32,
    points_after: u32,
    points_max: u32,
    final_allocation: Option<Value>,
    steps: Vec<Value>,
}

fn run_tree_preview_sequence(
    session: &SavedSession,
    add: &[u32],
    remove: &[u32],
    mode: u8,
    quest_points: u32,
    rt: &RuntimeData,
) -> Result<PreviewSummary, CliFailure> {
    if mode > 3 {
        return Err(CliFailure::bad_request(format!(
            "tree edit --mode must be 0..=3, got {mode}"
        )));
    }
    let mut working = session.clone();
    let mut added_all = Vec::new();
    let mut removed_all = Vec::new();
    let mut steps = Vec::new();
    let mut points_before: Option<u32> = None;
    let mut points_after: u32 = working.state.allocated_nodes.len() as u32;
    let mut points_max: u32 = working
        .state
        .character
        .level
        .saturating_sub(1)
        .saturating_add(quest_points);
    let mut final_allocation: Option<Value> = None;

    let ops: Vec<(&str, u32)> = add
        .iter()
        .map(|&id| ("allocate", id))
        .chain(remove.iter().map(|&id| ("refund", id)))
        .collect();

    if ops.is_empty() {
        return Err(CliFailure::bad_request(
            "specify at least one node ID with --add or --remove",
        ));
    }

    for (action, node_id) in ops {
        let calc_req = session_to_calc_request(&working, &CalcOverrides::default(), rt)?;
        let edit_req = json!({
            "request": calc_req,
            "node": node_id,
            "mode": mode,
            "action": action,
            "quest_points": quest_points,
        });
        let raw = api_tree::preview_tree_edit_json(
            &edit_req.to_string(),
            || Ok(Rc::clone(&rt.data)),
            || Ok(Rc::clone(&rt.game)),
            |text| rt.localize_input(text),
        )?;
        let resp: Value = serde_json::from_str(&raw)?;
        if points_before.is_none()
            && let Some(used) = resp
                .get("current_points")
                .and_then(|p| p.get("points_used"))
                .and_then(Value::as_u64)
        {
            points_before = Some(used as u32);
        }
        let valid = resp.get("valid").and_then(Value::as_bool).unwrap_or(false);
        steps.push(resp.clone());
        if !valid {
            let reason = resp
                .get("reason")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| format!("tree edit `{action}` failed for node {node_id}"));
            return Ok(PreviewSummary {
                valid: false,
                reason: Some(reason),
                added: added_all,
                removed: removed_all,
                points_before: points_before.unwrap_or(points_after),
                points_after,
                points_max,
                final_allocation,
                steps,
            });
        }
        if let Some(res) = resp.get("result") {
            if let Some(arr) = res.get("added").and_then(Value::as_array) {
                for id in arr.iter().filter_map(Value::as_u64).map(|n| n as u32) {
                    if !added_all.contains(&id) {
                        added_all.push(id);
                    }
                }
            }
            if let Some(arr) = res.get("removed").and_then(Value::as_array) {
                for id in arr.iter().filter_map(Value::as_u64).map(|n| n as u32) {
                    if !removed_all.contains(&id) {
                        removed_all.push(id);
                    }
                }
            }
            if let Some(u) = res.get("points_used").and_then(Value::as_u64) {
                points_after = u as u32;
            }
            if let Some(m) = res.get("points_max").and_then(Value::as_u64) {
                points_max = m as u32;
            }
            if let Some(alloc) = res.get("allocation") {
                apply_allocation_json(&mut working, alloc);
                final_allocation = Some(alloc.clone());
            }
        }
    }

    Ok(PreviewSummary {
        valid: true,
        reason: None,
        added: added_all,
        removed: removed_all,
        points_before: points_before.unwrap_or(session.state.allocated_nodes.len() as u32),
        points_after,
        points_max,
        final_allocation,
        steps,
    })
}

pub fn tree_preview(opts: &TreeEditOpts, format: OutputFormat) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;
    let preview = run_tree_preview_sequence(
        &session,
        &opts.add,
        &opts.remove,
        opts.mode,
        opts.quest_points,
        &rt,
    )?;
    let delta = preview.points_after as i64 - preview.points_before as i64;
    let payload = json!({
        "valid": preview.valid,
        "reason": preview.reason,
        "added": preview.added,
        "removed": preview.removed,
        "points_before": preview.points_before,
        "points_after": preview.points_after,
        "points_delta": delta,
        "points_max": preview.points_max,
        "steps": preview.steps,
    });
    if format.is_json() {
        return format.format_json(&payload);
    }

    let join_ids = |ids: &[u32]| ids.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
    let mut kv = vec![
        ("valid", preview.valid.to_string()),
        ("points_before", preview.points_before.to_string()),
        ("points_after", preview.points_after.to_string()),
        ("points_delta", format!("{delta:+}")),
        ("points_max", preview.points_max.to_string()),
        ("added", join_ids(&preview.added)),
        ("removed", join_ids(&preview.removed)),
    ];
    if let Some(reason) = preview.reason {
        kv.push(("reason", reason));
    }
    match format {
        OutputFormat::Csv => Ok(render_kv_csv(kv)),
        OutputFormat::Auto | OutputFormat::Text => Ok(render_kv_text(kv)),
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

pub fn tree_allocate(
    opts: &TreeEditOpts,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    if opts.add.is_empty() {
        return Err(CliFailure::bad_request(
            "provide at least one passive node ID to allocate",
        ));
    }
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let mut doc = BuildDoc::open_editable(&opts.build_source)?;
    for &id in &opts.add {
        if !rt.data.passive_nodes.contains_key(&id) {
            return Err(CliFailure::bad_request(format!(
                "unknown passive node ID: {id}"
            )));
        }
    }

    let detail = if opts.force {
        let session = doc.session_mut()?;
        let mut added = Vec::new();
        for &id in &opts.add {
            if !session.state.allocated_nodes.contains(&id) {
                session.state.allocated_nodes.push(id);
                added.push(id);
            }
        }
        format!(
            "allocated {} node(s) (forced; total={})",
            added.len(),
            session.state.allocated_nodes.len()
        )
    } else {
        let preview = run_tree_preview_sequence(
            doc.session()?,
            &opts.add,
            &[],
            opts.mode,
            opts.quest_points,
            &rt,
        )?;
        if !preview.valid {
            return Err(CliFailure::bad_request(preview.reason.unwrap_or_else(
                || "cannot allocate node(s): disconnected or invalid".into(),
            )));
        }
        if let Some(alloc) = &preview.final_allocation {
            apply_allocation_json(doc.session_mut()?, alloc);
        }
        format!(
            "allocated {} node(s) (points={}/{})",
            preview.added.len(),
            preview.points_after,
            preview.points_max
        )
    };

    finish_mutation(
        &doc,
        "tree-allocate",
        Some(detail),
        opts.out.as_deref(),
        opts.dry_run,
        format,
        is_tty,
    )
}

pub fn tree_deallocate(
    opts: &TreeEditOpts,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    if opts.remove.is_empty() {
        return Err(CliFailure::bad_request(
            "provide at least one passive node ID to deallocate",
        ));
    }
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let mut doc = BuildDoc::open_editable(&opts.build_source)?;

    let detail = if opts.force {
        let session = doc.session_mut()?;
        let before = session.state.allocated_nodes.len();
        session
            .state
            .allocated_nodes
            .retain(|id| !opts.remove.contains(id));
        for id in &opts.remove {
            session.state.attribute_choices.remove(id);
            if let Some(variants) = &mut session.state.variant_overrides {
                variants.remove(id);
            }
        }
        let removed = before.saturating_sub(session.state.allocated_nodes.len());
        format!(
            "deallocated {removed} node(s) (forced; total={})",
            session.state.allocated_nodes.len()
        )
    } else {
        let preview = run_tree_preview_sequence(
            doc.session()?,
            &[],
            &opts.remove,
            opts.mode,
            opts.quest_points,
            &rt,
        )?;
        if !preview.valid {
            return Err(CliFailure::bad_request(
                preview
                    .reason
                    .unwrap_or_else(|| "cannot deallocate node(s)".into()),
            ));
        }
        if let Some(alloc) = &preview.final_allocation {
            apply_allocation_json(doc.session_mut()?, alloc);
        }
        let session = doc.session_mut()?;
        for id in &preview.removed {
            session.state.attribute_choices.remove(id);
        }
        format!(
            "deallocated {} node(s) (points={}/{})",
            preview.removed.len(),
            preview.points_after,
            preview.points_max
        )
    };

    finish_mutation(
        &doc,
        "tree-deallocate",
        Some(detail),
        opts.out.as_deref(),
        opts.dry_run,
        format,
        is_tty,
    )
}

// ---------------------------------------------------------------------------
// 4. `pobr tree set-attr`
// ---------------------------------------------------------------------------

pub struct SetAttrOpts {
    pub build_source: String,
    pub node_id: u32,
    pub choice: String,
    pub out: Option<PathBuf>,
    pub dry_run: bool,
    pub resolve_opts: ResolveOptions,
}

pub fn tree_set_attr(
    opts: &SetAttrOpts,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    let normalized = opts.choice.trim().to_ascii_lowercase();
    if !matches!(normalized.as_str(), "str" | "dex" | "int") {
        return Err(CliFailure::bad_request(format!(
            "invalid attribute choice {:?}; expected str, dex, or int",
            opts.choice
        )));
    }
    if let Ok(rt) = RuntimeData::load(&opts.resolve_opts, None)
        && !rt.data.passive_nodes.contains_key(&opts.node_id)
    {
        return Err(CliFailure::bad_request(format!(
            "unknown passive node ID: {}",
            opts.node_id
        )));
    }
    let mut doc = BuildDoc::open_editable(&opts.build_source)?;
    doc.session_mut()?
        .state
        .attribute_choices
        .insert(opts.node_id, normalized.clone());
    finish_mutation(
        &doc,
        "tree-set-attr",
        Some(format!("node {} -> {normalized}", opts.node_id)),
        opts.out.as_deref(),
        opts.dry_run,
        format,
        is_tty,
    )
}

// ---------------------------------------------------------------------------
// 5. `pobr tree connectivity`
// ---------------------------------------------------------------------------

pub fn tree_connectivity(
    build_source: &str,
    resolve_opts: &ResolveOptions,
    lang: Option<&str>,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(resolve_opts, lang)?;
    let session = BuildDoc::load_readonly(build_source, Some(&rt))?;
    let val = check_session_connectivity(&session, &rt)?;
    if format.is_json() {
        return format.format_json(&val);
    }
    let disconnected = val
        .get("disconnected")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let free_nodes: Vec<String> = val
        .get("free_nodes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_u64)
        .map(|n| n.to_string())
        .collect();
    let kv = vec![
        ("connected", (!disconnected).to_string()),
        ("disconnected", disconnected.to_string()),
        ("allocated", session.state.allocated_nodes.len().to_string()),
        ("free_nodes", free_nodes.join(",")),
    ];
    match format {
        OutputFormat::Csv => Ok(render_kv_csv(kv)),
        OutputFormat::Auto | OutputFormat::Text => Ok(render_kv_text(kv)),
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

// ---------------------------------------------------------------------------
// 6. `pobr tree jewel` (`list`, `set`, `remove`, `reconcile`)
// ---------------------------------------------------------------------------

pub enum TreeJewelOp {
    List,
    Set {
        socket_node: u32,
        file_or_dash: Option<String>,
        text: Option<String>,
    },
    Remove {
        socket_node: u32,
        reconcile: bool,
    },
    Reconcile,
}

pub struct TreeJewelOpts {
    pub build_source: String,
    pub op: TreeJewelOp,
    pub out: Option<PathBuf>,
    pub dry_run: bool,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn tree_jewel(
    opts: &TreeJewelOpts,
    format: OutputFormat,
    is_tty: bool,
) -> Result<String, CliFailure> {
    match &opts.op {
        TreeJewelOp::List => {
            let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref()).ok();
            let session = BuildDoc::load_readonly(&opts.build_source, rt.as_ref())?;
            if format.is_json() {
                return format.format_json(&session.state.jewels);
            }
            let rows: Vec<(String, String, String, String)> = session
                .state
                .jewels
                .iter()
                .map(|j| {
                    let (rarity, name, base, _, _) = crate::runtime::summarize_item_text(&j.text);
                    (j.socket_node.to_string(), name, base, rarity)
                })
                .collect();
            match format {
                OutputFormat::Auto | OutputFormat::Csv => {
                    let mut csv = CsvBuilder::new(&["socket_id", "name", "base", "rarity"]);
                    for (socket, name, base, rarity) in &rows {
                        csv.row([
                            socket.as_str(),
                            name.as_str(),
                            base.as_str(),
                            rarity.as_str(),
                        ]);
                    }
                    Ok(csv.finish())
                }
                OutputFormat::Text => {
                    let mut s = String::new();
                    for (socket, name, base, rarity) in &rows {
                        let _ = writeln!(s, "{socket}: [{rarity}] {name} ({base})");
                    }
                    Ok(s)
                }
                OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
            }
        }
        TreeJewelOp::Set {
            socket_node,
            file_or_dash,
            text,
        } => {
            let raw = read_text_or_file(file_or_dash.as_deref(), text.as_deref())?;
            let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
            let item_text = crate::runtime::normalize_or_validate_item_text(&raw, &rt, None)?;
            let mut doc = BuildDoc::open_editable(&opts.build_source)?;
            let jewels = &mut doc.session_mut()?.state.jewels;
            jewels.retain(|j| j.socket_node != *socket_node);
            jewels.push(SavedJewel {
                socket_node: *socket_node,
                text: item_text,
                timeless_choices: BTreeMap::new(),
            });
            finish_mutation(
                &doc,
                "tree-jewel-set",
                Some(format!("socketed jewel at node {socket_node}")),
                opts.out.as_deref(),
                opts.dry_run,
                format,
                is_tty,
            )
        }
        TreeJewelOp::Remove {
            socket_node,
            reconcile,
        } => {
            let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
            let mut doc = BuildDoc::open_editable(&opts.build_source)?;
            let (before_root, before_grants) = if *reconcile {
                tree_root_and_grants(doc.session()?, &rt)?
            } else {
                (None, Vec::new())
            };
            let before_allocated = doc.session()?.state.allocated_nodes.clone();
            let before_len = doc.session()?.state.jewels.len();
            doc.session_mut()?
                .state
                .jewels
                .retain(|j| j.socket_node != *socket_node);
            if doc.session()?.state.jewels.len() == before_len {
                return Err(CliFailure::bad_request(format!(
                    "no jewel socketed at node {socket_node}"
                )));
            }
            let mut extra = String::new();
            if *reconcile && let Some(root) = before_root {
                let (_, after_grants) = tree_root_and_grants(doc.session()?, &rt)?;
                let req = json!({
                    "tree_version": doc.session()?.state.tree_version,
                    "allocated": before_allocated,
                    "remaining": doc.session()?.state.allocated_nodes,
                    "root": root,
                    "before_grants": before_grants,
                    "after_grants": after_grants,
                });
                let raw = web_data::reconcile_jewel_allocation_json(&req.to_string(), || {
                    Ok(Rc::clone(&rt.data))
                })?;
                let res: Value = serde_json::from_str(&raw)?;
                if let Some(retained) = res.get("retained").and_then(Value::as_array) {
                    let next: Vec<u32> = retained
                        .iter()
                        .filter_map(Value::as_u64)
                        .map(|n| n as u32)
                        .collect();
                    let pruned = doc
                        .session()?
                        .state
                        .allocated_nodes
                        .len()
                        .saturating_sub(next.len());
                    doc.session_mut()?.state.allocated_nodes = next;
                    extra = format!(" (reconciled, pruned {pruned} node(s))");
                }
            }
            finish_mutation(
                &doc,
                "tree-jewel-remove",
                Some(format!("removed jewel at node {socket_node}{extra}")),
                opts.out.as_deref(),
                opts.dry_run,
                format,
                is_tty,
            )
        }
        TreeJewelOp::Reconcile => {
            let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
            let mut doc = BuildDoc::open_editable(&opts.build_source)?;
            let (root, grants) = tree_root_and_grants(doc.session()?, &rt)?;
            let Some(root) = root else {
                return Err(CliFailure::bad_request(
                    "class start node unavailable for jewel reconciliation",
                ));
            };
            let req = json!({
                "tree_version": doc.session()?.state.tree_version,
                "allocated": doc.session()?.state.allocated_nodes,
                "remaining": doc.session()?.state.allocated_nodes,
                "root": root,
                "before_grants": grants,
                "after_grants": grants,
            });
            let raw = web_data::reconcile_jewel_allocation_json(&req.to_string(), || {
                Ok(Rc::clone(&rt.data))
            })?;
            let res: Value = serde_json::from_str(&raw)?;
            let retained: Vec<u32> = res
                .get("retained")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_u64)
                .map(|n| n as u32)
                .collect();
            let before = doc.session()?.state.allocated_nodes.len();
            doc.session_mut()?.state.allocated_nodes = retained.clone();
            let pruned = before.saturating_sub(retained.len());
            finish_mutation(
                &doc,
                "tree-jewel-reconcile",
                Some(format!(
                    "retained {} node(s), pruned {pruned}",
                    retained.len()
                )),
                opts.out.as_deref(),
                opts.dry_run,
                format,
                is_tty,
            )
        }
    }
}

// ---------------------------------------------------------------------------
// 7. `pobr tree power`
// ---------------------------------------------------------------------------

pub struct TreePowerOpts {
    pub build_source: String,
    pub metric: String,
    pub max_depth: u32,
    pub nodes: Option<Vec<u32>>,
    pub limit: usize,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

fn metric_to_stat_id(metric: &str) -> String {
    match metric.trim().to_ascii_lowercase().as_str() {
        "dps" | "totaldps" => "TotalDPS".to_string(),
        "combineddps" => "CombinedDPS".to_string(),
        "life" => "Life".to_string(),
        "ehp" | "totalehp" => "TotalEHP".to_string(),
        "es" | "energyshield" => "EnergyShield".to_string(),
        _ => metric.trim().to_string(),
    }
}

fn probe_node_power_pcts(
    calc_req: &Value,
    stat_id: &str,
    node_ids: &[u32],
    rt: &RuntimeData,
) -> Result<BTreeMap<u32, f64>, CliFailure> {
    let mut out = BTreeMap::new();
    for chunk in node_ids.chunks(16) {
        let req = json!({
            "request": calc_req,
            "power_stat": stat_id,
            "nodes": chunk,
        });
        let raw = analysis::node_power_json(
            &req.to_string(),
            || Ok(Rc::clone(&rt.data)),
            |text| rt.localize_input(text),
        )?;
        let val: Value = serde_json::from_str(&raw)?;
        let base = val.get("base").and_then(Value::as_f64).unwrap_or(0.0);
        if let Some(entries) = val.get("entries").and_then(Value::as_array) {
            for e in entries {
                let skill = e.get("skill").and_then(Value::as_u64).unwrap_or(0) as u32;
                let delta = e.get("delta").and_then(Value::as_f64).unwrap_or(0.0);
                let pct = if base.abs() > f64::EPSILON {
                    (delta / base) * 100.0
                } else {
                    0.0
                };
                out.insert(skill, pct);
            }
        }
    }
    Ok(out)
}

pub fn tree_power(opts: &TreePowerOpts, format: OutputFormat) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;
    let calc_req = session_to_calc_request(&session, &CalcOverrides::default(), &rt)?;
    let power_stat = metric_to_stat_id(&opts.metric);

    let req = json!({
        "request": calc_req,
        "power_stat": power_stat,
        "max_depth": opts.max_depth,
        "nodes": opts.nodes,
    });
    let raw = analysis::node_power_json(
        &req.to_string(),
        || Ok(Rc::clone(&rt.data)),
        |text| rt.localize_input(text),
    )?;
    let val: Value = serde_json::from_str(&raw)?;
    let base = val.get("base").and_then(Value::as_f64).unwrap_or(0.0);

    let mut ranked: Vec<(u32, f64, u32)> = val
        .get("entries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|e| {
            let skill = e.get("skill").and_then(Value::as_u64).unwrap_or(0) as u32;
            let delta = e.get("delta").and_then(Value::as_f64).unwrap_or(0.0);
            let distance = e.get("distance").and_then(Value::as_u64).unwrap_or(0) as u32;
            (skill, delta, distance)
        })
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.2.cmp(&b.2)).then(a.0.cmp(&b.0)));
    ranked = apply_limit(ranked, opts.limit);

    let top_ids: Vec<u32> = ranked.iter().map(|(id, _, _)| *id).collect();
    let primary_pct: BTreeMap<u32, f64> = ranked
        .iter()
        .map(|&(id, delta, _)| {
            let pct = if base.abs() > f64::EPSILON {
                (delta / base) * 100.0
            } else {
                0.0
            };
            (id, pct)
        })
        .collect();

    let dps_pcts = if power_stat == "TotalDPS" {
        primary_pct.clone()
    } else {
        probe_node_power_pcts(&calc_req, "TotalDPS", &top_ids, &rt)?
    };
    let life_pcts = if power_stat == "Life" {
        primary_pct.clone()
    } else {
        probe_node_power_pcts(&calc_req, "Life", &top_ids, &rt)?
    };
    let ehp_pcts = if power_stat == "TotalEHP" {
        primary_pct.clone()
    } else {
        probe_node_power_pcts(&calc_req, "TotalEHP", &top_ids, &rt)?
    };

    if format.is_json() {
        let entries: Vec<Value> = ranked
            .iter()
            .enumerate()
            .map(|(idx, &(id, delta, dist))| {
                let name = rt
                    .data
                    .passive_nodes
                    .get(&id)
                    .and_then(|n| n.name.clone())
                    .unwrap_or_default();
                json!({
                    "rank": idx + 1,
                    "node_id": id,
                    "name": name,
                    "distance": dist,
                    "delta": delta,
                    "dps_pct": dps_pcts.get(&id).copied().unwrap_or(0.0),
                    "life_pct": life_pcts.get(&id).copied().unwrap_or(0.0),
                    "ehp_pct": ehp_pcts.get(&id).copied().unwrap_or(0.0),
                })
            })
            .collect();
        return format.format_json(&json!({
            "metric": power_stat,
            "base": base,
            "entries": entries,
        }));
    }

    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv =
                CsvBuilder::new(&["rank", "node_id", "name", "dps_pct", "life_pct", "ehp_pct"]);
            for (idx, &(id, _, _)) in ranked.iter().enumerate() {
                let name = rt
                    .data
                    .passive_nodes
                    .get(&id)
                    .and_then(|n| n.name.as_deref())
                    .unwrap_or("");
                csv.row([
                    &(idx + 1).to_string(),
                    &id.to_string(),
                    name,
                    &fmt_num(dps_pcts.get(&id).copied().unwrap_or(0.0)),
                    &fmt_num(life_pcts.get(&id).copied().unwrap_or(0.0)),
                    &fmt_num(ehp_pcts.get(&id).copied().unwrap_or(0.0)),
                ]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            let _ = writeln!(
                s,
                "node power (metric={power_stat}, base={}):",
                fmt_num(base)
            );
            for (idx, &(id, _, dist)) in ranked.iter().enumerate() {
                let name = rt
                    .data
                    .passive_nodes
                    .get(&id)
                    .and_then(|n| n.name.as_deref())
                    .unwrap_or("");
                let _ = writeln!(
                    s,
                    "  #{:<2} {id} {name} (dist={dist}) dps={} life={} ehp={}",
                    idx + 1,
                    fmt_pct(dps_pcts.get(&id).copied().unwrap_or(0.0)),
                    fmt_pct(life_pcts.get(&id).copied().unwrap_or(0.0)),
                    fmt_pct(ehp_pcts.get(&id).copied().unwrap_or(0.0)),
                );
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}
