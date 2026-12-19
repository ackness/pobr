//! Passive jewel allocation and timeless-conquest catalog projection
//! (`overlay/passive_jewels.json`, schema `passive-jewels/v1`).
//!
//! Derives:
//! - `class_starts` from `facts/tables/{PassiveSkills,Characters}.json`;
//! - `ring_sizes` from `passive-tree/supplement`'s `PassiveJewelRadii`,
//!   projected `base/jewel_radii.json`, and `stat_descriptions.csd`'s
//!   `local_jewel_variable_ring_radius_value` branches (plus declared legacy
//!   without-"only" aliases in `rules/policies/passive-jewels.json`);
//! - `families`, `conquerors`, and `nodes` from `passive-tree/supplement`'s
//!   `AlternateTreeVersions`, `AlternatePassiveSkills`, and
//!   `AlternatePassiveAdditions` joined to `facts/tables/Stats.json` and
//!   rendered through the verified passive-tree CSD renderer.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use pobr_data::catalog::jewel_radii::JewelRadiiDef;
use pobr_data::catalog::passive_jewels::{JewelConqueror, JewelConquestFamily, JewelPassive};
use pobr_data::text::strip_display_markup;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::facts::reader::{Tables, VerifiedFacts, selected};
use crate::facts::trust::{read_regular, require, strict_json};
use crate::ordinary_facts::{CsdRenderer, VerifiedDescriptions, check_column, compact_bytes};
use crate::raw_source::sha256_hex;
use crate::schema_id;

const GENERATOR: &str = "pobr-pack passive_jewels";
const POLICY_SCHEMA: &str = "pobr-passive-jewels-policy/v1";
const FACTS_TABLES: [&str; 3] = ["Characters", "PassiveSkills", "Stats"];
const SUPP_TABLES: [&str; 4] = [
    "AlternateTreeVersions",
    "AlternatePassiveSkills",
    "AlternatePassiveAdditions",
    "PassiveJewelRadii",
];

const PASSIVE_TYPE_ATTRIBUTE: i64 = 1;
const PASSIVE_TYPE_SMALL_NORMAL: i64 = 2;
const PASSIVE_TYPE_KEYSTONE: i64 = 4;

const RING_RADIUS_STAT: &str = "local_jewel_variable_ring_radius_value";
const ALT_TREE_VERSION_STAT: &str = "local_unique_jewel_alternate_tree_version";
const ALT_TREE_SEED_STAT: &str = "local_unique_jewel_alternate_tree_seed";
const ALT_TREE_KEYSTONE_STAT: &str = "local_unique_jewel_alternate_tree_keystone";
const ALT_TREE_REVISION_STAT: &str = "local_unique_jewel_alternate_tree_internal_revision";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FamilyPolicy {
    conqueror_type: String,
    family_key: String,
    conqueror_name_marker: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    schema: String,
    statement: String,
    families: Vec<FamilyPolicy>,
    #[serde(default)]
    legacy_ring_aliases_without_only: Vec<String>,
}

#[derive(Serialize)]
struct PassiveJewelsDocument {
    _meta: Value,
    class_starts: BTreeMap<String, String>,
    conquerors: BTreeMap<String, JewelConqueror>,
    families: BTreeMap<String, JewelConquestFamily>,
    nodes: BTreeMap<String, JewelPassive>,
    ring_sizes: BTreeMap<String, usize>,
    tree_version: String,
}

pub(crate) fn validate_policy_doc(doc: Value) -> Result<(), String> {
    let policy: Policy =
        serde_json::from_value(doc).map_err(|e| format!("passive-jewels policy: {e}"))?;
    validate_policy(&policy)
}

pub(crate) fn project(
    facts: &mut VerifiedFacts,
    supplement: &selected::Input,
    descriptions: &VerifiedDescriptions,
    jewel_radii_bytes: &[u8],
    tree_version: &str,
    policy_path: &Path,
) -> Result<Vec<u8>, String> {
    require(
        !tree_version.trim().is_empty(),
        "passive_jewels: tree_version must be non-empty",
    )?;
    let policy_bytes = read_regular(policy_path)?;
    let policy_sha256 = sha256_hex(&policy_bytes);
    let policy: Policy = serde_json::from_value(strict_json(&policy_bytes)?)
        .map_err(|e| format!("passive-jewels policy: {e}"))?;
    validate_policy(&policy)?;

    facts.ensure_tables(&FACTS_TABLES)?;
    validate_facts_columns(facts)?;
    validate_supplement_columns(supplement)?;

    let jewel_radii: JewelRadiiDef = serde_json::from_slice(jewel_radii_bytes)
        .map_err(|e| format!("passive_jewels: invalid jewel_radii.json: {e}"))?;
    let renderer =
        CsdRenderer::new(descriptions.csd_document())?.with_plain_display_equivalence()?;

    let facts_tables = Tables::selected(facts, &FACTS_TABLES)?;
    let supp_tables = supplement.tables(&SUPP_TABLES)?;
    let projected = project_tables(
        &facts_tables,
        &supp_tables,
        &renderer,
        &jewel_radii,
        &policy,
    )?;

    let doc = PassiveJewelsDocument {
        _meta: json!({
            "schema": schema_id::PASSIVE_JEWELS,
            "generator": GENERATOR,
            "seed_tables": "unavailable",
            "game": "poe2",
            "game_patch": facts.game_patch()?,
            "realm": facts.realm()?,
            "facts_manifest_sha256": sha256_hex(&facts.manifest_bytes),
            "supplement_manifest_sha256": sha256_hex(&supplement.manifest_bytes),
            "descriptions_manifest_sha256": descriptions.descriptions_manifest_sha256(),
            "policy_sha256": policy_sha256,
        }),
        class_starts: projected.class_starts,
        conquerors: projected.conquerors,
        families: projected.families,
        nodes: projected.nodes,
        ring_sizes: projected.ring_sizes,
        tree_version: tree_version.to_owned(),
    };
    compact_bytes(&doc)
}

