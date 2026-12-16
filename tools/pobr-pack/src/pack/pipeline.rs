//! Single-pass offline compiler pipeline: `facts` + `rules/` + `--compat-seed` ->
//! `data/<patch>/`, `data/overlay-common/`, `data/CURRENT`, Web runtime blocks, and
//! `web/src/lib/configGameRelevance.json`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::facts::reader::{self, VerifiedFacts};
use crate::facts::trust::{read_regular, require};
use crate::ordinary_facts::{
    self, BranchCodecArgs, CodecArgs, PassiveTreeRefreshArgs, coverage::AdapterMode,
};
use crate::pack::{config_relevance, jewel_tables, runtime_pack, verify_rules, zip_util::InputDir};
use crate::projections;
use crate::raw_source::sha256_hex;
use crate::special_derived;

const COMPAT_SEED_FROZEN: [&str; 4] = [
    "generated/special_vendor.json",
    "overlay/trade_catalog.json",
    "overlay/trigger_configs.json",
    "overlay/uniques.json",
];

const STAT_DESC_SUPPLEMENT_TABLES: [&str; 12] = [
    "AlternateQualityTypes",
    "BaseItemTypes",
    "ItemClasses",
    "ModEffectStats",
    "ModGrantedSkills",
    "PassiveKeystoneList",
    "PassiveSkills",
    "PassiveTreeExpansionJewelSizes",
    "SkillGems",
    "SkillGemsForUniqueStat",
    "UltimatumWagerTypes",
    "UniqueMagesLegacy",
];

const PASSIVE_TREE_SUPPLEMENT_TABLES: [&str; 7] = [
    "Ascendancy",
    "AscendancyPassiveSkillOverrides",
    "PassiveJewelRadii",
    "PassiveJewelSlots",
    "PassiveSkills",
    "PassiveSkillStatCategories",
    "GrantedEffects",
];

const ACTOR_SUPPLEMENT_TABLES: [&str; 1] = ["MonsterVarieties"];

pub struct BuildArgs {
    pub facts: PathBuf,
    pub rules: PathBuf,
    pub compat_seed: PathBuf,
    pub crafting: Option<PathBuf>,
    pub locale: Option<PathBuf>,
    pub tree_reference: Option<PathBuf>,
    pub tree_descriptions: Option<PathBuf>,
    pub item_descriptions: Option<PathBuf>,
    pub out_data: PathBuf,
    pub web_pack_out: Option<PathBuf>,
    pub web_locales: Vec<String>,
    pub config_relevance_out: Option<PathBuf>,
    pub owned_config_options: Option<PathBuf>,
    pub strict: bool,
}

pub struct BuildSummary {
    pub version: String,
    pub realm: String,
    pub snapshot_files: usize,
    pub common_files: usize,
    pub locales: Vec<String>,
    pub web_releases: BTreeMap<String, (String, String)>,
    pub coverage_issues: BTreeMap<String, usize>,
}

