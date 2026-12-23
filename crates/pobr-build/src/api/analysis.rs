//! What-if analysis endpoints: `node_power_json` (the tree node power
//! heatmap), `optimize_variants_json` (generic variant evaluation), and
//! `attribution_json` (source-contribution attribution). All three share
//! the "a what-if = a full orchestration pass" basis: the baseline build is
//! assembled once, and each variant is a clone with incremental changes stacked on top, fully recalculated.
//! Imported tree-socket edits reparse the original XML to preserve socket item identity.

use std::collections::BTreeMap;

use pobr_data::passive_tree::NodeId;
use pobr_rules::ingest::item_text::parse_pob_xml_item;
use serde::{Deserialize, Serialize};

use super::request::{
    CalculateBuildRequest, CalculatedBuild, GemInput, JewelInput, SlotItemInput, SocketGroupInput,
    UtilitySlotInput, apply_legacy_full_dps_enabled, apply_request_overrides_with,
    calculate_build_with_full_dps, has_legacy_full_dps_enabled, orchestrator_options_with,
    parse_build_from_request_with_data, requests_full_dps, sync_inactive_weapon_set_nodes,
};
use super::{ApiError, slot_from_id};
use crate::build::GemSkillRef;
pub use crate::calc_orchestrator::affinity::{
    AffinityStacksOverride, AffinityTagSummary, BuildAffinityTagsResponse,
};
use crate::{Build, BuildData, DataOrchestratorOptions, decode_pob_code};

// node_power_json (the tree node power heatmap: a port of PoB2 CalcsTab:PowerBuilder)

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(optional_fields = nullable))]
pub struct NodePowerRequest {
    /// The full calculation request (baseline).
    pub request: CalculateBuildRequest,
    /// The target display stat id (e.g. `TotalDPS` / `Life` / `TotalEHP`).
    pub power_stat: String,
    /// The max BFS depth from the allocated frontier (PoB2's nodePowerMaxDepth; defaults to 5).
    pub max_depth: Option<u32>,
    /// Explicit single-node probes for the report, at most 16 per request.
    /// The caller obtains legal route cost from the passive planner.
    pub nodes: Option<Vec<u32>>,
    /// Calculates only a slice of the candidates, so a heatmap over thousands of
    /// nodes can be asked for in steps that report progress and can be abandoned.
    /// Absent: every candidate, as before.
    pub window: Option<NodePowerWindow>,
}

