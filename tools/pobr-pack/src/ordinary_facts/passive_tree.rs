//! Pure-facts passive tree projection (`base/passive_tree.json` and `base/passive_tree_meta.json`).
//!
//! Projects the Default passive graph, node text, class/ascendancy overrides, unlock
//! constraints, variant choice effects, planar geometry, and unconditional single-stat
//! `native_stats` directly from verified game `facts`, the passive-tree CSD bundle,
//! the passive-tree table supplement, and the target patch official-tree reference,
//! with zero `compat_seed` dependency.

mod ascendancy;
mod nonstat;
mod policy;
pub(super) mod render;
mod source;
mod unlock;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
#[cfg(test)]
use std::path::PathBuf;

use pobr_data::catalog::{
    PassiveNodeDef, PassiveNodeKind, PassiveNodeVariant, PassiveTreeMeta, PassiveVariantEffect,
};
use pobr_data::native_stat::{NativePassiveContext, NativePassiveStats};
use serde_json::{Value, json};

use super::coverage::Coverage;
use super::stat_set_codec::read_json;
use crate::facts::reader::{self, VerifiedFacts};
use crate::raw_source::sha256_hex;
use render::Renderer;

pub(super) const TABLES: [&str; 4] = [
    "PassiveSkills",
    "Stats",
    "Characters",
    "ClassPassiveSkillOverrides",
];

pub(super) const REFRESH_TABLES: [&str; 5] = [
    "PassiveSkills",
    "Stats",
    "Characters",
    "ClassPassiveSkillOverrides",
    "PassiveSkillTrees",
];

#[cfg(test)]
#[derive(Debug, Clone)]
pub(crate) struct RefreshArgs {
    pub reference: PathBuf,
    pub descriptions: PathBuf,
}

#[expect(
    dead_code,
    reason = "sidecar provenance retained from adapter converter"
)]
pub(super) struct Converted {
    pub base: BTreeMap<String, Vec<u8>>,
    pub policy_bytes: Vec<u8>,
    pub receipt: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TextOwner {
    TargetCsd,
    TargetCsdAndClientStrings,
    OfficialReference,
}

impl TextOwner {
    fn as_str(self) -> &'static str {
        match self {
            Self::TargetCsd => "target-csd",
            Self::TargetCsdAndClientStrings => "target-csd-and-client-strings",
            Self::OfficialReference => "official-reference",
        }
    }
}

pub(super) fn validate_policy_doc(doc: Value) -> Result<(), String> {
    let policy: policy::Policy =
        serde_json::from_value(doc).map_err(|e| format!("passive-tree policy: {e}"))?;
    policy.validate()
}

#[cfg(test)]
pub(super) fn convert(
    input: &VerifiedFacts,
    policy_path: &Path,
    refresh: &RefreshArgs,
    supplement: &reader::selected::Input,
    coverage: &mut Coverage,
) -> Result<Converted, String> {
    let descriptions = super::stat_descriptions::load_descriptions(input, &refresh.descriptions)?;
    convert_with_descriptions(
        input,
        policy_path,
        &refresh.reference,
        &descriptions,
        supplement,
        coverage,
    )
}