pub(crate) fn build(args: &BuildArgs) -> Result<BuildSummary, String> {
    verify_rules::verify_rules_dir(&args.rules)?;

    let facts_root = InputDir::open(&args.facts, "facts")?;
    let compat_root = InputDir::open(&args.compat_seed, "compat-seed")?;
    let crafting_root = args
        .crafting
        .as_ref()
        .map(|p| InputDir::open(p, "crafting"))
        .transpose()?;
    let locale_root = args
        .locale
        .as_ref()
        .map(|p| InputDir::open(p, "locale"))
        .transpose()?;

    let facts_dir = resolve_facts_dir(facts_root.path())?;
    let legacy_data_dir = resolve_legacy_data_dir(compat_root.path())?;
    let mode = if args.strict {
        AdapterMode::Strict
    } else {
        AdapterMode::Forward
    };

    let mut facts = reader::open_dir(&facts_dir)?;
    let version = facts.game_patch()?.to_owned();
    let realm = facts.realm()?.to_owned();
    let facts_manifest_sha256 = sha256_hex(&facts.manifest_bytes);
    let target_tree_version = tree_version_for_patch(&version);
    let cross_major_compat = !version.starts_with("0.5.");
    let compat_mode = if cross_major_compat {
        AdapterMode::Forward
    } else {
        mode
    };

    let policies = args.rules.join("policies");
    let mut snapshot: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut coverage_issues: BTreeMap<String, usize> = BTreeMap::new();

    // 1. Copy the PoBR-owned frozen files from `rules/engine/{base,overlay}/`.
    for name in verify_rules::EXPECTED_ENGINE_BASE {
        let bytes = read_regular(&args.rules.join("engine/base").join(name))?;
        insert_unique(&mut snapshot, format!("base/{name}"), bytes)?;
    }
    for name in verify_rules::EXPECTED_ENGINE_OVERLAY {
        let raw = read_regular(&args.rules.join("engine/overlay").join(name))?;
        let bytes = if name == "passive_jewels.json"
            && let Some(tree_ver) = target_tree_version
            && tree_ver != "0_5"
        {
            retarget_passive_jewels(&raw, tree_ver)?
        } else {
            raw
        };
        insert_unique(&mut snapshot, format!("overlay/{name}"), bytes)?;
    }
    // 2. Copy the 4 remaining frozen compatibility files from `--compat-seed`.
    for rel in COMPAT_SEED_FROZEN {
        let bytes = read_regular(&legacy_data_dir.join(rel))?;
        // The historical generator command includes a private build-machine path.
        // Keep it in the immutable input, not in the distributed full snapshot.
        let bytes = if rel == "overlay/trigger_configs.json" {
            public_trigger_configs(&bytes)?
        } else {
            bytes
        };
        insert_unique(&mut snapshot, rel.to_owned(), bytes)?;
    }

    // 3. Copy the shared overlay-common files from `rules/common/`.
    let mut common_files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for name in verify_rules::EXPECTED_COMMON {
        let bytes = read_regular(&args.rules.join("common").join(name))?;
        common_files.insert(format!("overlay-common/{name}"), bytes);
    }

    let branch_labels =
        BranchCodecArgs::from_file(legacy_data_dir.join("overlay/stat_set_labels.json"))?;

    // 4. Run pure-facts & lightweight ordinary domains first.
    record_domain(
        &mut snapshot,
        &mut coverage_issues,
        "stats-mods",
        ordinary_facts::run_stats_mods(&mut facts)?,
    )?;
    record_domain(
        &mut snapshot,
        &mut coverage_issues,
        "skills",
        ordinary_facts::run_skills(&mut facts, mode)?,
    )?;
    record_domain(
        &mut snapshot,
        &mut coverage_issues,
        "monster-resistances",
        ordinary_facts::run_monster_resistances(&mut facts)?,
    )?;
    record_domain(
        &mut snapshot,
        &mut coverage_issues,
        "totem-varieties",
        ordinary_facts::run_totem_varieties(&mut facts)?,
    )?;
    record_domain(
        &mut snapshot,
        &mut coverage_issues,
        "monster-scaling",
        ordinary_facts::run_monster_scaling(&mut facts)?,
    )?;
    record_domain(
        &mut snapshot,
        &mut coverage_issues,
        "gem-quality",
        ordinary_facts::run_gem_quality(&mut facts, &policies.join("gem-quality.json"), mode)?,
    )?;
    record_domain(
        &mut snapshot,
        &mut coverage_issues,
        "boss-poise",
        ordinary_facts::run_boss_poise(
            &mut facts,
            &BranchCodecArgs::from_file(policies.join("boss-poise.json"))?,
        )?,
    )?;

    let inheritance_path = resolve_optional_path(
        facts_root.path(),
        &[
            "base-items/supplement",
            "facts/inheritance",
            "facts/inheritance.json",
            "inheritance",
            "inheritance.json",
        ],
    );
    let inheritance_args = inheritance_path
        .map(BranchCodecArgs::from_dir_or_file)
        .transpose()?;
    record_domain(
        &mut snapshot,
        &mut coverage_issues,
        "base-items",
        ordinary_facts::run_base_items(
            &mut facts,
            &CodecArgs::from_paths(
                legacy_data_dir.join("overlay/base_item_overrides.json"),
                policies.join("base-items-inherited-tags.json"),
            )?,
            inheritance_args.as_ref(),
        )?,
    )?;

    record_domain_checked(
        &mut snapshot,
        &mut coverage_issues,
        "gem-effects",
        ordinary_facts::run_gem_effects(
            &mut facts,
            &CodecArgs::from_paths(
                legacy_data_dir.join("overlay/gem_effects.json"),
                policies.join("gem-effects.json"),
            )?,
            compat_mode,
        )?,
        args.strict && cross_major_compat,
    )?;
    record_domain_checked(
        &mut snapshot,
        &mut coverage_issues,
        "stat-set-codec",
        ordinary_facts::run_stat_set_codec(
            &mut facts,
            &CodecArgs::from_paths(
                legacy_data_dir.join("overlay/stat_set_labels.json"),
                policies.join("stat-set-codec.json"),
            )?,
            compat_mode,
        )?,
        args.strict && cross_major_compat,
    )?;
    record_domain_checked(
        &mut snapshot,
        &mut coverage_issues,
        "skill-stat-map",
        ordinary_facts::run_skill_stat_map(
            &mut facts,
            &CodecArgs::from_paths(
                legacy_data_dir.join("overlay/skill_stat_map.json"),
                policies.join("skill-stat-map.json"),
            )?,
            &branch_labels,
            compat_mode,
        )?,
        args.strict && cross_major_compat,
    )?;
    record_domain_checked(
        &mut snapshot,
        &mut coverage_issues,
        "skill-overrides",
        ordinary_facts::run_skill_overrides(
            &mut facts,
            &CodecArgs::from_paths(
                legacy_data_dir.join("overlay/skill_overrides.json"),
                policies.join("skill-overrides.json"),
            )?,
            &branch_labels,
            compat_mode,
        )?,
        args.strict && cross_major_compat,
    )?;
    record_domain_checked(
        &mut snapshot,
        &mut coverage_issues,
        "granted-effect-minions",
        ordinary_facts::run_granted_effect_minions(
            &mut facts,
            &CodecArgs::from_paths(
                legacy_data_dir.join("overlay/granted_effect_minions.json"),
                policies.join("actors-minion-links.json"),
            )?,
            compat_mode,
        )?,
        args.strict && cross_major_compat,
    )?;
    record_domain(
        &mut snapshot,
        &mut coverage_issues,
        "runtime-constants",
        ordinary_facts::run_runtime_constants(
            &mut facts,
            &CodecArgs::from_paths(
                legacy_data_dir.join("manifest.json"),
                policies.join("runtime-constants.json"),
            )?,
        )?,
    )?;

    // Actors (minions + spectres)
    {
        let minions_supp = open_supplement(
            &mut facts,
            facts_root.path(),
            "minions/supplement",
            &ACTOR_SUPPLEMENT_TABLES,
            &[],
        )?;
        record_domain(
            &mut snapshot,
            &mut coverage_issues,
            "minions",
            ordinary_facts::run_minions(
                &mut facts,
                &CodecArgs::from_paths(
                    legacy_data_dir.join("overlay/minions.json"),
                    policies.join("actors-minions.json"),
                )?,
                Some(&minions_supp),
                mode,
            )?,
        )?;
    }
    {
        let spectres_supp = open_supplement(
            &mut facts,
            facts_root.path(),
            "spectres/supplement",
            &ACTOR_SUPPLEMENT_TABLES,
            &[],
        )?;
        record_domain_checked(
            &mut snapshot,
            &mut coverage_issues,
            "spectres",
            ordinary_facts::run_spectres(
                &mut facts,
                &CodecArgs::from_paths(
                    legacy_data_dir.join("overlay/spectres.json"),
                    policies.join("actors-spectres.json"),
                )?,
                Some(&spectres_supp),
                compat_mode,
            )?,
            args.strict && cross_major_compat,
        )?;
    }

    // 5. Large CSD-backed domains, scoped sequentially so 166 MB tree-descriptions and
    // 122 MB item-descriptions are never parsed simultaneously in memory.
    let tree_descriptions = resolve_required_path(
        args.tree_descriptions.as_deref(),
        facts_root.path(),
        &[
            "passive-tree/tree-descriptions/descriptions.json",
            "facts/descriptions/passive_tree/descriptions.json",
            "descriptions/passive_tree/descriptions.json",
        ],
        "tree-descriptions/descriptions.json",
    )?;
    let tree_reference = resolve_tree_reference_path(
        args.tree_reference.as_deref(),
        facts_root.path(),
        compat_root.path(),
    )?;

    let mut jewel_tables = BTreeMap::new();
    {
        let tree_supp = open_supplement(
            &mut facts,
            facts_root.path(),
            "passive-tree/supplement",
            &PASSIVE_TREE_SUPPLEMENT_TABLES,
            jewel_tables::TIMELESS_TABLES,
        )?;
        let refresh = PassiveTreeRefreshArgs {
            reference: tree_reference,
            descriptions: tree_descriptions.clone(),
            context_baseline: None,
        };
        record_domain_checked(
            &mut snapshot,
            &mut coverage_issues,
            "passive-tree",
            ordinary_facts::run_passive_tree(
                &mut facts,
                &CodecArgs::from_paths(
                    legacy_data_dir.join("base/passive_tree.json"),
                    policies.join("passive-tree.json"),
                )?,
                &refresh,
                Some(&tree_supp),
                compat_mode,
            )?,
            args.strict && cross_major_compat,
        )?;
        let jewel_slots_bytes = projections::passive_jewel_slots::project(&mut facts, &tree_supp)?;
        insert_unique(
            &mut snapshot,
            "overlay/passive_jewel_slots.json".into(),
            jewel_slots_bytes,
        )?;
        let jewel_radii_bytes = projections::jewel_radii::project(
            &mut facts,
            &tree_supp,
            &policies.join("jewel-radii.json"),
        )?;
        insert_unique(
            &mut snapshot,
            "base/jewel_radii.json".into(),
            jewel_radii_bytes,
        )?;
        jewel_tables::collect(tree_supp, jewel_tables::TIMELESS_TABLES, &mut jewel_tables);
    }

    // Socketables uses the global CSD inside tree-descriptions/descriptions.json.
    {
        record_domain(
            &mut snapshot,
            &mut coverage_issues,
            "socketables",
            ordinary_facts::run_socketables(
                &mut facts,
                &CodecArgs::from_paths(
                    legacy_data_dir.join("overlay/runes.json"),
                    policies.join("socketables.json"),
                )?,
                &tree_descriptions,
                mode,
            )?,
        )?;
    }

    // Stat descriptions, mod scalability, catalysts, and item granted skills share item-descriptions / sd_supp.
    {
        let item_descriptions = resolve_required_path(
            args.item_descriptions.as_deref(),
            facts_root.path(),
            &[
                "stat-descriptions/item-descriptions/descriptions.json",
                "facts/descriptions/item_stats/descriptions.json",
                "descriptions/item_stats/descriptions.json",
            ],
            "item-descriptions/descriptions.json",
        )?;
        let loaded_descriptions =
            ordinary_facts::load_item_descriptions(&facts, &item_descriptions)?;
        let sd_supp = open_supplement(
            &mut facts,
            facts_root.path(),
            "stat-descriptions/supplement",
            &STAT_DESC_SUPPLEMENT_TABLES,
            jewel_tables::AFFINITY_TABLES,
        )?;
        record_domain(
            &mut snapshot,
            &mut coverage_issues,
            "stat-descriptions",
            ordinary_facts::run_stat_descriptions(
                &mut facts,
                &CodecArgs::from_paths(
                    legacy_data_dir.join("overlay/stat_descriptions.json"),
                    policies.join("stat-descriptions.json"),
                )?,
                &loaded_descriptions,
                Some(&sd_supp),
            )?,
        )?;
        let mod_scalability_bytes =
            projections::mod_scalability::project(&mut facts, &loaded_descriptions)?;
        insert_unique(
            &mut snapshot,
            "overlay/mod_scalability.json".into(),
            mod_scalability_bytes,
        )?;
        let catalysts_bytes = projections::catalysts::project(
            &mut facts,
            &sd_supp,
            &policies.join("catalysts.json"),
        )?;
        insert_unique(
            &mut snapshot,
            "overlay/catalysts.json".into(),
            catalysts_bytes,
        )?;
        let item_grants_bytes = projections::item_granted_skills::project(
            &mut facts,
            &sd_supp,
            &policies.join("item-granted-skills.json"),
        )?;
        insert_unique(
            &mut snapshot,
            "overlay/item_granted_skills.json".into(),
            item_grants_bytes,
        )?;
        jewel_tables::collect(sd_supp, jewel_tables::AFFINITY_TABLES, &mut jewel_tables);
    }
    if let Some(bytes) = jewel_tables::encode(&jewel_tables)? {
        insert_unique(&mut snapshot, jewel_tables::PATH.into(), bytes)?;
    }

    // 6. Derived & projected members (special-derived, crafting-catalog,
    // gem-descriptions, item-class-names, unarmed-data, weapon-types).
    let derived_bytes = special_derived::project(
        snapshot
            .get("base/passive_tree.json")
            .ok_or("missing base/passive_tree.json")?,
    )?;
    insert_unique(
        &mut snapshot,
        "generated/special_derived.json".into(),
        derived_bytes,
    )?;

    let crafting_dir = resolve_crafting_dir(
        crafting_root.as_ref().map(InputDir::path),
        facts_root.path(),
        &facts_dir,
    )?;
    let crafting_bytes = projections::crafting_catalog::project(
        &crafting_dir,
        &facts_manifest_sha256,
        &version,
        &realm,
    )?;
    insert_unique(
        &mut snapshot,
        "overlay/trade_crafting_sources.json".into(),
        crafting_bytes,
    )?;

    let gem_desc_bytes = projections::gem_descriptions::project(
        &mut facts,
        snapshot
            .get("overlay/gem_effects.json")
            .ok_or("missing overlay/gem_effects.json")?,
        snapshot
            .get("base/granted_effects.json")
            .ok_or("missing base/granted_effects.json")?,
    )?;
    insert_unique(
        &mut snapshot,
        "overlay/gem_descriptions.json".into(),
        gem_desc_bytes,
    )?;

    let item_class_bytes = projections::item_class_names::project(&mut facts)?;
    insert_unique(
        &mut snapshot,
        "overlay/item_class_names.json".into(),
        item_class_bytes,
    )?;

    let character_metadata = resolve_required_path(
        None,
        facts_root.path(),
        &[
            "characters/metadata/metadata.json",
            "facts/characters/metadata/metadata.json",
        ],
        "characters/metadata/metadata.json",
    )?;
    let unarmed_bytes = projections::unarmed_data::project(
        &mut facts,
        &character_metadata,
        &policies.join("unarmed-data.json"),
    )?;
    insert_unique(
        &mut snapshot,
        "base/unarmed_data.json".into(),
        unarmed_bytes,
    )?;

    let weapon_types_bytes =
        projections::weapon_types::project(&mut facts, &policies.join("weapon-types.json"))?;
    insert_unique(
        &mut snapshot,
        "base/weapon_types.json".into(),
        weapon_types_bytes,
    )?;

    // 7. Optional locale overlay (`i18n/<lang>/*.json`).
    let mut locales = BTreeSet::new();
    if let Some(ref loc_root) = locale_root {
        collect_locale_files(loc_root.path(), &version, &mut snapshot, &mut locales)?;
    }

    // 8. Build `data/<patch>/manifest.json`.
    let manifest_bytes = build_snapshot_manifest(&version, &snapshot, &locales)?;

    // 9. Write output data directory (`data/<patch>/`, `data/overlay-common/`, `data/CURRENT`).
    let version_dir = args.out_data.join(&version);
    write_file(&version_dir.join("manifest.json"), &manifest_bytes)?;
    for (rel, bytes) in &snapshot {
        write_file(&version_dir.join(rel), bytes)?;
    }
    for (rel, bytes) in &common_files {
        write_file(&args.out_data.join(rel), bytes)?;
    }
    write_file(
        &args.out_data.join("CURRENT"),
        format!("{version}\n").as_bytes(),
    )?;

    // 10. Optional Web runtime pack (`manifest.json` + `blocks/{core,rules,locale}.json`).
    let mut web_releases = BTreeMap::new();
    if let Some(ref web_out) = args.web_pack_out {
        let target_locales: Vec<String> = if !args.web_locales.is_empty() {
            args.web_locales.clone()
        } else if locales.contains("zh-CN") {
            vec!["zh-CN".to_owned()]
        } else {
            locales.iter().cloned().collect()
        };
        require(
            !target_locales.is_empty(),
            "--web-pack-out requires at least one locale (pass --locale)",
        )?;

        let mut all_files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        all_files.insert(format!("{version}/manifest.json"), manifest_bytes.clone());
        for (rel, bytes) in &snapshot {
            all_files.insert(format!("{version}/{rel}"), bytes.clone());
        }
        for (rel, bytes) in &common_files {
            all_files.insert(rel.clone(), bytes.clone());
        }

        for locale in &target_locales {
            let (release, payloads) = runtime_pack::assemble(&all_files, &version, &realm, locale)?;
            let dest = if target_locales.len() == 1 {
                web_out.clone()
            } else {
                web_out.join(locale)
            };
            for (rel, bytes) in &payloads {
                write_file(&dest.join(rel), bytes)?;
            }
            let rt_id = release["runtime_identity"]
                .as_str()
                .unwrap_or("")
                .to_owned();
            let rel_id = release["release_id"].as_str().unwrap_or("").to_owned();
            web_releases.insert(locale.clone(), (rt_id, rel_id));
        }
    }

    // 11. Optional `web/src/lib/configGameRelevance.json`.
    if let Some(ref rel_out) = args.config_relevance_out {
        let relevance_bytes =
            config_relevance::generate(&snapshot, args.owned_config_options.as_deref())?;
        write_file(rel_out, &relevance_bytes)?;
    }

    Ok(BuildSummary {
        version,
        realm,
        snapshot_files: snapshot.len(),
        common_files: common_files.len(),
        locales: locales.into_iter().collect(),
        web_releases,
        coverage_issues,
    })
}

