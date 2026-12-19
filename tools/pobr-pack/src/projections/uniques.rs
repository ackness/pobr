//! Unique-item catalog assembly (`overlay/uniques.json`, schema `uniques/v1`).
//!
//! Preserves the legacy `compat_seed` unique catalog verbatim while projecting:
//! 1. The three lookup-table Diamond jewels directly from target `facts` + CSD:
//!    - `From Nothing` (`PassiveKeystoneList` + `PassiveSkills` + `PassiveJewelRadii`
//!      + `JewelUniqueAllocateDisconnectedPassivesAroundKeystone` + `UniqueJewelLimits`);
//!    - `Pale Sovereign's Demand` (`Affinities` / `AffinityTiers` / `AffinityStats`
//!      + `UniqueConquerorJewel{Lesser,Moderate,Greater}Affinity1` + `UniqueJewelLimits`);
//!    - `Prism of Belief` (`SkillGemsForUniqueStat` + `SkillGems` + `BaseItemTypes`
//!      + `UniqueJewelSpecificSkillLevelBonus1` + `UniqueJewelLimits`).
//! 2. Curated 1.0/Abyssal uniques declared in `rules/policies/uniques.json`
//!    (fixed and dynamic-pool entries), resolving base names, item classes,
//!    base implicits, granted skills (`ModGrantedSkills` -> `SkillGems`),
//!    jewel limits (`UniqueJewelLimits`), roll ranges (`Mods`), and prose
//!    (`stat_descriptions.csd`) directly from target `facts`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use pobr_data::catalog::item_overlay::{UniqueDef, UniquesDef};
use pobr_data::catalog::jewel_radii::JewelRadiiDef;
use pobr_data::catalog::jewel_tables::AffinityTablesDef;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::facts::reader::{Tables, VerifiedFacts, selected};
use crate::facts::trust::{read_regular, require, strict_json};
use crate::ordinary_facts::{CsdRenderer, VerifiedDescriptions, compact_bytes};
use crate::raw_source::sha256_hex;
use crate::schema_id;

const GENERATOR: &str = "pobr-pack uniques";
const POLICY_SCHEMA: &str = "pobr-uniques-policy/v1";
const GLOBAL_CSD: &str = "Data/StatDescriptions/stat_descriptions.csd";