/// A slice of the candidate list of one request: stable between requests that
/// differ only in their window.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct NodePowerWindow {
    pub offset: usize,
    pub limit: usize,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct NodePowerEntry {
    /// The node's skill id.
    pub skill: u32,
    /// The target stat's delta after a single-point trial allocation (can be negative).
    pub delta: f64,
    /// The distance from the frontier; 0 for an explicit probe without route discovery.
    pub distance: u32,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct NodePowerResponse {
    /// The baseline stat value.
    pub base: f64,
    pub entries: Vec<NodePowerEntry>,
    /// How many candidates the whole request has; only given for a windowed request.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub total: Option<usize>,
}

/// Passive node power (PoB2 heatmap semantics): runs a BFS from the
/// allocated node set as the frontier, and for every unallocated,
/// stat-carrying node within depth, does a full recalculation with that
/// single node trial-allocated, producing the target stat's delta. Nodes
/// are evaluated individually because radius effects depend on node identity;
/// attribute-choice small nodes (which need a three-way choice) are skipped.
pub fn node_power_json<D>(
    request_json: &str,
    get_data: impl FnOnce() -> Result<D, ApiError>,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<String, ApiError>
where
    D: std::ops::Deref<Target = BuildData>,
{
    let req: NodePowerRequest = serde_json::from_slice(request_json.as_bytes())
        .map_err(|e| ApiError::bad_request(format!("invalid request json: {e}")))?;
    let max_depth = req.max_depth.unwrap_or(5).min(12);
    if req.nodes.as_ref().is_some_and(|nodes| nodes.len() > 16) {
        return Err(ApiError::bad_request(
            "node power accepts at most 16 explicit nodes",
        ));
    }
    let data = get_data()?;

    let mut base_build = parse_build_from_request_with_data(&req.request, &data)?;
    // Degraded records don't go into this response — the main panel's
    // calculate already reports the same item_errors.
    let _ = apply_request_overrides_with(&mut base_build, &req.request, &data, localize)?;
    let base_opts = orchestrator_options_with(&req.request, localize)?;
    let want_full_dps = requests_full_dps([req.power_stat.as_str()]);
    let base_groups = req.request.socket_groups.as_deref();
    let base = calculate_build_with_full_dps(
        &base_build,
        &data,
        &base_opts,
        want_full_dps,
        base_groups,
        None,
    )
    .map_err(|e| format!("calculate: {e}"))?
    .stat(&req.power_stat);

    // Topology: skill id -> node definition plus undirected adjacency.
    let mut by_skill: BTreeMap<u32, &pobr_data::catalog::PassiveNodeDef> = BTreeMap::new();
    let mut adjacency: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for node in data.passive_nodes.values() {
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
    // except where nothing in the build can tell two nodes apart. When Full DPS
    // evaluates an included group bound to an inactive weapon set, exclusive
    // allocations or inactive-set radius jewels can also distinguish twins.
    let evaluates_inactive_full_dps = want_full_dps
        && !base_build.inactive_weapon_set_nodes.is_empty()
        && has_inactive_set_full_dps_group(&base_build, &data, &base_opts, base_groups);
    let interchangeable =
        !evaluates_inactive_full_dps && nodes_are_interchangeable(&base_build, &data);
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
        crate::calc_orchestrator::radius_jewel_membership(&base_build, &data, &ids)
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
        candidates.sort_unstable_by(|a, b| (&a.definition, a.skill).cmp(&(&b.definition, b.skill)));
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
                if want_full_dps {
                    sync_inactive_weapon_set_nodes(
                        &mut variant,
                        req.request.weapon_swap.as_ref(),
                        &[candidate.skill],
                        &[],
                    );
                }
                let delta = calculate_build_with_full_dps(
                    &variant,
                    &data,
                    &base_opts,
                    want_full_dps,
                    base_groups,
                    None,
                )
                .map_err(|e| format!("calculate: {e}"))?
                .stat(&req.power_stat)
                    - base;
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
        entries.sort_unstable_by_key(|entry| entry.skill);
    }

    Ok(serde_json::to_string(&NodePowerResponse {
        base,
        entries,
        total: req.window.is_some().then_some(total),
    })
    .map_err(|e| format!("serialize: {e}"))?)
}

/// Whether Full DPS evaluation will inspect any inactive weapon set
/// (`target != prepared.weapon_set`), evaluated against the prepared build view
/// so item-bound groups and `Third -> First` fallback are already resolved.
/// Checks both the current unlock state and `third_unlocked = true` so a group
/// bound to Weapon Set 3 stays conservative even when a trial passive unlocks
/// the third weapon set.
pub(crate) fn has_inactive_set_full_dps_group(
    build: &Build,
    data: &BuildData,
    opts: &DataOrchestratorOptions,
    socket_groups: Option<&[SocketGroupInput]>,
) -> bool {
    let mut legacy_build;
    let source = if has_legacy_full_dps_enabled(socket_groups) {
        legacy_build = build.clone();
        apply_legacy_full_dps_enabled(&mut legacy_build, socket_groups, None);
        &legacy_build
    } else {
        build
    };
    let prepared = crate::calc_orchestrator::prepared_build_view(source, data, opts);
    if prepared.weapon_set != build.weapon_set {
        return true;
    }
    let third_unlocked = crate::calc_orchestrator::additional_weapon_set_unlocked(&prepared, data);
    let touches_inactive = |groups: &[crate::SocketGroup], active: crate::WeaponSet| {
        groups.iter().any(|group| {
            group.enabled
                && group.include_in_full_dps
                && [third_unlocked, true].into_iter().any(|unlocked| {
                    crate::calc_orchestrator::effective_group_weapon_set(group, active, unlocked)
                        .is_some_and(|target| target != active)
                })
        })
    };
    touches_inactive(&source.socket_groups, source.weapon_set)
        || touches_inactive(&prepared.socket_groups, prepared.weapon_set)
}

/// Whether trial-allocating a node gives the same result for any two nodes with the
/// same definition, apart from the circles of radius jewels that hold them.
fn nodes_are_interchangeable(build: &Build, data: &BuildData) -> bool {
    let state = crate::calc_orchestrator::passive_jewel_state(build, data);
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

/// Appends gems to a skill group (the gem-combination optimization channel).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct AddGemsInput {
    /// The target skill group (0-based, aligned with the request's socket_groups).
    pub group_index: usize,
    pub gems: Vec<GemInput>,
}

/// A single variant: each channel can be stacked arbitrarily; all-empty = recompute the baseline.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(optional_fields))]
pub struct VariantInput {
    /// An echo label (for display in the frontend's result rows; not consumed by the calculation).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub add_gems: Option<AddGemsInput>,
    /// Overrides an equipment slot (an empty `text` means unequip that slot).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<Vec<SlotItemInput>>", optional))]
    pub set_items: Vec<SlotItemInput>,
    /// Whole-list replacements use the same validation and socket gating as normal edits.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub jewels: Option<Vec<JewelInput>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flasks: Option<Vec<UtilitySlotInput>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub socket_groups: Option<Vec<SocketGroupInput>>,
    /// Additional allocated nodes (connectivity isn't validated — this is a
    /// hypothetical what-if, so pathing is the caller's responsibility).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<Vec<u32>>", optional))]
    pub allocate_nodes: Vec<u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<Vec<u32>>", optional))]
    pub deallocate_nodes: Vec<u32>,
    /// Arbitrary mod text (the catch-all channel: "as long as there's a mod
    /// line, it can be calculated"; Chinese lines are automatically reverse-translated to English).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<Vec<String>>", optional))]
    pub extra_modifiers: Vec<String>,
    /// Optional stack-count override for `Pale Sovereign's Demand` Affinity jewels
    /// (e.g. `"max"` to preview full-stack potential regardless of current gear tags).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub affinity_stacks: Option<AffinityStacksOverride>,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(optional_fields = nullable))]
pub struct OptimizeVariantsRequest {
    /// The full calculation request (baseline; overrides apply as usual).
    pub request: CalculateBuildRequest,
    /// The display stat ids to collect (display_catalog; an unknown id records 0).
    pub stats: Vec<String>,
    pub variants: Vec<VariantInput>,
    /// Defaults to true; the frontend turns this off in later batches when
    /// calling in batches, to skip one baseline calculation.
    pub include_baseline: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "VariantStats"))]
pub struct VariantStatsJson {
    /// The index within the request (lets the frontend map back to a variant's definition).
    pub index: usize,
    pub label: Option<String>,
    /// An empty table plus an error when the calculation fails (a single
    /// variant failing doesn't take down the whole batch).
    pub stats: BTreeMap<String, f64>,
    pub error: Option<String>,
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<Vec<String>>", optional))]
    pub unsupported: Vec<String>,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct OptimizeVariantsResponse {
    pub baseline: Option<BTreeMap<String, f64>>,
    pub variants: Vec<VariantStatsJson>,
}

/// The cap on variants per call.
pub const VARIANT_CAP: usize = 512;

/// Collects a batch of display stat values from a calculation.
fn collect_stats(calculated: &CalculatedBuild, stat_ids: &[String]) -> BTreeMap<String, f64> {
    stat_ids
        .iter()
        .map(|id| (id.clone(), calculated.stat(id)))
        .collect()
}

/// Applies a variant's incremental changes onto copies of the build/orchestration options.
pub fn apply_variant(
    build: &mut Build,
    opts: &mut DataOrchestratorOptions,
    variant: &VariantInput,
    baseline_request: &CalculateBuildRequest,
    data: &BuildData,
    imported_xml: &mut Option<String>,
    localize: impl Fn(&str) -> String + Copy,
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
                && data.passive_nodes.get(id).is_some_and(|node| {
                    node.kind == pobr_data::catalog::PassiveNodeKind::JewelSocket
                })
        });
    let actually_added: Vec<u32> = final_nodes
        .iter()
        .copied()
        .filter(|id| !previously_allocated.contains(id))
        .collect();
    let actually_removed: Vec<u32> = previously_allocated
        .iter()
        .copied()
        .filter(|id| !final_set.contains(id))
        .collect();
    let allocation_changed = !actually_added.is_empty() || !actually_removed.is_empty();
    // Imported active socket jewels lose their socket identity in Build.jewels.
    // Reparse the original XML against the final allocation only when a socket
    // changed; this also retains ItemSet jewels and shared item IDs exactly.
    let rebuilt_from_xml = socket_changed
        && variant.jewels.is_none()
        && baseline_request.jewels.is_none()
        && !baseline_request.pob_code.trim().is_empty();
    if rebuilt_from_xml {
        let xml = if let Some(xml) = imported_xml.as_deref() {
            xml
        } else {
            let xml = decode_pob_code(baseline_request.pob_code.trim())
                .map_err(|e| format!("decode: {e}"))?;
            imported_xml.insert(xml)
        };
        let mut rebuilt = crate::xml_build::import_build_with_classes(
            xml,
            Some(&final_nodes),
            &data.passive_classes,
        )
        .map_err(|e| format!("parse build: {e}"))?
        .build;
        let mut final_request = baseline_request.clone();
        final_request.allocated_nodes = Some(final_nodes);
        apply_request_overrides_with(&mut rebuilt, &final_request, data, localize)
            .map_err(ApiError::into_json)?;
        // Without an explicit `weapon_swap` override, `import_build_with_classes`
        // copies `final_nodes` into every inactive set; preserve the imported
        // inactive weapon-set allocations and apply only the net delta.
        if baseline_request.weapon_swap.is_none() && !build.inactive_weapon_set_nodes.is_empty() {
            rebuilt.inactive_weapon_set_nodes =
                std::mem::take(&mut build.inactive_weapon_set_nodes);
            if allocation_changed {
                sync_inactive_weapon_set_nodes(
                    &mut rebuilt,
                    None,
                    &actually_added,
                    &actually_removed,
                );
            }
        }
        *build = rebuilt;
    } else if allocation_changed {
        sync_inactive_weapon_set_nodes(
            build,
            baseline_request.weapon_swap.as_ref(),
            &actually_added,
            &actually_removed,
        );
    }
    if variant.flasks.is_some() || variant.socket_groups.is_some() {
        let overrides = CalculateBuildRequest {
            flasks: variant.flasks.clone(),
            socket_groups: variant.socket_groups.clone(),
            ..Default::default()
        };
        let issues = apply_request_overrides_with(build, &overrides, data, localize)
            .map_err(ApiError::into_json)?;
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
                stat_set_indexes: gem.stat_set_indexes.clone(),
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
        if let Ok(squire_slot) = super::squire_slot_from_id(&item.slot) {
            if item.text.trim().is_empty() {
                build.squire_items.remove(&squire_slot);
            } else {
                let text = localize(&item.text);
                let parsed = parse_pob_xml_item(&text)
                    .map_err(|e| format!("parse item in slot {}: {e:?}", item.slot))?;
                build.squire_items.insert(squire_slot, parsed);
            }
            continue;
        }
        let slot = slot_from_id(&item.slot)?;
        if item.text.trim().is_empty() {
            build.items.remove(&slot);
        } else {
            let text = localize(&item.text);
            let parsed = parse_pob_xml_item(&text)
                .map_err(|e| format!("parse item in slot {}: {e:?}", item.slot))?;
            build.items.insert(slot, parsed);
        }
    }
    // Socket jewels are gated by the final socket allocation, not non-socket passives.
    // Reapply the complete list only when a jewel socket's allocation changed.
    let jewels = variant.jewels.as_deref().or(if socket_changed {
        baseline_request.jewels.as_deref()
    } else {
        None
    });
    if let Some(jewels) = jewels {
        let overrides = CalculateBuildRequest {
            jewels: Some(jewels.to_vec()),
            ..Default::default()
        };
        let issues = apply_request_overrides_with(build, &overrides, data, localize)
            .map_err(ApiError::into_json)?;
        if let Some(issue) = issues.first() {
            return Err(format!("{}: {}", issue.slot, issue.message));
        }
    }
    if let Some(stacks) = &variant.affinity_stacks {
        opts.affinity_stacks = stacks.clone();
    }
    opts.extra_modifier_texts
        .extend(variant.extra_modifiers.iter().map(|line| localize(line)));
    Ok(())
}

