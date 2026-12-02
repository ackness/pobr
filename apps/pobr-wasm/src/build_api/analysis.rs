//! What-if analysis endpoints: `node_power_json` (the tree node power
//! heatmap), `optimize_variants_json` (generic variant evaluation), and
//! `attribution_json` (source-contribution attribution). All three share
//! the "a what-if = a full orchestration pass" basis: the baseline build is
//! assembled once, and each variant is a clone with incremental changes stacked on top, fully recalculated.
//! Imported tree-socket edits reparse the original XML to preserve socket item identity.

use std::collections::BTreeMap;

use pobr_build::build::GemSkillRef;
use pobr_build::{
    Build, BuildData, DataOrchestratorOptions, decode_pob_code, parse_build_with_allocated_nodes,
};
use pobr_core::ingest::item_text::parse_pob_xml_item;
use pobr_data::passive_tree::NodeId;
use serde::{Deserialize, Serialize};

use super::request::{
    CalculateBuildRequest, CalculatedBuild, GemInput, JewelInput, SlotItemInput, SocketGroupInput,
    UtilitySlotInput, apply_request_overrides, calculate_build, orchestrator_options,
    parse_build_from_request, run_session_for_build,
};
use super::{localize_input_text, slot_from_id};
use crate::state;

// node_power_json (the tree node power heatmap: a port of PoB2 CalcsTab:PowerBuilder)

#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(optional_fields = nullable))]
pub(super) struct NodePowerRequest {
    /// The full calculation request (baseline).
    request: CalculateBuildRequest,
    /// The target display stat id (e.g. `TotalDPS` / `Life` / `TotalEHP`).
    power_stat: String,
    /// The max BFS depth from the allocated frontier (PoB2's nodePowerMaxDepth; defaults to 5).
    max_depth: Option<u32>,
    /// Explicit single-node probes for the report, at most 16 per request.
    /// The caller obtains legal route cost from the passive planner.
    nodes: Option<Vec<u32>>,
    /// Calculates only a slice of the candidates, so a heatmap over thousands of
    /// nodes can be asked for in steps that report progress and can be abandoned.
    /// Absent: every candidate, as before.
    window: Option<NodePowerWindow>,
}

/// A slice of the candidate list of one request: stable between requests that
/// differ only in their window.
#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
struct NodePowerWindow {
    offset: usize,
    limit: usize,
}

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
struct NodePowerEntry {
    /// The node's skill id.
    skill: u32,
    /// The target stat's delta after a single-point trial allocation (can be negative).
    delta: f64,
    /// The distance from the frontier; 0 for an explicit probe without route discovery.
    distance: u32,
}

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub(super) struct NodePowerResponse {
    /// The baseline stat value.
    base: f64,
    entries: Vec<NodePowerEntry>,
    /// How many candidates the whole request has; only given for a windowed request.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    total: Option<usize>,
}

/// Passive node power (PoB2 heatmap semantics): runs a BFS from the
/// allocated node set as the frontier, and for every unallocated,
/// stat-carrying node within depth, does a full recalculation with that
/// single node trial-allocated, producing the target stat's delta. Nodes
/// are evaluated individually because radius effects depend on node identity;
/// attribute-choice small nodes (which need a three-way choice) are skipped.
pub fn node_power_json(request_json: &str) -> Result<String, String> {
    state::cached_response("node_power", request_json, || {
        node_power_impl(request_json).map_err(super::ApiError::into_json)
    })
}