pub(super) fn convert_with_descriptions(
    input: &VerifiedFacts,
    policy_path: &Path,
    reference_path: &Path,
    descriptions: &super::VerifiedDescriptions,
    supplement: &reader::selected::Input,
    coverage: &mut Coverage,
) -> Result<Converted, String> {
    let pinned_policy = read_json(policy_path, "passive-tree policy")?;
    let policy: policy::Policy = serde_json::from_value(pinned_policy.document)
        .map_err(|e| format!("passive-tree policy: {e}"))?;
    policy.validate()?;

    let facts = source::Facts::read_with_coverage(input, &policy, coverage)?;
    for field in [
        "IsKeystone",
        "IsNotable",
        "IsJewelSocket",
        "IsAscendancyStartingNode",
        "IsJustIcon",
        "IsAnointmentOnly",
    ] {
        source::column(input, "PassiveSkills", field, "bool", false, None)?;
    }

    let ascendancy = ascendancy::Source::read(input, &facts, supplement)?;
    let nonstat = nonstat::Source::read(input, supplement)?;
    unlock::validate(input)?;

    if descriptions.csd_document()["format"] != "repoe-native-description-branches/v1" {
        return Err("passive-tree description format mismatch".into());
    }
    let renderer = Renderer::new(descriptions.csd_document())?;
    let reference = read_json(reference_path, "official passive tree reference")?;
    if reference.document["tree"] != "Default" {
        return Err("official passive tree reference is not Default tree".into());
    }
    let ref_nodes = reference
        .document
        .get("nodes")
        .and_then(Value::as_object)
        .ok_or("official passive tree reference missing nodes object")?;
    let variant_effect_to_parent = build_variant_effect_parents(ref_nodes)?;

    let metadata = ascendancy.build_metadata(&facts)?;
    let (_graph, instances) = reader::tree(input)?;

    // Build class override lookup indexed by base PassiveSkills row.
    let mut class_overrides_by_base: BTreeMap<usize, Vec<(&str, usize)>> = BTreeMap::new();
    for rel in &facts.class_overrides {
        class_overrides_by_base
            .entry(rel.base_row)
            .or_default()
            .push((rel.character_name.as_str(), rel.target_row));
    }

    // Partition PSG default-graph instances into emitted vs natively excluded placeholders.
    let mut emitted_instances = Vec::new();
    let mut excluded_counts = BTreeMap::<&str, usize>::new();
    for instance in &instances {
        let skill = u32::try_from(instance.graph_id)
            .map_err(|_| format!("passive graph_id {} out of u32 range", instance.graph_id))?;
        let row = instance.definition.row;
        let raw = facts.tables.row("PassiveSkills", row)?;
        if raw["Id"].as_str() != Some(instance.definition.id.as_str()) {
            return Err(format!(
                "PSG definition mismatch for skill {skill}: {} != {}",
                instance.definition.id, raw["Id"]
            ));
        }
        if source::graph_id(raw)? != skill {
            return Err(format!(
                "PSG graph_id mismatch for {}: {skill}",
                instance.definition.id
            ));
        }
        if let Some(asc_val) = raw.get("Ascendancy").filter(|v| !v.is_null()) {
            let asc_row = source::physical_index(asc_val)?;
            if ascendancy.excluded_rows.contains(&asc_row) {
                *excluded_counts.entry("excluded-ascendancy").or_default() += 1;
                continue;
            }
        }
        let name = raw["Name"]
            .as_str()
            .ok_or_else(|| format!("PassiveSkills/{row}: missing Name"))?;
        if ascendancy::is_placeholder_name(name) {
            *excluded_counts.entry("placeholder-name").or_default() += 1;
            continue;
        }
        let anointment_only = bool_field(raw, "IsAnointmentOnly")?;
        if !anointment_only && !ref_nodes.contains_key(&skill.to_string()) {
            *excluded_counts
                .entry("absent-from-official-tree")
                .or_default() += 1;
            continue;
        }
        emitted_instances.push((skill, instance));
    }
    emitted_instances.sort_by_key(|(skill, _)| *skill);
    let emitted_skills: BTreeSet<u32> = emitted_instances.iter().map(|(s, _)| *s).collect();

    let patch = input.manifest["source_identity"]["game_patch"]
        .as_str()
        .ok_or("missing game patch")?;
    let tree_version = crate::pack::pipeline::tree_version_for_patch(patch).map(str::to_owned);

    let mut nodes = Vec::with_capacity(emitted_instances.len());
    let mut owner_counts = BTreeMap::<&str, usize>::new();
    let mut fallback_nodes = Vec::new();
    let mut fallback_overrides = Vec::new();
    let mut native_count = 0usize;
    let mut armour_count = 0usize;
    let mut variant_count = 0usize;
    let mut variant_effect_nodes = 0usize;

    for (skill, instance) in emitted_instances {
        let row = instance.definition.row;
        let raw = facts.tables.row("PassiveSkills", row)?;
        let id = instance.definition.id.clone();
        let name = raw["Name"]
            .as_str()
            .ok_or_else(|| format!("PassiveSkills/{row}: missing Name"))?
            .to_owned();
        let kind = classify_kind(raw)?;
        let anointment_only = bool_field(raw, "IsAnointmentOnly")?;
        let native_stat_vec = facts.stats(input, row)?;
        let stat_pairs: Vec<(String, i64)> = native_stat_vec
            .iter()
            .map(|s| (s.id.clone(), s.value))
            .collect();
        let apply_to_armour = stat_pairs
            .iter()
            .any(|(stat_id, _)| stat_id == &policy.apply_to_armour_stat);
        if apply_to_armour {
            armour_count += 1;
        }

        let ascendancy_id = if raw["Ascendancy"].is_null() {
            None
        } else {
            let asc_row = source::physical_index(&raw["Ascendancy"])?;
            let entry = ascendancy.entries.get(&asc_row).ok_or_else(|| {
                format!("node {skill} ({id}): targets unavailable ascendancy row {asc_row}")
            })?;
            Some(entry.id.clone())
        };

        let mut unlock_constraint = unlock::project(&facts, &ascendancy, row)?;
        if let Some(ref mut constraint) = unlock_constraint {
            constraint.nodes = remap_unlock_nodes(&constraint.nodes, &variant_effect_to_parent);
        }

        let (stats, text_owner, fallback_reason) = render_text(
            raw,
            skill,
            &id,
            &stat_pairs,
            &renderer,
            &nonstat,
            &reference.document,
            false,
        )?;
        *owner_counts.entry(text_owner.as_str()).or_default() += 1;
        if let Some(reason) = fallback_reason {
            fallback_nodes.push(json!({"skill": skill, "id": id, "reason": reason}));
        }

        let (x, y) = if anointment_only {
            (None, None)
        } else {
            let (px, py) = reference_coords(&reference.document, skill, &id)?;
            (Some(px), Some(py))
        };

        let connections: Vec<u32> = instance
            .connections
            .iter()
            .filter_map(|&target| u32::try_from(target).ok())
            .filter(|target| emitted_skills.contains(target))
            .collect();

        // Project class + ascendancy overrides.
        let mut variants = Vec::new();
        let mut seen_selectors = BTreeSet::new();
        let mut override_targets: Vec<(&str, usize)> = Vec::new();
        if let Some(list) = class_overrides_by_base.get(&row) {
            override_targets.extend(list.iter().copied());
        }
        if let Some(list) = ascendancy.links.get(&id) {
            for link in list {
                override_targets.push((link.selector.as_str(), link.target));
            }
        }
        for (selector, target_row) in override_targets {
            if !seen_selectors.insert(selector) {
                return Err(format!(
                    "node {skill} ({id}): duplicate override selector {selector:?}"
                ));
            }
            let target_raw = facts.tables.row("PassiveSkills", target_row)?;
            unlock::validate_variant(target_raw)?;
            let target_skill = source::graph_id(target_raw)?;
            let target_id = target_raw["Id"]
                .as_str()
                .ok_or("variant PassiveSkills row missing Id")?;
            let target_name = target_raw["Name"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let target_stats: Vec<(String, i64)> = facts
                .stats(input, target_row)?
                .into_iter()
                .map(|s| (s.id, s.value))
                .collect();
            let (v_stats, _v_owner, v_fallback) = render_text(
                target_raw,
                target_skill,
                target_id,
                &target_stats,
                &renderer,
                &nonstat,
                &reference.document,
                true,
            )?;
            if let Some(reason) = v_fallback {
                fallback_overrides.push(json!({
                    "base_skill": skill,
                    "class": selector,
                    "variant_skill": target_skill,
                    "variant_id": target_id,
                    "reason": reason,
                }));
            }
            variants.push(PassiveNodeVariant {
                class: selector.to_owned(),
                variant_skill: Some(target_skill),
                name: target_name,
                stats: v_stats,
            });
        }
        variants.sort_by(|a, b| a.class.cmp(&b.class));
        variant_count += variants.len();

        let variant_effects =
            project_variant_effects(&reference.document, &facts, &facts.graph_id_to_row, skill)?;
        if !variant_effects.is_empty() {
            variant_effect_nodes += 1;
        }

        let native_stats = if facts.reference_context_verified
            && kind == PassiveNodeKind::Normal
            && ascendancy_id.is_none()
            && unlock_constraint.is_none()
            && variants.is_empty()
            && variant_effects.is_empty()
            && !apply_to_armour
            && text_owner == TextOwner::TargetCsd
            && native_stat_vec.len() == 1
            && matches!(
                stats.as_slice(),
                [line] if !line.is_empty() && line.trim() == line && !line.contains(['\n', '\r'])
            )
            && !facts.involved.contains_key(&row)
            && facts.differences(raw)?.is_empty()
        {
            native_count += 1;
            Some(NativePassiveStats {
                data_version: patch.to_owned(),
                tree_version: tree_version.clone(),
                node_id: skill,
                node_slug: id.clone(),
                modifier_texts: stats.clone(),
                context: NativePassiveContext::UnconditionalPlayer,
                stats: native_stat_vec,
            })
        } else {
            None
        };

        let group = u32::try_from(instance.group + 1)
            .map_err(|_| format!("node {skill}: group index overflow"))?;
        let orbit =
            u32::try_from(instance.radius).map_err(|_| format!("node {skill}: orbit overflow"))?;
        let orbit_index = u32::try_from(instance.position)
            .map_err(|_| format!("node {skill}: orbit_index overflow"))?;

        nodes.push(PassiveNodeDef {
            skill,
            id,
            name: Some(name),
            kind,
            stats,
            native_stats,
            group: Some(group),
            orbit: Some(orbit),
            orbit_index: Some(orbit_index),
            x,
            y,
            connections,
            ascendancy_id,
            unlock_constraint,
            variants,
            variant_effects,
            apply_to_armour,
        });
    }

    validate_output(&nodes, &metadata)?;

    let receipt = json!({
        "facts_manifest_sha256": sha256_hex(&input.manifest_bytes),
        "policy_sha256": sha256_hex(&pinned_policy.bytes),
        "reference_sha256": sha256_hex(&reference.bytes),
        "descriptions_sha256": descriptions.descriptions_sha256(),
        "emitted_nodes": nodes.len(),
        "excluded_counts": excluded_counts,
        "text_owners": owner_counts,
        "official_reference_fallback_nodes": fallback_nodes,
        "official_reference_fallback_overrides": fallback_overrides,
        "native_packets": native_count,
        "apply_to_armour_nodes": armour_count,
        "variants": variant_count,
        "variant_effect_nodes": variant_effect_nodes,
        "ascendancy": ascendancy.receipt,
        "nonstat": nonstat.receipt,
        "statement": policy.statement,
    });

    Ok(Converted {
        base: BTreeMap::from([
            ("passive_tree.json".into(), super::pretty_bytes(&nodes)?),
            (
                "passive_tree_meta.json".into(),
                super::pretty_bytes(&metadata)?,
            ),
        ]),
        policy_bytes: pinned_policy.bytes,
        receipt,
    })
}

fn bool_field(raw: &Value, field: &str) -> Result<bool, String> {
    raw.get(field)
        .and_then(Value::as_bool)
        .ok_or_else(|| format!("PassiveSkills.{field}: bool required"))
}

fn classify_kind(raw: &Value) -> Result<PassiveNodeKind, String> {
    if bool_field(raw, "IsKeystone")? {
        Ok(PassiveNodeKind::Keystone)
    } else if bool_field(raw, "IsNotable")? {
        Ok(PassiveNodeKind::Notable)
    } else if bool_field(raw, "IsJewelSocket")? {
        Ok(PassiveNodeKind::JewelSocket)
    } else if bool_field(raw, "IsAscendancyStartingNode")? {
        Ok(PassiveNodeKind::AscendancyStart)
    } else if bool_field(raw, "IsJustIcon")? {
        Ok(PassiveNodeKind::Mastery)
    } else {
        Ok(PassiveNodeKind::Normal)
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "node/override text projection takes explicit verified sources"
)]
fn render_text(
    raw: &Value,
    skill: u32,
    id: &str,
    stats: &[(String, i64)],
    renderer: &Renderer<'_>,
    nonstat: &nonstat::Source<'_>,
    reference: &Value,
    is_override: bool,
) -> Result<(Vec<String>, TextOwner, Option<String>), String> {
    Renderer::stat_values(stats)?;
    nonstat.validate_physical(raw)?;

    let csd_result = nonstat.render(raw).and_then(|(extra_lines, extra_ev)| {
        let (mut lines, _descriptions) = renderer.render(stats)?;
        lines.extend(extra_lines);
        Ok((lines, !extra_ev.is_empty()))
    });

    match csd_result {
        Ok((lines, has_nonstat)) => {
            let owner = if has_nonstat {
                TextOwner::TargetCsdAndClientStrings
            } else {
                TextOwner::TargetCsd
            };
            Ok((lines, owner, None))
        }
        Err(reason) => {
            if is_override
                && !has_nonstat_or_buff(raw)
                && let Some((lines, _ev)) = zero_stat_override(reference, raw, stats, renderer)
            {
                return Ok((lines, TextOwner::TargetCsd, None));
            }
            let section = if is_override {
                "skillOverrides"
            } else {
                "nodes"
            };
            let lines = reference_stats(reference, section, skill, id).map_err(|ref_err| {
                format!("{id} (skill {skill}): CSD failed ({reason}); {ref_err}")
            })?;
            Ok((lines, TextOwner::OfficialReference, Some(reason)))
        }
    }
}

fn has_nonstat_or_buff(raw: &Value) -> bool {
    !raw["GrantedSkill"].is_null()
        || raw["SkillPointsGranted"].as_i64().is_some_and(|n| n != 0)
        || raw["WeaponPointsGranted"].as_i64().is_some_and(|n| n != 0)
        || raw["PassiveSkillBuffs"]
            .as_array()
            .is_some_and(|v| !v.is_empty())
}

// A class override can retain a zero-valued stat after its bonus is removed.
// Accept the remaining CSD packet only when the client's complete override text
// confirms it for this exact identity.
fn zero_stat_override(
    reference: &Value,
    raw: &Value,
    stats: &[(String, i64)],
    renderer: &Renderer<'_>,
) -> Option<(Vec<String>, Vec<Value>)> {
    if !stats.iter().any(|(_, value)| *value == 0) {
        return None;
    }
    let skill = source::graph_id(raw).ok()?;
    let entry = reference.get("skillOverrides")?.get(skill.to_string())?;
    if entry["skill"] != skill || entry["id"] != raw["Id"] {
        return None;
    }
    let nonzero: Vec<_> = stats.iter().filter(|(_, v)| *v != 0).cloned().collect();
    let (lines, evidence) = renderer.render(&nonzero).ok()?;
    (!lines.is_empty() && entry["stats"] == json!(lines)).then_some((lines, evidence))
}

fn reference_entry<'a>(
    reference: &'a Value,
    section: &str,
    skill: u32,
    id: &str,
) -> Result<&'a Value, String> {
    let entry = reference
        .get(section)
        .and_then(|map| map.get(skill.to_string()))
        .ok_or_else(|| format!("official tree reference missing {section}/{skill} ({id})"))?;
    if entry["skill"].as_u64() != Some(u64::from(skill)) || entry["id"].as_str() != Some(id) {
        return Err(format!(
            "official tree reference identity mismatch at {section}/{skill}: expected {id}, got skill={} id={}",
            entry["skill"], entry["id"]
        ));
    }
    Ok(entry)
}

