//! Unique-item catalog assembly (`overlay/uniques.json`, schema `uniques/v1`).
//!
//! Preserves the legacy `compat_seed` unique catalog verbatim while projecting
//! the three lookup-table Diamond jewels directly from target `facts` + CSD:
//! - `From Nothing` (`PassiveKeystoneList` + `PassiveSkills` + `PassiveJewelRadii`
//!   + `JewelUniqueAllocateDisconnectedPassivesAroundKeystone` + `UniqueJewelLimits`);
//! - `Pale Sovereign's Demand` (`Affinities` / `AffinityTiers` / `AffinityStats`
//!   + `UniqueConquerorJewel{Lesser,Moderate,Greater}Affinity1` + `UniqueJewelLimits`);
//! - `Prism of Belief` (`SkillGemsForUniqueStat` + `SkillGems` + `BaseItemTypes`
//!   + `UniqueJewelSpecificSkillLevelBonus1` + `UniqueJewelLimits`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use pobr_data::catalog::item_overlay::{UniqueDef, UniquesDef};
use pobr_data::catalog::jewel_radii::JewelRadiiDef;
use pobr_data::catalog::jewel_tables::AffinityTablesDef;
use serde_json::{Value, json};

use crate::facts::reader::{Tables, VerifiedFacts, selected};
use crate::facts::trust::{read_regular, require, strict_json};
use crate::ordinary_facts::{VerifiedDescriptions, pretty_bytes};
use crate::raw_source::sha256_hex;
use crate::schema_id;

const GENERATOR: &str = "pobr-pack uniques";
const GLOBAL_CSD: &str = "Data/StatDescriptions/stat_descriptions.csd";

const FACTS_TABLES: [&str; 3] = ["BaseItemTypes", "Mods", "Stats"];
const SUPP_TABLES: [&str; 7] = [
    "BaseItemTypes",
    "PassiveKeystoneList",
    "PassiveSkills",
    "SkillGems",
    "SkillGemsForUniqueStat",
    "UniqueJewelLimits",
    "Words",
];

const DIAMOND_BASE_ID: &str = "Metadata/Items/Jewels/JewelDiamond";
const JEWEL_ITEM_TYPE: &str = "jewel";

const FROM_NOTHING_NAME: &str = "From Nothing";
const PALE_SOVEREIGN_NAME: &str = "Pale Sovereign's Demand";
const PRISM_OF_BELIEF_NAME: &str = "Prism of Belief";

const MOD_FROM_NOTHING: &str = "JewelUniqueAllocateDisconnectedPassivesAroundKeystone";
const STAT_FROM_NOTHING_KEYSTONE: &str =
    "local_unique_jewel_disconnected_passives_can_be_allocated_around_keystone_hash";
const STAT_JEWEL_RADIUS: &str = "local_jewel_effect_base_radius";

const MOD_PRISM_OF_BELIEF: &str = "UniqueJewelSpecificSkillLevelBonus1";
const STAT_PRISM_SKILL: &str = "unique_jewel_specific_skill_level_+_skill";
const STAT_PRISM_LEVEL: &str = "unique_jewel_specific_skill_level_+_level";

const MOD_AFFINITY_LESSER: &str = "UniqueConquerorJewelLesserAffinity1";
const MOD_AFFINITY_MODERATE: &str = "UniqueConquerorJewelModerateAffinity1";
const MOD_AFFINITY_GREATER: &str = "UniqueConquerorJewelGreaterAffinity1";
const STAT_AFFINITY_LESSER: &str = "unique_jewel_conquerors_demand_lesser_affinity_selection";
const STAT_AFFINITY_MEDIUM: &str = "unique_jewel_conquerors_demand_medium_affinity_selection";
const STAT_AFFINITY_GREATER: &str = "unique_jewel_conquerors_demand_greater_affinity_selection";

type ModStatRanges = BTreeMap<String, (i32, i32)>;
type ModStatsById = BTreeMap<String, ModStatRanges>;