pub(crate) fn tree_version_for_patch(patch: &str) -> Option<&'static str> {
    const TREE_VERSIONS: &[(&str, &str)] = &[
        ("0.1", "0_1"),
        ("0.2", "0_2"),
        ("0.3", "0_3"),
        ("0.4", "0_4"),
        ("0.5", "0_5"),
        ("1.0", "1_0"),
    ];
    TREE_VERSIONS
        .iter()
        .find(|(prefix, _)| {
            patch == *prefix
                || patch
                    .strip_prefix(prefix)
                    .is_some_and(|rest| rest.starts_with('.'))
        })
        .map(|(_, label)| *label)
}

fn retarget_passive_jewels(raw: &[u8], tree_version: &str) -> Result<Vec<u8>, String> {
    let mut doc: Value = serde_json::from_slice(raw).map_err(|e| e.to_string())?;
    let obj = doc
        .as_object_mut()
        .ok_or("passive_jewels.json root must be an object")?;
    obj.insert(
        "tree_version".into(),
        Value::String(tree_version.to_owned()),
    );
    serde_json::to_vec(&doc).map_err(|e| e.to_string())
}

fn allowed_cross_major_drift_kinds(domain: &str) -> &'static [&'static str] {
    match domain {
        "gem-effects" => &["codec-tuple-mismatch"],
        "stat-set-codec" => &["codec-owner-unknown", "codec-ownership-unlisted"],
        "skill-stat-map" => &[
            "scope-binding-incomplete",
            "scope-skill-removed",
            "scope-stat-removed",
            "stat-absent-stale",
            "stat-absent-unlisted",
        ],
        "skill-overrides" => &["base-multiplier-no-target"],
        "granted-effect-minions" => &["missing-target-effect"],
        "spectres" => &["missing-target-variety"],
        "passive-tree" => &[
            "ascendancy-exclusion-changed",
            "ascendancy-frame",
            "excluded-ascendancy-node",
            "excluded-definition",
            "placement-rebase",
            "reference-context-changed",
            "reference-membership",
            "reference-missing",
            "render-context-changed",
            "text-binding-stale",
            "unclassified-name",
            "variant-context-changed",
            "variant-context-missing",
        ],
        _ => &[],
    }
}