const FACTS_TABLES: [&str; 6] = [
    "BaseItemTypes",
    "ItemClasses",
    "Mods",
    "SkillGems",
    "Stats",
    "Tags",
];
const SUPP_TABLES: [&str; 8] = [
    "BaseItemTypes",
    "ModGrantedSkills",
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UniquesPolicy {
    schema: String,
    statement: String,
    #[serde(default)]
    implicit_display_skills: BTreeMap<String, String>,
    #[serde(default)]
    unrendered_stats: BTreeSet<String>,
    item_class_to_type: BTreeMap<String, String>,
    entries: Vec<CuratedUniqueSpec>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CuratedUniqueSpec {
    name: String,
    base_item_id: String,
    #[serde(default)]
    extra_implicit_mod_ids: Vec<String>,
    #[serde(default)]
    granted_skill_mod_ids: Vec<String>,
    #[serde(default)]
    explicit_mod_ids: Vec<String>,
    #[serde(default)]
    limited_to_from_table: bool,
    #[serde(default)]
    mod_pools: Vec<ModPoolSpec>,
    #[serde(default)]
    provenance: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModPoolSpec {
    selector: ModPoolSelector,
    groups: Vec<u32>,
    #[serde(default)]
    desecrated: bool,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum ModPoolSelector {
    SpawnWeightTag {
        tag: String,
    },
    IdPrefixes {
        prefixes: Vec<String>,
        domain: i32,
        generation_type: i32,
    },
}

struct BaseItemRecord {
    name: String,
    item_class: String,
    implicit_mod_ids: Vec<String>,
}

struct ModRecord {
    id: String,
    domain: i32,
    generation_type: i32,
    stats: Vec<(String, i64, i64)>,
    spawn_weights: Vec<(String, i64)>,
}

struct FactsCatalog {
    bases: BTreeMap<String, BaseItemRecord>,
    mods_by_id: BTreeMap<String, usize>,
    mods: Vec<ModRecord>,
    skill_gem_names_by_base_id: BTreeMap<String, String>,
    mod_granted_skill_names: BTreeMap<String, String>,
}

pub(crate) fn validate_policy_doc(doc: Value) -> Result<(), String> {
    let policy: UniquesPolicy =
        serde_json::from_value(doc).map_err(|e| format!("uniques policy: {e}"))?;
    validate_policy(&policy)
}

pub(crate) fn project(
    legacy_uniques_path: &Path,
    policy_path: &Path,
    facts: &mut VerifiedFacts,
    sd_supp: &selected::Input,
    descriptions: &VerifiedDescriptions,
    jewel_radii_bytes: &[u8],
    jewel_tables_bytes: &[u8],
) -> Result<Vec<u8>, String> {
    let legacy_bytes = read_regular(legacy_uniques_path)?;
    let legacy_doc = strict_json(&legacy_bytes)
        .map_err(|e| format!("uniques: invalid legacy uniques.json: {e}"))?;
    let legacy_meta = legacy_doc.get("_meta").cloned().unwrap_or(Value::Null);
    let mut legacy_def: UniquesDef = serde_json::from_value(legacy_doc)
        .map_err(|e| format!("uniques: legacy uniques DTO: {e}"))?;

    let policy_bytes = read_regular(policy_path)?;
    let policy_sha256 = sha256_hex(&policy_bytes);
    let policy: UniquesPolicy = serde_json::from_value(strict_json(&policy_bytes)?)
        .map_err(|e| format!("uniques: invalid policy: {e}"))?;
    validate_policy(&policy)?;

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
    let jt_doc = strict_json(jewel_tables_bytes)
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
    generated.push(build_prism_of_belief(
        &diamond_base,
        &limits,
        &mods,
        sd_supp,
        &supp,
        descriptions,
    )?);

    let curated_names: Vec<String> = if !policy.entries.is_empty() {
        let catalog = build_facts_catalog(&tables, &supp)?;
        let renderer =
            CsdRenderer::global(descriptions.csd_document())?.with_plain_display_equivalence()?;
        let mut names = Vec::with_capacity(policy.entries.len());
        for spec in &policy.entries {
            names.push(spec.name.clone());
            generated.push(build_curated_unique(
                spec, &policy, &catalog, &limits, &renderer,
            )?);
        }
        names
    } else {
        Vec::new()
    };

    let existing_names: BTreeSet<String> = legacy_def
        .uniques
        .iter()
        .map(|entry| entry.name.clone())
        .collect();
    let mut seen_generated = BTreeSet::new();
    let generated_names: Vec<String> = generated.iter().map(|entry| entry.name.clone()).collect();
    for entry in &generated {
        require(
            !existing_names.contains(&entry.name),
            &format!(
                "uniques: generated entry {:?} collides with legacy compat_seed entry",
                entry.name
            ),
        )?;
        require(
            seen_generated.insert(entry.name.as_str()),
            &format!("uniques: duplicate generated entry {:?}", entry.name),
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
            "policy_sha256": policy_sha256,
            "facts_generated": generated_names,
            "policy_curated": curated_names,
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
    compact_bytes(&output)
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
    sd_supp: &selected::Input,
    supp: &Tables<'_>,
    descriptions: &VerifiedDescriptions,
) -> Result<UniqueDef, String> {
    sd_supp.column(
        "SkillGemsForUniqueStat",
        "Unknown0",
        &json!({
            "name": Value::Null,
            "type": "string",
            "array": false,
            "interval": false,
            "localized": true,
            "references": Value::Null,
        }),
    )?;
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
                gems.len() == 1,
                &format!(
                    "uniques: SkillGemsForUniqueStat/{row_idx}.SkillGems expected 1 gem, got {}",
                    gems.len()
                ),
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
        if let Some(prev) = out.insert(name.to_owned(), limit) {
            return Err(format!(
                "uniques: duplicate UniqueJewelLimits entry for {name:?} ({prev} vs {limit})"
            ));
        }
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
            if group["language_origin"].as_str() != Some("implicit-default")
                || !group["declared_language"].is_null()
            {
                continue;
            }
            let Some(branches) = group["branches"].as_array() else {
                continue;
            };
            for branch in branches {
                if !branch["restrictions_raw"]
                    .as_array()
                    .is_some_and(Vec::is_empty)
                {
                    continue;
                }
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

fn validate_policy(policy: &UniquesPolicy) -> Result<(), String> {
    require(
        policy.schema == POLICY_SCHEMA && !policy.statement.trim().is_empty(),
        "uniques: policy schema or statement mismatch",
    )?;
    let mut seen_names = BTreeSet::new();
    for entry in &policy.entries {
        require(
            !entry.name.trim().is_empty() && !entry.base_item_id.trim().is_empty(),
            "uniques: policy entry has empty name or base_item_id",
        )?;
        require(
            seen_names.insert(entry.name.as_str()),
            &format!("uniques: duplicate policy entry {:?}", entry.name),
        )?;
        require(
            !entry.explicit_mod_ids.is_empty() || !entry.mod_pools.is_empty(),
            &format!(
                "uniques: policy entry {:?} must declare explicit_mod_ids or mod_pools",
                entry.name
            ),
        )?;
        let mut seen_groups = BTreeSet::new();
        for pool in &entry.mod_pools {
            require(
                !pool.groups.is_empty(),
                &format!(
                    "uniques: policy entry {:?} has pool with empty groups",
                    entry.name
                ),
            )?;
            for &group in &pool.groups {
                require(
                    group > 0,
                    &format!(
                        "uniques: policy entry {:?} has non-positive pool group {group}",
                        entry.name
                    ),
                )?;
                require(
                    seen_groups.insert(group),
                    &format!(
                        "uniques: policy entry {:?} has duplicate pool group {group}",
                        entry.name
                    ),
                )?;
            }
            match &pool.selector {
                ModPoolSelector::SpawnWeightTag { tag } => {
                    require(
                        !tag.trim().is_empty(),
                        &format!(
                            "uniques: policy entry {:?} has empty spawn_weight_tag",
                            entry.name
                        ),
                    )?;
                }
                ModPoolSelector::IdPrefixes { prefixes, .. } => {
                    require(
                        !prefixes.is_empty() && prefixes.iter().all(|p| !p.trim().is_empty()),
                        &format!(
                            "uniques: policy entry {:?} has empty id_prefixes",
                            entry.name
                        ),
                    )?;
                }
            }
        }
    }
    Ok(())
}

fn build_facts_catalog(tables: &Tables<'_>, supp: &Tables<'_>) -> Result<FactsCatalog, String> {
    let mut item_classes = Vec::with_capacity(tables.len("ItemClasses"));
    for row_idx in 0..tables.len("ItemClasses") {
        let id = tables.row("ItemClasses", row_idx)?["Id"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        item_classes.push(id);
    }

    let mut stat_ids = Vec::with_capacity(tables.len("Stats"));
    for row_idx in 0..tables.len("Stats") {
        let id = tables.row("Stats", row_idx)?["Id"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        stat_ids.push(id);
    }

    let mut tag_ids = Vec::with_capacity(tables.len("Tags"));
    for row_idx in 0..tables.len("Tags") {
        let id = tables.row("Tags", row_idx)?["Id"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        tag_ids.push(id);
    }

    let mut mods = Vec::with_capacity(tables.len("Mods"));
    let mut mods_by_id = BTreeMap::new();
    let mut mod_id_by_row = Vec::with_capacity(tables.len("Mods"));
    for row_idx in 0..tables.len("Mods") {
        let row = tables.row("Mods", row_idx)?;
        let id = row["Id"].as_str().unwrap_or_default().to_owned();
        mod_id_by_row.push(id.clone());
        if id.is_empty() {
            continue;
        }
        let domain = row.get("Domain").and_then(Value::as_i64).unwrap_or(0) as i32;
        let generation_type = row
            .get("GenerationType")
            .and_then(Value::as_i64)
            .unwrap_or(0) as i32;
        let mut stats = Vec::new();
        for slot in 1..=6 {
            let key = format!("Stat{slot}");
            let Some(stat_val) = row.get(&key) else {
                continue;
            };
            if stat_val.is_null() {
                continue;
            }
            let stat_idx = req_usize(stat_val, &format!("Mods/{row_idx}.{key}"))?;
            let stat_id = stat_ids
                .get(stat_idx)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    format!("uniques: Mods/{row_idx}.{key} -> invalid Stats/{stat_idx}")
                })?;
            let min = row[format!("Stat{slot}Min")]
                .as_i64()
                .ok_or_else(|| format!("uniques: Mods/{row_idx}.Stat{slot}Min must be i64"))?;
            let max = row[format!("Stat{slot}Max")]
                .as_i64()
                .ok_or_else(|| format!("uniques: Mods/{row_idx}.Stat{slot}Max must be i64"))?;
            stats.push((stat_id.clone(), min, max));
        }
        let mut spawn_weights = Vec::new();
        match (row.get("SpawnWeight_Tags"), row.get("SpawnWeight_Values")) {
            (None, None) => {}
            (Some(tags_val), Some(vals_val)) => {
                let sw_tags = tags_val.as_array().ok_or_else(|| {
                    format!("uniques: Mods/{row_idx}.SpawnWeight_Tags must be array")
                })?;
                let sw_vals = vals_val.as_array().ok_or_else(|| {
                    format!("uniques: Mods/{row_idx}.SpawnWeight_Values must be array")
                })?;
                require(
                    sw_tags.len() == sw_vals.len(),
                    &format!(
                        "uniques: Mods/{row_idx} SpawnWeight_Tags ({}) vs SpawnWeight_Values ({}) length mismatch",
                        sw_tags.len(),
                        sw_vals.len()
                    ),
                )?;
                for (k, (tag_val, weight_val)) in sw_tags.iter().zip(sw_vals.iter()).enumerate() {
                    let ti = req_usize(tag_val, &format!("Mods/{row_idx}.SpawnWeight_Tags[{k}]"))?;
                    let tid = tag_ids.get(ti).filter(|s| !s.is_empty()).ok_or_else(|| {
                        format!(
                            "uniques: Mods/{row_idx}.SpawnWeight_Tags[{k}] -> invalid Tags/{ti}"
                        )
                    })?;
                    let w = weight_val.as_i64().ok_or_else(|| {
                        format!("uniques: Mods/{row_idx}.SpawnWeight_Values[{k}] must be i64")
                    })?;
                    spawn_weights.push((tid.clone(), w));
                }
            }
            _ => {
                return Err(format!(
                    "uniques: Mods/{row_idx} missing paired SpawnWeight_Tags / SpawnWeight_Values"
                ));
            }
        }
        let idx = mods.len();
        mods_by_id.insert(id.clone(), idx);
        mods.push(ModRecord {
            id,
            domain,
            generation_type,
            stats,
            spawn_weights,
        });
    }

    let mut bases = BTreeMap::new();
    let mut base_id_name_by_row = Vec::with_capacity(tables.len("BaseItemTypes"));
    for row_idx in 0..tables.len("BaseItemTypes") {
        let row = tables.row("BaseItemTypes", row_idx)?;
        let id = row["Id"].as_str().unwrap_or_default().to_owned();
        let name = row["Name"].as_str().unwrap_or_default().to_owned();
        base_id_name_by_row.push((id.clone(), name.clone()));
        if id.is_empty() || name.is_empty() {
            continue;
        }
        let item_class = row
            .get("ItemClass")
            .and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .and_then(|ci| item_classes.get(ci))
            .cloned()
            .unwrap_or_default();
        let mut implicit_mod_ids = Vec::new();
        if let Some(arr) = row.get("Implicit_Mods").and_then(Value::as_array) {
            for val in arr {
                let mi = req_usize(val, &format!("BaseItemTypes/{row_idx}.Implicit_Mods"))?;
                let mid = mod_id_by_row
                    .get(mi)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        format!(
                            "uniques: BaseItemTypes/{row_idx}.Implicit_Mods -> invalid Mods/{mi}"
                        )
                    })?;
                implicit_mod_ids.push(mid.clone());
            }
        }
        bases.insert(
            id,
            BaseItemRecord {
                name,
                item_class,
                implicit_mod_ids,
            },
        );
    }

    let mut skill_gem_names_by_base_id = BTreeMap::new();
    let mut skill_gem_name_by_row = Vec::with_capacity(tables.len("SkillGems"));
    for row_idx in 0..tables.len("SkillGems") {
        let row = tables.row("SkillGems", row_idx)?;
        let resolved = row
            .get("BaseItemType")
            .and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .and_then(|bi| base_id_name_by_row.get(bi))
            .cloned();
        if let Some((bit_id, bit_name)) = resolved {
            if !bit_id.is_empty() && !bit_name.is_empty() {
                skill_gem_names_by_base_id.insert(bit_id, bit_name.clone());
            }
            skill_gem_name_by_row.push(bit_name);
        } else {
            skill_gem_name_by_row.push(String::new());
        }
    }

    let mut mod_granted_skill_names = BTreeMap::new();
    for row_idx in 0..supp.len("ModGrantedSkills") {
        let row = supp.row("ModGrantedSkills", row_idx)?;
        let mod_row = req_usize(&row["Mod"], &format!("ModGrantedSkills/{row_idx}.Mod"))?;
        let skill_row = req_usize(&row["Skill"], &format!("ModGrantedSkills/{row_idx}.Skill"))?;
        if let (Some(mid), Some(skill_name)) = (
            mod_id_by_row.get(mod_row).filter(|s| !s.is_empty()),
            skill_gem_name_by_row
                .get(skill_row)
                .filter(|s| !s.is_empty()),
        ) {
            mod_granted_skill_names.insert(mid.clone(), skill_name.clone());
        }
    }

    Ok(FactsCatalog {
        bases,
        mods_by_id,
        mods,
        skill_gem_names_by_base_id,
        mod_granted_skill_names,
    })
}

fn build_curated_unique(
    spec: &CuratedUniqueSpec,
    policy: &UniquesPolicy,
    catalog: &FactsCatalog,
    limits: &BTreeMap<String, u32>,
    renderer: &CsdRenderer<'_>,
) -> Result<UniqueDef, String> {
    let _ = &spec.provenance;
    let base = catalog.bases.get(&spec.base_item_id).ok_or_else(|| {
        format!(
            "uniques: {:?} references unknown BaseItemTypes.Id {:?}",
            spec.name, spec.base_item_id
        )
    })?;
    let item_type = policy
        .item_class_to_type
        .get(&base.item_class)
        .ok_or_else(|| {
            format!(
                "uniques: {:?} base {:?} has unmapped ItemClass {:?}",
                spec.name, base.name, base.item_class
            )
        })?;

    let mut implicits = Vec::new();
    for mod_id in &base.implicit_mod_ids {
        if let Some(gem_base_id) = policy.implicit_display_skills.get(mod_id) {
            let skill_name = catalog
                .skill_gem_names_by_base_id
                .get(gem_base_id)
                .ok_or_else(|| {
                    format!(
                        "uniques: implicit_display_skills[{mod_id:?}] -> missing SkillGem {gem_base_id:?}"
                    )
                })?;
            implicits.push(format!("Grants Skill: {skill_name}"));
        } else {
            implicits.extend(render_mod_by_id(
                catalog,
                mod_id,
                renderer,
                &policy.unrendered_stats,
            )?);
        }
    }
    for mod_id in &spec.extra_implicit_mod_ids {
        implicits.extend(render_mod_by_id(
            catalog,
            mod_id,
            renderer,
            &policy.unrendered_stats,
        )?);
    }
    for mod_id in &spec.granted_skill_mod_ids {
        let skill_name = catalog.mod_granted_skill_names.get(mod_id).ok_or_else(|| {
            format!(
                "uniques: {:?} granted_skill_mod_id {mod_id:?} missing from ModGrantedSkills",
                spec.name
            )
        })?;
        implicits.push(format!("Grants Skill: Level (1-20) {skill_name}"));
    }

    let mut fixed_explicits = Vec::new();
    for mod_id in &spec.explicit_mod_ids {
        fixed_explicits.extend(render_mod_by_id(
            catalog,
            mod_id,
            renderer,
            &policy.unrendered_stats,
        )?);
    }

    let mut variants = Vec::new();
    let mut seen_variant_labels = BTreeSet::new();
    let mut pool_lines = Vec::new();
    let mut ordinal = 1usize;
    for pool in &spec.mod_pools {
        let matching: Vec<&ModRecord> = catalog
            .mods
            .iter()
            .filter(|m| match &pool.selector {
                ModPoolSelector::SpawnWeightTag { tag } => m
                    .spawn_weights
                    .iter()
                    .any(|(t, weight)| t == tag && *weight > 0),
                ModPoolSelector::IdPrefixes {
                    prefixes,
                    domain,
                    generation_type,
                } => {
                    m.domain == *domain
                        && m.generation_type == *generation_type
                        && prefixes.iter().any(|p| m.id.starts_with(p))
                }
            })
            .collect();
        require(
            !matching.is_empty(),
            &format!("uniques: {:?} pool selector matched zero mods", spec.name),
        )?;

        let mut rendered_entries: Vec<(String, String, Vec<String>)> =
            Vec::with_capacity(matching.len());
        for mod_rec in matching {
            let lines = render_mod_record(mod_rec, renderer, &policy.unrendered_stats)?;
            let label = strip_range_parens(&lines.join(" / "));
            rendered_entries.push((label, mod_rec.id.clone(), lines));
        }
        rendered_entries.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));

        let groups_csv = pool
            .groups
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let desecrated = if pool.desecrated { "{desecrated}" } else { "" };

        for (label, mod_id, lines) in rendered_entries {
            require(
                seen_variant_labels.insert(label.clone()),
                &format!(
                    "uniques: {:?} duplicate variant label {:?} from mod {mod_id:?}",
                    spec.name, label
                ),
            )?;
            variants.push(label);
            for line in lines {
                pool_lines.push(format!(
                    "{{variant:{ordinal}}}{{group:{groups_csv}}}{desecrated}{line}"
                ));
            }
            ordinal += 1;
        }
    }

    let mut lines = Vec::new();
    lines.push(spec.name.clone());
    lines.push(base.name.clone());
    if !variants.is_empty() {
        lines.push("Selected Variant: 1".to_owned());
        for name in &variants {
            lines.push(format!("Variant: {name}"));
        }
    }
    if spec.limited_to_from_table {
        let limit = required_limit(limits, &spec.name)?;
        lines.push(format!("Limited to: {limit}"));
    }
    lines.push(format!("Implicits: {}", implicits.len()));
    lines.extend(implicits);
    lines.extend(fixed_explicits);
    lines.extend(pool_lines);

    Ok(UniqueDef {
        name: spec.name.clone(),
        base: base.name.clone(),
        item_type: item_type.clone(),
        raw: format!("{}\n", lines.join("\n")),
        variants,
        league: None,
        source: None,
        upgrade: None,
    })
}

fn render_mod_by_id(
    catalog: &FactsCatalog,
    mod_id: &str,
    renderer: &CsdRenderer<'_>,
    unrendered_stats: &BTreeSet<String>,
) -> Result<Vec<String>, String> {
    let &idx = catalog
        .mods_by_id
        .get(mod_id)
        .ok_or_else(|| format!("uniques: missing Mods.Id {mod_id:?}"))?;
    render_mod_record(&catalog.mods[idx], renderer, unrendered_stats)
}

fn render_mod_record(
    mod_rec: &ModRecord,
    renderer: &CsdRenderer<'_>,
    unrendered_stats: &BTreeSet<String>,
) -> Result<Vec<String>, String> {
    let stats: Vec<(String, i64, i64)> = mod_rec
        .stats
        .iter()
        .filter(|(sid, _, _)| !unrendered_stats.contains(sid))
        .cloned()
        .collect();
    require(
        !stats.is_empty(),
        &format!("uniques: mod {:?} has no renderable stats", mod_rec.id),
    )?;
    renderer
        .render_ranges(&stats, true)
        .map_err(|e| format!("uniques: rendering mod {:?}: {e}", mod_rec.id))
}

/// Removes parentheses around numeric ranges (`(5-15)` -> `5-15`) so `Variant:`
/// header labels remain readable without matching item roll-range scanners.
fn strip_range_parens(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'('
            && let Some((end, inner)) = parse_numeric_range(&text[i..])
        {
            out.push_str(inner);
            i += end;
            continue;
        }
        let ch = text[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn parse_numeric_range(s: &str) -> Option<(usize, &str)> {
    let rest = s.strip_prefix('(')?;
    let close = rest.find(')')?;
    let inner = &rest[..close];
    let split = inner.char_indices().skip(1).find(|&(_, ch)| ch == '-')?.0;
    let lhs = &inner[..split];
    let rhs = &inner[split + 1..];
    if is_signed_number(lhs) && is_signed_number(rhs) {
        Some((close + 2, inner))
    } else {
        None
    }
}

fn is_signed_number(s: &str) -> bool {
    let s = s.strip_prefix('-').unwrap_or(s);
    if s.is_empty() {
        return false;
    }
    let mut dots = 0usize;
    for ch in s.chars() {
        if ch == '.' {
            dots += 1;
            if dots > 1 {
                return false;
            }
        } else if !ch.is_ascii_digit() {
            return false;
        }
    }
    !s.starts_with('.') && !s.ends_with('.')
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

    fn synthetic_inputs(
        policy_doc: Value,
    ) -> (
        PathBuf,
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
        let policy_path = dir.join("uniques-policy.json");
        std::fs::write(&policy_path, serde_json::to_vec(&policy_doc).unwrap()).unwrap();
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
            "tables/ItemClasses.json".into(),
            table_doc(
                "ItemClasses",
                &["Id"],
                vec![
                    json!({"Id": "Jewel"}),
                    json!({"Id": "CrestShield"}),
                    json!({"Id": "Dagger"}),
                    json!({"Id": "Ring"}),
                ],
            ),
        );
        facts_docs.insert(
            "tables/Tags.json".into(),
            table_doc(
                "Tags",
                &["Id"],
                vec![
                    json!({"Id": "heart_unique_jewel_prefix"}),
                    json!({"Id": "heart_unique_jewel_suffix"}),
                ],
            ),
        );
        facts_docs.insert(
            "tables/BaseItemTypes.json".into(),
            table_doc(
                "BaseItemTypes",
                &["Id", "Name", "ItemClass", "Implicit_Mods"],
                vec![
                    json!({"Id": DIAMOND_BASE_ID, "Name": "Diamond", "ItemClass": 0, "Implicit_Mods": []}),
                    json!({"Id": "Metadata/Items/Gems/SkillGemEarthshatter", "Name": "Earthshatter", "ItemClass": 0, "Implicit_Mods": []}),
                    json!({"Id": "Metadata/Items/Gems/SkillGemSummonBeast", "Name": "Companion: {0}", "ItemClass": 0, "Implicit_Mods": []}),
                    json!({"Id": "Metadata/Items/Gem/SkillGemShieldBlock", "Name": "Raise Shield", "ItemClass": 0, "Implicit_Mods": []}),
                    json!({"Id": "Metadata/Items/Armours/Shields/FourShieldStrInt11", "Name": "Deified Crest Shield", "ItemClass": 1, "Implicit_Mods": [5]}),
                    json!({"Id": "Metadata/Items/Weapons/OneHandWeapons/Daggers/FourDagger1", "Name": "Glass Shank", "ItemClass": 2, "Implicit_Mods": []}),
                    json!({"Id": "Metadata/Items/Rings/FourRing12", "Name": "Abyssal Signet", "ItemClass": 3, "Implicit_Mods": []}),
                ],
            ),
        );
        facts_docs.insert(
            "tables/SkillGems.json".into(),
            table_doc(
                "SkillGems",
                &["BaseItemType"],
                vec![
                    json!({"BaseItemType": 1}),
                    json!({"BaseItemType": 2}),
                    json!({"BaseItemType": 3}),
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
                    json!({"Id": "base_resist_all_elements_%"}),
                    json!({"Id": "local_physical_damage_+%"}),
                    json!({"Id": "local_weapon_no_physical_damage"}),
                    json!({"Id": "unique_dagger_freeze_duration_+%_final"}),
                    json!({"Id": "visual_flaming_arrows"}),
                    json!({"Id": "abyssal_wasting_fire_resistance_%"}),
                    json!({"Id": "critical_strike_chance_+%"}),
                ],
            ),
        );
        facts_docs.insert(
            "tables/Mods.json".into(),
            table_doc(
                "Mods",
                &[
                    "Id",
                    "Domain",
                    "GenerationType",
                    "Stat1",
                    "Stat1Min",
                    "Stat1Max",
                    "Stat2",
                    "Stat2Min",
                    "Stat2Max",
                    "SpawnWeight_Tags",
                    "SpawnWeight_Values",
                ],
                vec![
                    json!({
                        "Id": MOD_FROM_NOTHING, "Domain": 11, "GenerationType": 3,
                        "Stat1": 0, "Stat1Min": 0, "Stat1Max": 0,
                        "Stat2": 1, "Stat2Min": 1000, "Stat2Max": 1000,
                        "SpawnWeight_Tags": [], "SpawnWeight_Values": []
                    }),
                    json!({
                        "Id": MOD_PRISM_OF_BELIEF, "Domain": 11, "GenerationType": 3,
                        "Stat1": 2, "Stat1Min": 0, "Stat1Max": 0,
                        "Stat2": 3, "Stat2Min": 1, "Stat2Max": 3,
                        "SpawnWeight_Tags": [], "SpawnWeight_Values": []
                    }),
                    json!({
                        "Id": MOD_AFFINITY_LESSER, "Domain": 11, "GenerationType": 3,
                        "Stat1": 4, "Stat1Min": 1, "Stat1Max": 2,
                        "Stat2": null, "Stat2Min": 0, "Stat2Max": 0,
                        "SpawnWeight_Tags": [], "SpawnWeight_Values": []
                    }),
                    json!({
                        "Id": MOD_AFFINITY_MODERATE, "Domain": 11, "GenerationType": 3,
                        "Stat1": 5, "Stat1Min": 1, "Stat1Max": 1,
                        "Stat2": null, "Stat2Min": 0, "Stat2Max": 0,
                        "SpawnWeight_Tags": [], "SpawnWeight_Values": []
                    }),
                    json!({
                        "Id": MOD_AFFINITY_GREATER, "Domain": 11, "GenerationType": 3,
                        "Stat1": 6, "Stat1Min": 1, "Stat1Max": 1,
                        "Stat2": null, "Stat2Min": 0, "Stat2Max": 0,
                        "SpawnWeight_Tags": [], "SpawnWeight_Values": []
                    }),
                    json!({
                        "Id": "ShieldImplicitDisplayRaiseShield1", "Domain": 1, "GenerationType": 3,
                        "Stat1": null, "Stat1Min": 0, "Stat1Max": 0,
                        "Stat2": null, "Stat2Min": 0, "Stat2Max": 0,
                        "SpawnWeight_Tags": [], "SpawnWeight_Values": []
                    }),
                    json!({
                        "Id": "UniqueAllResistances33", "Domain": 1, "GenerationType": 3,
                        "Stat1": 7, "Stat1Min": 15, "Stat1Max": 25,
                        "Stat2": 11, "Stat2Min": 1, "Stat2Max": 1,
                        "SpawnWeight_Tags": [], "SpawnWeight_Values": []
                    }),
                    json!({
                        "Id": "UniqueLocalNoWeaponPhysicalDamage1", "Domain": 1, "GenerationType": 3,
                        "Stat1": 9, "Stat1Min": 1, "Stat1Max": 1,
                        "Stat2": null, "Stat2Min": 0, "Stat2Max": 0,
                        "SpawnWeight_Tags": [], "SpawnWeight_Values": []
                    }),
                    json!({
                        "Id": "UniqueWintersBiteFreezeDuration1", "Domain": 1, "GenerationType": 3,
                        "Stat1": 10, "Stat1Min": -50, "Stat1Max": -40,
                        "Stat2": null, "Stat2Min": 0, "Stat2Max": 0,
                        "SpawnWeight_Tags": [], "SpawnWeight_Values": []
                    }),
                    json!({
                        "Id": "UniqueHeartPrefixRes", "Domain": 11, "GenerationType": 1,
                        "Stat1": 7, "Stat1Min": 10, "Stat1Max": 15,
                        "Stat2": null, "Stat2Min": 0, "Stat2Max": 0,
                        "SpawnWeight_Tags": [0], "SpawnWeight_Values": [100]
                    }),
                    json!({
                        "Id": "UniqueHeartSuffixCrit", "Domain": 11, "GenerationType": 2,
                        "Stat1": 13, "Stat1Min": 10, "Stat1Max": 20,
                        "Stat2": null, "Stat2Min": 0, "Stat2Max": 0,
                        "SpawnWeight_Tags": [1], "SpawnWeight_Values": [100]
                    }),
                    json!({
                        "Id": "PassageUniqueAmanamuHybrid", "Domain": 1, "GenerationType": 3,
                        "Stat1": 12, "Stat1Min": -15, "Stat1Max": -10,
                        "Stat2": 13, "Stat2Min": 15, "Stat2Max": 15,
                        "SpawnWeight_Tags": [], "SpawnWeight_Values": []
                    }),
                ],
            ),
        );
        let facts = VerifiedFacts {
            root: dir.clone(),
            manifest: json!({"source_identity": {"game_patch": "1.0.0.4.3"}}),
            manifest_bytes: b"{}".to_vec(),
            documents: facts_docs,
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
            "tables/ModGrantedSkills.json".into(),
            table_doc(
                "ModGrantedSkills",
                &["Mod", "Skill"],
                vec![json!({"Mod": 6, "Skill": 0})],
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
        let mut prism_table = table_doc(
            "SkillGemsForUniqueStat",
            &["Index", "SkillGems", "Unknown0"],
            vec![
                json!({"Index": 1, "SkillGems": [0], "Unknown0": ""}),
                json!({"Index": 2, "SkillGems": [1], "Unknown0": "Tamed Companion"}),
                json!({"Index": 3, "SkillGems": [1], "Unknown0": "Tamed Companion"}),
            ],
        );
        prism_table["columns"][2]["schema"] = json!({
            "name": Value::Null,
            "type": "string",
            "array": false,
            "interval": false,
            "localized": true,
            "references": Value::Null,
        });
        supp_docs.insert("tables/SkillGemsForUniqueStat.json".into(), prism_table);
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
                    json!({"Text": "Heart of the Well"}),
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
                    json!({"JewelName": 3, "Limit": 1}),
                ],
            ),
        );
        let supp = selected::Input {
            manifest: json!({}),
            manifest_bytes: b"{}".to_vec(),
            documents: supp_docs,
        };

        let desc_record = |ids: Value, branches: Value| {
            json!({
                "kind": "description",
                "ids": ids,
                "raw_slice_sha256": "00",
                "groups": [{
                    "language_origin": "implicit-default",
                    "declared_language": null,
                    "branches": branches
                }]
            })
        };
        let branch = |cond: Value, tmpl: &str, quant_lex: Value, quant_tok: Value| {
            json!({
                "condition_tokens_raw": cond,
                "template_raw": tmpl,
                "restrictions_raw": [],
                "template_syntax_diagnostics": [],
                "quantifiers_lexical": quant_lex,
                "quantifier_tokens_raw": quant_tok
            })
        };
        let csd_doc = json!({
            "files": {
                GLOBAL_CSD: {
                    "path": GLOBAL_CSD,
                    "records": [
                        desc_record(
                            json!([STAT_FROM_NOTHING_KEYSTONE]),
                            json!([branch(json!(["#"]), "Passives in Radius of {} can be Allocated\\nwithout being connected to your tree", json!([]), json!([]))])
                        ),
                        desc_record(
                            json!([STAT_PRISM_LEVEL, STAT_PRISM_SKILL]),
                            json!([branch(json!(["1|#", "#"]), "+{0} to Level of all {1} Skills", json!([]), json!([]))])
                        ),
                        desc_record(
                            json!([STAT_AFFINITY_LESSER]),
                            json!([branch(json!(["#"]), "Grants {0}", json!([]), json!([]))])
                        ),
                        desc_record(
                            json!([STAT_AFFINITY_MEDIUM]),
                            json!([branch(json!(["#"]), "Grants {0}", json!([]), json!([]))])
                        ),
                        desc_record(
                            json!([STAT_AFFINITY_GREATER]),
                            json!([branch(json!(["#"]), "Grants {0}", json!([]), json!([]))])
                        ),
                        desc_record(
                            json!(["base_resist_all_elements_%"]),
                            json!([branch(json!(["1|#"]), "{0:+d}% to all [Resistances|Elemental Resistances]", json!([]), json!([]))])
                        ),
                        desc_record(
                            json!(["local_physical_damage_+%", "local_weapon_no_physical_damage"]),
                            json!([branch(json!(["#", "1"]), "No Physical Damage", json!([]), json!([]))])
                        ),
                        desc_record(
                            json!(["unique_dagger_freeze_duration_+%_final"]),
                            json!([branch(
                                json!(["#|-1"]),
                                "{0}% less [Freeze] Duration on Enemies",
                                json!([{"name_raw": "negate", "argument_tokens_raw": ["1"]}]),
                                json!(["negate", "1"])
                            )])
                        ),
                        desc_record(
                            json!(["abyssal_wasting_fire_resistance_%"]),
                            json!([branch(json!(["#|-1"]), "[AbyssalWasting|Abyssal Wasting] also applies {0:-d}% to\\n [Resistances|Fire Resistance]", json!([]), json!([]))])
                        ),
                        desc_record(
                            json!(["critical_strike_chance_+%"]),
                            json!([branch(json!(["1|#"]), "{0}% increased Critical Hit Chance", json!([]), json!([]))])
                        ),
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
            policy_path,
            facts,
            supp,
            descriptions,
            radii_bytes,
            jt_bytes,
        )
    }

    fn empty_policy() -> Value {
        json!({
            "schema": POLICY_SCHEMA,
            "statement": "test policy",
            "item_class_to_type": {},
            "entries": []
        })
    }

    #[test]
    fn projects_three_lookup_diamonds_and_merges_sorted_with_legacy() {
        let (legacy_path, policy_path, mut facts, supp, descriptions, radii_bytes, jt_bytes) =
            synthetic_inputs(empty_policy());
        let out = project(
            &legacy_path,
            &policy_path,
            &mut facts,
            &supp,
            &descriptions,
            &radii_bytes,
            &jt_bytes,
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
    fn projects_curated_fixed_and_pool_uniques_from_policy_and_facts() {
        let policy = json!({
            "schema": POLICY_SCHEMA,
            "statement": "synthetic curated test policy",
            "implicit_display_skills": {
                "ShieldImplicitDisplayRaiseShield1": "Metadata/Items/Gem/SkillGemShieldBlock"
            },
            "unrendered_stats": ["visual_flaming_arrows"],
            "item_class_to_type": {
                "CrestShield": "shield",
                "Dagger": "dagger",
                "Jewel": "jewel",
                "Ring": "ring"
            },
            "entries": [
                {
                    "name": "Aegis Aurora",
                    "base_item_id": "Metadata/Items/Armours/Shields/FourShieldStrInt11",
                    "granted_skill_mod_ids": ["UniqueAllResistances33"],
                    "explicit_mod_ids": ["UniqueAllResistances33"]
                },
                {
                    "name": "Winter's Bite",
                    "base_item_id": "Metadata/Items/Weapons/OneHandWeapons/Daggers/FourDagger1",
                    "explicit_mod_ids": [
                        "UniqueLocalNoWeaponPhysicalDamage1",
                        "UniqueWintersBiteFreezeDuration1"
                    ]
                },
                {
                    "name": "Heart of the Well",
                    "base_item_id": DIAMOND_BASE_ID,
                    "limited_to_from_table": true,
                    "mod_pools": [
                        {
                            "selector": {"kind": "spawn_weight_tag", "tag": "heart_unique_jewel_prefix"},
                            "groups": [1, 2],
                            "desecrated": true
                        },
                        {
                            "selector": {"kind": "spawn_weight_tag", "tag": "heart_unique_jewel_suffix"},
                            "groups": [3, 4],
                            "desecrated": true
                        }
                    ]
                },
                {
                    "name": "Grip of Kulemak",
                    "base_item_id": "Metadata/Items/Rings/FourRing12",
                    "mod_pools": [
                        {
                            "selector": {
                                "kind": "id_prefixes",
                                "prefixes": ["PassageUniqueAmanamu"],
                                "domain": 1,
                                "generation_type": 3
                            },
                            "groups": [1, 2, 3, 4],
                            "desecrated": true
                        }
                    ]
                }
            ]
        });
        let (legacy_path, policy_path, mut facts, supp, descriptions, radii_bytes, jt_bytes) =
            synthetic_inputs(policy);
        let out = project(
            &legacy_path,
            &policy_path,
            &mut facts,
            &supp,
            &descriptions,
            &radii_bytes,
            &jt_bytes,
        )
        .expect("project curated uniques");
        let parsed: UniquesDef = serde_json::from_slice(&out).expect("parse UniquesDef");
        let by_name = |name: &str| {
            parsed
                .uniques
                .iter()
                .find(|u| u.name == name)
                .unwrap_or_else(|| panic!("missing {name}"))
        };

        let aegis = by_name("Aegis Aurora");
        assert_eq!(aegis.base, "Deified Crest Shield");
        assert_eq!(aegis.item_type, "shield");
        assert!(aegis.raw.contains(
            "Implicits: 2\nGrants Skill: Raise Shield\nGrants Skill: Level (1-20) Earthshatter\n"
        ));
        assert!(
            aegis
                .raw
                .contains("+(15-25)% to all Elemental Resistances\n")
        );

        let bite = by_name("Winter's Bite");
        assert_eq!(bite.base, "Glass Shank");
        assert_eq!(bite.item_type, "dagger");
        assert!(bite.raw.contains(
            "Implicits: 0\nNo Physical Damage\n(40-50)% less Freeze Duration on Enemies\n"
        ));

        let heart = by_name("Heart of the Well");
        assert_eq!(heart.base, "Diamond");
        assert_eq!(heart.item_type, "jewel");
        assert_eq!(
            heart.variants,
            [
                "+10-15% to all Elemental Resistances",
                "10-20% increased Critical Hit Chance",
            ]
        );
        assert!(heart.raw.contains("Limited to: 1\n"));
        assert!(heart.raw.contains(
            "{variant:1}{group:1,2}{desecrated}+(10-15)% to all Elemental Resistances\n"
        ));
        assert!(heart.raw.contains(
            "{variant:2}{group:3,4}{desecrated}(10-20)% increased Critical Hit Chance\n"
        ));

        let grip = by_name("Grip of Kulemak");
        assert_eq!(grip.base, "Abyssal Signet");
        assert_eq!(grip.item_type, "ring");
        assert_eq!(
            grip.variants,
            [
                "Abyssal Wasting also applies -15-10% to Fire Resistance / 15% increased Critical Hit Chance"
            ]
        );
        assert!(grip.raw.contains("{variant:1}{group:1,2,3,4}{desecrated}Abyssal Wasting also applies -(15-10)% to Fire Resistance\n"));
        assert!(
            grip.raw.contains(
                "{variant:1}{group:1,2,3,4}{desecrated}15% increased Critical Hit Chance\n"
            )
        );
        let _ = std::fs::remove_dir_all(legacy_path.parent().unwrap());
    }

    #[test]
    fn rejects_affinity_count_mismatch_between_mods_and_table() {
        let (legacy_path, policy_path, mut facts, supp, descriptions, radii_bytes, _) =
            synthetic_inputs(empty_policy());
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
            &policy_path,
            &mut facts,
            &supp,
            &descriptions,
            &radii_bytes,
            &bad_jt,
        )
        .expect_err("must reject Lesser count 1 != mod max 2");
        assert!(err.contains("count mismatch"), "{err}");
        let _ = std::fs::remove_dir_all(legacy_path.parent().unwrap());
    }

    #[test]
    fn rejects_invalid_pool_groups_and_malformed_spawn_weights() {
        for (bad_groups, expected) in [
            (json!([0, 1]), "non-positive pool group"),
            (json!([1, 1]), "duplicate pool group"),
        ] {
            let policy = json!({
                "schema": POLICY_SCHEMA,
                "statement": "test",
                "item_class_to_type": {"Jewel": "jewel"},
                "entries": [{
                    "name": "Heart of the Well",
                    "base_item_id": DIAMOND_BASE_ID,
                    "mod_pools": [{
                        "selector": {"kind": "spawn_weight_tag", "tag": "heart_unique_jewel_prefix"},
                        "groups": bad_groups,
                        "desecrated": true
                    }]
                }]
            });
            let (legacy_path, policy_path, mut facts, supp, descriptions, radii_bytes, jt_bytes) =
                synthetic_inputs(policy);
            let err = project(
                &legacy_path,
                &policy_path,
                &mut facts,
                &supp,
                &descriptions,
                &radii_bytes,
                &jt_bytes,
            )
            .expect_err("must reject invalid pool.groups");
            assert!(err.contains(expected), "{err}");
            let _ = std::fs::remove_dir_all(legacy_path.parent().unwrap());
        }

        let valid_policy = json!({
            "schema": POLICY_SCHEMA,
            "statement": "test",
            "item_class_to_type": {"Jewel": "jewel"},
            "entries": [{
                "name": "Heart of the Well",
                "base_item_id": DIAMOND_BASE_ID,
                "mod_pools": [{
                    "selector": {"kind": "spawn_weight_tag", "tag": "heart_unique_jewel_prefix"},
                    "groups": [1, 2],
                    "desecrated": true
                }]
            }]
        });
        let (legacy_path, policy_path, mut facts, supp, descriptions, radii_bytes, jt_bytes) =
            synthetic_inputs(valid_policy);
        // Corrupt SpawnWeight_Tags vs SpawnWeight_Values length on a Mod row.
        facts.documents.get_mut("tables/Mods.json").unwrap()["rows"][9]["values"]["SpawnWeight_Values"] =
            json!([100, 200]);
        let err = project(
            &legacy_path,
            &policy_path,
            &mut facts,
            &supp,
            &descriptions,
            &radii_bytes,
            &jt_bytes,
        )
        .expect_err("must reject SpawnWeight length mismatch");
        assert!(err.contains("length mismatch"), "{err}");
        let _ = std::fs::remove_dir_all(legacy_path.parent().unwrap());
    }

    #[test]
    fn rejects_prism_unknown0_schema_drift_and_multi_gem_rows() {
        let (legacy_path, policy_path, mut facts, mut supp, descriptions, radii_bytes, jt_bytes) =
            synthetic_inputs(empty_policy());
        supp.documents
            .get_mut("tables/SkillGemsForUniqueStat.json")
            .unwrap()["columns"][2]["schema"]["type"] = json!("i32");
        let err = project(
            &legacy_path,
            &policy_path,
            &mut facts,
            &supp,
            &descriptions,
            &radii_bytes,
            &jt_bytes,
        )
        .expect_err("must reject Unknown0 schema drift");
        assert!(err.contains("schema mismatch"), "{err}");
        let _ = std::fs::remove_dir_all(legacy_path.parent().unwrap());

        let (legacy_path, policy_path, mut facts, mut supp, descriptions, radii_bytes, jt_bytes) =
            synthetic_inputs(empty_policy());
        supp.documents
            .get_mut("tables/SkillGemsForUniqueStat.json")
            .unwrap()["rows"][0]["values"]["SkillGems"] = json!([0, 1]);
        let err = project(
            &legacy_path,
            &policy_path,
            &mut facts,
            &supp,
            &descriptions,
            &radii_bytes,
            &jt_bytes,
        )
        .expect_err("must reject multi-gem SkillGemsForUniqueStat row");
        assert!(err.contains("expected 1 gem"), "{err}");
        let _ = std::fs::remove_dir_all(legacy_path.parent().unwrap());
    }

    #[test]
    fn rejects_duplicate_jewel_limit_entries() {
        let (legacy_path, policy_path, mut facts, mut supp, descriptions, radii_bytes, jt_bytes) =
            synthetic_inputs(empty_policy());
        let limits_doc = supp
            .documents
            .get_mut("tables/UniqueJewelLimits.json")
            .unwrap();
        limits_doc["rows"]
            .as_array_mut()
            .unwrap()
            .push(json!({"_row": 4, "values": {"JewelName": 0, "Limit": 2}}));
        limits_doc["validation"]["rows"] = json!(5);
        let err = project(
            &legacy_path,
            &policy_path,
            &mut facts,
            &supp,
            &descriptions,
            &radii_bytes,
            &jt_bytes,
        )
        .expect_err("must reject duplicate jewel limit name");
        assert!(err.contains("duplicate UniqueJewelLimits"), "{err}");
        let _ = std::fs::remove_dir_all(legacy_path.parent().unwrap());
    }

    #[test]
    fn csd_template_requires_implicit_default_language_and_unrestricted_branch() {
        let csd_doc = json!({
            "files": {
                GLOBAL_CSD: {
                    "path": GLOBAL_CSD,
                    "records": [
                        {
                            "kind": "description",
                            "ids": ["test_stat"],
                            "raw_slice_sha256": "00",
                            "groups": [
                                {
                                    "language_origin": "explicit-lang",
                                    "declared_language": null,
                                    "branches": [{
                                        "condition_tokens_raw": ["#"],
                                        "template_raw": "Wrong non-default language",
                                        "restrictions_raw": []
                                    }]
                                },
                                {
                                    "language_origin": "implicit-default",
                                    "declared_language": null,
                                    "branches": [
                                        {
                                            "condition_tokens_raw": ["#"],
                                            "template_raw": "Restricted table_only template",
                                            "restrictions_raw": ["table_only"]
                                        },
                                        {
                                            "condition_tokens_raw": ["#"],
                                            "template_raw": "Clean default template {0}",
                                            "restrictions_raw": []
                                        }
                                    ]
                                }
                            ]
                        },
                        {
                            "kind": "description",
                            "ids": ["restricted_only"],
                            "raw_slice_sha256": "00",
                            "groups": [{
                                "language_origin": "implicit-default",
                                "declared_language": null,
                                "branches": [{
                                    "condition_tokens_raw": ["#"],
                                    "template_raw": "Only restricted",
                                    "restrictions_raw": ["gem_quality"]
                                }]
                            }]
                        }
                    ]
                }
            }
        });
        let descriptions = VerifiedDescriptions::for_test(csd_doc);
        assert_eq!(
            csd_template(&descriptions, &["test_stat"], &["#"]).unwrap(),
            "Clean default template {0}"
        );
        let err = csd_template(&descriptions, &["restricted_only"], &["#"])
            .expect_err("restricted-only branch must not match");
        assert!(err.contains("missing English CSD template"), "{err}");
    }
}