struct ProjectedData {
    class_starts: BTreeMap<String, String>,
    conquerors: BTreeMap<String, JewelConqueror>,
    families: BTreeMap<String, JewelConquestFamily>,
    nodes: BTreeMap<String, JewelPassive>,
    ring_sizes: BTreeMap<String, usize>,
}

fn validate_policy(policy: &Policy) -> Result<(), String> {
    require(
        policy.schema == POLICY_SCHEMA && !policy.statement.trim().is_empty(),
        "passive-jewels policy identity mismatch",
    )?;
    require(
        !policy.families.is_empty(),
        "passive-jewels policy families must be non-empty",
    )?;
    let mut seen_types = BTreeSet::new();
    let mut seen_keys = BTreeSet::new();
    for fam in &policy.families {
        require(
            !fam.conqueror_type.trim().is_empty()
                && !fam.family_key.trim().is_empty()
                && !fam.conqueror_name_marker.is_empty(),
            "passive-jewels policy family has empty required field",
        )?;
        require(
            seen_types.insert(fam.conqueror_type.as_str()),
            &format!(
                "passive-jewels policy duplicate conqueror_type {:?}",
                fam.conqueror_type
            ),
        )?;
        require(
            seen_keys.insert(fam.family_key.as_str()),
            &format!(
                "passive-jewels policy duplicate family_key {:?}",
                fam.family_key
            ),
        )?;
    }
    let mut seen_aliases = BTreeSet::new();
    for alias in &policy.legacy_ring_aliases_without_only {
        require(
            !alias.trim().is_empty() && seen_aliases.insert(alias.as_str()),
            &format!(
                "passive-jewels policy empty/duplicate legacy_ring_aliases_without_only {alias:?}"
            ),
        )?;
    }
    Ok(())
}

fn validate_facts_columns(facts: &VerifiedFacts) -> Result<(), String> {
    check_column(
        facts,
        "Characters",
        &["Name"],
        &json!({"name": "Name", "type": "string", "array": false, "interval": false, "references": null}),
    )?;
    check_column(
        facts,
        "PassiveSkills",
        &["Id"],
        &json!({"name": "Id", "type": "string", "array": false, "interval": false, "references": null}),
    )?;
    check_column(
        facts,
        "PassiveSkills",
        &["Characters"],
        &json!({"name": "Characters", "type": "foreignrow", "array": true, "interval": false, "references": {"table": "Characters"}}),
    )?;
    check_column(
        facts,
        "Stats",
        &["Id"],
        &json!({"name": "Id", "type": "string", "array": false, "interval": false, "references": null}),
    )?;
    Ok(())
}

fn validate_supplement_columns(supplement: &selected::Input) -> Result<(), String> {
    supplement.column(
        "AlternateTreeVersions",
        "ConquerorType",
        &json!({"type": "string", "array": false}),
    )?;
    supplement.column(
        "AlternateTreeVersions",
        "SmallNormalPassiveReplaced",
        &json!({"type": "bool", "array": false}),
    )?;
    supplement.column_fields(
        "AlternateTreeVersions",
        &[
            "SmallAttributePassiveSkillAdditionsMin",
            "SmallAttributePassiveSkillAdditionsMax",
        ],
        &json!({"type": "i32", "array": false, "interval": true}),
    )?;

    for (field, schema) in [
        ("Id", json!({"type": "string", "array": false})),
        (
            "AlternateTreeVersion",
            json!({"type": "foreignrow", "array": false, "references": {"table": "AlternateTreeVersions"}}),
        ),
        ("Name", json!({"type": "string", "array": false})),
        ("PassiveType", json!({"type": "i32", "array": true})),
        (
            "Stats",
            json!({"type": "foreignrow", "array": true, "references": {"table": "Stats"}}),
        ),
        ("ConquerorIndex", json!({"type": "i32", "array": false})),
        ("ConquerorVersion", json!({"type": "i32", "array": false})),
    ] {
        supplement.column("AlternatePassiveSkills", field, &schema)?;
    }
    supplement.column_fields(
        "AlternatePassiveSkills",
        &["RandomMin", "RandomMax"],
        &json!({"type": "i32", "array": false, "interval": true}),
    )?;
    for slot in 1..=6 {
        let min = format!("Stat{slot}Min");
        let max = format!("Stat{slot}Max");
        supplement.column_fields(
            "AlternatePassiveSkills",
            &[&min, &max],
            &json!({"type": "i32", "array": false, "interval": true}),
        )?;
    }

    for (field, schema) in [
        ("Id", json!({"type": "string", "array": false})),
        (
            "AlternateTreeVersion",
            json!({"type": "foreignrow", "array": false, "references": {"table": "AlternateTreeVersions"}}),
        ),
        ("PassiveType", json!({"type": "i32", "array": true})),
        (
            "Stats",
            json!({"type": "foreignrow", "array": true, "references": {"table": "Stats"}}),
        ),
    ] {
        supplement.column("AlternatePassiveAdditions", field, &schema)?;
    }
    for slot in 1..=3 {
        let min = format!("Stat{slot}Min");
        let max = format!("Stat{slot}Max");
        supplement.column_fields(
            "AlternatePassiveAdditions",
            &[&min, &max],
            &json!({"type": "i32", "array": false, "interval": true}),
        )?;
    }

    for (field, schema) in [
        ("ID", json!({"type": "string", "array": false})),
        ("RingInnerRadius", json!({"type": "i32", "array": false})),
        ("RingOuterRadius", json!({"type": "i32", "array": false})),
    ] {
        supplement.column("PassiveJewelRadii", field, &schema)?;
    }
    Ok(())
}