fn record_domain(
    snapshot: &mut BTreeMap<String, Vec<u8>>,
    coverage_issues: &mut BTreeMap<String, usize>,
    name: &str,
    output: ordinary_facts::DomainOutput,
) -> Result<(), String> {
    record_domain_checked(snapshot, coverage_issues, name, output, false)
}

fn record_domain_checked(
    snapshot: &mut BTreeMap<String, Vec<u8>>,
    coverage_issues: &mut BTreeMap<String, usize>,
    name: &str,
    output: ordinary_facts::DomainOutput,
    strict_cross_major_check: bool,
) -> Result<(), String> {
    if strict_cross_major_check {
        let allowed = allowed_cross_major_drift_kinds(name);
        let unexpected: Vec<&str> = output
            .issue_kinds
            .iter()
            .map(String::as_str)
            .filter(|kind| !allowed.contains(kind))
            .collect();
        if !unexpected.is_empty() {
            return Err(format!(
                "{name}: unexpected strict coverage issue kinds on cross-major build: {unexpected:?}"
            ));
        }
    }
    if output.issue_count > 0 {
        coverage_issues.insert(name.to_owned(), output.issue_count);
    }
    for (rel, bytes) in output.files {
        insert_unique(snapshot, rel, bytes)?;
    }
    Ok(())
}
fn public_trigger_configs(raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut doc: Value = serde_json::from_slice(raw).map_err(|e| e.to_string())?;
    let meta = doc
        .get_mut("_meta")
        .and_then(Value::as_object_mut)
        .ok_or("Missing compatibility trigger metadata")?;
    meta.remove("regen_command");
    serde_json::to_vec(&doc).map_err(|e| e.to_string())
}