fn node_power_impl(request_json: &str) -> Result<String, super::ApiError> {
    let req: NodePowerRequest = serde_json::from_str(request_json)
        .map_err(|e| super::ApiError::bad_request(format!("invalid request json: {e}")))?;
    let max_depth = req.max_depth.unwrap_or(5).min(12);
    if req.nodes.as_ref().is_some_and(|nodes| nodes.len() > 16) {
        return Err(super::ApiError::bad_request(
            "node power accepts at most 16 explicit nodes",
        ));
    }
    let data = state::build_data().map_err(super::ApiError::not_initialized)?;

    let mut base_build = parse_build_from_request(&req.request)?;
    // Degraded records don't go into this response — the main panel's
    // calculate already reports the same item_errors.
    let _ = apply_request_overrides(&mut base_build, &req.request, &data)?;
    let base = run_session_for_build(&base_build, &req.request)?.stat(&req.power_stat);

    // Topology: skill id -> node definition plus undirected adjacency.
    let mut by_skill: BTreeMap<u32, &pobr_data::catalog::PassiveNodeDef> = BTreeMap::new();
    let mut adjacency: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for node in data
        .passive_nodes_for(base_build.tree_version.as_deref())
        .values()
    {
        by_skill.insert(node.skill, node);
        for &target in &node.connections {
            adjacency.entry(node.skill).or_default().push(target);
            adjacency.entry(target).or_default().push(node.skill);
        }
    }

    let allocated: std::collections::HashSet<u32> = base_build
        .tree
        .allocated_nodes
        .iter()
        .map(|n| n.0)
        .collect();

    // BFS: the frontier = the allocated node set (depth 0), expanding layer by layer into unallocated nodes.
    let mut distance: BTreeMap<u32, u32> = BTreeMap::new();
    let mut frontier: Vec<u32> = allocated.iter().copied().collect();
    for depth in 1..=if req.nodes.is_some() { 0 } else { max_depth } {
        let mut next = Vec::new();
        for &skill in &frontier {
            for &neighbor in adjacency.get(&skill).map(Vec::as_slice).unwrap_or(&[]) {
                if allocated.contains(&neighbor) || distance.contains_key(&neighbor) {
                    continue;
                }
                distance.insert(neighbor, depth);
                next.push(neighbor);
            }
        }
        if next.is_empty() {
            break;
        }
        frontier = next;
    }

    if let Some(nodes) = req.nodes {
        // Explicit probes do not claim a graph distance. Complete legal routes
        // are evaluated separately by the same variant evaluator as planners.
        distance = nodes
            .into_iter()
            .filter(|id| !allocated.contains(id))
            .map(|id| (id, 0))
            .collect();
    }

    // Node identity matters: radius grants and transformations can distinguish
    // nodes with identical original text, so every candidate is recalculated,
    // except where nothing in the build can tell two nodes apart.
    let interchangeable = nodes_are_interchangeable(&base_build, &data);
    struct Candidate {
        skill: u32,
        distance: u32,
        /// Shared by the nodes a calculation can be shared between.
        definition: Option<String>,
    }
    let mut candidates: Vec<Candidate> = Vec::new();
    for (&skill, &dist) in &distance {
        let Some(node) = by_skill.get(&skill) else {
            continue;
        };
        if node.stats.is_empty() || node.name.as_deref() == Some("Attribute") {
            continue;
        }
        candidates.push(Candidate {
            skill,
            distance: dist,
            definition: (interchangeable
                && node.kind != pobr_data::catalog::PassiveNodeKind::JewelSocket)
                .then(|| definition_key(node)),
        });
    }
    // Where radius jewels are, two nodes are alike only if the same circles hold them.
    let circles = if interchangeable {
        let ids: Vec<u32> = candidates.iter().map(|candidate| candidate.skill).collect();
        pobr_build::calc_orchestrator::radius_jewel_membership(&base_build, &data, &ids)
    } else {
        BTreeMap::new()
    };
    for candidate in &mut candidates {
        if let Some(definition) = &mut candidate.definition {
            use std::fmt::Write;
            let _ = write!(definition, "|{:?}", circles.get(&candidate.skill));
        }
    }
    let total = candidates.len();
    if let Some(window) = &req.window {
        // Twins sit next to each other, so each window shares what it can. The order
        // is by definition, then by node: the same for every window of one request.
        candidates.sort_by(|a, b| (&a.definition, a.skill).cmp(&(&b.definition, b.skill)));
        let end = window.offset.saturating_add(window.limit).min(total);
        candidates = candidates
            .drain(window.offset.min(end)..end)
            .collect::<Vec<_>>();
    }
    let mut by_definition: std::collections::HashMap<String, f64> =
        std::collections::HashMap::new();
    let mut entries: Vec<NodePowerEntry> = Vec::new();
    for candidate in candidates {
        let shared = candidate
            .definition
            .as_ref()
            .and_then(|key| by_definition.get(key));
        let delta = match shared {
            Some(&delta) => delta,
            None => {
                let mut variant = base_build.clone();
                variant.tree.allocated_nodes.push(NodeId(candidate.skill));
                let delta =
                    run_session_for_build(&variant, &req.request)?.stat(&req.power_stat) - base;
                if let Some(key) = candidate.definition {
                    by_definition.insert(key, delta);
                }
                delta
            }
        };
        entries.push(NodePowerEntry {
            skill: candidate.skill,
            delta,
            distance: candidate.distance,
        });
    }
    if req.window.is_some() {
        entries.sort_by_key(|entry| entry.skill);
    }

    Ok(serde_json::to_string(&NodePowerResponse {
        base,
        entries,
        total: req.window.is_some().then_some(total),
    })
    .map_err(|e| format!("serialize: {e}"))?)
}