fn foreign_row(v: &Value, context: &str) -> Result<usize, String> {
    v.as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| format!("passive_jewels: {context} must be a non-negative row index"))
}

fn non_empty_str<'a>(v: &'a Value, context: &str) -> Result<&'a str, String> {
    v.as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("passive_jewels: {context} must be a non-empty string"))
}

fn i64_val(v: &Value, context: &str) -> Result<i64, String> {
    v.as_i64()
        .ok_or_else(|| format!("passive_jewels: {context} must be an integer"))
}

fn i64_array(v: &Value, context: &str) -> Result<Vec<i64>, String> {
    v.as_array()
        .ok_or_else(|| format!("passive_jewels: {context} must be an array"))?
        .iter()
        .enumerate()
        .map(|(i, item)| i64_val(item, &format!("{context}[{i}]")))
        .collect()
}

fn render_plain_lines(
    renderer: &CsdRenderer<'_>,
    stats: &[(String, i64)],
    context: &str,
) -> Result<Vec<String>, String> {
    let (raw_lines, _) = renderer
        .render(stats)
        .map_err(|e| format!("passive_jewels: {context} CSD render failed: {e}"))?;
    let lines: Vec<String> = raw_lines
        .into_iter()
        .map(|line| strip_display_markup(&line))
        .collect();
    require(
        !lines.is_empty() && lines.iter().all(|l| !l.trim().is_empty()),
        &format!("passive_jewels: {context} rendered empty stat lines"),
    )?;
    Ok(lines)
}

fn project_tables(
    facts_tables: &Tables<'_>,
    supp_tables: &Tables<'_>,
    renderer: &CsdRenderer<'_>,
    jewel_radii: &JewelRadiiDef,
    policy: &Policy,
) -> Result<ProjectedData, String> {
    let class_starts = project_class_starts(facts_tables)?;
    let ring_sizes = project_ring_sizes(supp_tables, renderer, jewel_radii, policy)?;
    let timeless = project_timeless(facts_tables, supp_tables, renderer, policy)?;

    Ok(ProjectedData {
        class_starts,
        conquerors: timeless.conquerors,
        families: timeless.families,
        nodes: timeless.nodes,
        ring_sizes,
    })
}

fn project_class_starts(facts_tables: &Tables<'_>) -> Result<BTreeMap<String, String>, String> {
    let mut char_names = BTreeMap::new();
    for row_idx in 0..facts_tables.len("Characters") {
        let row = facts_tables.row("Characters", row_idx)?;
        let name = non_empty_str(&row["Name"], &format!("Characters[{row_idx}].Name"))?;
        char_names.insert(row_idx, name.to_ascii_lowercase());
    }
    require(
        !char_names.is_empty(),
        "passive_jewels: Characters table must be non-empty",
    )?;

    let mut class_starts = BTreeMap::new();
    for row_idx in 0..facts_tables.len("PassiveSkills") {
        let row = facts_tables.row("PassiveSkills", row_idx)?;
        let chars = row["Characters"].as_array().ok_or_else(|| {
            format!("passive_jewels: PassiveSkills[{row_idx}].Characters must be array")
        })?;
        if chars.is_empty() {
            continue;
        }
        let passive_id = non_empty_str(&row["Id"], &format!("PassiveSkills[{row_idx}].Id"))?;
        for (i, c) in chars.iter().enumerate() {
            let char_row = foreign_row(c, &format!("PassiveSkills[{row_idx}].Characters[{i}]"))?;
            let class_key = char_names.get(&char_row).ok_or_else(|| {
                format!("passive_jewels: PassiveSkills[{row_idx}] invalid Characters FK {char_row}")
            })?;
            require(
                class_starts
                    .insert(class_key.clone(), passive_id.to_owned())
                    .is_none(),
                &format!("passive_jewels: duplicate class_starts entry for {class_key:?}"),
            )?;
        }
    }

    require(
        class_starts.len() == char_names.len(),
        &format!(
            "passive_jewels: class_starts count ({}) != Characters count ({})",
            class_starts.len(),
            char_names.len()
        ),
    )?;
    Ok(class_starts)
}