fn reference_stats(
    reference: &Value,
    section: &str,
    skill: u32,
    id: &str,
) -> Result<Vec<String>, String> {
    let entry = reference_entry(reference, section, skill, id)?;
    match entry.get("stats") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("invalid stat line in official tree {section}/{skill}"))
            })
            .collect(),
        Some(_) => Err(format!(
            "official tree {section}/{skill} stats must be an array"
        )),
    }
}

fn reference_coords(reference: &Value, skill: u32, id: &str) -> Result<(f64, f64), String> {
    let entry = reference_entry(reference, "nodes", skill, id)?;
    let x = entry["x"]
        .as_f64()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("official tree nodes/{skill} ({id}) missing finite x"))?;
    let y = entry["y"]
        .as_f64()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("official tree nodes/{skill} ({id}) missing finite y"))?;
    Ok((x, y))
}

fn project_variant_effects(
    reference: &Value,
    facts: &source::Facts<'_>,
    graph_id_to_row: &BTreeMap<u32, Vec<usize>>,
    skill: u32,
) -> Result<Vec<PassiveVariantEffect>, String> {
    let Some(effects_list) = reference["nodes"][skill.to_string()]
        .get("variantEffects")
        .and_then(Value::as_array)
    else {
        return Ok(Vec::new());
    };
    let mut entries = Vec::with_capacity(effects_list.len());
    for item in effects_list {
        let effect_u64 = item
            .get("effect")
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("node {skill}: variantEffects entry missing numeric effect"))?;
        let effect = u32::try_from(effect_u64).map_err(|_| {
            format!("node {skill}: variantEffects effect {effect_u64} out of u32 range")
        })?;
        let rows = graph_id_to_row.get(&effect).ok_or_else(|| {
            format!("node {skill}: variantEffects effect {effect} missing from PassiveSkills")
        })?;
        let &[row] = rows.as_slice() else {
            return Err(format!(
                "node {skill}: variantEffects effect {effect} ambiguously matches {} PassiveSkills rows",
                rows.len()
            ));
        };
        let raw = facts.tables.row("PassiveSkills", row)?;
        let id = raw["Id"].as_str().map(str::to_owned);
        let name = raw["Name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let stats = item
            .get("stats")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .map(|v| {
                        v.as_str()
                            .map(|s| s.trim().to_owned())
                            .ok_or_else(|| format!("node {skill}: invalid variantEffects stat"))
                    })
                    .collect::<Result<Vec<_>, _>>()
            })
            .transpose()?
            .unwrap_or_default()
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect();
        entries.push(PassiveVariantEffect {
            effect,
            id,
            name,
            stats,
        });
    }
    Ok(entries)
}