/// Whether trial-allocating a node gives the same result for any two nodes with the
/// same definition, apart from the circles of radius jewels that hold them.
///
/// A node's identity reaches the calculation through the tree around it and the
/// jewels that read it: a radius jewel scales the nodes in its circle (see
/// [`pobr_build::calc_orchestrator::radius_jewel_membership`]), and a conquering or
/// transforming jewel rewrites nodes by their id. Without a jewel of the second kind,
/// a node enters the calculation as its kind, name and lines of text, and the circles
/// that hold it (its id is only the label its modifiers are attributed to).
///
/// The calculation reads the jewel state for the lines it rewrites (`nodes`), the
/// directives it has handled and the nodes it could not resolve; which points a jewel
/// lets the player allocate (`allocation_grants`, and the `rings` that show them) is
/// only about whether a point can be taken, never about what it gives, so a build with a
/// "can be Allocated without being connected" jewel still shares.
fn nodes_are_interchangeable(build: &Build, data: &BuildData) -> bool {
    let state = pobr_build::calc_orchestrator::passive_jewel_state(build, data);
    state.nodes.is_empty() && state.conquered.is_empty() && state.unresolved.is_empty()
}

/// Everything a node's definition says except where it is and what it is called by id.
/// Fields added to the definition later are part of the key until they are excluded here.
fn definition_key(node: &pobr_data::catalog::PassiveNodeDef) -> String {
    let mut shared = node.clone();
    shared.skill = 0;
    shared.id.clear();
    shared.group = None;
    shared.orbit = None;
    shared.orbit_index = None;
    shared.x = None;
    shared.y = None;
    shared.connections.clear();
    format!("{shared:?}")
}

// optimize_variants_json (generic variant evaluation: the compute side of the optimization framework)
//
// Division-of-labor contract: Rust only does the expensive part — each
// variant stacks a set of incremental changes on top of the baseline build
// and does a full recalculation, returning display stat values; scoring /
// constraints / sorting happen on the frontend in
// `web/src/lib/optimize.ts`, so switching the target objective re-sorts
// instantly with zero recalculation. Gems/equipment/passives/arbitrary mod
// text all share this one channel.

/// Appends gems to a skill group (the gem-combination optimization channel).
#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
struct AddGemsInput {
    /// The target skill group (0-based, aligned with the request's socket_groups).
    group_index: usize,
    gems: Vec<GemInput>,
}