fn insert_unique(
    map: &mut BTreeMap<String, Vec<u8>>,
    key: String,
    bytes: Vec<u8>,
) -> Result<(), String> {
    require(
        map.insert(key.clone(), bytes).is_none(),
        &format!("duplicate snapshot member emitted: {key}"),
    )
}

fn resolve_crafting_dir(
    explicit: Option<&Path>,
    facts_root: &Path,
    facts_dir: &Path,
) -> Result<PathBuf, String> {
    if let Some(path) = explicit {
        return Ok(path.to_path_buf());
    }
    let bundled = facts_root.join("crafting");
    if bundled.is_dir() {
        // The unified archive keeps the crafting manifest beside its payload.
        return Ok(bundled);
    }
    if facts_root.join("crafting.json").is_file() {
        return Ok(facts_root.to_path_buf());
    }
    if facts_dir.join("crafting.json").is_file() {
        return Ok(facts_dir.to_path_buf());
    }
    Err(
        "missing crafting facts (pass --crafting <dir|zip> or include crafting.json in facts)"
            .into(),
    )
}

fn resolve_facts_dir(root: &Path) -> Result<PathBuf, String> {
    let nested = root.join("facts");
    if nested.join("manifest.json").is_file() {
        return Ok(nested);
    }
    if root.join("manifest.json").is_file() {
        return Ok(root.to_path_buf());
    }
    Err(format!(
        "facts manifest.json not found under {} or {}/facts",
        root.display(),
        root.display()
    ))
}