fn validate_output(nodes: &[PassiveNodeDef], meta: &PassiveTreeMeta) -> Result<(), String> {
    if meta.tree.trim().is_empty() || meta.classes.is_empty() {
        return Err("passive_tree_meta must carry a tree name and classes".into());
    }
    let mut class_names = BTreeSet::new();
    let mut ascendancy_ids = BTreeSet::new();
    for class in &meta.classes {
        if class.name.trim().is_empty() || !class_names.insert(class.name.as_str()) {
            return Err(format!(
                "invalid or duplicate passive_tree_meta class {:?}",
                class.name
            ));
        }
        for asc in &class.ascendancies {
            if asc.id.trim().is_empty()
                || asc.name.trim().is_empty()
                || !ascendancy_ids.insert(asc.id.as_str())
            {
                return Err(format!(
                    "invalid or duplicate passive_tree_meta ascendancy {:?}",
                    asc.id
                ));
            }
        }
    }

    let mut skills = BTreeSet::new();
    let mut prev_skill: Option<u32> = None;
    for node in nodes {
        if node.id.trim().is_empty() {
            return Err(format!("node {} has empty id", node.skill));
        }
        if !skills.insert(node.skill) {
            return Err(format!("duplicate passive skill {}", node.skill));
        }
        if prev_skill.is_some_and(|prev| prev >= node.skill) {
            return Err("passive_tree nodes must be strictly sorted by skill".into());
        }
        prev_skill = Some(node.skill);
        if let Some(ref asc) = node.ascendancy_id
            && !ascendancy_ids.contains(asc.as_str())
        {
            return Err(format!(
                "node {} references unknown ascendancy {asc:?}",
                node.skill
            ));
        }
    }
    for node in nodes {
        for target in &node.connections {
            if !skills.contains(target) {
                return Err(format!(
                    "node {} has dangling connection to {target}",
                    node.skill
                ));
            }
        }
        if let Some(ref constraint) = node.unlock_constraint {
            for prereq in &constraint.nodes {
                if !skills.contains(prereq) {
                    return Err(format!(
                        "node {} has dangling unlock_constraint prerequisite {prereq}",
                        node.skill
                    ));
                }
            }
        }
    }
    Ok(())
}