/// A single variant: each channel can be stacked arbitrarily; all-empty = recompute the baseline.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(optional_fields))]
struct VariantInput {
    /// An echo label (for display in the frontend's result rows; not consumed by the calculation).
    label: Option<String>,
    add_gems: Option<AddGemsInput>,
    /// Overrides an equipment slot (an empty `text` means unequip that slot).
    #[cfg_attr(test, ts(as = "Option<Vec<SlotItemInput>>", optional))]
    set_items: Vec<SlotItemInput>,
    /// Whole-list replacements use the same validation and socket gating as normal edits.
    jewels: Option<Vec<JewelInput>>,
    flasks: Option<Vec<UtilitySlotInput>>,
    socket_groups: Option<Vec<SocketGroupInput>>,
    /// Additional allocated nodes (connectivity isn't validated — this is a
    /// hypothetical what-if, so pathing is the caller's responsibility).
    #[cfg_attr(test, ts(as = "Option<Vec<u32>>", optional))]
    allocate_nodes: Vec<u32>,
    #[cfg_attr(test, ts(as = "Option<Vec<u32>>", optional))]
    deallocate_nodes: Vec<u32>,
    /// Arbitrary mod text (the catch-all channel: "as long as there's a mod
    /// line, it can be calculated"; Chinese lines are automatically reverse-translated to English).
    #[cfg_attr(test, ts(as = "Option<Vec<String>>", optional))]
    extra_modifiers: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(optional_fields = nullable))]
pub(super) struct OptimizeVariantsRequest {
    /// The full calculation request (baseline; overrides apply as usual).
    request: CalculateBuildRequest,
    /// The display stat ids to collect (display_catalog; an unknown id records 0).
    stats: Vec<String>,
    variants: Vec<VariantInput>,
    /// Defaults to true; the frontend turns this off in later batches when
    /// calling in batches, to skip one baseline calculation.
    include_baseline: Option<bool>,
}

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "VariantStats"))]
struct VariantStatsJson {
    /// The index within the request (lets the frontend map back to a variant's definition).
    index: usize,
    label: Option<String>,
    /// An empty table plus an error when the calculation fails (a single
    /// variant failing doesn't take down the whole batch).
    stats: BTreeMap<String, f64>,
    error: Option<String>,
    #[cfg_attr(test, ts(as = "Option<Vec<String>>", optional))]
    unsupported: Vec<String>,
}

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub(super) struct OptimizeVariantsResponse {
    baseline: Option<BTreeMap<String, f64>>,
    variants: Vec<VariantStatsJson>,
}

/// The cap on variants per call. wasm runs single-threaded and
/// synchronously, so a batch that's too large makes the UI unresponsive —
/// the frontend calls in small batches instead, yielding the main thread between them (with progress and cancellation).
const VARIANT_CAP: usize = 512;

/// Collects a batch of display stat values from a calculation.
fn collect_stats(calculated: &CalculatedBuild, stat_ids: &[String]) -> BTreeMap<String, f64> {
    stat_ids
        .iter()
        .map(|id| (id.clone(), calculated.stat(id)))
        .collect()
}