fn resolve_legacy_data_dir(compat_root: &Path) -> Result<PathBuf, String> {
    let direct = compat_root.join("data/0.5.5.4.2");
    if direct.join("manifest.json").is_file() {
        return Ok(direct);
    }
    let data_dir = compat_root.join("data");
    if data_dir.is_dir() {
        let mut versions = Vec::new();
        for entry in fs::read_dir(&data_dir).map_err(|e| e.to_string())? {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.is_dir() && path.join("manifest.json").is_file() {
                versions.push(path);
            }
        }
        versions.sort();
        if versions.len() == 1 {
            return Ok(versions.pop().unwrap());
        }
    }
    if compat_root.join("manifest.json").is_file() && compat_root.join("base").is_dir() {
        return Ok(compat_root.to_path_buf());
    }
    Err(format!(
        "compat-seed snapshot directory (data/<version>/manifest.json) not found under {}",
        compat_root.display()
    ))
}

fn resolve_optional_path(root: &Path, candidates: &[&str]) -> Option<PathBuf> {
    for rel in candidates {
        let p = root.join(rel);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

fn resolve_required_path(
    explicit: Option<&Path>,
    root: &Path,
    candidates: &[&str],
    label: &str,
) -> Result<PathBuf, String> {
    if let Some(p) = explicit {
        require(p.is_file(), &format!("{label} not found: {}", p.display()))?;
        return Ok(p.to_path_buf());
    }
    for rel in candidates {
        let p = root.join(rel);
        if p.is_file() {
            return Ok(p);
        }
    }
    Err(format!("{label} not found under {}", root.display()))
}

fn open_supplement(
    facts: &mut VerifiedFacts,
    facts_root: &Path,
    legacy_rel: &str,
    unified_tables: &[&str],
    optional_tables: &[&str],
) -> Result<reader::selected::Input, String> {
    let legacy_dir = facts_root.join(legacy_rel);
    if legacy_dir.join("manifest.json").is_file() {
        return reader::selected::open(&legacy_dir, &facts.manifest);
    }
    let tables: Vec<&str> = unified_tables
        .iter()
        .copied()
        .chain(optional_tables.iter().copied().filter(|name| {
            facts.manifest["files"]
                .get(format!("tables/{name}.json"))
                .is_some()
        }))
        .collect();
    reader::selected::from_facts(facts, &tables)
}

fn resolve_tree_reference_path(
    explicit: Option<&Path>,
    facts_root: &Path,
    compat_root: &Path,
) -> Result<PathBuf, String> {
    if let Some(path) = explicit {
        return if path.is_file() {
            Ok(path.to_path_buf())
        } else {
            Err(format!("missing tree reference: {}", path.display()))
        };
    }
    for dir_rel in [
        "passive-tree/tree-reference",
        "facts/tree-reference",
        "tree-reference",
    ] {
        let dir = facts_root.join(dir_rel);
        if !dir.is_dir() {
            continue;
        }
        let mut matches: Vec<PathBuf> = fs::read_dir(&dir)
            .map_err(|e| format!("read {}: {e}", dir.display()))?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("official-tree-") && n.ends_with(".json"))
            })
            .collect();
        matches.sort();
        if matches.len() == 1 {
            return Ok(matches.remove(0));
        }
        if matches.len() > 1 {
            return Err(format!(
                "ambiguous official-tree references in {}: {:?}",
                dir.display(),
                matches
            ));
        }
    }
    resolve_required_path(
        None,
        compat_root,
        &["official-tree-bd87e651.json"],
        "official-tree-bd87e651.json",
    )
}