pub(crate) fn project(
    legacy_uniques_path: &Path,
    facts: &mut VerifiedFacts,
    sd_supp: &selected::Input,
    descriptions: &VerifiedDescriptions,
    jewel_radii_bytes: &[u8],
    jewel_tables_bytes: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let legacy_bytes = read_regular(legacy_uniques_path)?;
    let legacy_doc = strict_json(&legacy_bytes)
        .map_err(|e| format!("uniques: invalid legacy uniques.json: {e}"))?;
    let legacy_meta = legacy_doc.get("_meta").cloned().unwrap_or(Value::Null);
    let mut legacy_def: UniquesDef = serde_json::from_value(legacy_doc)
        .map_err(|e| format!("uniques: legacy uniques DTO: {e}"))?;

    facts.ensure_tables(&FACTS_TABLES)?;
    let tables = Tables::selected(facts, &FACTS_TABLES)?;
    let supp = sd_supp.tables(&SUPP_TABLES)?;

    let diamond_base = resolve_diamond_base(&tables)?;
    let limits = resolve_jewel_limits(&supp)?;
    let mods = index_mods(&tables)?;
    let radii: JewelRadiiDef = serde_json::from_slice(jewel_radii_bytes)
        .map_err(|e| format!("uniques: invalid jewel_radii.json: {e}"))?;

    let mut generated = Vec::new();
    generated.push(build_from_nothing(
        &diamond_base,
        &limits,
        &mods,
        &supp,
        descriptions,
        &radii,
    )?);
    if let Some(jt_bytes) = jewel_tables_bytes {
        let jt_doc = strict_json(jt_bytes)
            .map_err(|e| format!("uniques: invalid jewel_tables.json: {e}"))?;
        let affinities: AffinityTablesDef = serde_json::from_value(jt_doc["affinities"].clone())
            .map_err(|e| format!("uniques: jewel_tables.affinities: {e}"))?;
        generated.push(build_pale_sovereign(
            &diamond_base,
            &limits,
            &mods,
            descriptions,
            &affinities,
        )?);
    }
    generated.push(build_prism_of_belief(
        &diamond_base,
        &limits,
        &mods,
        &supp,
        descriptions,
    )?);

    let existing_names: BTreeSet<String> = legacy_def
        .uniques
        .iter()
        .map(|entry| entry.name.clone())
        .collect();
    let generated_names: Vec<String> = generated.iter().map(|entry| entry.name.clone()).collect();
    for entry in &generated {
        require(
            !existing_names.contains(&entry.name),
            &format!(
                "uniques: generated entry {:?} collides with legacy compat_seed entry",
                entry.name
            ),
        )?;
    }

    legacy_def.uniques.extend(generated);
    // Preserve exact relative order for same-(item_type, name) legacy entries
    // (e.g. Grand Spectrum Ruby/Emerald/Sapphire) via stable sort.
    legacy_def
        .uniques
        .sort_by(|a, b| (&a.item_type, &a.name).cmp(&(&b.item_type, &b.name)));

    let output = json!({
        "_meta": {
            "schema": schema_id::UNIQUES,
            "generator": GENERATOR,
            "facts_manifest_sha256": sha256_hex(&facts.manifest_bytes),
            "descriptions_sha256": descriptions.descriptions_sha256(),
            "facts_generated": generated_names,
            "legacy_compatibility": {
                "file": "overlay/uniques.json",
                "bytes": legacy_bytes.len(),
                "sha256": sha256_hex(&legacy_bytes),
                "metadata": legacy_meta,
            },
        },
        "uniques": legacy_def.uniques,
    });
    let _: UniquesDef = serde_json::from_value(output.clone())
        .map_err(|e| format!("uniques: output DTO validation failed: {e}"))?;
    pretty_bytes(&output)
}

fn build_from_nothing(
    diamond_base: &str,
    limits: &BTreeMap<String, u32>,
    mods: &ModStatsById,
    supp: &Tables<'_>,
    descriptions: &VerifiedDescriptions,
    radii: &JewelRadiiDef,
) -> Result<UniqueDef, String> {
    let limit = required_limit(limits, FROM_NOTHING_NAME)?;
    let mod_stats = mods
        .get(MOD_FROM_NOTHING)
        .ok_or_else(|| format!("uniques: missing Mod {MOD_FROM_NOTHING}"))?;
    require(
        mod_stats.contains_key(STAT_FROM_NOTHING_KEYSTONE),
        &format!("uniques: {MOD_FROM_NOTHING} missing stat {STAT_FROM_NOTHING_KEYSTONE}"),
    )?;
    let &(radius_min, radius_max) = mod_stats
        .get(STAT_JEWEL_RADIUS)
        .ok_or_else(|| format!("uniques: {MOD_FROM_NOTHING} missing stat {STAT_JEWEL_RADIUS}"))?;
    require(
        radius_min == radius_max && radius_min > 0,
        &format!(
            "uniques: {MOD_FROM_NOTHING} {STAT_JEWEL_RADIUS} must be a fixed positive radius, got {radius_min}..={radius_max}"
        ),
    )?;
    let radius_u32 = u32::try_from(radius_min).map_err(|_| "negative radius")?;
    let radius_label = resolve_circle_radius_label(radii, radius_u32)?;

    let template = csd_template(descriptions, &[STAT_FROM_NOTHING_KEYSTONE], &["#"])?;
    // Game CSD templates encode line breaks as literal two-character `\n` escapes.
    let single_line = template.replace("\\n", " ").replace('\n', " ");
    let placeholder = if single_line.contains("{}") {
        "{}"
    } else if single_line.contains("{0}") {
        "{0}"
    } else {
        return Err(format!(
            "uniques: unexpected CSD template for {STAT_FROM_NOTHING_KEYSTONE}: {single_line:?}"
        ));
    };

    let mut keystones = BTreeSet::new();
    for row_idx in 0..supp.len("PassiveKeystoneList") {
        let row = supp.row("PassiveKeystoneList", row_idx)?;
        let passive_idx = req_usize(
            &row["Passive"],
            &format!("PassiveKeystoneList/{row_idx}.Passive"),
        )?;
        let passive = supp.row("PassiveSkills", passive_idx)?;
        let is_keystone = passive["IsKeystone"].as_bool().unwrap_or(false);
        require(
            is_keystone,
            &format!(
                "uniques: PassiveKeystoneList/{row_idx} -> PassiveSkills/{passive_idx} is not a keystone"
            ),
        )?;
        let name = req_nonempty_str(
            &passive["Name"],
            &format!("PassiveSkills/{passive_idx}.Name"),
        )?;
        keystones.insert(name.to_owned());
    }
    require(
        !keystones.is_empty(),
        "uniques: PassiveKeystoneList yielded zero keystones",
    )?;

    let variants: Vec<String> = keystones.into_iter().collect();
    let mut lines = Vec::with_capacity(variants.len() * 2 + 6);
    lines.push(FROM_NOTHING_NAME.to_owned());
    lines.push(diamond_base.to_owned());
    for name in &variants {
        lines.push(format!("Variant: {name}"));
    }
    lines.push("Selected Variant: 1".to_owned());
    lines.push(format!("Radius: {radius_label}"));
    lines.push(format!("Limited to: {limit}"));
    lines.push("Implicits: 0".to_owned());
    for (idx, name) in variants.iter().enumerate() {
        let ordinal = idx + 1;
        let rendered = single_line.replacen(placeholder, name, 1);
        lines.push(format!("{{variant:{ordinal}}}{rendered}"));
    }

    Ok(UniqueDef {
        name: FROM_NOTHING_NAME.to_owned(),
        base: diamond_base.to_owned(),
        item_type: JEWEL_ITEM_TYPE.to_owned(),
        raw: format!("{}\n", lines.join("\n")),
        variants,
        league: None,
        source: None,
        upgrade: None,
    })
}