/// Applies a variant's incremental changes onto copies of the build/orchestration options.
fn apply_variant(
    build: &mut Build,
    opts: &mut DataOrchestratorOptions,
    variant: &VariantInput,
    baseline_request: &CalculateBuildRequest,
    data: &BuildData,
    imported_xml: &mut Option<String>,
) -> Result<(), String> {
    let previously_allocated: std::collections::HashSet<u32> = build
        .tree
        .allocated_nodes
        .iter()
        .map(|node| node.0)
        .collect();
    if !variant.allocate_nodes.is_empty() {
        let mut allocated = previously_allocated.clone();
        for &node in &variant.allocate_nodes {
            if allocated.insert(node) {
                build.tree.allocated_nodes.push(NodeId(node));
            }
        }
    }
    if !variant.deallocate_nodes.is_empty() {
        build
            .tree
            .allocated_nodes
            .retain(|node| !variant.deallocate_nodes.contains(&node.0));
    }
    let final_nodes: Vec<u32> = build
        .tree
        .allocated_nodes
        .iter()
        .map(|node| node.0)
        .collect();
    let final_set: std::collections::HashSet<u32> = final_nodes.iter().copied().collect();
    let socket_changed = variant
        .allocate_nodes
        .iter()
        .chain(&variant.deallocate_nodes)
        .any(|id| {
            previously_allocated.contains(id) != final_set.contains(id)
                && data
                    .passive_nodes_for(build.tree_version.as_deref())
                    .get(id)
                    .is_some_and(|node| {
                        node.kind == pobr_data::catalog::PassiveNodeKind::JewelSocket
                    })
        });
    // Imported active socket jewels lose their socket identity in Build.jewels.
    // Reparse the original XML against the final allocation only when a socket
    // changed; this also retains ItemSet jewels and shared item IDs exactly.
    if socket_changed
        && variant.jewels.is_none()
        && baseline_request.jewels.is_none()
        && !baseline_request.pob_code.trim().is_empty()
    {
        let xml = if let Some(xml) = imported_xml.as_deref() {
            xml
        } else {
            let xml = decode_pob_code(baseline_request.pob_code.trim())
                .map_err(|e| format!("decode: {e}"))?;
            imported_xml.insert(xml)
        };
        let mut rebuilt = parse_build_with_allocated_nodes(xml, &final_nodes)
            .map_err(|e| format!("parse build: {e}"))?;
        let mut final_request = baseline_request.clone();
        final_request.allocated_nodes = Some(final_nodes);
        apply_request_overrides(&mut rebuilt, &final_request, data).map_err(|e| e.into_json())?;
        *build = rebuilt;
    }
    if variant.flasks.is_some() || variant.socket_groups.is_some() {
        let overrides = CalculateBuildRequest {
            flasks: variant.flasks.clone(),
            socket_groups: variant.socket_groups.clone(),
            ..Default::default()
        };
        let issues = apply_request_overrides(build, &overrides, data).map_err(|e| e.into_json())?;
        if let Some(issue) = issues.first() {
            return Err(format!("{}: {}", issue.slot, issue.message));
        }
    }
    if let Some(add) = &variant.add_gems {
        let group_count = build.socket_groups.len();
        let group = build
            .socket_groups
            .get_mut(add.group_index)
            .ok_or_else(|| {
                format!(
                    "group_index {} out of range (build has {group_count} socket groups)",
                    add.group_index
                )
            })?;
        for gem in &add.gems {
            if gem.skill_id.is_empty() {
                continue;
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
                name_spec: None,
                corrupted: gem.corrupted,
                minion: gem.minion.clone(),
                minion_skill: gem.minion_skill,
                ..Default::default()
            });
            if let Some(effect) = data.gem_effects.get(&gem.skill_id) {
                group.gem_ids.push(effect.gem_id.clone());
            }
        }
    }
    for item in &variant.set_items {
        let slot = slot_from_id(&item.slot)?;
        if item.text.trim().is_empty() {
            build.items.remove(&slot);
        } else {
            let text = localize_input_text(&item.text);
            let parsed = parse_pob_xml_item(&text)
                .map_err(|e| format!("parse item in slot {}: {e:?}", item.slot))?;
            build.items.insert(slot, parsed);
        }
    }
    // Socket jewels are gated by the final allocation, not the baseline tree.
    // Reapply the complete list when points change so an existing jewel is
    // activated or deactivated along with its socket.
    let tree_changed = !variant.allocate_nodes.is_empty() || !variant.deallocate_nodes.is_empty();
    let jewels = variant.jewels.as_deref().or(if tree_changed {
        baseline_request.jewels.as_deref()
    } else {
        None
    });
    if let Some(jewels) = jewels {
        let overrides = CalculateBuildRequest {
            jewels: Some(jewels.to_vec()),
            ..Default::default()
        };
        let issues = apply_request_overrides(build, &overrides, data).map_err(|e| e.into_json())?;
        if let Some(issue) = issues.first() {
            return Err(format!("{}: {}", issue.slot, issue.message));
        }
    }
    opts.extra_modifier_texts.extend(
        variant
            .extra_modifiers
            .iter()
            .map(|line| localize_input_text(line)),
    );
    Ok(())
}