fn collect_locale_files(
    locale_root: &Path,
    version: &str,
    snapshot: &mut BTreeMap<String, Vec<u8>>,
    locales: &mut BTreeSet<String>,
) -> Result<(), String> {
    let versioned = locale_root.join(format!("data/{version}/i18n"));
    let plain_i18n = locale_root.join("i18n");
    let i18n_dir = if versioned.is_dir() {
        versioned
    } else if plain_i18n.is_dir() {
        plain_i18n
    } else {
        locale_root.to_path_buf()
    };

    let mut lang_dirs: Vec<PathBuf> = fs::read_dir(&i18n_dir)
        .map_err(|e| format!("read locale dir {}: {e}", i18n_dir.display()))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    lang_dirs.sort();

    for lang_dir in lang_dirs {
        let lang = lang_dir
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("invalid locale directory name")?
            .to_owned();
        let mut files: Vec<PathBuf> = fs::read_dir(&lang_dir)
            .map_err(|e| format!("read {}: {e}", lang_dir.display()))?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("json"))
            .collect();
        files.sort();
        if files.is_empty() {
            continue;
        }
        locales.insert(lang.clone());
        for file in files {
            let name = file
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or("invalid locale file name")?;
            let bytes = read_regular(&file)?;
            insert_unique(snapshot, format!("i18n/{lang}/{name}"), bytes)?;
        }
    }
    Ok(())
}