fn build_pale_sovereign(
    diamond_base: &str,
    limits: &BTreeMap<String, u32>,
    mods: &ModStatsById,
    descriptions: &VerifiedDescriptions,
    affinities: &AffinityTablesDef,
) -> Result<UniqueDef, String> {
    let limit = required_limit(limits, PALE_SOVEREIGN_NAME)?;
    let tier_specs = [
        ("Lesser", MOD_AFFINITY_LESSER, STAT_AFFINITY_LESSER),
        ("Medium", MOD_AFFINITY_MODERATE, STAT_AFFINITY_MEDIUM),
        ("Greater", MOD_AFFINITY_GREATER, STAT_AFFINITY_GREATER),
    ];

    let mut tier_templates = BTreeMap::new();
    let mut expected_counts = BTreeMap::new();
    for (tier, mod_id, stat_id) in tier_specs {
        let mod_stats = mods
            .get(mod_id)
            .ok_or_else(|| format!("uniques: missing Mod {mod_id}"))?;
        let &(min, max) = mod_stats
            .get(stat_id)
            .ok_or_else(|| format!("uniques: {mod_id} missing stat {stat_id}"))?;
        require(
            min == 1 && max >= 1,
            &format!("uniques: {mod_id}.{stat_id} expected 1..=N, got {min}..={max}"),
        )?;
        expected_counts.insert(tier, usize::try_from(max).map_err(|_| "invalid count")?);

        let template = csd_template(descriptions, &[stat_id], &["#"])?;
        require(
            template.contains("{0}"),
            &format!("uniques: unexpected CSD template for {stat_id}: {template:?}"),
        )?;
        tier_templates.insert(tier, template);
    }

    let mut by_tier: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for entry in &affinities.entries {
        let tier = match entry.tier.as_str() {
            "Lesser" => "Lesser",
            "Medium" => "Medium",
            "Greater" => "Greater",
            other => {
                return Err(format!(
                    "uniques: unknown affinity tier {other:?} on {}",
                    entry.id
                ));
            }
        };
        by_tier.entry(tier).or_default().push(entry.id.clone());
    }
    for (tier, _, _) in tier_specs {
        let list = by_tier
            .get_mut(tier)
            .ok_or_else(|| format!("uniques: missing affinity entries for tier {tier}"))?;
        list.sort();
        list.dedup();
        let expected = expected_counts[tier];
        require(
            list.len() == expected,
            &format!(
                "uniques: {PALE_SOVEREIGN_NAME} tier {tier} count mismatch: affinities={} vs mod max={expected}",
                list.len()
            ),
        )?;
    }

    let lesser = &by_tier["Lesser"];
    let medium = &by_tier["Medium"];
    let greater = &by_tier["Greater"];
    let mut variants = Vec::with_capacity(lesser.len() + medium.len() + greater.len());
    variants.extend(lesser.iter().cloned());
    variants.extend(medium.iter().cloned());
    variants.extend(greater.iter().cloned());

    let mut lines = Vec::with_capacity(variants.len() * 2 + 8);
    lines.push(PALE_SOVEREIGN_NAME.to_owned());
    lines.push(diamond_base.to_owned());
    lines.push("Version: Lesser + Moderate".to_owned());
    lines.push("Version: Lesser + Moderate + Greater".to_owned());
    lines.push("Selected Version: 1".to_owned());
    lines.push("Selected Variant: 1".to_owned());
    for name in &variants {
        lines.push(format!("Variant: {name}"));
    }
    lines.push(format!("Limited to: {limit}"));
    lines.push("Implicits: 0".to_owned());

    let mut ordinal = 1usize;
    for (tier, group, version_tag, list) in [
        ("Lesser", 1u32, "", lesser),
        ("Medium", 2u32, "", medium),
        ("Greater", 3u32, "{version:2}", greater),
    ] {
        let template = &tier_templates[tier];
        for name in list {
            let rendered = template.replacen("{0}", name, 1);
            lines.push(format!(
                "{{variant:{ordinal}}}{{group:{group}}}{version_tag}{rendered}"
            ));
            ordinal += 1;
        }
    }

    Ok(UniqueDef {
        name: PALE_SOVEREIGN_NAME.to_owned(),
        base: diamond_base.to_owned(),
        item_type: JEWEL_ITEM_TYPE.to_owned(),
        raw: format!("{}\n", lines.join("\n")),
        variants,
        league: None,
        source: None,
        upgrade: None,
    })
}