/// Generic variant evaluation: the baseline build is decoded/assembled once,
/// and each variant is a clone with incremental changes stacked on top for a
/// full recalculation. An imported build is reparsed only when a variant
/// changes a tree-socket allocation without an explicit jewel list.
pub fn optimize_variants_json(request_json: &str) -> Result<String, String> {
    state::cached_response("optimize_variants", request_json, || {
        optimize_variants_impl(request_json).map_err(super::ApiError::into_json)
    })
}

fn optimize_variants_impl(request_json: &str) -> Result<String, super::ApiError> {
    let req: OptimizeVariantsRequest = serde_json::from_str(request_json)
        .map_err(|e| super::ApiError::bad_request(format!("invalid request json: {e}")))?;
    if req.stats.is_empty() {
        return Err(super::ApiError::bad_request("stats must not be empty"));
    }
    if req.variants.len() > VARIANT_CAP {
        return Err(super::ApiError::bad_request(format!(
            "{} variants exceed cap {VARIANT_CAP}; split into batches",
            req.variants.len()
        )));
    }
    let data = state::build_data().map_err(super::ApiError::not_initialized)?;

    let mut base_build = parse_build_from_request(&req.request)?;
    // Degraded records don't go into this response — the main panel's
    // calculate already reports the same item_errors.
    let _ = apply_request_overrides(&mut base_build, &req.request, &data)?;
    let base_opts = orchestrator_options(&req.request)?;

    let baseline = if req.include_baseline.unwrap_or(true) {
        let calculated = calculate_build(&base_build, &data, &base_opts)
            .map_err(|e| format!("calculate baseline: {e}"))?;
        Some(collect_stats(&calculated, &req.stats))
    } else {
        None
    };

    let mut variants = Vec::with_capacity(req.variants.len());
    let mut imported_xml = None;
    for (index, variant) in req.variants.iter().enumerate() {
        let mut build = base_build.clone();
        let mut opts = base_opts.clone();
        let calculation = apply_variant(
            &mut build,
            &mut opts,
            variant,
            &req.request,
            &data,
            &mut imported_xml,
        )
        .and_then(|()| {
            calculate_build(&build, &data, &opts).map_err(|e| format!("calculate: {e}"))
        });
        variants.push(match calculation {
            Ok(calculated) => VariantStatsJson {
                index,
                label: variant.label.clone(),
                stats: collect_stats(&calculated, &req.stats),
                error: None,
                unsupported: calculated.session.unsupported_modifier_texts().to_vec(),
            },
            Err(error) => VariantStatsJson {
                index,
                label: variant.label.clone(),
                stats: BTreeMap::new(),
                error: Some(error),
                unsupported: Vec::new(),
            },
        });
    }

    Ok(
        serde_json::to_string(&OptimizeVariantsResponse { baseline, variants })
            .map_err(|e| format!("serialize: {e}"))?,
    )
}

// 0.4 attribution_json (source contribution, on a recompute-delta basis)

/// The attribution request: for each source (equipment slot / skill group /
/// flask), does a "recompute after removal", reporting its marginal
/// contribution to the specified display fields (marginal via recompute —
/// reuses the full pipeline, zero new calculation logic). Shaped
/// isomorphically to node_power / optimize_variants: embeds a full
/// calculation request as the baseline.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(optional_fields = nullable))]
pub struct AttributionRequest {
    /// The full calculation request (baseline; overrides apply as usual).
    request: CalculateBuildRequest,
    /// The target display fields for attribution (display_catalog ids); defaults to `TotalDPS`/`Life`/`TotalEHP`.
    #[cfg_attr(test, ts(as = "Option<Vec<String>>", optional))]
    fields: Vec<String>,
}

const DEFAULT_ATTRIBUTION_FIELDS: &[&str] = &["TotalDPS", "Life", "TotalEHP"];

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "AttributionEntry"))]
struct AttributionEntryJson {
    /// The source category: `item` / `socket_group` / `flask` / `limb`.
    #[cfg_attr(test, ts(type = "'item' | 'socket_group' | 'flask' | 'limb'"))]
    kind: &'static str,
    /// The source's stable id (equipment slot id / group index / flask slot
    /// name / limb slot id).
    id: String,
    /// This source's marginal contribution to each field (`baseline - the
    /// value after removal`; positive = a gain).
    deltas: BTreeMap<String, f64>,
}

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub(super) struct AttributionResponse {
    /// The baseline (full build) value for each field.
    baseline: BTreeMap<String, f64>,
    entries: Vec<AttributionEntryJson>,
}