fn build_variant_effect_parents(
    ref_nodes: &serde_json::Map<String, Value>,
) -> Result<BTreeMap<u32, u32>, String> {
    let mut map = BTreeMap::new();
    for node in ref_nodes.values() {
        let Some(parent_u64) = node.get("skill").and_then(Value::as_u64) else {
            continue;
        };
        let Some(effects_list) = node.get("variantEffects").and_then(Value::as_array) else {
            continue;
        };
        let parent = u32::try_from(parent_u64)
            .map_err(|_| format!("variantEffects parent skill {parent_u64} out of u32 range"))?;
        for item in effects_list {
            if let Some(eff_u64) = item.get("effect").and_then(Value::as_u64) {
                let eff = u32::try_from(eff_u64)
                    .map_err(|_| format!("variantEffects effect {eff_u64} out of u32 range"))?;
                map.insert(eff, parent);
            }
        }
    }
    Ok(map)
}

fn remap_unlock_nodes(nodes: &[u32], variant_effect_to_parent: &BTreeMap<u32, u32>) -> Vec<u32> {
    let mut rewritten = Vec::with_capacity(nodes.len());
    let mut seen = BTreeSet::new();
    for &req in nodes {
        let mapped = variant_effect_to_parent.get(&req).copied().unwrap_or(req);
        if seen.insert(mapped) {
            rewritten.push(mapped);
        }
    }
    rewritten
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_stat_requires_the_exact_override_and_full_client_text() {
        let scope = "Data/StatDescriptions/stat_descriptions.csd";
        let document = json!({"files": {scope: {"path": scope, "records": [{
            "kind": "description", "ids": ["damage_+%"], "raw_slice_sha256": "a".repeat(64),
            "groups": [{"language_origin": "implicit-default", "declared_language": null, "branches": [{
                "condition_tokens_raw": ["1|#"], "restrictions_raw": [],
                "template_syntax_diagnostics": [],
                "quantifiers_lexical": [{"name_raw": "canonical_line", "argument_tokens_raw": []}],
                "quantifier_tokens_raw": ["canonical_line"], "template_raw": "{0}% increased Damage"
            }]}]
        }]}}});
        let renderer = Renderer::global(&document).unwrap();
        let raw = json!({"Id": "my_override", "PassiveSkillGraphId": 10});
        let check = |id: &str, lines: &[&str], value| {
            let reference =
                json!({"skillOverrides": {"10": {"skill": 10, "id": id, "stats": lines}}});
            let stats = [("damage_+%".into(), 10), ("other".into(), value)];
            zero_stat_override(&reference, &raw, &stats, &renderer).is_some()
        };
        let lines = ["10% increased Damage"];
        assert!(check("my_override", &lines, 0));
        assert!(!check("other_override", &lines, 0));
        assert!(!check("my_override", &lines, 1));
        assert!(!check(
            "my_override",
            &["10% increased Damage", "Other effect"],
            0
        ));
    }

    #[test]
    fn official_reference_requires_exact_skill_and_id_identity() {
        let reference = json!({
            "nodes": {
                "53527": {
                    "skill": 53527,
                    "id": "stun17",
                    "stats": ["50% increased [Melee] Damage against [HeavyStun|Heavy Stunned] enemies"],
                    "x": 100.5,
                    "y": -200.25
                }
            }
        });
        assert_eq!(
            reference_stats(&reference, "nodes", 53527, "stun17").unwrap(),
            vec!["50% increased [Melee] Damage against [HeavyStun|Heavy Stunned] enemies"]
        );
        assert_eq!(
            reference_coords(&reference, 53527, "stun17").unwrap(),
            (100.5, -200.25)
        );
        assert!(reference_stats(&reference, "nodes", 53527, "wrong_id").is_err());
        assert!(reference_stats(&reference, "nodes", 99999, "stun17").is_err());
    }

    #[test]
    fn classify_kind_respects_precedence_and_placeholder_filter() {
        let notable_socket = json!({
            "IsKeystone": false,
            "IsNotable": true,
            "IsJewelSocket": true,
            "IsAscendancyStartingNode": false,
            "IsJustIcon": false
        });
        assert_eq!(
            classify_kind(&notable_socket).unwrap(),
            PassiveNodeKind::Notable
        );
        let mastery = json!({
            "IsKeystone": false,
            "IsNotable": false,
            "IsJewelSocket": false,
            "IsAscendancyStartingNode": false,
            "IsJustIcon": true
        });
        assert_eq!(classify_kind(&mastery).unwrap(), PassiveNodeKind::Mastery);
        assert!(ascendancy::is_placeholder_name(""));
        assert!(ascendancy::is_placeholder_name("[DNT-UNUSED] Piscator"));
        assert!(!ascendancy::is_placeholder_name("Deadeye"));
    }

    #[test]
    fn repo_policy_validates_without_compat_seed() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../rules/policies/passive-tree.json");
        let pinned = read_json(&path, "passive-tree policy").expect("read repo policy");
        let parsed: policy::Policy =
            serde_json::from_value(pinned.document).expect("deserialize evergreen policy");
        parsed.validate().expect("validate evergreen policy");
    }

    #[test]
    fn unlock_prerequisites_remap_variant_effect_children_to_parent() {
        let ref_nodes = json!({
            "635": {
                "skill": 635,
                "variantEffects": [
                    {"effect": 19007},
                    {"effect": 19993},
                    {"effect": 20051}
                ]
            }
        });
        let map = build_variant_effect_parents(ref_nodes.as_object().unwrap()).unwrap();
        assert_eq!(remap_unlock_nodes(&[20051], &map), vec![635]);
        assert_eq!(remap_unlock_nodes(&[19007, 20051, 42], &map), vec![635, 42]);
    }

    #[test]
    fn project_variant_effects_rejects_ambiguous_graph_id_matches() {
        let docs = BTreeMap::from([(
            "tables/PassiveSkills.json".into(),
            json!({
                "table": "PassiveSkills",
                "raw_resource": "Data/Balance/PassiveSkills.datc64",
                "row_key": "_row",
                "physical_fields": ["Id", "Name"],
                "columns": [
                    {"source_column": 0, "physical_fields": ["Id"], "schema": {"type": "string"}},
                    {"source_column": 1, "physical_fields": ["Name"], "schema": {"type": "string"}},
                ],
                "rows": [
                    {"_row": 0, "values": {"Id": "variant_real", "Name": "Real Variant"}},
                    {"_row": 1, "values": {"Id": "variant_dup", "Name": "Placeholder Dup"}},
                ],
                "validation": {"rows": 2, "warnings": [], "schema_row_bytes": 1, "actual_row_bytes": 1}
            }),
        )]);
        let tables = reader::Tables::selected_documents(&docs, &["PassiveSkills"]).unwrap();
        let facts = source::Facts {
            tables,
            graph_id_to_row: BTreeMap::from([(19007, vec![0, 1])]),
            involved: BTreeMap::new(),
            class_overrides: Vec::new(),
            reference_row: 0,
            reference_context_verified: true,
            slots: Vec::new(),
        };
        let reference = json!({
            "nodes": {
                "635": {
                    "skill": 635,
                    "variantEffects": [{"effect": 19007, "stats": ["+10 to Strength"]}]
                }
            }
        });
        let err = project_variant_effects(&reference, &facts, &facts.graph_id_to_row, 635)
            .expect_err("ambiguous graph_id_to_row must fail");
        assert!(
            err.contains("ambiguously matches 2 PassiveSkills rows"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn convert_requires_verified_descriptions_manifest() {
        use std::fs;
        use std::sync::atomic::{AtomicU64, Ordering};

        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "pobr-tree-desc-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        let desc_path = dir.join("descriptions.json");
        fs::write(
            &desc_path,
            b"{\"format\":\"repoe-native-description-branches/v1\",\"files\":{}}",
        )
        .unwrap();
        let ref_path = dir.join("reference.json");
        fs::write(&ref_path, b"{\"tree\":\"Default\",\"nodes\":{}}").unwrap();

        let input = VerifiedFacts {
            root: PathBuf::new(),
            manifest: json!({
                "source_identity": {
                    "game": "poe2",
                    "game_patch": "1.0.0.4.3",
                    "realm": "international"
                }
            }),
            manifest_bytes: Vec::new(),
            documents: BTreeMap::new(),
            bytes: BTreeMap::new(),
        };
        let supp = reader::selected::Input {
            manifest: Value::Null,
            manifest_bytes: Vec::new(),
            documents: BTreeMap::new(),
        };
        let policy_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../rules/policies/passive-tree.json");
        let refresh = RefreshArgs {
            reference: ref_path,
            descriptions: desc_path,
        };
        let mut coverage =
            Coverage::new(super::super::coverage::AdapterMode::Strict, "passive-tree");
        // Must fail before reading tables because manifest.json beside descriptions.json is absent.
        let err = convert(&input, &policy_path, &refresh, &supp, &mut coverage)
            .err()
            .expect("missing descriptions manifest must fail");
        assert!(
            err.contains("description manifest"),
            "unexpected error: {err}"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