fn project_ring_sizes(
    supp_tables: &Tables<'_>,
    renderer: &CsdRenderer<'_>,
    jewel_radii: &JewelRadiiDef,
    policy: &Policy,
) -> Result<BTreeMap<String, usize>, String> {
    let (_, bands) = jewel_radii
        .tree_versions
        .iter()
        .next_back()
        .ok_or("passive_jewels: jewel_radii.tree_versions must be non-empty")?;

    let mut ring_sizes = BTreeMap::new();
    let mut rendered_by_id: BTreeMap<String, (String, usize)> = BTreeMap::new();

    for row_idx in 0..supp_tables.len("PassiveJewelRadii") {
        let row = supp_tables.row("PassiveJewelRadii", row_idx)?;
        let radius_id = non_empty_str(&row["ID"], &format!("PassiveJewelRadii[{row_idx}].ID"))?;
        let inner = u32::try_from(i64_val(
            &row["RingInnerRadius"],
            &format!("PassiveJewelRadii[{row_idx}].RingInnerRadius"),
        )?)
        .map_err(|_| {
            format!("passive_jewels: PassiveJewelRadii[{row_idx}] negative RingInnerRadius")
        })?;
        let outer = u32::try_from(i64_val(
            &row["RingOuterRadius"],
            &format!("PassiveJewelRadii[{row_idx}].RingOuterRadius"),
        )?)
        .map_err(|_| {
            format!("passive_jewels: PassiveJewelRadii[{row_idx}] negative RingOuterRadius")
        })?;
        require(
            inner > 0 && outer > inner,
            &format!(
                "passive_jewels: PassiveJewelRadii[{row_idx}] ({radius_id:?}) invalid ring bounds {inner}..{outer}"
            ),
        )?;

        let matches: Vec<usize> = bands
            .iter()
            .enumerate()
            .filter_map(|(i, b)| (b.inner == inner && b.outer == outer).then_some(i + 1))
            .collect();
        let [one_based_index] = matches.as_slice() else {
            return Err(format!(
                "passive_jewels: PassiveJewelRadii[{row_idx}] ({radius_id:?} {inner}..{outer}) did not match a unique ring band in base/jewel_radii.json"
            ));
        };

        let ordinal = i64::try_from(row_idx + 1)
            .map_err(|_| "passive_jewels: ring ordinal overflow".to_owned())?;
        let lines = render_plain_lines(
            renderer,
            &[(RING_RADIUS_STAT.to_owned(), ordinal)],
            &format!("ring_sizes[{radius_id}]"),
        )?;
        let [line] = lines.as_slice() else {
            return Err(format!(
                "passive_jewels: {RING_RADIUS_STAT}={ordinal} must render a single line"
            ));
        };
        let canonical = line.to_ascii_lowercase();
        require(
            ring_sizes
                .insert(canonical.clone(), *one_based_index)
                .is_none(),
            &format!("passive_jewels: duplicate ring_sizes phrase {canonical:?}"),
        )?;
        require(
            rendered_by_id
                .insert(radius_id.to_owned(), (canonical, *one_based_index))
                .is_none(),
            &format!("passive_jewels: duplicate PassiveJewelRadii.ID {radius_id:?}"),
        )?;
    }

    for alias_id in &policy.legacy_ring_aliases_without_only {
        let (canonical, index) = rendered_by_id.get(alias_id).ok_or_else(|| {
            format!(
                "passive_jewels: legacy_ring_aliases_without_only {alias_id:?} absent from PassiveJewelRadii"
            )
        })?;
        let short = canonical.strip_prefix("only ").ok_or_else(|| {
            format!(
                "passive_jewels: ring phrase {canonical:?} for {alias_id:?} does not start with \"only \""
            )
        })?;
        require(
            ring_sizes.insert(short.to_owned(), *index).is_none(),
            &format!("passive_jewels: duplicate legacy ring_sizes alias {short:?}"),
        )?;
    }

    Ok(ring_sizes)
}

struct ActiveFamily<'a> {
    policy: &'a FamilyPolicy,
    small_normal_replaced: bool,
    small_attr_additions_min: i64,
    small_attr_additions_max: i64,
}

struct TimelessData {
    conquerors: BTreeMap<String, JewelConqueror>,
    families: BTreeMap<String, JewelConquestFamily>,
    nodes: BTreeMap<String, JewelPassive>,
}