/// The requested display fields, leaving out absent outputs.
fn display_values_map(calculated: &CalculatedBuild, fields: &[String]) -> BTreeMap<String, f64> {
    let all = calculated.display_values();
    fields
        .iter()
        .filter_map(|f| {
            all.iter()
                .find(|v| v.id.as_str() == f.as_str())
                .map(|v| (f.clone(), v.value))
        })
        .collect()
}

/// 0.4: source-contribution attribution (a recompute-delta basis).
///
/// Computation cost = `1 + the number of sources` full orchestration
/// passes; feeds the click-triggered attribution panel, and isn't called on every recalculation.
pub fn attribution_json(request_json: &str) -> Result<String, String> {
    state::cached_response("attribution", request_json, || {
        attribution_impl(request_json).map_err(super::ApiError::into_json)
    })
}

fn attribution_impl(request_json: &str) -> Result<String, super::ApiError> {
    let req: AttributionRequest = serde_json::from_str(request_json)
        .map_err(|e| super::ApiError::bad_request(format!("invalid request json: {e}")))?;
    let fields: Vec<String> = if req.fields.is_empty() {
        DEFAULT_ATTRIBUTION_FIELDS
            .iter()
            .map(|s| s.to_string())
            .collect()
    } else {
        req.fields.clone()
    };
    let calc_req = &req.request;
    let data = state::build_data().map_err(super::ApiError::not_initialized)?;
    let mut build = parse_build_from_request(calc_req)?;
    // Degraded records don't go into this response — the main panel's
    // calculate already reports the same item_errors.
    let _ = apply_request_overrides(&mut build, calc_req, &data)?;

    let baseline = display_values_map(&run_session_for_build(&build, calc_req)?, &fields);

    // The variant list: equipment slots (remove the item) / enabled skill
    // groups (disable them) / flask slots and limbs (remove them). Jewels aren't
    // individually attributed yet (radius jewels are geometrically coupled
    // to tree sockets, skipped for v1).
    let mut variants: Vec<(&'static str, String, Build)> = Vec::new();
    let mut slots: Vec<_> = build.items.keys().copied().collect();
    slots.sort_by_key(|s| s.id());
    for slot in slots {
        let mut v = build.clone();
        v.items.remove(&slot);
        variants.push(("item", slot.id().to_string(), v));
    }
    for (idx, group) in build.socket_groups.iter().enumerate() {
        if !group.enabled {
            continue;
        }
        let mut v = build.clone();
        v.socket_groups[idx].enabled = false;
        variants.push(("socket_group", idx.to_string(), v));
    }
    for (idx, (slot_name, _)) in build.utility_slots.iter().enumerate() {
        let mut v = build.clone();
        v.utility_slots.remove(idx);
        variants.push(("flask", slot_name.clone(), v));
    }
    for slot in build.limbs.keys() {
        let mut v = build.clone();
        v.limbs.remove(slot);
        variants.push(("limb", slot.id().to_string(), v));
    }

    let entries = variants
        .into_iter()
        .map(|(kind, id, variant)| {
            let without = display_values_map(&run_session_for_build(&variant, calc_req)?, &fields);
            let deltas = fields
                .iter()
                .map(|f| {
                    let base = baseline.get(f).copied().unwrap_or(0.0);
                    let removed = without.get(f).copied().unwrap_or(0.0);
                    (f.clone(), base - removed)
                })
                .collect();
            Ok(AttributionEntryJson { kind, id, deltas })
        })
        .collect::<Result<Vec<_>, super::ApiError>>()?;

    let response = AttributionResponse { baseline, entries };
    Ok(serde_json::to_string(&response).map_err(|e| format!("serialize: {e}"))?)
}