fn build_prism_of_belief(
    diamond_base: &str,
    limits: &BTreeMap<String, u32>,
    mods: &ModStatsById,
    supp: &Tables<'_>,
    descriptions: &VerifiedDescriptions,
) -> Result<UniqueDef, String> {
    let limit = required_limit(limits, PRISM_OF_BELIEF_NAME)?;
    let mod_stats = mods
        .get(MOD_PRISM_OF_BELIEF)
        .ok_or_else(|| format!("uniques: missing Mod {MOD_PRISM_OF_BELIEF}"))?;
    require(
        mod_stats.contains_key(STAT_PRISM_SKILL),
        &format!("uniques: {MOD_PRISM_OF_BELIEF} missing stat {STAT_PRISM_SKILL}"),
    )?;
    let &(level_min, level_max) = mod_stats
        .get(STAT_PRISM_LEVEL)
        .ok_or_else(|| format!("uniques: {MOD_PRISM_OF_BELIEF} missing stat {STAT_PRISM_LEVEL}"))?;
    require(
        level_min >= 1 && level_max >= level_min,
        &format!(
            "uniques: {MOD_PRISM_OF_BELIEF} {STAT_PRISM_LEVEL} must be positive range, got {level_min}..={level_max}"
        ),
    )?;
    let range_text = if level_min == level_max {
        level_min.to_string()
    } else {
        format!("({level_min}-{level_max})")
    };

    let template = csd_template(
        descriptions,
        &[STAT_PRISM_LEVEL, STAT_PRISM_SKILL],
        &["1|#", "#"],
    )?;
    require(
        template.contains("{0}") && template.contains("{1}"),
        &format!("uniques: unexpected CSD template for Prism of Belief: {template:?}"),
    )?;

    let mut skills = BTreeSet::new();
    for row_idx in 0..supp.len("SkillGemsForUniqueStat") {
        let row = supp.row("SkillGemsForUniqueStat", row_idx)?;
        let override_name = row
            .get("Unknown0")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let resolved = if let Some(name) = override_name {
            name.to_owned()
        } else {
            let gems = row["SkillGems"].as_array().ok_or_else(|| {
                format!("uniques: SkillGemsForUniqueStat/{row_idx}.SkillGems must be array")
            })?;
            require(
                !gems.is_empty(),
                &format!("uniques: SkillGemsForUniqueStat/{row_idx}.SkillGems is empty"),
            )?;
            let gem_idx = req_usize(
                &gems[0],
                &format!("SkillGemsForUniqueStat/{row_idx}.SkillGems[0]"),
            )?;
            let gem = supp.row("SkillGems", gem_idx)?;
            let bit_idx = req_usize(
                &gem["BaseItemType"],
                &format!("SkillGems/{gem_idx}.BaseItemType"),
            )?;
            let bit = supp.row("BaseItemTypes", bit_idx)?;
            req_nonempty_str(&bit["Name"], &format!("BaseItemTypes/{bit_idx}.Name"))?.to_owned()
        };
        require(
            !resolved.contains("[DNT") && !resolved.contains("{0}"),
            &format!(
                "uniques: SkillGemsForUniqueStat/{row_idx} resolved placeholder name {resolved:?}"
            ),
        )?;
        skills.insert(resolved);
    }
    require(
        !skills.is_empty(),
        "uniques: SkillGemsForUniqueStat yielded zero skills",
    )?;

    let variants: Vec<String> = skills.into_iter().collect();
    let mut lines = Vec::with_capacity(variants.len() * 2 + 5);
    lines.push(PRISM_OF_BELIEF_NAME.to_owned());
    lines.push(diamond_base.to_owned());
    for name in &variants {
        lines.push(format!("Variant: {name}"));
    }
    lines.push("Selected Variant: 1".to_owned());
    lines.push(format!("Limited to: {limit}"));
    lines.push("Implicits: 0".to_owned());
    for (idx, name) in variants.iter().enumerate() {
        let ordinal = idx + 1;
        let rendered = template
            .replacen("{0}", &range_text, 1)
            .replacen("{1}", name, 1);
        lines.push(format!("{{variant:{ordinal}}}{rendered}"));
    }

    Ok(UniqueDef {
        name: PRISM_OF_BELIEF_NAME.to_owned(),
        base: diamond_base.to_owned(),
        item_type: JEWEL_ITEM_TYPE.to_owned(),
        raw: format!("{}\n", lines.join("\n")),
        variants,
        league: None,
        source: None,
        upgrade: None,
    })
}