fn project_timeless(
    facts_tables: &Tables<'_>,
    supp_tables: &Tables<'_>,
    renderer: &CsdRenderer<'_>,
    policy: &Policy,
) -> Result<TimelessData, String> {
    let mut stat_id_by_row = BTreeMap::new();
    for row_idx in 0..facts_tables.len("Stats") {
        let row = facts_tables.row("Stats", row_idx)?;
        let id = non_empty_str(&row["Id"], &format!("Stats[{row_idx}].Id"))?;
        stat_id_by_row.insert(row_idx, id.to_owned());
    }

    let policy_by_conqueror_type: BTreeMap<&str, &FamilyPolicy> = policy
        .families
        .iter()
        .map(|f| (f.conqueror_type.as_str(), f))
        .collect();

    let mut active_by_ver_row: BTreeMap<usize, ActiveFamily<'_>> = BTreeMap::new();
    let mut seen_conqueror_types: BTreeSet<&str> = BTreeSet::new();
    for row_idx in 0..supp_tables.len("AlternateTreeVersions") {
        let row = supp_tables.row("AlternateTreeVersions", row_idx)?;
        let ctype = non_empty_str(
            &row["ConquerorType"],
            &format!("AlternateTreeVersions[{row_idx}].ConquerorType"),
        )?;
        let Some(&fam_policy) = policy_by_conqueror_type.get(ctype) else {
            continue;
        };
        require(
            seen_conqueror_types.insert(ctype),
            &format!("passive_jewels: duplicate AlternateTreeVersions ConquerorType {ctype:?}"),
        )?;
        let small_normal_replaced = row["SmallNormalPassiveReplaced"].as_bool().ok_or_else(|| {
            format!("passive_jewels: AlternateTreeVersions[{row_idx}].SmallNormalPassiveReplaced must be bool")
        })?;
        let add_min = i64_val(
            &row["SmallAttributePassiveSkillAdditionsMin"],
            &format!("AlternateTreeVersions[{row_idx}].SmallAttributePassiveSkillAdditionsMin"),
        )?;
        let add_max = i64_val(
            &row["SmallAttributePassiveSkillAdditionsMax"],
            &format!("AlternateTreeVersions[{row_idx}].SmallAttributePassiveSkillAdditionsMax"),
        )?;
        require(
            add_min >= 0 && add_max >= add_min,
            &format!(
                "passive_jewels: AlternateTreeVersions[{row_idx}] invalid attribute additions range {add_min}..{add_max}"
            ),
        )?;
        active_by_ver_row.insert(
            row_idx,
            ActiveFamily {
                policy: fam_policy,
                small_normal_replaced,
                small_attr_additions_min: add_min,
                small_attr_additions_max: add_max,
            },
        );
    }

    require(
        seen_conqueror_types.len() == policy.families.len()
            && active_by_ver_row.len() == policy.families.len(),
        "passive_jewels: one or more policy families absent from AlternateTreeVersions",
    )?;

    let mut families: BTreeMap<String, JewelConquestFamily> = policy
        .families
        .iter()
        .map(|f| (f.family_key.clone(), JewelConquestFamily::default()))
        .collect();
    let mut conqueror_count_by_family: BTreeMap<&str, usize> = BTreeMap::new();
    let mut conquerors: BTreeMap<String, JewelConqueror> = BTreeMap::new();
    let mut nodes: BTreeMap<String, JewelPassive> = BTreeMap::new();

    for row_idx in 0..supp_tables.len("AlternatePassiveSkills") {
        let row = supp_tables.row("AlternatePassiveSkills", row_idx)?;
        let ver_row = foreign_row(
            &row["AlternateTreeVersion"],
            &format!("AlternatePassiveSkills[{row_idx}].AlternateTreeVersion"),
        )?;
        let Some(active) = active_by_ver_row.get(&ver_row) else {
            continue;
        };

        let id = non_empty_str(&row["Id"], &format!("AlternatePassiveSkills[{row_idx}].Id"))?;
        let name = non_empty_str(
            &row["Name"],
            &format!("AlternatePassiveSkills[{row_idx}].Name"),
        )?;
        let rand_min = i64_val(
            &row["RandomMin"],
            &format!("AlternatePassiveSkills[{row_idx}].RandomMin"),
        )?;
        let rand_max = i64_val(
            &row["RandomMax"],
            &format!("AlternatePassiveSkills[{row_idx}].RandomMax"),
        )?;
        require(
            rand_min == 0 && rand_max == 0,
            &format!(
                "passive_jewels: AlternatePassiveSkills {id:?} has non-zero RandomMin/Max ({rand_min}..{rand_max})"
            ),
        )?;

        let stat_pairs = collect_stat_pairs(
            row,
            &stat_id_by_row,
            6,
            &format!("AlternatePassiveSkills[{row_idx}] ({id})"),
        )?;
        let stats = render_plain_lines(renderer, &stat_pairs, id)?;
        require(
            nodes
                .insert(
                    id.to_owned(),
                    JewelPassive {
                        name: name.to_owned(),
                        stats,
                    },
                )
                .is_none(),
            &format!("passive_jewels: duplicate AlternatePassiveSkills.Id {id:?}"),
        )?;

        let passive_types = i64_array(
            &row["PassiveType"],
            &format!("AlternatePassiveSkills[{row_idx}].PassiveType"),
        )?;
        if passive_types.contains(&PASSIVE_TYPE_SMALL_NORMAL) {
            require(
                active.small_normal_replaced,
                &format!(
                    "passive_jewels: family {:?} has small-normal replacement {id:?} but SmallNormalPassiveReplaced=false",
                    active.policy.family_key
                ),
            )?;
            let fam_entry = families
                .get_mut(&active.policy.family_key)
                .expect("family key pre-seeded");
            require(
                fam_entry.small_replacement.replace(id.to_owned()).is_none(),
                &format!(
                    "passive_jewels: family {:?} has multiple small-normal replacements",
                    active.policy.family_key
                ),
            )?;
        }

        let conq_idx = i64_val(
            &row["ConquerorIndex"],
            &format!("AlternatePassiveSkills[{row_idx}].ConquerorIndex"),
        )?;
        if conq_idx > 0 {
            require(
                passive_types.contains(&PASSIVE_TYPE_KEYSTONE),
                &format!(
                    "passive_jewels: conqueror entry {id:?} (ConquerorIndex={conq_idx}) is not a keystone"
                ),
            )?;
            let conq_ver = i64_val(
                &row["ConquerorVersion"],
                &format!("AlternatePassiveSkills[{row_idx}].ConquerorVersion"),
            )?;
            let ver_i64 = i64::try_from(ver_row)
                .map_err(|_| "passive_jewels: AlternateTreeVersion row overflow".to_owned())?;
            let lines = render_plain_lines(
                renderer,
                &[
                    (ALT_TREE_VERSION_STAT.to_owned(), ver_i64),
                    (ALT_TREE_SEED_STAT.to_owned(), 1),
                    (ALT_TREE_KEYSTONE_STAT.to_owned(), conq_idx),
                    (ALT_TREE_REVISION_STAT.to_owned(), conq_ver),
                ],
                &format!("conqueror[{id}]"),
            )?;
            let (_, raw_name) = lines[0]
                .split_once(&active.policy.conqueror_name_marker)
                .ok_or_else(|| {
                    format!(
                        "passive_jewels: conqueror CSD line {:?} missing marker {:?}",
                        lines[0], active.policy.conqueror_name_marker
                    )
                })?;
            let conqueror_key = raw_name.trim().to_ascii_lowercase();
            require(
                !conqueror_key.is_empty(),
                &format!("passive_jewels: empty conqueror name extracted for {id:?}"),
            )?;
            require(
                conquerors
                    .insert(
                        conqueror_key.clone(),
                        JewelConqueror {
                            family: active.policy.family_key.clone(),
                            keystone: id.to_owned(),
                        },
                    )
                    .is_none(),
                &format!("passive_jewels: duplicate conqueror key {conqueror_key:?}"),
            )?;
            *conqueror_count_by_family
                .entry(active.policy.family_key.as_str())
                .or_default() += 1;
        }
    }

    for row_idx in 0..supp_tables.len("AlternatePassiveAdditions") {
        let row = supp_tables.row("AlternatePassiveAdditions", row_idx)?;
        let ver_row = foreign_row(
            &row["AlternateTreeVersion"],
            &format!("AlternatePassiveAdditions[{row_idx}].AlternateTreeVersion"),
        )?;
        let Some(active) = active_by_ver_row.get(&ver_row) else {
            continue;
        };
        let passive_types = i64_array(
            &row["PassiveType"],
            &format!("AlternatePassiveAdditions[{row_idx}].PassiveType"),
        )?;
        if !passive_types.contains(&PASSIVE_TYPE_ATTRIBUTE) {
            continue;
        }
        let id = non_empty_str(
            &row["Id"],
            &format!("AlternatePassiveAdditions[{row_idx}].Id"),
        )?;
        let stat_pairs = collect_stat_pairs(
            row,
            &stat_id_by_row,
            3,
            &format!("AlternatePassiveAdditions[{row_idx}] ({id})"),
        )?;
        let lines = render_plain_lines(renderer, &stat_pairs, id)?;
        families
            .get_mut(&active.policy.family_key)
            .expect("family key pre-seeded")
            .attribute_additions
            .extend(lines);
    }

    for active in active_by_ver_row.values() {
        let key = active.policy.family_key.as_str();
        let fam = families
            .get(key)
            .ok_or_else(|| format!("passive_jewels: missing pre-seeded family {key:?}"))?;
        require(
            conqueror_count_by_family.get(key).copied().unwrap_or(0) > 0,
            &format!("passive_jewels: family {key:?} has no conquerors"),
        )?;
        require(
            fam.small_replacement.is_some() == active.small_normal_replaced,
            &format!(
                "passive_jewels: family {key:?} small_replacement presence disagrees with SmallNormalPassiveReplaced={}",
                active.small_normal_replaced
            ),
        )?;
        let expects_attr = active.small_attr_additions_max > 0;
        require(
            !fam.attribute_additions.is_empty() == expects_attr,
            &format!(
                "passive_jewels: family {key:?} attribute_additions presence disagrees with SmallAttributePassiveSkillAdditions ({}..{})",
                active.small_attr_additions_min, active.small_attr_additions_max
            ),
        )?;
    }

    Ok(TimelessData {
        conquerors,
        families,
        nodes,
    })
}

