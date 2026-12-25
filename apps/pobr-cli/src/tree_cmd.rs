//! `pobr tree` subcommands: `show`, `search`, `preview`, `allocate`,
//! `deallocate`, `set-attr`, `connectivity`, `jewel`, and `power`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::rc::Rc;

use pobr_build::api::analysis;
use pobr_build::api::request::{
    CalculateBuildRequest, WeaponSwapInput, calculate_build, orchestrator_options_with,
};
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

/// Prunes stale `attribute_choices` and `variant_overrides` entries whose node IDs are no
/// longer allocated in any weapon set (shared or exclusive).
fn prune_orphaned_tree_metadata(session: &mut SavedSession) {
    let mut kept: BTreeSet<u32> = session.state.allocated_nodes.iter().copied().collect();
    if let Some(swap) = &session.state.weapon_swap {
        kept.extend(&swap.exclusive_nodes[0]);
        kept.extend(&swap.exclusive_nodes[1]);
        if let Some(third) = &swap.third_exclusive_nodes {
            kept.extend(third);
        }
    }
    session
        .state
        .attribute_choices
        .retain(|id, _| kept.contains(id));
    if let Some(variants) = &mut session.state.variant_overrides {
        variants.retain(|id, _| kept.contains(id));
    }
}

/// Applies reconciled active-set `retained` nodes, keeping the active weapon-set exclusive
/// list and tree metadata (`attribute_choices` / `variant_overrides`) in sync. Returns count pruned.
fn apply_reconciled_nodes(session: &mut SavedSession, retained: Vec<u32>) -> usize {
    let retained_set: BTreeSet<u32> = retained.iter().copied().collect();
    let pruned = session
        .state
        .allocated_nodes
        .len()
        .saturating_sub(retained.len());
    let active_set = session.active_weapon_set();
    session.state.allocated_nodes = retained;
    if let Some(swap) = &mut session.state.weapon_swap {
        let active_excl = match active_set {
            1 => Some(&mut swap.exclusive_nodes[0]),
            2 => Some(&mut swap.exclusive_nodes[1]),
            _ => swap.third_exclusive_nodes.as_mut(),
        };
        if let Some(list) = active_excl {
            list.retain(|id| retained_set.contains(id));
        }
    }
    prune_orphaned_tree_metadata(session);
    pruned
}