/// Generic variant evaluation: the baseline build is decoded/assembled once,
/// and each variant is a clone with incremental changes stacked on top for a
/// full recalculation. An imported build is reparsed only when a variant
/// changes a tree-socket allocation without an explicit jewel list.
pub fn optimize_variants_json<D>(
    request_json: &str,
    get_data: impl FnOnce() -> Result<D, ApiError>,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<String, ApiError>
where
    D: std::ops::Deref<Target = BuildData>,
{
    let req: OptimizeVariantsRequest = serde_json::from_slice(request_json.as_bytes())
        .map_err(|e| ApiError::bad_request(format!("invalid request json: {e}")))?;
    if req.stats.is_empty() {
        return Err(ApiError::bad_request("stats must not be empty"));
    }
    if req.variants.len() > VARIANT_CAP {
        return Err(ApiError::bad_request(format!(
            "{} variants exceed cap {VARIANT_CAP}; split into batches",
            req.variants.len()
        )));
    }
    let data = get_data()?;

    let mut base_build = parse_build_from_request_with_data(&req.request, &data)?;
    // Degraded records don't go into this response — the main panel's
    // calculate already reports the same item_errors.
    let _ = apply_request_overrides_with(&mut base_build, &req.request, &data, localize)?;
    let base_opts = orchestrator_options_with(&req.request, localize)?;
    let want_full_dps = requests_full_dps(req.stats.iter().map(String::as_str));

    let calculate_baseline = || {
        calculate_build_with_full_dps(
            &base_build,
            &data,
            &base_opts,
            want_full_dps,
            req.request.socket_groups.as_deref(),
            None,
        )
    };
    let mut baseline_errors = None;
    let baseline = if req.include_baseline.unwrap_or(true) {
        let calculated = calculate_baseline().map_err(|e| format!("calculate baseline: {e}"))?;
        baseline_errors = Some(calculated.full_dps_errors().collect::<Vec<_>>());
        Some(collect_stats(&calculated, &req.stats))
    } else {
        None
    };

    let mut variants = Vec::with_capacity(req.variants.len());
    let mut imported_xml = None;
    for (index, variant) in req.variants.iter().enumerate() {
        let mut build = base_build.clone();
        let mut opts = base_opts.clone();
        let variant_groups = variant
            .socket_groups
            .as_deref()
            .or(req.request.socket_groups.as_deref());
        let calculation = apply_variant(
            &mut build,
            &mut opts,
            variant,
            &req.request,
            &data,
            &mut imported_xml,
            localize,
        )
        .and_then(|()| {
            calculate_build_with_full_dps(&build, &data, &opts, want_full_dps, variant_groups, None)
                .map_err(|e| format!("calculate: {e}"))
        });
        variants.push(match calculation {
            Ok(calculated) => {
                // A hidden baseline is needed only to identify pre-existing failures.
                // If it cannot be calculated, keep the error local to the variant.
                if baseline_errors.is_none() && calculated.full_dps_errors().next().is_some() {
                    baseline_errors = Some(
                        calculate_baseline()
                            .map(|base| base.full_dps_errors().collect())
                            .unwrap_or_default(),
                    );
                }
                let error =
                    calculated.new_full_dps_error(baseline_errors.as_deref().unwrap_or_default());
                VariantStatsJson {
                    index,
                    label: variant.label.clone(),
                    stats: if error.is_some() {
                        BTreeMap::new()
                    } else {
                        collect_stats(&calculated, &req.stats)
                    },
                    error,
                    unsupported: calculated.variant_unsupported(),
                }
            }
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

/// Evaluates how many equipped items currently carry each Affinity modifier tag
/// (and which sockets already hold an Affinity jewel) on the prepared build view.
pub fn build_affinity_tags_json<D>(
    request_json: &str,
    get_data: impl FnOnce() -> Result<D, ApiError>,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<String, ApiError>
where
    D: std::ops::Deref<Target = BuildData>,
{
    let req: CalculateBuildRequest = serde_json::from_slice(request_json.as_bytes())
        .map_err(|e| ApiError::bad_request(format!("invalid request json: {e}")))?;
    let data = get_data()?;
    let mut build = parse_build_from_request_with_data(&req, &data)?;
    let _ = apply_request_overrides_with(&mut build, &req, &data, localize)?;
    let opts = orchestrator_options_with(&req, localize)?;
    let prepared = crate::calc_orchestrator::prepared_build_view(&build, &data, &opts);
    let summary =
        crate::calc_orchestrator::affinity::evaluate_build_affinity_tags(&prepared, &data);
    serde_json::to_string(&summary).map_err(|e| ApiError::from(format!("serialize: {e}")))
}

// 0.4 attribution_json (source contribution, on a recompute-delta basis)

/// The attribution request: for each source (equipment slot / skill group /
/// flask), does a "recompute after removal", reporting its marginal
/// contribution to the specified display fields.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(optional_fields = nullable))]
pub struct AttributionRequest {
    /// The full calculation request (baseline; overrides apply as usual).
    pub request: CalculateBuildRequest,
    /// The target display fields for attribution (display_catalog ids); defaults to `TotalDPS`/`Life`/`TotalEHP`.
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<Vec<String>>", optional))]
    pub fields: Vec<String>,
}

const DEFAULT_ATTRIBUTION_FIELDS: &[&str] = &["TotalDPS", "Life", "TotalEHP"];

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "AttributionEntry"))]
pub struct AttributionEntryJson {
    /// The source category: `item` / `socket_group` / `flask` / `limb`.
    #[cfg_attr(
        feature = "ts-rs",
        ts(type = "'item' | 'socket_group' | 'flask' | 'limb'")
    )]
    pub kind: &'static str,
    /// The source's stable id (equipment slot id / group index / flask slot
    /// name / limb slot id).
    pub id: String,
    /// This source's marginal contribution to each field (`baseline - the
    /// value after removal`; positive = a gain).
    pub deltas: BTreeMap<String, f64>,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct AttributionResponse {
    /// The baseline (full build) value for each field.
    pub baseline: BTreeMap<String, f64>,
    pub entries: Vec<AttributionEntryJson>,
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

/// Source-contribution attribution (recompute-delta basis).
pub fn attribution_json<D>(
    request_json: &str,
    get_data: impl FnOnce() -> Result<D, ApiError>,
    localize: impl Fn(&str) -> String + Copy,
) -> Result<String, ApiError>
where
    D: std::ops::Deref<Target = BuildData>,
{
    let req: AttributionRequest = serde_json::from_slice(request_json.as_bytes())
        .map_err(|e| ApiError::bad_request(format!("invalid request json: {e}")))?;
    let fields: Vec<String> = if req.fields.is_empty() {
        DEFAULT_ATTRIBUTION_FIELDS
            .iter()
            .map(|s| s.to_string())
            .collect()
    } else {
        req.fields.clone()
    };
    let calc_req = &req.request;
    let data = get_data()?;
    let mut build = parse_build_from_request_with_data(calc_req, &data)?;
    // Degraded records don't go into this response — the main panel's
    // calculate already reports the same item_errors.
    let _ = apply_request_overrides_with(&mut build, calc_req, &data, localize)?;

    let base_opts = orchestrator_options_with(calc_req, localize)?;
    let want_full_dps = requests_full_dps(fields.iter().map(String::as_str));
    let base_groups = calc_req.socket_groups.as_deref();
    let baseline = display_values_map(
        &calculate_build_with_full_dps(&build, &data, &base_opts, want_full_dps, base_groups, None)
            .map_err(|e| format!("calculate: {e}"))?,
        &fields,
    );

    // The variant list: equipment slots (remove the item) / enabled skill
    // groups (disable them) / flask slots and limbs (remove them). Jewels aren't
    // individually attributed yet (radius jewels are geometrically coupled
    // to tree sockets, skipped for v1).
    let mut variants: Vec<(&'static str, String, Build, Option<usize>)> = Vec::new();
    let mut slots: Vec<_> = build.items.keys().copied().collect();
    slots.sort_unstable_by_key(|s| s.id());
    for slot in slots {
        let mut v = build.clone();
        v.items.remove(&slot);
        variants.push(("item", slot.id().to_string(), v, None));
    }
    for (idx, group) in build.socket_groups.iter().enumerate() {
        let legacy_full_dps = want_full_dps
            && base_groups
                .and_then(|gs| gs.get(idx))
                .and_then(|g| g.full_dps_enabled)
                .unwrap_or(false);
        if !group.enabled && !legacy_full_dps {
            continue;
        }
        let mut v = build.clone();
        v.socket_groups[idx].enabled = false;
        variants.push(("socket_group", idx.to_string(), v, Some(idx)));
    }
    for (idx, (slot_name, _)) in build.utility_slots.iter().enumerate() {
        let mut v = build.clone();
        v.utility_slots.remove(idx);
        variants.push(("flask", slot_name.clone(), v, None));
    }
    for slot in build.limbs.keys() {
        let mut v = build.clone();
        v.limbs.remove(slot);
        variants.push(("limb", slot.id().to_string(), v, None));
    }
    for slot in build.squire_items.keys() {
        let mut v = build.clone();
        v.squire_items.remove(slot);
        variants.push(("item", slot.id().to_string(), v, None));
    }

    let entries = variants
        .into_iter()
        .map(|(kind, id, variant, disabled_group)| {
            let without = display_values_map(
                &calculate_build_with_full_dps(
                    &variant,
                    &data,
                    &base_opts,
                    want_full_dps,
                    base_groups,
                    disabled_group,
                )
                .map_err(|e| format!("calculate: {e}"))?,
                &fields,
            );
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
        .collect::<Result<Vec<_>, ApiError>>()?;

    let response = AttributionResponse { baseline, entries };
    Ok(serde_json::to_string(&response).map_err(|e| format!("serialize: {e}"))?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::request::CharacterOverride;

    #[test]
    fn node_power_twin_dedup_stays_enabled_for_xml_builds_without_inactive_set_full_dps() {
        let data = BuildData::empty();
        let opts = DataOrchestratorOptions::default();
        let xml = r#"<PathOfBuilding2>
            <Build level="90" className="Witch"/>
            <Tree activeSpec="1"><Spec nodes="54447" treeVersion="1_0"/></Tree>
        </PathOfBuilding2>"#;
        let code = crate::encode_pob_code(xml).unwrap();
        let make_req = |groups: Vec<SocketGroupInput>| CalculateBuildRequest {
            pob_code: code.clone(),
            character: Some(CharacterOverride {
                class_name: Some("Witch".into()),
                level: Some(90),
                ..Default::default()
            }),
            socket_groups: Some(groups),
            ..Default::default()
        };

        let build_from = |req: &CalculateBuildRequest| {
            let mut build = parse_build_from_request_with_data(req, &data).unwrap();
            apply_request_overrides_with(&mut build, req, &data, str::to_owned).unwrap();
            build
        };

        // 1. Imported XML populates `inactive_weapon_set_nodes`, but an active-set
        // FullDPS group (or a non-FullDPS / disabled Set 2 group) keeps twin dedup on.
        let active_only = make_req(vec![
            SocketGroupInput {
                enabled: true,
                weapon_set: Some(1),
                include_in_full_dps: true,
                ..Default::default()
            },
            SocketGroupInput {
                enabled: true,
                weapon_set: Some(2),
                include_in_full_dps: false,
                ..Default::default()
            },
            SocketGroupInput {
                enabled: false,
                weapon_set: Some(2),
                include_in_full_dps: true,
                ..Default::default()
            },
        ]);
        let build = build_from(&active_only);
        assert!(!build.inactive_weapon_set_nodes.is_empty());
        assert!(
            !has_inactive_set_full_dps_group(
                &build,
                &data,
                &opts,
                active_only.socket_groups.as_deref()
            ),
            "common XML build without an inactive-set FullDPS group must keep twin dedup enabled"
        );
        assert!(nodes_are_interchangeable(&build, &data));

        // 2. An enabled included group on Set 2 disables twin dedup.
        let set2 = make_req(vec![SocketGroupInput {
            enabled: true,
            weapon_set: Some(2),
            include_in_full_dps: true,
            ..Default::default()
        }]);
        let build = build_from(&set2);
        assert!(has_inactive_set_full_dps_group(
            &build,
            &data,
            &opts,
            set2.socket_groups.as_deref()
        ));

        // 3. A legacy `full_dps_enabled: true` group masked off on Set 2 disables twin dedup.
        let legacy_set2 = make_req(vec![SocketGroupInput {
            enabled: false,
            full_dps_enabled: Some(true),
            weapon_set: Some(2),
            include_in_full_dps: true,
            ..Default::default()
        }]);
        let build = build_from(&legacy_set2);
        assert!(has_inactive_set_full_dps_group(
            &build,
            &data,
            &opts,
            legacy_set2.socket_groups.as_deref()
        ));

        // 4. An included group on Set 3 conservatively disables twin dedup even before
        // the third-set keystone is allocated.
        let set3 = make_req(vec![SocketGroupInput {
            enabled: true,
            weapon_set: Some(3),
            include_in_full_dps: true,
            ..Default::default()
        }]);
        let build = build_from(&set3);
        assert!(has_inactive_set_full_dps_group(
            &build,
            &data,
            &opts,
            set3.socket_groups.as_deref()
        ));
    }
}