fn collect_stat_pairs(
    row: &Value,
    stat_id_by_row: &BTreeMap<usize, String>,
    max_slots: usize,
    context: &str,
) -> Result<Vec<(String, i64)>, String> {
    let stats_arr = row["Stats"]
        .as_array()
        .ok_or_else(|| format!("passive_jewels: {context}.Stats must be array"))?;
    require(
        !stats_arr.is_empty() && stats_arr.len() <= max_slots,
        &format!(
            "passive_jewels: {context} has {} stats (expected 1..={max_slots})",
            stats_arr.len()
        ),
    )?;
    let mut pairs = Vec::with_capacity(stats_arr.len());
    for (idx, stat_val) in stats_arr.iter().enumerate() {
        let slot = idx + 1;
        let stat_row = foreign_row(stat_val, &format!("{context}.Stats[{idx}]"))?;
        let stat_id = stat_id_by_row
            .get(&stat_row)
            .ok_or_else(|| format!("passive_jewels: {context} invalid Stats FK {stat_row}"))?;
        let min = i64_val(
            &row[format!("Stat{slot}Min")],
            &format!("{context}.Stat{slot}Min"),
        )?;
        let max = i64_val(
            &row[format!("Stat{slot}Max")],
            &format!("{context}.Stat{slot}Max"),
        )?;
        require(
            min == max,
            &format!(
                "passive_jewels: {context} stat {stat_id:?} has variable roll range {min}..={max}"
            ),
        )?;
        pairs.push((stat_id.clone(), min));
    }
    Ok(pairs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pobr_data::catalog::jewel_radii::JewelRadiusBandDef;

    fn table_doc(name: &str, fields: &[&str], rows: Vec<Value>) -> Value {
        let wrapped: Vec<Value> = rows
            .into_iter()
            .enumerate()
            .map(|(i, values)| json!({"_row": i, "values": values}))
            .collect();
        let columns: Vec<Value> = fields
            .iter()
            .enumerate()
            .map(|(i, field)| {
                json!({
                    "source_column": i,
                    "physical_fields": [field],
                    "schema": {"type": "string"},
                })
            })
            .collect();
        let count = wrapped.len();
        json!({
            "table": name,
            "raw_resource": format!("Data/Balance/{name}.datc64"),
            "row_key": "Physical row",
            "physical_fields": fields,
            "columns": columns,
            "rows": wrapped,
            "validation": {"rows": count, "warnings": [], "schema_row_bytes": 1, "actual_row_bytes": 1},
        })
    }

    fn csd_record(ids: &[&str], branches: Vec<(Vec<&str>, &str)>) -> Value {
        let branch_vals: Vec<Value> = branches
            .into_iter()
            .map(|(conds, tpl)| {
                json!({
                    "condition_tokens_raw": conds,
                    "restrictions_raw": [],
                    "template_raw": tpl,
                    "template_syntax_diagnostics": [],
                    "quantifiers_lexical": [],
                    "quantifier_tokens_raw": [],
                    "span": {"line_start": 1, "line_end": 1},
                })
            })
            .collect();
        json!({
            "kind": "description",
            "ids": ids,
            "raw_slice_sha256": "synthetic",
            "groups": [{
                "language_origin": "implicit-default",
                "declared_language": null,
                "branches": branch_vals,
            }],
        })
    }

    fn synthetic_inputs() -> (
        BTreeMap<String, Value>,
        BTreeMap<String, Value>,
        Value,
        JewelRadiiDef,
        Policy,
    ) {
        let facts_docs = BTreeMap::from([
            (
                "tables/Characters.json".to_owned(),
                table_doc(
                    "Characters",
                    &["Name"],
                    vec![json!({"Name": "Witch"}), json!({"Name": "Sorceress"})],
                ),
            ),
            (
                "tables/PassiveSkills.json".to_owned(),
                table_doc(
                    "PassiveSkills",
                    &["Id", "Characters"],
                    vec![
                        json!({"Id": "ordinary_1", "Characters": []}),
                        json!({"Id": "witch595", "Characters": [0, 1]}),
                    ],
                ),
            ),
            (
                "tables/Stats.json".to_owned(),
                table_doc(
                    "Stats",
                    &["Id"],
                    vec![
                        json!({"Id": "tribute_stat"}),
                        json!({"Id": "ks_stat"}),
                        json!({"Id": "notable_stat"}),
                    ],
                ),
            ),
        ]);

        let supp_docs = BTreeMap::from([
            (
                "tables/AlternateTreeVersions.json".to_owned(),
                table_doc(
                    "AlternateTreeVersions",
                    &[
                        "ConquerorType",
                        "SmallNormalPassiveReplaced",
                        "SmallAttributePassiveSkillAdditionsMin",
                        "SmallAttributePassiveSkillAdditionsMax",
                    ],
                    vec![
                        json!({
                            "ConquerorType": "None",
                            "SmallNormalPassiveReplaced": false,
                            "SmallAttributePassiveSkillAdditionsMin": 0,
                            "SmallAttributePassiveSkillAdditionsMax": 0,
                        }),
                        json!({
                            "ConquerorType": "Abyss",
                            "SmallNormalPassiveReplaced": true,
                            "SmallAttributePassiveSkillAdditionsMin": 1,
                            "SmallAttributePassiveSkillAdditionsMax": 1,
                        }),
                    ],
                ),
            ),
            (
                "tables/AlternatePassiveSkills.json".to_owned(),
                table_doc(
                    "AlternatePassiveSkills",
                    &[
                        "Id",
                        "AlternateTreeVersion",
                        "Name",
                        "PassiveType",
                        "Stats",
                        "Stat1Min",
                        "Stat1Max",
                        "ConquerorIndex",
                        "ConquerorVersion",
                        "RandomMin",
                        "RandomMax",
                    ],
                    vec![
                        json!({
                            "Id": "abyss_keystone_1",
                            "AlternateTreeVersion": 1,
                            "Name": "Sacrifice of Flesh",
                            "PassiveType": [4],
                            "Stats": [1],
                            "Stat1Min": 1,
                            "Stat1Max": 1,
                            "ConquerorIndex": 1,
                            "ConquerorVersion": 0,
                            "RandomMin": 0,
                            "RandomMax": 0,
                        }),
                        json!({
                            "Id": "abyss_small_tribute",
                            "AlternateTreeVersion": 1,
                            "Name": "Tribute",
                            "PassiveType": [2],
                            "Stats": [0],
                            "Stat1Min": 5,
                            "Stat1Max": 5,
                            "ConquerorIndex": 0,
                            "ConquerorVersion": 0,
                            "RandomMin": 0,
                            "RandomMax": 0,
                        }),
                        json!({
                            "Id": "abyss_notable_1",
                            "AlternateTreeVersion": 1,
                            "Name": "Disciple of Darkness",
                            "PassiveType": [3],
                            "Stats": [2],
                            "Stat1Min": 20,
                            "Stat1Max": 20,
                            "ConquerorIndex": 0,
                            "ConquerorVersion": 0,
                            "RandomMin": 0,
                            "RandomMax": 0,
                        }),
                    ],
                ),
            ),
            (
                "tables/AlternatePassiveAdditions.json".to_owned(),
                table_doc(
                    "AlternatePassiveAdditions",
                    &[
                        "Id",
                        "AlternateTreeVersion",
                        "PassiveType",
                        "Stats",
                        "Stat1Min",
                        "Stat1Max",
                    ],
                    vec![json!({
                        "Id": "abyss_attribute_tribute",
                        "AlternateTreeVersion": 1,
                        "PassiveType": [1],
                        "Stats": [0],
                        "Stat1Min": 3,
                        "Stat1Max": 3,
                    })],
                ),
            ),
            (
                "tables/PassiveJewelRadii.json".to_owned(),
                table_doc(
                    "PassiveJewelRadii",
                    &["ID", "RingInnerRadius", "RingOuterRadius"],
                    vec![
                        json!({"ID": "VerySmall", "RingInnerRadius": 650, "RingOuterRadius": 950}),
                        json!({"ID": "Small", "RingInnerRadius": 800, "RingOuterRadius": 1100}),
                    ],
                ),
            ),
        ]);

        let csd = json!({
            "files": {
                "Data/StatDescriptions/passive_skill_stat_descriptions.csd": {
                    "path": "Data/StatDescriptions/passive_skill_stat_descriptions.csd",
                    "records": [],
                },
                "Data/StatDescriptions/stat_descriptions.csd": {
                    "path": "Data/StatDescriptions/stat_descriptions.csd",
                    "records": [
                        csd_record(&["tribute_stat"], vec![(vec!["#"], "{0:+d} to [Tribute]")]),
                        csd_record(&["ks_stat"], vec![(vec!["#"], "Prevent 20% of [Life] Loss")]),
                        csd_record(&["notable_stat"], vec![(vec!["#"], "{0}% increased Tribute")]),
                        csd_record(
                            &[RING_RADIUS_STAT],
                            vec![
                                (vec!["1"], "Only affects Passives in Very Small Ring"),
                                (vec!["2"], "Only affects Passives in Small Ring"),
                            ],
                        ),
                        csd_record(
                            &[
                                ALT_TREE_VERSION_STAT,
                                ALT_TREE_SEED_STAT,
                                ALT_TREE_KEYSTONE_STAT,
                                ALT_TREE_REVISION_STAT,
                            ],
                            vec![(
                                vec!["1", "#", "1", "#"],
                                "Glorifying the defilement of {1} souls in tribute to Amanamu\\nPassives in radius are Conquered by the Abyssals",
                            )],
                        ),
                    ],
                },
            }
        });

        let radii = JewelRadiiDef {
            distance_multiplier: 1.2,
            tree_versions: BTreeMap::from([(
                "0_1".to_owned(),
                vec![
                    JewelRadiusBandDef {
                        label: "Small".into(),
                        inner: 0,
                        outer: 1000,
                        colour: "^xBB6600".into(),
                    },
                    JewelRadiusBandDef {
                        label: "Variable".into(),
                        inner: 650,
                        outer: 950,
                        colour: "^xD35400".into(),
                    },
                    JewelRadiusBandDef {
                        label: "Variable".into(),
                        inner: 800,
                        outer: 1100,
                        colour: "^x66FFCC".into(),
                    },
                ],
            )]),
        };

        let policy = Policy {
            schema: POLICY_SCHEMA.into(),
            statement: "test policy".into(),
            families: vec![FamilyPolicy {
                conqueror_type: "Abyss".into(),
                family_key: "abyss".into(),
                conqueror_name_marker: " souls in tribute to ".into(),
            }],
            legacy_ring_aliases_without_only: vec!["Small".into()],
        };

        (facts_docs, supp_docs, csd, radii, policy)
    }

    #[test]
    fn projects_class_starts_rings_conquerors_families_and_nodes_from_facts() {
        let (facts_docs, supp_docs, csd, radii, policy) = synthetic_inputs();
        validate_policy(&policy).unwrap();
        let facts_tables = Tables::selected_documents(&facts_docs, &FACTS_TABLES).unwrap();
        let supp_tables = Tables::selected_documents(&supp_docs, &SUPP_TABLES).unwrap();
        let renderer = CsdRenderer::new(&csd)
            .unwrap()
            .with_plain_display_equivalence()
            .unwrap();

        let projected =
            project_tables(&facts_tables, &supp_tables, &renderer, &radii, &policy).unwrap();

        assert_eq!(
            projected.class_starts,
            BTreeMap::from([
                ("sorceress".to_owned(), "witch595".to_owned()),
                ("witch".to_owned(), "witch595".to_owned()),
            ])
        );
        assert_eq!(
            projected.ring_sizes,
            BTreeMap::from([
                ("affects passives in small ring".to_owned(), 3),
                ("only affects passives in small ring".to_owned(), 3),
                ("only affects passives in very small ring".to_owned(), 2),
            ])
        );
        assert_eq!(projected.conquerors.len(), 1);
        assert_eq!(projected.conquerors["amanamu"].family, "abyss");
        assert_eq!(projected.conquerors["amanamu"].keystone, "abyss_keystone_1");
        assert_eq!(
            projected.families["abyss"].small_replacement.as_deref(),
            Some("abyss_small_tribute")
        );
        assert_eq!(
            projected.families["abyss"].attribute_additions,
            vec!["+3 to Tribute"]
        );
        assert_eq!(
            projected.nodes["abyss_keystone_1"].stats,
            vec!["Prevent 20% of Life Loss"]
        );
        assert_eq!(
            projected.nodes["abyss_small_tribute"].stats,
            vec!["+5 to Tribute"]
        );
        assert_eq!(
            projected.nodes["abyss_notable_1"].stats,
            vec!["20% increased Tribute"]
        );
    }

    #[test]
    fn rejects_variable_stat_range_and_missing_ring_alias() {
        let (facts_docs, mut supp_docs, csd, radii, policy) = synthetic_inputs();
        supp_docs
            .get_mut("tables/AlternatePassiveSkills.json")
            .unwrap()["rows"][2]["values"]["Stat1Max"] = json!(25);
        let facts_tables = Tables::selected_documents(&facts_docs, &FACTS_TABLES).unwrap();
        let supp_tables = Tables::selected_documents(&supp_docs, &SUPP_TABLES).unwrap();
        let renderer = CsdRenderer::new(&csd).unwrap();
        assert!(
            project_tables(&facts_tables, &supp_tables, &renderer, &radii, &policy)
                .err()
                .expect("expected error")
                .contains("variable roll range")
        );

        let (facts_docs, supp_docs, csd, radii, mut policy) = synthetic_inputs();
        policy
            .legacy_ring_aliases_without_only
            .push("Massive".into());
        let facts_tables = Tables::selected_documents(&facts_docs, &FACTS_TABLES).unwrap();
        let supp_tables = Tables::selected_documents(&supp_docs, &SUPP_TABLES).unwrap();
        let renderer = CsdRenderer::new(&csd).unwrap();
        assert!(
            project_tables(&facts_tables, &supp_tables, &renderer, &radii, &policy)
                .err()
                .expect("expected error")
                .contains("absent from PassiveJewelRadii")
        );
    }

    #[test]
    fn rejects_duplicate_conqueror_type_hiding_missing_policy_family() {
        let (facts_docs, mut supp_docs, csd, radii, mut policy) = synthetic_inputs();
        policy.families.push(FamilyPolicy {
            conqueror_type: "Kalguuran".into(),
            family_key: "kalguuran".into(),
            conqueror_name_marker: " deeds in the name of ".into(),
        });
        // Add a second Abyss row while omitting Kalguuran: total matching rows == 2,
        // so naive len() checks would pass and emit an empty Kalguuran family.
        supp_docs
            .get_mut("tables/AlternateTreeVersions.json")
            .unwrap()
            .as_object_mut()
            .unwrap()
            .get_mut("rows")
            .unwrap()
            .as_array_mut()
            .unwrap()
            .push(json!({
                "_row": 2,
                "values": {
                    "ConquerorType": "Abyss",
                    "SmallNormalPassiveReplaced": true,
                    "SmallAttributePassiveSkillAdditionsMin": 1,
                    "SmallAttributePassiveSkillAdditionsMax": 1,
                }
            }));
        supp_docs
            .get_mut("tables/AlternateTreeVersions.json")
            .unwrap()["validation"]["rows"] = json!(3);

        let facts_tables = Tables::selected_documents(&facts_docs, &FACTS_TABLES).unwrap();
        let supp_tables = Tables::selected_documents(&supp_docs, &SUPP_TABLES).unwrap();
        let renderer = CsdRenderer::new(&csd).unwrap();
        let err = project_tables(&facts_tables, &supp_tables, &renderer, &radii, &policy)
            .err()
            .expect("duplicate ConquerorType must fail");
        assert!(
            err.contains("duplicate AlternateTreeVersions ConquerorType"),
            "unexpected error: {err}"
        );
    }
}