/// Computes the set of currently allocated nodes that remain reachable from the class start
/// root plus active jewel allocation grants (preserving ascendancy allocations).
fn reachable_allocated_nodes(
    session: &SavedSession,
    rt: &RuntimeData,
    root: u32,
) -> Result<Vec<u32>, CliFailure> {
    let calc_req_val = session_to_calc_request(session, &CalcOverrides::default(), rt)?;
    let calc_req: CalculateBuildRequest = serde_json::from_value(calc_req_val)
        .map_err(|e| CliFailure::bad_request(format!("build request: {e}")))?;
    let build = rt.build_from_request(&calc_req)?;
    let effects = pobr_build::calc_orchestrator::passive_jewel_state(&build, &rt.data);

    let nodes = &rt.data.passive_nodes;
    let mut adj: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    for node in nodes.values() {
        adj.entry(node.skill).or_default();
        for &other in &node.connections {
            if let Some(target) = nodes.get(&other)
                && target.ascendancy_id == node.ascendancy_id
            {
                adj.entry(node.skill).or_default().insert(other);
                adj.entry(other).or_default().insert(node.skill);
            }
        }
    }

    let allocated_set: BTreeSet<u32> = session.state.allocated_nodes.iter().copied().collect();
    let mut roots = BTreeSet::new();
    if adj.contains_key(&root) {
        roots.insert(root);
    }
    let mut connected = BTreeSet::new();
    loop {
        let before = roots.len();
        let mut queue: std::collections::VecDeque<u32> = roots.iter().copied().collect();
        let mut seen = roots.clone();
        while let Some(id) = queue.pop_front() {
            if allocated_set.contains(&id) {
                connected.insert(id);
            }
            if let Some(neighbors) = adj.get(&id) {
                for &next in neighbors {
                    if allocated_set.contains(&next) && seen.insert(next) {
                        queue.push_back(next);
                    }
                }
            }
        }
        for grant in &effects.allocation_grants {
            if connected.contains(&grant.source) {
                for &start in &grant.roots {
                    if adj.contains_key(&start) {
                        roots.insert(start);
                    }
                }
            }
        }
        if roots.len() == before {
            break;
        }
    }
    for grant in &effects.allocation_grants {
        if connected.contains(&grant.source) {
            for &id in &grant.nodes {
                if allocated_set.contains(&id) {
                    connected.insert(id);
                }
            }
        }
    }
    Ok(session
        .state
        .allocated_nodes
        .iter()
        .copied()
        .filter(|id| {
            connected.contains(id) || nodes.get(id).is_some_and(|n| n.ascendancy_id.is_some())
        })
        .collect())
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
        if opts.mode > 3 {
            return Err(CliFailure::bad_request(format!(
                "tree edit --mode must be 0..=3, got {}",
                opts.mode
            )));
        }
        let session = doc.session_mut()?;
        let active_set = session.active_weapon_set();
        let mut added = Vec::new();
        for &id in &opts.add {
            if opts.mode == 0 {
                if let Some(swap) = &mut session.state.weapon_swap {
                    swap.exclusive_nodes[0].retain(|&n| n != id);
                    swap.exclusive_nodes[1].retain(|&n| n != id);
                    if let Some(third) = &mut swap.third_exclusive_nodes {
                        third.retain(|&n| n != id);
                    }
                }
                if !session.state.allocated_nodes.contains(&id) {
                    session.state.allocated_nodes.push(id);
                    added.push(id);
                }
            } else {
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
                // Preserve weapon-set disjointness (`AllocationTree::validate_nodes`):
                // remove `id` from every other exclusive set before adding to `opts.mode`.
                if opts.mode != 1 {
                    swap.exclusive_nodes[0].retain(|&n| n != id);
                }
                if opts.mode != 2 {
                    swap.exclusive_nodes[1].retain(|&n| n != id);
                }
                if opts.mode != 3
                    && let Some(third) = &mut swap.third_exclusive_nodes
                {
                    third.retain(|&n| n != id);
                }
                let target_list = match opts.mode {
                    1 => &mut swap.exclusive_nodes[0],
                    2 => &mut swap.exclusive_nodes[1],
                    _ => swap.third_exclusive_nodes.get_or_insert_with(Vec::new),
                };
                if !target_list.contains(&id) {
                    target_list.push(id);
                    added.push(id);
                }
                if opts.mode == active_set {
                    if !session.state.allocated_nodes.contains(&id) {
                        session.state.allocated_nodes.push(id);
                    }
                } else {
                    session.state.allocated_nodes.retain(|&n| n != id);
                }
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
        if opts.mode > 3 {
            return Err(CliFailure::bad_request(format!(
                "tree edit --mode must be 0..=3, got {}",
                opts.mode
            )));
        }
        let session = doc.session_mut()?;
        let active_set = session.active_weapon_set();
        let mut removed = 0usize;
        if opts.mode == 0 {
            let before = session.state.allocated_nodes.len();
            session
                .state
                .allocated_nodes
                .retain(|id| !opts.remove.contains(id));
            removed = before.saturating_sub(session.state.allocated_nodes.len());
            if let Some(swap) = &mut session.state.weapon_swap {
                swap.exclusive_nodes[0].retain(|id| !opts.remove.contains(id));
                swap.exclusive_nodes[1].retain(|id| !opts.remove.contains(id));
                if let Some(third) = &mut swap.third_exclusive_nodes {
                    third.retain(|id| !opts.remove.contains(id));
                }
            }
        } else if let Some(swap) = &mut session.state.weapon_swap {
            let target_list = match opts.mode {
                1 => Some(&mut swap.exclusive_nodes[0]),
                2 => Some(&mut swap.exclusive_nodes[1]),
                _ => swap.third_exclusive_nodes.as_mut(),
            };
            if let Some(list) = target_list {
                let before = list.len();
                list.retain(|id| !opts.remove.contains(id));
                removed = before.saturating_sub(list.len());
            }
            if opts.mode == active_set {
                let before = session.state.allocated_nodes.len();
                session
                    .state
                    .allocated_nodes
                    .retain(|id| !opts.remove.contains(id));
                removed = removed.max(before.saturating_sub(session.state.allocated_nodes.len()));
            }
        }
        prune_orphaned_tree_metadata(session);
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
        prune_orphaned_tree_metadata(doc.session_mut()?);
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
    let rt = RuntimeData::load(&opts.resolve_opts, None)?;
    if !rt.data.passive_nodes.contains_key(&opts.node_id) {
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
            let extracted = crate::item_cmd::extract_item_text(&raw)?;
            let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
            if !rt.data.passive_nodes.contains_key(socket_node) {
                return Err(CliFailure::bad_request(format!(
                    "unknown passive jewel socket node ID: {socket_node}"
                )));
            }
            let item_text = crate::runtime::normalize_or_validate_item_text(&extracted, &rt, None)?;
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
                    let pruned = apply_reconciled_nodes(doc.session_mut()?, next);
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
            let (root, _) = tree_root_and_grants(doc.session()?, &rt)?;
            let Some(root) = root else {
                return Err(CliFailure::bad_request(
                    "class start node unavailable for jewel reconciliation",
                ));
            };
            let retained = reachable_allocated_nodes(doc.session()?, &rt, root)?;
            let retained_len = retained.len();
            let pruned = apply_reconciled_nodes(doc.session_mut()?, retained);
            finish_mutation(
                &doc,
                "tree-jewel-reconcile",
                Some(format!("retained {retained_len} node(s), pruned {pruned}")),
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

struct TopNodeMetrics {
    dps: BTreeMap<u32, f64>,
    life: BTreeMap<u32, f64>,
    ehp: BTreeMap<u32, f64>,
}

/// Evaluates each candidate node once on top of the base build to collect `TotalDPS`,
/// `Life`, and `TotalEHP` percentage deltas simultaneously (avoiding 3 redundant passes).
fn probe_top_node_metrics(
    calc_req_val: &Value,
    node_ids: &[u32],
    rt: &RuntimeData,
) -> Result<TopNodeMetrics, CliFailure> {
    let mut dps_pcts = BTreeMap::new();
    let mut life_pcts = BTreeMap::new();
    let mut ehp_pcts = BTreeMap::new();
    if node_ids.is_empty() {
        return Ok(TopNodeMetrics {
            dps: dps_pcts,
            life: life_pcts,
            ehp: ehp_pcts,
        });
    }
    let req: CalculateBuildRequest = serde_json::from_value(calc_req_val.clone())
        .map_err(|e| CliFailure::bad_request(format!("invalid calc request: {e}")))?;
    let localize = |text: &str| rt.localize_input(text);
    let base_build = rt.build_from_request(&req)?;
    let options = orchestrator_options_with(&req, localize)?;
    let base_calc = calculate_build(&base_build, &rt.data, &options)
        .map_err(|e| CliFailure::internal(format!("calculate build: {e}")))?;
    let base_dps = base_calc.stat("TotalDPS");
    let base_life = base_calc.stat("Life");
    let base_ehp = base_calc.stat("TotalEHP");
    let pct = |after: f64, before: f64| {
        if before.is_finite() && before.abs() > f64::EPSILON && after.is_finite() {
            ((after - before) / before) * 100.0
        } else {
            0.0
        }
    };
    let mut variant = base_build;
    for &id in node_ids {
        variant
            .tree
            .allocated_nodes
            .push(pobr_data::passive_tree::NodeId(id));
        let calc = calculate_build(&variant, &rt.data, &options)
            .map_err(|e| CliFailure::internal(format!("calculate node {id}: {e}")))?;
        dps_pcts.insert(id, pct(calc.stat("TotalDPS"), base_dps));
        life_pcts.insert(id, pct(calc.stat("Life"), base_life));
        ehp_pcts.insert(id, pct(calc.stat("TotalEHP"), base_ehp));
        variant.tree.allocated_nodes.pop();
    }
    Ok(TopNodeMetrics {
        dps: dps_pcts,
        life: life_pcts,
        ehp: ehp_pcts,
    })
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
    let TopNodeMetrics {
        dps: dps_pcts,
        life: life_pcts,
        ehp: ehp_pcts,
    } = probe_top_node_metrics(&calc_req, &top_ids, &rt)?;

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

// ---------------------------------------------------------------------------
// 10. `pobr tree prune`, `steiner`, `radius-jewels`, `plan`
// ---------------------------------------------------------------------------

pub struct TreePruneCmdOpts {
    pub build_source: String,
    pub metric: String,
    pub max_cluster: usize,
    pub protect: Vec<u32>,
    pub overcap: f64,
    pub limit: usize,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn tree_prune_cmd(opts: &TreePruneCmdOpts, format: OutputFormat) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;
    let req = crate::planner_fmt::session_to_typed_calc_request(
        &session,
        &CalcOverrides::default(),
        &rt,
    )?;
    let objective = pobr_build::planner::solvers::SolverObjective::parse(&opts.metric)?;
    let report = pobr_build::planner::solvers::tree_prune(
        &req,
        &rt.data,
        &pobr_build::planner::solvers::TreePruneOptions {
            objective,
            max_cluster: opts.max_cluster,
            protect: opts.protect.iter().copied().collect(),
            limit: opts.limit,
            overcap: opts.overcap,
        },
        |s| rt.localize_input(s),
    )?;
    if format.is_json() {
        return format.format_json(&report);
    }
    if format.is_csv() {
        let mut csv = CsvBuilder::new(&[
            "rank",
            "root_node",
            "root_name",
            "points_freed",
            "safe",
            "loss_per_point",
            "dps_delta_pct",
            "ehp_delta_pct",
            "protection_reasons",
        ]);
        for c in &report.candidates {
            csv.row([
                &c.rank.to_string(),
                &c.root_node.to_string(),
                c.root_name.as_str(),
                &c.points_freed.to_string(),
                &c.safe.to_string(),
                &fmt_num(c.loss_per_point),
                &fmt_num(c.dps_delta_pct),
                &fmt_num(c.ehp_delta_pct),
                &c.protection_reasons.join("|"),
            ]);
        }
        return Ok(csv.finish());
    }
    let mut s = String::new();
    let _ = writeln!(
        s,
        "tree prune (metric={}, max_cluster={}, evaluated={}):",
        report.objective, report.max_cluster, report.branches_evaluated
    );
    for c in &report.candidates {
        let tag = if c.safe {
            "[safe]".to_string()
        } else {
            format!("[protected: {}]", c.protection_reasons.join(","))
        };
        let _ = writeln!(
            s,
            "  #{:<2} {} (#{}) frees={} loss/pt={} dps={} ehp={} {}",
            c.rank,
            c.root_name,
            c.root_node,
            c.points_freed,
            fmt_num(c.loss_per_point),
            fmt_pct(c.dps_delta_pct),
            fmt_pct(c.ehp_delta_pct),
            tag
        );
    }
    Ok(s)
}

pub struct TreeSteinerCmdOpts {
    pub build_source: String,
    pub targets: Vec<u32>,
    pub from: Option<Vec<u32>>,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn tree_steiner_cmd(
    opts: &TreeSteinerCmdOpts,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;
    let seeds: BTreeSet<u32> = if let Some(explicit) = &opts.from {
        explicit.iter().copied().collect()
    } else if !session.state.allocated_nodes.is_empty() {
        session.state.allocated_nodes.iter().copied().collect()
    } else {
        let (root, _) = tree_root_and_grants(&session, &rt)?;
        root.into_iter().collect()
    };
    let report = pobr_build::planner::solvers::tree_steiner(&rt.data, &seeds, &opts.targets)?;
    if format.is_json() {
        return format.format_json(&report);
    }
    if format.is_csv() {
        let mut csv =
            CsvBuilder::new(&["target", "target_name", "incremental_cost", "added_nodes"]);
        for st in &report.steps {
            let nodes_str: Vec<String> = st.added_nodes.iter().map(ToString::to_string).collect();
            csv.row([
                &st.target.to_string(),
                st.target_name.as_str(),
                &st.incremental_cost.to_string(),
                &nodes_str.join(" "),
            ]);
        }
        return Ok(csv.finish());
    }
    let mut s = String::new();
    let _ = writeln!(
        s,
        "tree steiner (seeds={}, targets={}, total_added_points={}):",
        report.seed_count,
        report.targets.len(),
        report.total_added_points
    );
    for st in &report.steps {
        let _ = writeln!(
            s,
            "  -> {} (#{}) +{} pts: {:?}",
            st.target_name, st.target, st.incremental_cost, st.added_nodes
        );
    }
    if !report.unreachable_targets.is_empty() {
        let _ = writeln!(s, "  unreachable: {:?}", report.unreachable_targets);
    }
    Ok(s)
}

pub struct TreeRadiusJewelsCmdOpts {
    pub build_source: String,
    pub radius: String,
    pub stat_filter: Option<String>,
    pub limit: usize,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn tree_radius_jewels_cmd(
    opts: &TreeRadiusJewelsCmdOpts,
    format: OutputFormat,
) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;
    let req = crate::planner_fmt::session_to_typed_calc_request(
        &session,
        &CalcOverrides::default(),
        &rt,
    )?;
    let report = pobr_build::planner::solvers::tree_radius_jewels(
        &req,
        &rt.data,
        &pobr_build::planner::solvers::RadiusJewelsOptions {
            radius: opts.radius.clone(),
            stat_filter: opts.stat_filter.clone(),
            limit: opts.limit,
        },
    )?;
    if format.is_json() {
        return format.format_json(&report);
    }
    if format.is_csv() {
        let mut csv = CsvBuilder::new(&[
            "rank",
            "socket_node",
            "roi_tier",
            "travel_points",
            "notables_in_radius",
            "allocated_notables",
            "matching_notables",
            "notable_names",
        ]);
        for row in &report.sockets {
            csv.row([
                &row.rank.to_string(),
                &row.socket_node.to_string(),
                row.roi_tier,
                &row.travel_points
                    .map(|p| p.to_string())
                    .unwrap_or_else(|| "unreachable".to_string()),
                &row.notables_in_radius.to_string(),
                &row.allocated_notables.to_string(),
                &row.matching_notables.to_string(),
                &row.notable_names.join(" | "),
            ]);
        }
        return Ok(csv.finish());
    }
    let mut s = String::new();
    let _ = writeln!(
        s,
        "tree radius-jewels (radius={}, range={}..{} units, scanned={}):",
        report.radius_label,
        fmt_num(report.inner_units),
        fmt_num(report.outer_units),
        report.sockets_scanned
    );
    for row in &report.sockets {
        let _ = writeln!(
            s,
            "  #{:<2} socket #{} [{}] travel={} notables={}/{} alloc={} | {}",
            row.rank,
            row.socket_node,
            row.roi_tier,
            row.travel_points
                .map(|p| p.to_string())
                .unwrap_or_else(|| "?".to_string()),
            row.matching_notables,
            row.notables_in_radius,
            row.allocated_notables,
            row.notable_names.join(", ")
        );
    }
    Ok(s)
}

pub struct TreePlanCmdOpts {
    pub build_source: String,
    pub metric: String,
    pub points: usize,
    pub limit: usize,
    pub resolve_opts: ResolveOptions,
    pub lang: Option<String>,
}

pub fn tree_plan_cmd(opts: &TreePlanCmdOpts, format: OutputFormat) -> Result<String, CliFailure> {
    let rt = RuntimeData::load(&opts.resolve_opts, opts.lang.as_deref())?;
    let session = BuildDoc::load_readonly(&opts.build_source, Some(&rt))?;
    let req = crate::planner_fmt::session_to_typed_calc_request(
        &session,
        &CalcOverrides::default(),
        &rt,
    )?;
    let objective = pobr_build::planner::solvers::SolverObjective::parse(&opts.metric)?;
    let report = pobr_build::planner::solvers::tree_plan(
        &req,
        &rt.data,
        objective,
        opts.points,
        opts.limit,
        |s| rt.localize_input(s),
    )?;
    if format.is_json() {
        return format.format_json(&report);
    }
    if format.is_csv() {
        let mut csv = CsvBuilder::new(&[
            "section",
            "rank",
            "node_id",
            "name",
            "points",
            "dps_delta_pct",
            "ehp_delta_pct",
            "detail",
        ]);
        for c in &report.safe_prune_candidates {
            csv.row([
                "prune",
                &c.rank.to_string(),
                &c.root_node.to_string(),
                c.root_name.as_str(),
                &format!("-{}", c.points_freed),
                &fmt_num(c.dps_delta_pct),
                &fmt_num(c.ehp_delta_pct),
                &format!("loss/pt={}", fmt_num(c.loss_per_point)),
            ]);
        }
        for u in &report.upgrade_notables {
            csv.row([
                "upgrade",
                &u.rank.to_string(),
                &u.target_node.to_string(),
                u.target_name.as_str(),
                &format!("+{}", u.points_cost),
                &fmt_num(u.dps_delta_pct),
                &fmt_num(u.ehp_delta_pct),
                u.tier,
            ]);
        }
        return Ok(csv.finish());
    }
    let mut s = String::new();
    let _ = writeln!(
        s,
        "tree plan (metric={}, budget={} pts):",
        report.objective, report.point_budget
    );
    let _ = writeln!(s, "  safe prune candidates:");
    for c in &report.safe_prune_candidates {
        let _ = writeln!(
            s,
            "    - {} (#{}) frees={} loss/pt={} dps={} ehp={}",
            c.root_name,
            c.root_node,
            c.points_freed,
            fmt_num(c.loss_per_point),
            fmt_pct(c.dps_delta_pct),
            fmt_pct(c.ehp_delta_pct),
        );
    }
    let _ = writeln!(s, "  top upgrade notables:");
    for u in &report.upgrade_notables {
        let _ = writeln!(
            s,
            "    + [{}] {} (#{}) +{} pts score/pt={} dps={} ehp={}",
            u.tier,
            u.target_name,
            u.target_node,
            u.points_cost,
            fmt_num(u.score_per_point),
            fmt_pct(u.dps_delta_pct),
            fmt_pct(u.ehp_delta_pct),
        );
    }
    let _ = writeln!(s, "  top large-radius jewel sockets:");
    for j in &report.top_jewel_sockets {
        let _ = writeln!(
            s,
            "    * socket #{} [{}] travel={} notables={} (alloc={})",
            j.socket_node,
            j.roi_tier,
            j.travel_points
                .map(|p| p.to_string())
                .unwrap_or_else(|| "?".to_string()),
            j.notables_in_radius,
            j.allocated_notables
        );
    }
    Ok(s)
}