fn resolve_diamond_base(tables: &Tables<'_>) -> Result<String, String> {
    for row_idx in 0..tables.len("BaseItemTypes") {
        let row = tables.row("BaseItemTypes", row_idx)?;
        if row["Id"].as_str() == Some(DIAMOND_BASE_ID) {
            return Ok(
                req_nonempty_str(&row["Name"], &format!("BaseItemTypes/{row_idx}.Name"))?
                    .to_owned(),
            );
        }
    }
    Err(format!("uniques: missing BaseItemTypes {DIAMOND_BASE_ID}"))
}

fn resolve_jewel_limits(supp: &Tables<'_>) -> Result<BTreeMap<String, u32>, String> {
    let mut out = BTreeMap::new();
    for row_idx in 0..supp.len("UniqueJewelLimits") {
        let row = supp.row("UniqueJewelLimits", row_idx)?;
        let word_idx = req_usize(
            &row["JewelName"],
            &format!("UniqueJewelLimits/{row_idx}.JewelName"),
        )?;
        let word = supp.row("Words", word_idx)?;
        let name = req_nonempty_str(&word["Text"], &format!("Words/{word_idx}.Text"))?;
        let limit = row["Limit"]
            .as_u64()
            .and_then(|v| u32::try_from(v).ok())
            .filter(|&v| v > 0)
            .ok_or_else(|| format!("UniqueJewelLimits/{row_idx}.Limit must be positive u32"))?;
        out.insert(name.to_owned(), limit);
    }
    Ok(out)
}

fn required_limit(limits: &BTreeMap<String, u32>, name: &str) -> Result<u32, String> {
    limits
        .get(name)
        .copied()
        .ok_or_else(|| format!("uniques: {name:?} missing from UniqueJewelLimits"))
}

fn index_mods(tables: &Tables<'_>) -> Result<ModStatsById, String> {
    let needed = [
        MOD_FROM_NOTHING,
        MOD_PRISM_OF_BELIEF,
        MOD_AFFINITY_LESSER,
        MOD_AFFINITY_MODERATE,
        MOD_AFFINITY_GREATER,
    ];
    let mut out = BTreeMap::new();
    for row_idx in 0..tables.len("Mods") {
        let row = tables.row("Mods", row_idx)?;
        let Some(id) = row["Id"].as_str() else {
            continue;
        };
        if !needed.contains(&id) {
            continue;
        }
        let mut stats = BTreeMap::new();
        for slot in 1..=6 {
            let key = format!("Stat{slot}");
            let Some(stat_val) = row.get(&key) else {
                continue;
            };
            if stat_val.is_null() {
                continue;
            }
            let stat_idx = req_usize(stat_val, &format!("Mods/{row_idx}.{key}"))?;
            let stat_id = req_nonempty_str(
                &tables.row("Stats", stat_idx)?["Id"],
                &format!("Stats/{stat_idx}.Id"),
            )?;
            let min = req_i32(
                &row[format!("Stat{slot}Min")],
                &format!("Mods/{row_idx}.Stat{slot}Min"),
            )?;
            let max = req_i32(
                &row[format!("Stat{slot}Max")],
                &format!("Mods/{row_idx}.Stat{slot}Max"),
            )?;
            stats.insert(stat_id.to_owned(), (min, max));
        }
        out.insert(id.to_owned(), stats);
    }
    Ok(out)
}

fn resolve_circle_radius_label(radii: &JewelRadiiDef, outer: u32) -> Result<String, String> {
    let bands = radii
        .tree_versions
        .values()
        .next_back()
        .ok_or("uniques: jewel_radii.json has no tree_versions")?;
    let mut matches = bands
        .iter()
        .filter(|band| band.inner == 0 && band.outer == outer);
    let first = matches
        .next()
        .ok_or_else(|| format!("uniques: no named circle radius matching outer={outer}"))?;
    require(
        matches.next().is_none(),
        &format!("uniques: ambiguous circle radius outer={outer}"),
    )?;
    Ok(first.label.clone())
}