fn build_snapshot_manifest(
    version: &str,
    snapshot: &BTreeMap<String, Vec<u8>>,
    locales: &BTreeSet<String>,
) -> Result<Vec<u8>, String> {
    let mut base_domains = BTreeSet::new();
    let mut generated_domains = BTreeSet::new();
    let mut overlay_domains = BTreeSet::new();
    let mut files_map = Map::new();

    for (rel, bytes) in snapshot {
        files_map.insert(rel.clone(), Value::String(sha256_hex(bytes)));
        if let Some(stem) = top_level_stem(rel, "base/") {
            base_domains.insert(stem);
        } else if let Some(stem) = top_level_stem(rel, "generated/") {
            generated_domains.insert(stem);
        } else if let Some(stem) = top_level_stem(rel, "overlay/") {
            overlay_domains.insert(stem);
        }
    }

    let doc = json!({
        "contract_version": pobr_data::CONTRACT_VERSION,
        "domains": {
            "base": base_domains.into_iter().collect::<Vec<_>>(),
            "generated": generated_domains.into_iter().collect::<Vec<_>>(),
            "overlay": overlay_domains.into_iter().collect::<Vec<_>>(),
        },
        "files": Value::Object(files_map),
        "languages": locales.iter().cloned().collect::<Vec<_>>(),
        "poe_version": version,
        "schema_version": 3,
    });
    let mut bytes = serde_json::to_vec(&doc).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn top_level_stem(rel: &str, prefix: &str) -> Option<String> {
    let rest = rel.strip_prefix(prefix)?;
    if rest.contains('/') {
        return None;
    }
    rest.strip_suffix(".json").map(ToOwned::to_owned)
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
    }
    fs::write(path, bytes).map_err(|e| format!("write {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::{resolve_crafting_dir, resolve_tree_reference_path};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[test]
    fn full_snapshot_omits_generator_command_but_keeps_trigger_rules_and_provenance() {
        let source = serde_json::json!({"configs": [{"id": 4}], "_meta": {"revision": 1, "regen_command": "private"}});
        let bytes = super::public_trigger_configs(source.to_string().as_bytes()).unwrap();
        let doc: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            doc,
            serde_json::json!({"configs": [{"id": 4}], "_meta": {"revision": 1}})
        );
    }

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "pobr-pack-pipeline-{label}-{}-{id}",
                std::process::id()
            ));
            fs::create_dir(&dir).expect("create fresh temp dir");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn resolve_crafting_dir_prefers_explicit_then_unified_then_flat_fallbacks() {
        let tmp = TempDir::new("crafting");
        let facts_root = tmp.0.join("archive");
        let facts_dir = facts_root.join("facts");
        let explicit = tmp.0.join("explicit-crafting");
        fs::create_dir_all(&facts_dir).unwrap();
        fs::create_dir_all(&explicit).unwrap();

        assert!(resolve_crafting_dir(None, &facts_root, &facts_dir).is_err());

        fs::write(facts_dir.join("crafting.json"), b"{}").unwrap();
        assert_eq!(
            resolve_crafting_dir(None, &facts_root, &facts_dir).unwrap(),
            facts_dir
        );

        fs::write(facts_root.join("crafting.json"), b"{}").unwrap();
        assert_eq!(
            resolve_crafting_dir(None, &facts_root, &facts_dir).unwrap(),
            facts_root
        );

        let unified = facts_root.join("crafting");
        fs::create_dir_all(&unified).unwrap();
        assert_eq!(
            resolve_crafting_dir(None, &facts_root, &facts_dir).unwrap(),
            unified
        );

        assert_eq!(
            resolve_crafting_dir(Some(&explicit), &facts_root, &facts_dir).unwrap(),
            explicit
        );
    }

    #[test]
    fn resolve_tree_reference_path_discovers_versioned_official_tree_or_falls_back() {
        let tmp = TempDir::new("tree-ref");
        let facts_root = tmp.0.join("facts");
        let compat_root = tmp.0.join("compat");
        let tree_dir = facts_root.join("passive-tree/tree-reference");
        fs::create_dir_all(&tree_dir).unwrap();
        fs::create_dir_all(&compat_root).unwrap();
        let fallback = compat_root.join("official-tree-bd87e651.json");
        fs::write(&fallback, b"{}").unwrap();

        assert_eq!(
            resolve_tree_reference_path(None, &facts_root, &compat_root).unwrap(),
            fallback
        );

        let tree_1_0 = tree_dir.join("official-tree-73854d1d.json");
        fs::write(&tree_1_0, b"{}").unwrap();
        assert_eq!(
            resolve_tree_reference_path(None, &facts_root, &compat_root).unwrap(),
            tree_1_0
        );

        fs::write(tree_dir.join("official-tree-bd87e651.json"), b"{}").unwrap();
        assert!(resolve_tree_reference_path(None, &facts_root, &compat_root).is_err());
    }

    #[test]
    fn tree_version_for_patch_and_passive_jewels_retargeting() {
        assert_eq!(super::tree_version_for_patch("0.5.5.10"), Some("0_5"));
        assert_eq!(super::tree_version_for_patch("1.0.0.1"), Some("1_0"));
        assert_eq!(super::tree_version_for_patch("1.0.0.1b"), Some("1_0"));
        assert_eq!(super::tree_version_for_patch("9.9.0"), None);
        let updated =
            super::retarget_passive_jewels(br#"{"tree_version":"0_5","ring_sizes":{}}"#, "1_0")
                .unwrap();
        let doc: serde_json::Value = serde_json::from_slice(&updated).unwrap();
        assert_eq!(doc["tree_version"], "1_0");
    }
}