fn csd_template(
    descriptions: &VerifiedDescriptions,
    expected_ids: &[&str],
    expected_condition: &[&str],
) -> Result<String, String> {
    let records = descriptions.csd_document()["files"][GLOBAL_CSD]["records"]
        .as_array()
        .ok_or_else(|| format!("uniques: missing {GLOBAL_CSD} records in item descriptions"))?;
    let expected_ids_vec: Vec<&str> = expected_ids.to_vec();
    let expected_cond_vec: Vec<&str> = expected_condition.to_vec();
    for record in records {
        let Some(ids) = record["ids"].as_array() else {
            continue;
        };
        let ids_str: Vec<&str> = ids.iter().filter_map(Value::as_str).collect();
        if ids_str != expected_ids_vec {
            continue;
        }
        let Some(groups) = record["groups"].as_array() else {
            continue;
        };
        for group in groups {
            if !group["declared_language"].is_null() {
                continue;
            }
            let Some(branches) = group["branches"].as_array() else {
                continue;
            };
            for branch in branches {
                let cond: Vec<&str> = branch["condition_tokens_raw"]
                    .as_array()
                    .map(|arr| arr.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                if cond == expected_cond_vec
                    && let Some(template) = branch["template_raw"].as_str()
                {
                    return Ok(template.to_owned());
                }
            }
        }
    }
    Err(format!(
        "uniques: missing English CSD template for ids={expected_ids:?} cond={expected_condition:?}"
    ))
}

fn req_usize(value: &Value, label: &str) -> Result<usize, String> {
    value
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .ok_or_else(|| format!("uniques: {label} must be usize"))
}

fn req_i32(value: &Value, label: &str) -> Result<i32, String> {
    value
        .as_i64()
        .and_then(|v| i32::try_from(v).ok())
        .ok_or_else(|| format!("uniques: {label} must be i32"))
}

fn req_nonempty_str<'a>(value: &'a Value, label: &str) -> Result<&'a str, String> {
    value
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("uniques: {label} must be non-empty string"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facts::reader::{VerifiedFacts, selected};
    use pobr_data::catalog::jewel_tables::{AffinityEntryDef, AffinityTierDef, AffinityTypeDef};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn table_doc(name: &str, fields: &[&str], rows: Vec<Value>) -> Value {
        let columns: Vec<Value> = fields
            .iter()
            .enumerate()
            .map(|(i, f)| {
                json!({
                    "source_column": i,
                    "physical_fields": [f],
                    "schema": {"type": "i32"},
                })
            })
            .collect();
        let wrapped: Vec<Value> = rows
            .into_iter()
            .enumerate()
            .map(|(i, values)| json!({"_row": i, "values": values}))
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

    fn synthetic_inputs() -> (
        PathBuf,
        VerifiedFacts,
        selected::Input,
        VerifiedDescriptions,
        Vec<u8>,
        Vec<u8>,
    ) {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("pobr-pack-uniques-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let legacy_path = dir.join("uniques.json");
        std::fs::write(
            &legacy_path,
            serde_json::to_vec(&json!({
                "_meta": {"schema": "uniques/v1", "generator": "test"},
                "uniques": [
                    {
                        "name": "Controlled Metamorphosis",
                        "base": "Diamond",
                        "item_type": "jewel",
                        "raw": "Controlled Metamorphosis\nDiamond\nLimited to: 1\n"
                    },
                    {
                        "name": "The Adorned",
                        "base": "Diamond",
                        "item_type": "jewel",
                        "raw": "The Adorned\nDiamond\nLimited to: 1\n"
                    }
                ]
            }))
            .unwrap(),
        )
        .unwrap();

        let mut facts_docs = BTreeMap::new();
        facts_docs.insert(
            "tables/BaseItemTypes.json".into(),
            table_doc(
                "BaseItemTypes",
                &["Id", "Name"],
                vec![
                    json!({"Id": DIAMOND_BASE_ID, "Name": "Diamond"}),
                    json!({"Id": "Metadata/Items/Gems/SkillGemEarthshatter", "Name": "Earthshatter"}),
                    json!({"Id": "Metadata/Items/Gems/SkillGemSummonBeast", "Name": "Companion: {0}"}),
                ],
            ),
        );
        facts_docs.insert(
            "tables/Stats.json".into(),
            table_doc(
                "Stats",
                &["Id"],
                vec![
                    json!({"Id": STAT_FROM_NOTHING_KEYSTONE}),
                    json!({"Id": STAT_JEWEL_RADIUS}),
                    json!({"Id": STAT_PRISM_SKILL}),
                    json!({"Id": STAT_PRISM_LEVEL}),
                    json!({"Id": STAT_AFFINITY_LESSER}),
                    json!({"Id": STAT_AFFINITY_MEDIUM}),
                    json!({"Id": STAT_AFFINITY_GREATER}),
                ],
            ),
        );
        facts_docs.insert(
            "tables/Mods.json".into(),
            table_doc(
                "Mods",
                &[
                    "Id", "Stat1", "Stat1Min", "Stat1Max", "Stat2", "Stat2Min", "Stat2Max",
                ],
                vec![
                    json!({
                        "Id": MOD_FROM_NOTHING,
                        "Stat1": 0, "Stat1Min": 0, "Stat1Max": 0,
                        "Stat2": 1, "Stat2Min": 1000, "Stat2Max": 1000
                    }),
                    json!({
                        "Id": MOD_PRISM_OF_BELIEF,
                        "Stat1": 2, "Stat1Min": 0, "Stat1Max": 0,
                        "Stat2": 3, "Stat2Min": 1, "Stat2Max": 3
                    }),
                    json!({
                        "Id": MOD_AFFINITY_LESSER,
                        "Stat1": 4, "Stat1Min": 1, "Stat1Max": 2,
                        "Stat2": null, "Stat2Min": 0, "Stat2Max": 0
                    }),
                    json!({
                        "Id": MOD_AFFINITY_MODERATE,
                        "Stat1": 5, "Stat1Min": 1, "Stat1Max": 1,
                        "Stat2": null, "Stat2Min": 0, "Stat2Max": 0
                    }),
                    json!({
                        "Id": MOD_AFFINITY_GREATER,
                        "Stat1": 6, "Stat1Min": 1, "Stat1Max": 1,
                        "Stat2": null, "Stat2Min": 0, "Stat2Max": 0
                    }),
                ],
            ),
        );
        let facts = VerifiedFacts {
            root: dir.clone(),
            manifest: json!({"source_identity": {"game_patch": "1.0.0.4.3"}}),
            manifest_bytes: b"{}".to_vec(),
            documents: facts_docs,
            bytes: BTreeMap::new(),
        };

        let mut supp_docs = BTreeMap::new();
        supp_docs.insert(
            "tables/BaseItemTypes.json".into(),
            table_doc(
                "BaseItemTypes",
                &["Id", "Name"],
                vec![
                    json!({"Id": DIAMOND_BASE_ID, "Name": "Diamond"}),
                    json!({"Id": "Metadata/Items/Gems/SkillGemEarthshatter", "Name": "Earthshatter"}),
                    json!({"Id": "Metadata/Items/Gems/SkillGemSummonBeast", "Name": "Companion: {0}"}),
                ],
            ),
        );
        supp_docs.insert(
            "tables/SkillGems.json".into(),
            table_doc(
                "SkillGems",
                &["BaseItemType"],
                vec![json!({"BaseItemType": 1}), json!({"BaseItemType": 2})],
            ),
        );
        supp_docs.insert(
            "tables/SkillGemsForUniqueStat.json".into(),
            table_doc(
                "SkillGemsForUniqueStat",
                &["Index", "SkillGems", "Unknown0"],
                vec![
                    json!({"Index": 1, "SkillGems": [0], "Unknown0": ""}),
                    json!({"Index": 2, "SkillGems": [1], "Unknown0": "Tamed Companion"}),
                    json!({"Index": 3, "SkillGems": [1], "Unknown0": "Tamed Companion"}),
                ],
            ),
        );
        supp_docs.insert(
            "tables/PassiveSkills.json".into(),
            table_doc(
                "PassiveSkills",
                &["Id", "Name", "IsKeystone"],
                vec![
                    json!({"Id": "avatar_of_fire", "Name": "Avatar of Fire", "IsKeystone": true}),
                    json!({"Id": "trarthan", "Name": "Trarthan Ingenuity", "IsKeystone": true}),
                ],
            ),
        );
        supp_docs.insert(
            "tables/PassiveKeystoneList.json".into(),
            table_doc(
                "PassiveKeystoneList",
                &["Passive", "DisplayText"],
                vec![
                    json!({"Passive": 1, "DisplayText": "[TrarthanRebellionTechnique|Trarthan Rebellion Technique]"}),
                    json!({"Passive": 0, "DisplayText": "[AvatarOfFire|Avatar of Fire]"}),
                ],
            ),
        );
        supp_docs.insert(
            "tables/Words.json".into(),
            table_doc(
                "Words",
                &["Text"],
                vec![
                    json!({"Text": FROM_NOTHING_NAME}),
                    json!({"Text": PALE_SOVEREIGN_NAME}),
                    json!({"Text": PRISM_OF_BELIEF_NAME}),
                ],
            ),
        );
        supp_docs.insert(
            "tables/UniqueJewelLimits.json".into(),
            table_doc(
                "UniqueJewelLimits",
                &["JewelName", "Limit"],
                vec![
                    json!({"JewelName": 0, "Limit": 1}),
                    json!({"JewelName": 1, "Limit": 1}),
                    json!({"JewelName": 2, "Limit": 1}),
                ],
            ),
        );
        let supp = selected::Input {
            manifest: json!({}),
            manifest_bytes: b"{}".to_vec(),
            documents: supp_docs,
        };

        let csd_doc = json!({
            "files": {
                GLOBAL_CSD: {
                    "records": [
                        {
                            "ids": [STAT_FROM_NOTHING_KEYSTONE],
                            "groups": [{
                                "declared_language": null,
                                "branches": [{
                                    "condition_tokens_raw": ["#"],
                                    "template_raw": "Passives in Radius of {} can be Allocated\\nwithout being connected to your tree"
                                }]
                            }]
                        },
                        {
                            "ids": [STAT_PRISM_LEVEL, STAT_PRISM_SKILL],
                            "groups": [{
                                "declared_language": null,
                                "branches": [{
                                    "condition_tokens_raw": ["1|#", "#"],
                                    "template_raw": "+{0} to Level of all {1} Skills"
                                }]
                            }]
                        },
                        {
                            "ids": [STAT_AFFINITY_LESSER],
                            "groups": [{
                                "declared_language": null,
                                "branches": [{
                                    "condition_tokens_raw": ["#"],
                                    "template_raw": "Grants {0}"
                                }]
                            }]
                        },
                        {
                            "ids": [STAT_AFFINITY_MEDIUM],
                            "groups": [{
                                "declared_language": null,
                                "branches": [{
                                    "condition_tokens_raw": ["#"],
                                    "template_raw": "Grants {0}"
                                }]
                            }]
                        },
                        {
                            "ids": [STAT_AFFINITY_GREATER],
                            "groups": [{
                                "declared_language": null,
                                "branches": [{
                                    "condition_tokens_raw": ["#"],
                                    "template_raw": "Grants {0}"
                                }]
                            }]
                        }
                    ]
                }
            }
        });
        let descriptions = VerifiedDescriptions::for_test(csd_doc);
        let radii_bytes = serde_json::to_vec(&JewelRadiiDef::default()).unwrap();
        let jt_bytes = serde_json::to_vec(&json!({
            "affinities": AffinityTablesDef {
                tiers: vec![
                    AffinityTierDef { id: "Lesser".into(), bonus_count: 3, affinity_count: 2, selector_stat: STAT_AFFINITY_LESSER.into() },
                    AffinityTierDef { id: "Medium".into(), bonus_count: 5, affinity_count: 1, selector_stat: STAT_AFFINITY_MEDIUM.into() },
                    AffinityTierDef { id: "Greater".into(), bonus_count: 7, affinity_count: 1, selector_stat: STAT_AFFINITY_GREATER.into() },
                ],
                types: vec![AffinityTypeDef {
                    tag: "fire".into(),
                    item_count_stat: "x".into(),
                    tracking_stat: "y".into(),
                }],
                entries: vec![
                    AffinityEntryDef { id: "Lesser Molten Affinity".into(), tier: "Lesser".into(), tag: "fire".into(), key: 2, bonuses: vec![] },
                    AffinityEntryDef { id: "Lesser Glacial Affinity".into(), tier: "Lesser".into(), tag: "fire".into(), key: 1, bonuses: vec![] },
                    AffinityEntryDef { id: "Moderate Impact Affinity".into(), tier: "Medium".into(), tag: "fire".into(), key: 1, bonuses: vec![] },
                    AffinityEntryDef { id: "Greater Glacial Affinity".into(), tier: "Greater".into(), tag: "fire".into(), key: 1, bonuses: vec![] },
                ],
            }
        }))
        .unwrap();

        (
            legacy_path,
            facts,
            supp,
            descriptions,
            radii_bytes,
            jt_bytes,
        )
    }

    #[test]
    fn projects_three_lookup_diamonds_and_merges_sorted_with_legacy() {
        let (legacy_path, mut facts, supp, descriptions, radii_bytes, jt_bytes) =
            synthetic_inputs();
        let out = project(
            &legacy_path,
            &mut facts,
            &supp,
            &descriptions,
            &radii_bytes,
            Some(&jt_bytes),
        )
        .expect("project uniques");
        let parsed: UniquesDef = serde_json::from_slice(&out).expect("parse UniquesDef");
        let names: Vec<&str> = parsed.uniques.iter().map(|u| u.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Controlled Metamorphosis",
                "From Nothing",
                "Pale Sovereign's Demand",
                "Prism of Belief",
                "The Adorned",
            ]
        );

        let from_nothing = &parsed.uniques[1];
        assert_eq!(
            from_nothing.variants,
            ["Avatar of Fire", "Trarthan Ingenuity"]
        );
        assert!(from_nothing.raw.contains("Radius: Small\n"));
        assert!(from_nothing.raw.contains("Limited to: 1\n"));
        assert!(from_nothing.raw.contains(
            "{variant:2}Passives in Radius of Trarthan Ingenuity can be Allocated without being connected to your tree"
        ));

        let pale = &parsed.uniques[2];
        assert_eq!(
            pale.variants,
            [
                "Lesser Glacial Affinity",
                "Lesser Molten Affinity",
                "Moderate Impact Affinity",
                "Greater Glacial Affinity",
            ]
        );
        assert!(pale.raw.contains("Version: Lesser + Moderate\n"));
        assert!(pale.raw.contains("Version: Lesser + Moderate + Greater\n"));
        assert!(
            pale.raw
                .contains("{variant:1}{group:1}Grants Lesser Glacial Affinity\n")
        );
        assert!(
            pale.raw
                .contains("{variant:3}{group:2}Grants Moderate Impact Affinity\n")
        );
        assert!(
            pale.raw
                .contains("{variant:4}{group:3}{version:2}Grants Greater Glacial Affinity\n")
        );

        let prism = &parsed.uniques[3];
        assert_eq!(prism.variants, ["Earthshatter", "Tamed Companion"]);
        assert!(
            prism
                .raw
                .contains("{variant:1}+(1-3) to Level of all Earthshatter Skills\n")
        );
        assert!(
            prism
                .raw
                .contains("{variant:2}+(1-3) to Level of all Tamed Companion Skills\n")
        );
        let _ = std::fs::remove_dir_all(legacy_path.parent().unwrap());
    }

    #[test]
    fn rejects_affinity_count_mismatch_between_mods_and_table() {
        let (legacy_path, mut facts, supp, descriptions, radii_bytes, _) = synthetic_inputs();
        let bad_jt = serde_json::to_vec(&json!({
            "affinities": AffinityTablesDef {
                tiers: vec![],
                types: vec![],
                entries: vec![
                    AffinityEntryDef { id: "Lesser Molten Affinity".into(), tier: "Lesser".into(), tag: "fire".into(), key: 1, bonuses: vec![] },
                    AffinityEntryDef { id: "Moderate Impact Affinity".into(), tier: "Medium".into(), tag: "fire".into(), key: 1, bonuses: vec![] },
                    AffinityEntryDef { id: "Greater Glacial Affinity".into(), tier: "Greater".into(), tag: "fire".into(), key: 1, bonuses: vec![] },
                ],
            }
        }))
        .unwrap();
        let err = project(
            &legacy_path,
            &mut facts,
            &supp,
            &descriptions,
            &radii_bytes,
            Some(&bad_jt),
        )
        .expect_err("must reject Lesser count 1 != mod max 2");
        assert!(err.contains("count mismatch"), "{err}");
        let _ = std::fs::remove_dir_all(legacy_path.parent().unwrap());
    }
}
