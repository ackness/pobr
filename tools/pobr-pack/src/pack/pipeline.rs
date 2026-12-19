//! Single-pass offline compiler pipeline: `facts` + `rules/` + `--compat-seed` ->
//! `data/<patch>/`, `data/overlay-common/`, `data/CURRENT`, Web runtime blocks, and
//! `web/src/lib/configGameRelevance.json`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Map, Value, json};

use crate::facts::reader::{self, VerifiedFacts};
use crate::facts::trust::{
    is_safe_game_patch, read_regular, read_regular_under, require, strict_json,
    validate_game_patch, validate_relative_path,
};
use crate::ordinary_facts::{
    self,
    coverage::{self, AdapterMode, Issue as CoverageIssue},
};
use crate::pack::{
    config_relevance, jewel_tables, lossless, prune, runtime_pack, verify_rules, zip_util::InputDir,
};
use crate::projections;
use crate::raw_source::sha256_hex;
use crate::special_derived;

static ATOMIC_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

const COMPAT_SEED_FROZEN: [&str; 2] = [
    "generated/special_vendor.json",
    "overlay/trade_catalog.json",
];

const STAT_DESC_SUPPLEMENT_TABLES: [&str; 14] = [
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
    "UniqueJewelLimits",
    "UniqueMagesLegacy",
    "Words",
];

const PASSIVE_TREE_SUPPLEMENT_TABLES: [&str; 10] = [
    "Ascendancy",
    "AscendancyPassiveSkillOverrides",
    "BaseItemTypes",
    "ClientStrings",
    "GrantedEffects",
    "PassiveJewelRadii",
    "PassiveJewelSlots",
    "PassiveSkills",
    "PassiveSkillStatCategories",
    "SkillGems",
];

const ACTOR_SUPPLEMENT_TABLES: [&str; 1] = ["MonsterCategories"];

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
    pub coverage_report_out: Option<PathBuf>,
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
    pub coverage_issue_details: Vec<CoverageIssue>,
    pub coverage_report: Value,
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
    let legacy = VerifiedLegacy::open(compat_root.path())?;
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

    let policies = args.rules.join("policies");
    let mut snapshot: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut coverage_acc = coverage::Coverage::new(mode, "build");

    // 1. Copy and compact the PoBR-owned frozen files from `rules/engine/{base,overlay}/`.
    for name in verify_rules::EXPECTED_ENGINE_BASE {
        let rel = format!("base/{name}");
        let bytes = compact_copied_json(
            &read_regular(&args.rules.join("engine/base").join(name))?,
            &rel,
        )?;
        insert_unique(&mut snapshot, rel, bytes)?;
    }
    for name in verify_rules::EXPECTED_ENGINE_OVERLAY {
        let rel = format!("overlay/{name}");
        let bytes = compact_copied_json(
            &read_regular(&args.rules.join("engine/overlay").join(name))?,
            &rel,
        )?;
        insert_unique(&mut snapshot, rel, bytes)?;
    }
    // 2. Copy and compact the 2 remaining frozen compatibility files from `--compat-seed`
    // (verified against compat-seed manifest digest/size before compacting).
    for rel in COMPAT_SEED_FROZEN {
        let bytes = compact_copied_json(&legacy.read_verified(rel)?, rel)?;
        insert_unique(&mut snapshot, rel.to_owned(), bytes)?;
    }

    // 3. Copy the shared overlay-common files from `rules/common/`.
    let mut common_files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for name in verify_rules::EXPECTED_COMMON {
        let bytes = read_regular(&args.rules.join("common").join(name))?;
        common_files.insert(format!("overlay-common/{name}"), bytes);
    }

    // 4. Run pure-facts & lightweight ordinary domains first.
    record_domain(
        &mut snapshot,
        &mut coverage_acc,
        "stats-mods",
        ordinary_facts::run_stats_mods(&mut facts)?,
    )?;
    record_domain(
        &mut snapshot,
        &mut coverage_acc,
        "skills",
        ordinary_facts::run_skills(&mut facts, mode)?,
    )?;
    record_domain(
        &mut snapshot,
        &mut coverage_acc,
        "monster-resistances",
        ordinary_facts::run_monster_resistances(&mut facts)?,
    )?;
    record_domain(
        &mut snapshot,
        &mut coverage_acc,
        "totem-varieties",
        ordinary_facts::run_totem_varieties(&mut facts)?,
    )?;
    record_domain(
        &mut snapshot,
        &mut coverage_acc,
        "monster-scaling",
        ordinary_facts::run_monster_scaling(&mut facts)?,
    )?;
    record_domain(
        &mut snapshot,
        &mut coverage_acc,
        "gem-quality",
        ordinary_facts::run_gem_quality(&mut facts, &policies.join("gem-quality.json"), mode)?,
    )?;
    record_domain(
        &mut snapshot,
        &mut coverage_acc,
        "boss-poise",
        ordinary_facts::run_boss_poise(&mut facts, &policies.join("boss-poise.json"))?,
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
    let (base_items_output, base_items_defs, has_base_inheritance) =
        ordinary_facts::run_base_items(&mut facts, inheritance_path.as_deref())?;
    record_domain(
        &mut snapshot,
        &mut coverage_acc,
        "base-items",
        base_items_output,
    )?;

    record_domain(
        &mut snapshot,
        &mut coverage_acc,
        "gem-effects",
        ordinary_facts::run_gem_effects(&mut facts, &policies.join("gem-effects.json"), mode)?,
    )?;
    record_domain(
        &mut snapshot,
        &mut coverage_acc,
        "stat-set-codec",
        ordinary_facts::run_stat_set_codec(&mut facts, &policies.join("stat-set-codec.json"))?,
    )?;
    record_domain(
        &mut snapshot,
        &mut coverage_acc,
        "skill-overrides",
        ordinary_facts::run_skill_overrides(&mut facts, &policies.join("skill-overrides.json"))?,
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
    let character_metadata_doc =
        projections::unarmed_data::load_verified_character_metadata(&facts, &character_metadata)?;
    record_domain(
        &mut snapshot,
        &mut coverage_acc,
        "runtime-constants",
        ordinary_facts::run_runtime_constants(
            &mut facts,
            &character_metadata_doc,
            &policies.join("runtime-constants.json"),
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
            &mut coverage_acc,
            "minions",
            ordinary_facts::run_minions(
                &mut facts,
                &policies.join("actors-minions.json"),
                &minions_supp,
            )?,
        )?;
    }
    let minion_links_output = ordinary_facts::run_granted_effect_minions(
        &mut facts,
        &policies.join("actors-minion-links.json"),
        snapshot
            .get("overlay/minions.json")
            .ok_or("missing overlay/minions.json")?,
    )?;
    record_domain(
        &mut snapshot,
        &mut coverage_acc,
        "granted-effect-minions",
        minion_links_output,
    )?;
    {
        let spectres_supp = open_supplement(
            &mut facts,
            facts_root.path(),
            "spectres/supplement",
            &ACTOR_SUPPLEMENT_TABLES,
            &[],
        )?;
        record_domain(
            &mut snapshot,
            &mut coverage_acc,
            "spectres",
            ordinary_facts::run_spectres(
                &mut facts,
                &policies.join("actors-spectres.json"),
                &spectres_supp,
            )?,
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
    let tree_reference =
        resolve_tree_reference_path(args.tree_reference.as_deref(), facts_root.path())?;

    let mut jewel_tables = BTreeMap::new();
    {
        let loaded_tree_descriptions =
            ordinary_facts::load_item_descriptions(&facts, &tree_descriptions)?;
        {
            let mut tree_supp = open_supplement(
                &mut facts,
                facts_root.path(),
                "passive-tree/supplement",
                &PASSIVE_TREE_SUPPLEMENT_TABLES,
                jewel_tables::TIMELESS_TABLES,
            )?;
            record_domain(
                &mut snapshot,
                &mut coverage_acc,
                "passive-tree",
                ordinary_facts::run_passive_tree(
                    &mut facts,
                    &policies.join("passive-tree.json"),
                    &tree_reference,
                    &loaded_tree_descriptions,
                    &tree_supp,
                    mode,
                )?,
            )?;
            let jewel_slots_bytes =
                projections::passive_jewel_slots::project(&mut facts, &tree_supp)?;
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
            let passive_jewels_bytes = projections::passive_jewels::project(
                &mut facts,
                &tree_supp,
                &loaded_tree_descriptions,
                &jewel_radii_bytes,
                target_tree_version.ok_or_else(|| {
                    format!("passive_jewels: unsupported game_patch {version:?} for tree_version")
                })?,
                &policies.join("passive-jewels.json"),
            )?;
            insert_unique(
                &mut snapshot,
                "base/jewel_radii.json".into(),
                jewel_radii_bytes,
            )?;
            insert_unique(
                &mut snapshot,
                "overlay/passive_jewels.json".into(),
                passive_jewels_bytes,
            )?;
            jewel_tables::collect(
                &mut tree_supp,
                jewel_tables::TIMELESS_TABLES,
                &mut jewel_tables,
            );
        }

        // Socketables shares the verified global CSD inside tree-descriptions/descriptions.json.
        record_domain(
            &mut snapshot,
            &mut coverage_acc,
            "socketables",
            ordinary_facts::run_socketables(
                &mut facts,
                &policies.join("socketables.json"),
                &loaded_tree_descriptions,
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
        record_domain(
            &mut snapshot,
            &mut coverage_acc,
            "base-item-overrides",
            ordinary_facts::run_base_item_overrides(
                &mut facts,
                &base_items_defs,
                has_base_inheritance,
                &loaded_descriptions,
                &policies.join("base-items-inherited-tags.json"),
            )?,
        )?;
        let mut sd_supp = open_supplement(
            &mut facts,
            facts_root.path(),
            "stat-descriptions/supplement",
            &STAT_DESC_SUPPLEMENT_TABLES,
            jewel_tables::AFFINITY_TABLES,
        )?;
        record_domain(
            &mut snapshot,
            &mut coverage_acc,
            "stat-descriptions",
            ordinary_facts::run_stat_descriptions(
                &facts,
                &policies.join("stat-descriptions.json"),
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
        jewel_tables::collect(
            &mut sd_supp,
            jewel_tables::AFFINITY_TABLES,
            &mut jewel_tables,
        );
        let stat_descriptions_bytes = snapshot
            .get("overlay/stat_descriptions.json")
            .map(Vec::as_slice);
        let jewel_tables_bytes =
            jewel_tables::encode(&jewel_tables, &mut facts, stat_descriptions_bytes)?;
        insert_unique(&mut snapshot, jewel_tables::PATH.into(), jewel_tables_bytes)?;
        let jewel_radii_bytes = snapshot
            .get("base/jewel_radii.json")
            .ok_or("missing base/jewel_radii.json")?;
        let jewel_tables_bytes = snapshot
            .get(jewel_tables::PATH)
            .ok_or("missing base/jewel_tables.json")?;
        // Verify legacy uniques.json against compat-seed manifest before handing path to uniques.
        let _ = legacy.read_verified("overlay/uniques.json")?;
        let uniques_bytes = projections::uniques::project(
            &legacy.data_dir().join("overlay/uniques.json"),
            &policies.join("uniques.json"),
            &mut facts,
            &sd_supp,
            &loaded_descriptions,
            jewel_radii_bytes,
            jewel_tables_bytes,
        )?;
        insert_unique(&mut snapshot, "overlay/uniques.json".into(), uniques_bytes)?;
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

    let crafting_source = resolve_crafting_source(
        crafting_root.as_ref().map(InputDir::path),
        facts_root.path(),
        &facts_dir,
        &facts,
    )?;
    let crafting_bytes = project_crafting(
        &crafting_source,
        &mut facts,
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

    let unarmed_bytes = projections::unarmed_data::project(
        &mut facts,
        &character_metadata_doc,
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
        collect_locale_files(
            loc_root.path(),
            &version,
            &realm,
            &mut snapshot,
            &mut locales,
        )?;
    }

    // 7b. Prune unreachable monster/NPC skills, non-player mod domains, and
    // unreferenced stat/description entries from the emitted runtime snapshot.
    prune::prune_snapshot(&mut snapshot, &common_files, &args.rules)?;

    // 8. Build `data/<patch>/manifest.json` in memory.
    let manifest_bytes = build_snapshot_manifest(&version, &snapshot, &locales)?;

    // 9. Optional Web runtime pack (`manifest.json` + `blocks/{core,rules,locale}.json`),
    // assembled and verified completely in memory before any disk writes.
    let mut web_releases = BTreeMap::new();
    let web_pack_tree: Option<(&Path, BTreeMap<String, Vec<u8>>)> = if let Some(ref web_out) =
        args.web_pack_out
    {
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

        let mut staged_web = BTreeMap::new();
        for locale in &target_locales {
            require(
                is_valid_language_tag(locale),
                &format!("invalid --web-locale language tag: {locale:?}"),
            )?;
            let (release, payloads) = runtime_pack::assemble(&all_files, &version, &realm, locale)?;
            for (rel, bytes) in payloads {
                validate_relative_path(&rel)?;
                let staged_rel = if target_locales.len() == 1 {
                    rel
                } else {
                    format!("{locale}/{rel}")
                };
                insert_unique(&mut staged_web, staged_rel, bytes)?;
            }
            let rt_id = release["runtime_identity"]
                .as_str()
                .unwrap_or("")
                .to_owned();
            let rel_id = release["release_id"].as_str().unwrap_or("").to_owned();
            web_releases.insert(locale.clone(), (rt_id, rel_id));
        }
        Some((web_out.as_path(), staged_web))
    } else {
        None
    };

    // 10. Optional `web/src/lib/configGameRelevance.json` and structured coverage report,
    // generated in memory before disk writes so snapshot directories stay pure.
    let config_relevance_output: Option<(&Path, Vec<u8>)> =
        if let Some(ref rel_out) = args.config_relevance_out {
            let relevance_bytes =
                config_relevance::generate(&snapshot, args.owned_config_options.as_deref())?;
            Some((rel_out.as_path(), relevance_bytes))
        } else {
            None
        };

    let coverage_report = coverage_acc.summary();
    let coverage_issues = coverage_acc.counts_by_domain();
    let coverage_issue_details = coverage_acc.into_issues();
    let coverage_report_output: Option<(&Path, Vec<u8>)> =
        if let Some(ref cov_out) = args.coverage_report_out {
            let report_bytes = ordinary_facts::pretty_bytes(&coverage_report)?;
            Some((cov_out.as_path(), report_bytes))
        } else {
            None
        };

    // 11. Atomically commit all validated outputs to disk; update `CURRENT` last.
    validate_game_patch(&version)?;
    let mut version_tree = BTreeMap::new();
    insert_unique(&mut version_tree, "manifest.json".into(), manifest_bytes)?;
    for (rel, bytes) in &snapshot {
        insert_unique(&mut version_tree, rel.clone(), bytes.clone())?;
    }
    let mut common_tree = BTreeMap::new();
    for (rel, bytes) in &common_files {
        let stripped = rel
            .strip_prefix("overlay-common/")
            .ok_or_else(|| format!("unexpected common file path: {rel}"))?;
        insert_unique(&mut common_tree, stripped.to_owned(), bytes.clone())?;
    }

    let version_dir = args.out_data.join(&version);
    let overlay_common_dir = args.out_data.join("overlay-common");
    let current_path = args.out_data.join("CURRENT");

    // Pre-flight target checks so a symlink destination fails before modifying any directory.
    reject_symlink_or_non_dir(&args.out_data)?;
    reject_symlink_or_non_dir(&version_dir)?;
    reject_symlink_or_non_dir(&overlay_common_dir)?;
    reject_symlink_or_non_file(&current_path)?;
    if let Some((web_out, _)) = &web_pack_tree {
        reject_symlink_or_non_dir(web_out)?;
    }
    if let Some((rel_out, _)) = &config_relevance_output {
        reject_symlink_or_non_file(rel_out)?;
    }
    if let Some((cov_out, _)) = &coverage_report_output {
        reject_symlink_or_non_file(cov_out)?;
    }

    write_tree_atomic(&version_dir, &version_tree)?;
    write_tree_atomic(&overlay_common_dir, &common_tree)?;
    if let Some((web_out, web_tree)) = &web_pack_tree {
        write_tree_atomic(web_out, web_tree)?;
    }
    if let Some((rel_out, relevance_bytes)) = &config_relevance_output {
        write_file_atomic(rel_out, relevance_bytes)?;
    }
    if let Some((cov_out, coverage_bytes)) = &coverage_report_output {
        write_file_atomic(cov_out, coverage_bytes)?;
    }
    write_file_atomic(&current_path, format!("{version}\n").as_bytes())?;

    Ok(BuildSummary {
        version,
        realm,
        snapshot_files: snapshot.len(),
        common_files: common_files.len(),
        locales: locales.into_iter().collect(),
        web_releases,
        coverage_issues,
        coverage_issue_details,
        coverage_report,
    })
}

pub(crate) fn tree_version_for_patch(patch: &str) -> Option<&'static str> {
    if !is_safe_game_patch(patch) {
        return None;
    }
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
                || patch.strip_prefix(prefix).is_some_and(|rest| {
                    rest.strip_prefix('.').is_some_and(|tail| {
                        !tail.is_empty()
                            && tail
                                .split('.')
                                .all(|seg| !seg.is_empty() && seg.as_bytes()[0].is_ascii_digit())
                    })
                })
        })
        .map(|(_, label)| *label)
}

fn record_domain(
    snapshot: &mut BTreeMap<String, Vec<u8>>,
    coverage_acc: &mut coverage::Coverage,
    name: &str,
    output: ordinary_facts::DomainOutput,
) -> Result<(), String> {
    require(
        output.issues.iter().all(|issue| issue.domain() == name),
        &format!("coverage issue domain mismatch for {name}"),
    )?;
    coverage_acc.extend_issues(output.issues);
    for (rel, bytes) in output.files {
        insert_unique(snapshot, rel, bytes)?;
    }
    Ok(())
}

fn compact_copied_json(bytes: &[u8], label: &str) -> Result<Vec<u8>, String> {
    lossless::LosslessValue::parse(bytes)
        .map(|value| value.to_compact_bytes())
        .map_err(|e| format!("{label}: {e}"))
}

fn insert_unique(
    map: &mut BTreeMap<String, Vec<u8>>,
    key: String,
    bytes: Vec<u8>,
) -> Result<(), String> {
    validate_relative_path(&key)?;
    require(
        map.insert(key.clone(), bytes).is_none(),
        &format!("duplicate snapshot member emitted: {key}"),
    )
}

#[derive(Debug, PartialEq, Eq)]
enum CraftingSource {
    Standalone(PathBuf),
    EmbeddedInFacts,
}

fn resolve_crafting_source(
    explicit: Option<&Path>,
    facts_root: &Path,
    facts_dir: &Path,
    facts: &VerifiedFacts,
) -> Result<CraftingSource, String> {
    if let Some(path) = explicit {
        return Ok(CraftingSource::Standalone(path.to_path_buf()));
    }
    let bundled = facts_root.join("crafting");
    if bundled.is_dir() {
        // The unified archive keeps the crafting manifest beside its payload.
        return Ok(CraftingSource::Standalone(bundled));
    }
    if facts_root != facts_dir && facts_root.join("crafting.json").is_file() {
        return Ok(CraftingSource::Standalone(facts_root.to_path_buf()));
    }
    if facts_dir.join("crafting.json").is_file()
        || facts.manifest["files"].get("crafting.json").is_some()
    {
        return Ok(CraftingSource::EmbeddedInFacts);
    }
    Err(
        "missing crafting facts (pass --crafting <dir|zip> or include crafting.json in facts)"
            .into(),
    )
}

fn project_crafting(
    source: &CraftingSource,
    facts: &mut VerifiedFacts,
    facts_manifest_sha256: &str,
    version: &str,
    realm: &str,
) -> Result<Vec<u8>, String> {
    match source {
        CraftingSource::Standalone(dir) => {
            projections::crafting_catalog::project(dir, facts_manifest_sha256, version, realm)
        }
        CraftingSource::EmbeddedInFacts => projections::crafting_catalog::project_embedded(facts),
    }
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

struct VerifiedLegacy {
    legacy_data_dir: PathBuf,
    legacy_rel_prefix: Option<String>,
    snapshot_manifest: Value,
    part_manifest: Option<Value>,
}

impl VerifiedLegacy {
    fn open(compat_root: &Path) -> Result<Self, String> {
        let (legacy_data_dir, legacy_rel_prefix) = resolve_legacy_data_dir(compat_root)?;
        let snapshot_manifest_bytes = read_regular_under(&legacy_data_dir, "manifest.json")?;
        let snapshot_manifest = strict_json(&snapshot_manifest_bytes)
            .map_err(|e| format!("compat-seed snapshot manifest.json: {e}"))?;
        require(
            snapshot_manifest["files"].is_object(),
            "compat-seed snapshot manifest.json missing files inventory",
        )?;

        let part_manifest = if let Some(ref prefix) = legacy_rel_prefix {
            let root_manifest_path = compat_root.join("manifest.json");
            match fs::symlink_metadata(&root_manifest_path) {
                Ok(meta) => {
                    require(
                        !meta.file_type().is_symlink() && meta.is_file(),
                        "compat-seed manifest.json must be a regular non-symlink file",
                    )?;
                    let part_bytes = read_regular_under(compat_root, "manifest.json")?;
                    let part_doc = strict_json(&part_bytes)
                        .map_err(|e| format!("compat-seed manifest.json: {e}"))?;
                    require(
                        part_doc["schema"] == "pobr-build-data-part/v1"
                            && part_doc["files"].is_object(),
                        "compat-seed manifest.json has invalid schema or files inventory",
                    )?;
                    let manifest_key = format!("{prefix}/manifest.json");
                    verify_part_entry(&part_doc, &manifest_key, &snapshot_manifest_bytes)?;
                    Some(part_doc)
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(format!("stat {}: {e}", root_manifest_path.display())),
            }
        } else {
            None
        };

        Ok(Self {
            legacy_data_dir,
            legacy_rel_prefix,
            snapshot_manifest,
            part_manifest,
        })
    }

    fn data_dir(&self) -> &Path {
        &self.legacy_data_dir
    }

    fn read_verified(&self, rel: &str) -> Result<Vec<u8>, String> {
        validate_relative_path(rel)?;
        let raw = read_regular_under(&self.legacy_data_dir, rel)?;
        let actual_sha = sha256_hex(&raw);

        let snap_entry = self
            .snapshot_manifest
            .get("files")
            .and_then(Value::as_object)
            .and_then(|files| files.get(rel))
            .ok_or_else(|| format!("compat-seed snapshot manifest missing {rel}"))?;
        if let Some(expected_sha) = snap_entry.as_str() {
            require(
                expected_sha == actual_sha,
                &format!("compat-seed sha256 mismatch for {rel}"),
            )?;
        } else if let Some(obj) = snap_entry.as_object() {
            let expected_bytes = obj
                .get("bytes")
                .and_then(Value::as_u64)
                .ok_or_else(|| format!("compat-seed manifest missing bytes for {rel}"))?;
            let expected_sha = obj
                .get("sha256")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("compat-seed manifest missing sha256 for {rel}"))?;
            require(
                raw.len() as u64 == expected_bytes && actual_sha == expected_sha,
                &format!("compat-seed fingerprint mismatch for {rel}"),
            )?;
        } else {
            return Err(format!(
                "compat-seed snapshot manifest has invalid entry for {rel}"
            ));
        }

        if let (Some(part), Some(prefix)) = (&self.part_manifest, &self.legacy_rel_prefix) {
            let full_key = format!("{prefix}/{rel}");
            verify_part_entry(part, &full_key, &raw)?;
        }

        Ok(raw)
    }
}

fn verify_part_entry(part_manifest: &Value, key: &str, raw: &[u8]) -> Result<(), String> {
    let entry = part_manifest
        .get("files")
        .and_then(Value::as_object)
        .and_then(|files| files.get(key))
        .and_then(Value::as_object)
        .ok_or_else(|| format!("part manifest missing file entry {key}"))?;
    let expected_bytes = entry
        .get("bytes")
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("part manifest missing bytes for {key}"))?;
    let expected_sha = entry
        .get("sha256")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("part manifest missing sha256 for {key}"))?;
    require(
        raw.len() as u64 == expected_bytes && sha256_hex(raw) == expected_sha,
        &format!("part manifest fingerprint mismatch for {key}"),
    )
}

fn resolve_legacy_data_dir(compat_root: &Path) -> Result<(PathBuf, Option<String>), String> {
    let data_dir = compat_root.join("data");
    if let Ok(meta) = fs::symlink_metadata(&data_dir) {
        require(
            !meta.file_type().is_symlink() && meta.is_dir(),
            &format!(
                "{}: regular non-symlink directory required",
                data_dir.display()
            ),
        )?;
        let direct = data_dir.join("0.5.5.4.2");
        if let Ok(dmeta) = fs::symlink_metadata(&direct) {
            require(
                !dmeta.file_type().is_symlink() && dmeta.is_dir(),
                &format!(
                    "{}: regular non-symlink directory required",
                    direct.display()
                ),
            )?;
            if direct.join("manifest.json").is_file() {
                return Ok((direct, Some("data/0.5.5.4.2".to_owned())));
            }
        }
        let mut versions = Vec::new();
        for entry in
            fs::read_dir(&data_dir).map_err(|e| format!("read {}: {e}", data_dir.display()))?
        {
            let entry = entry.map_err(|e| format!("dir entry in {}: {e}", data_dir.display()))?;
            let ft = entry
                .file_type()
                .map_err(|e| format!("file type in {}: {e}", data_dir.display()))?;
            if ft.is_symlink() {
                return Err(format!(
                    "{}: symlink forbidden inside compat-seed data/",
                    entry.path().display()
                ));
            }
            let path = entry.path();
            if ft.is_dir() && path.join("manifest.json").is_file() {
                let ver_name = entry
                    .file_name()
                    .into_string()
                    .map_err(|_| "non-UTF8 version dir in compat-seed")?;
                validate_game_patch(&ver_name)?;
                versions.push((path, format!("data/{ver_name}")));
            }
        }
        versions.sort_by(|a, b| a.0.cmp(&b.0));
        if versions.len() == 1 {
            let (path, prefix) = versions.pop().unwrap();
            return Ok((path, Some(prefix)));
        }
    }
    if compat_root.join("manifest.json").is_file() && compat_root.join("base").is_dir() {
        return Ok((compat_root.to_path_buf(), None));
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
        let entries = fs::read_dir(&dir)
            .map_err(|e| format!("read {}: {e}", dir.display()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("dir entry in {}: {e}", dir.display()))?;
        let mut matches: Vec<PathBuf> = entries
            .into_iter()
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
    Err(format!(
        "official-tree-*.json reference not found under {}",
        facts_root.display()
    ))
}

/// BCP-47 language tag validator matching `pipeline/runtime/data_bundle.py::LANGUAGE_TAG`
/// (`[a-z]{2,3}(?:-[A-Za-z0-9]{2,8})*`).
fn is_valid_language_tag(tag: &str) -> bool {
    let mut parts = tag.split('-');
    let Some(primary) = parts.next() else {
        return false;
    };
    if !(2..=3).contains(&primary.len()) || !primary.bytes().all(|b| b.is_ascii_lowercase()) {
        return false;
    }
    parts.all(|sub| (2..=8).contains(&sub.len()) && sub.bytes().all(|b| b.is_ascii_alphanumeric()))
}

fn collect_locale_files(
    locale_root: &Path,
    version: &str,
    realm: &str,
    snapshot: &mut BTreeMap<String, Vec<u8>>,
    locales: &mut BTreeSet<String>,
) -> Result<(), String> {
    validate_game_patch(version)?;

    // Validate optional `manifest.json` (`pobr-build-data-part/v1`, kind=`language`) when present.
    let part_manifest = match fs::symlink_metadata(locale_root.join("manifest.json")) {
        Ok(meta) => {
            require(
                !meta.file_type().is_symlink() && meta.is_file(),
                "locale manifest.json must be a regular non-symlink file",
            )?;
            let raw = read_regular_under(locale_root, "manifest.json")?;
            let doc = strict_json(&raw).map_err(|e| format!("locale manifest.json: {e}"))?;
            require(
                doc["schema"] == "pobr-build-data-part/v1"
                    && doc["kind"] == "language"
                    && doc["target"]["game"] == "poe2"
                    && doc["target"]["game_patch"] == version
                    && doc["target"]["realm"] == realm
                    && doc["files"].is_object(),
                "locale manifest.json schema/kind/target mismatch",
            )?;
            Some(doc)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => {
            return Err(format!(
                "stat {}: {e}",
                locale_root.join("manifest.json").display()
            ));
        }
    };

    let data_dir = locale_root.join("data");
    let plain_i18n = locale_root.join("i18n");
    let (i18n_dir, rel_prefix) = match fs::symlink_metadata(&data_dir) {
        Ok(meta) => {
            require(
                !meta.file_type().is_symlink() && meta.is_dir(),
                &format!(
                    "{}: regular non-symlink directory required",
                    data_dir.display()
                ),
            )?;
            let ver_dir = data_dir.join(version);
            let ver_meta = fs::symlink_metadata(&ver_dir).map_err(|_| {
                format!("locale package contains data/ but is missing data/{version}/i18n")
            })?;
            require(
                !ver_meta.file_type().is_symlink() && ver_meta.is_dir(),
                &format!(
                    "{}: regular non-symlink directory required",
                    ver_dir.display()
                ),
            )?;
            let versioned = ver_dir.join("i18n");
            let i18n_meta = fs::symlink_metadata(&versioned).map_err(|_| {
                format!("locale package contains data/ but is missing data/{version}/i18n")
            })?;
            require(
                !i18n_meta.file_type().is_symlink() && i18n_meta.is_dir(),
                &format!(
                    "{}: regular non-symlink directory required",
                    versioned.display()
                ),
            )?;
            (versioned, format!("data/{version}/i18n"))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            match fs::symlink_metadata(&plain_i18n) {
                Ok(meta) => {
                    require(
                        !meta.file_type().is_symlink() && meta.is_dir(),
                        &format!(
                            "{}: regular non-symlink directory required",
                            plain_i18n.display()
                        ),
                    )?;
                    (plain_i18n, "i18n".to_owned())
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    (locale_root.to_path_buf(), String::new())
                }
                Err(e) => return Err(format!("stat {}: {e}", plain_i18n.display())),
            }
        }
        Err(e) => return Err(format!("stat {}: {e}", data_dir.display())),
    };

    let entries = fs::read_dir(&i18n_dir)
        .map_err(|e| format!("read locale dir {}: {e}", i18n_dir.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("dir entry in {}: {e}", i18n_dir.display()))?;
    let mut lang_dirs: Vec<(String, PathBuf)> = Vec::new();
    for entry in entries {
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| format!("non-UTF8 entry in {}", i18n_dir.display()))?;
        let ft = entry
            .file_type()
            .map_err(|e| format!("file type for {}/{name}: {e}", i18n_dir.display()))?;
        require(
            !ft.is_symlink(),
            &format!(
                "{}/{name}: symlink forbidden in locale directory",
                i18n_dir.display()
            ),
        )?;
        if ft.is_dir() {
            require(
                is_valid_language_tag(&name),
                &format!("invalid BCP-47 locale directory name: {name:?}"),
            )?;
            lang_dirs.push((name, entry.path()));
        } else if !(i18n_dir == locale_root && name == "manifest.json" && ft.is_file()) {
            return Err(format!(
                "{}/{name}: unexpected non-directory entry in locale root",
                i18n_dir.display()
            ));
        }
    }
    lang_dirs.sort_by(|a, b| a.0.cmp(&b.0));

    let mut verified_manifest_keys = BTreeSet::new();
    for (lang, lang_dir) in lang_dirs {
        let file_entries = fs::read_dir(&lang_dir)
            .map_err(|e| format!("read {}: {e}", lang_dir.display()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("dir entry in {}: {e}", lang_dir.display()))?;
        let mut names = Vec::new();
        for entry in file_entries {
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| format!("non-UTF8 file in {}", lang_dir.display()))?;
            let ft = entry
                .file_type()
                .map_err(|e| format!("file type for {}/{name}: {e}", lang_dir.display()))?;
            require(
                !ft.is_symlink() && ft.is_file(),
                &format!(
                    "{}/{name}: regular non-symlink file required in locale directory",
                    lang_dir.display()
                ),
            )?;
            require(
                name.ends_with(".json"),
                &format!(
                    "{}/{name}: unexpected non-.json file in locale directory",
                    lang_dir.display()
                ),
            )?;
            names.push(name);
        }
        names.sort();
        require(
            !names.is_empty(),
            &format!(
                "locale directory {} contains no JSON files",
                lang_dir.display()
            ),
        )?;

        let mut has_display_texts = false;
        for name in names {
            let rel_from_root = if rel_prefix.is_empty() {
                format!("{lang}/{name}")
            } else {
                format!("{rel_prefix}/{lang}/{name}")
            };
            let bytes = read_regular_under(locale_root, &rel_from_root)?;
            if let Some(ref part) = part_manifest {
                verify_part_entry(part, &rel_from_root, &bytes)?;
                verified_manifest_keys.insert(rel_from_root);
            }
            let doc = strict_json(&bytes).map_err(|e| format!("i18n/{lang}/{name}: {e}"))?;
            if name == "display_texts.json" {
                require(
                    doc["schema"].as_str() == Some("pobr-native-display-texts/v1")
                        && doc["game_patch"].as_str() == Some(version)
                        && doc["realm"].as_str() == Some(realm)
                        && doc["locale"].as_str() == Some(lang.as_str()),
                    &format!(
                        "i18n/{lang}/display_texts.json target/locale mismatch (expected {version}/{realm}/{lang})"
                    ),
                )?;
                has_display_texts = true;
            }
            let rel = format!("i18n/{lang}/{name}");
            let compact = compact_copied_json(&bytes, &rel)?;
            insert_unique(snapshot, rel, compact)?;
        }
        require(
            has_display_texts,
            &format!("locale {lang} missing required display_texts.json"),
        )?;
        locales.insert(lang);
    }

    if let Some(ref part) = part_manifest {
        let expected_keys: BTreeSet<String> = part["files"]
            .as_object()
            .expect("validated files object")
            .keys()
            .cloned()
            .collect();
        require(
            verified_manifest_keys == expected_keys,
            &format!(
                "locale manifest.json files mismatch (missing on disk: {:?})",
                expected_keys
                    .difference(&verified_manifest_keys)
                    .collect::<Vec<_>>()
            ),
        )?;
    }

    require(
        !locales.is_empty(),
        &format!(
            "locale package {} contains no locale overlays for {version}",
            locale_root.display()
        ),
    )?;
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

struct TempDirGuard(Option<PathBuf>);

impl TempDirGuard {
    fn new(path: PathBuf) -> Self {
        Self(Some(path))
    }

    fn path(&self) -> &Path {
        self.0.as_deref().expect("active staging dir")
    }

    fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        if let Some(dir) = self.0.take() {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

struct TempFileGuard(Option<PathBuf>);

impl TempFileGuard {
    fn new(path: PathBuf) -> Self {
        Self(Some(path))
    }

    fn path(&self) -> &Path {
        self.0.as_deref().expect("active temp file")
    }

    fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(file) = self.0.take() {
            let _ = fs::remove_file(file);
        }
    }
}

fn reject_symlink_or_non_dir(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(meta) => require(
            !meta.file_type().is_symlink() && meta.is_dir(),
            &format!(
                "{}: regular non-symlink directory required for output",
                path.display()
            ),
        ),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("stat {}: {e}", path.display())),
    }
}

fn reject_symlink_or_non_file(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(meta) => require(
            !meta.file_type().is_symlink() && meta.is_file(),
            &format!(
                "{}: regular non-symlink file required for output",
                path.display()
            ),
        ),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("stat {}: {e}", path.display())),
    }
}

fn parent_dir_for_atomic(dest: &Path) -> Result<(PathBuf, String), String> {
    let name = dest
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty() && *n != "." && *n != "..")
        .ok_or_else(|| format!("invalid atomic output path: {}", dest.display()))?
        .to_owned();
    let parent = match dest.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    reject_symlink_or_non_dir(&parent)?;
    fs::create_dir_all(&parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
    Ok((parent, name))
}

fn create_sibling_staging_dir(parent: &Path, name: &str) -> Result<TempDirGuard, String> {
    let pid = std::process::id();
    for _ in 0..1000 {
        let seq = ATOMIC_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{name}.stage-{pid}-{seq}"));
        match fs::create_dir(&candidate) {
            Ok(()) => return Ok(TempDirGuard::new(candidate)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(format!("create staging dir {}: {e}", candidate.display()));
            }
        }
    }
    Err(format!(
        "failed to allocate unique staging dir under {}",
        parent.display()
    ))
}

fn allocate_sibling_backup_path(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let pid = std::process::id();
    for _ in 0..1000 {
        let seq = ATOMIC_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{name}.old-{pid}-{seq}"));
        match fs::symlink_metadata(&candidate) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(candidate),
            Ok(_) => continue,
            Err(e) => return Err(format!("stat {}: {e}", candidate.display())),
        }
    }
    Err(format!(
        "failed to allocate unique backup path under {}",
        parent.display()
    ))
}

/// Write a directory tree into a sibling staging directory using `File::create_new`,
/// then atomically replace `dest` (removing stale files on overwrite and cleaning up
/// staging artifacts on any error).
fn write_tree_atomic(dest: &Path, files: &BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    for rel in files.keys() {
        validate_relative_path(rel)?;
    }
    reject_symlink_or_non_dir(dest)?;
    let (parent, name) = parent_dir_for_atomic(dest)?;
    let mut stage = create_sibling_staging_dir(&parent, &name)?;

    for (rel, bytes) in files {
        let target = stage.path().join(rel);
        if let Some(dir) = target.parent() {
            fs::create_dir_all(dir).map_err(|e| format!("create staging parent for {rel}: {e}"))?;
        }
        let mut out =
            File::create_new(&target).map_err(|e| format!("create staged file {rel}: {e}"))?;
        out.write_all(bytes)
            .map_err(|e| format!("write staged file {rel}: {e}"))?;
        out.flush()
            .map_err(|e| format!("flush staged file {rel}: {e}"))?;
    }

    match fs::symlink_metadata(dest) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            fs::rename(stage.path(), dest)
                .map_err(|e| format!("commit {}: {e}", dest.display()))?;
            stage.disarm();
        }
        Ok(meta) => {
            require(
                !meta.file_type().is_symlink() && meta.is_dir(),
                &format!(
                    "{}: regular non-symlink directory required for output",
                    dest.display()
                ),
            )?;
            let backup = allocate_sibling_backup_path(&parent, &name)?;
            fs::rename(dest, &backup)
                .map_err(|e| format!("move existing {} aside: {e}", dest.display()))?;
            if let Err(err) = fs::rename(stage.path(), dest) {
                let _ = fs::rename(&backup, dest);
                return Err(format!("commit {}: {err}", dest.display()));
            }
            stage.disarm();
            fs::remove_dir_all(&backup)
                .map_err(|e| format!("remove replaced backup {}: {e}", backup.display()))?;
        }
        Err(e) => return Err(format!("stat {}: {e}", dest.display())),
    }
    Ok(())
}

/// Atomically write a single regular file via a sibling `File::create_new` temp file + `rename`,
/// refusing symlink destinations.
fn write_file_atomic(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    reject_symlink_or_non_file(dest)?;
    let (parent, name) = parent_dir_for_atomic(dest)?;
    let pid = std::process::id();
    let mut guard = None;
    for _ in 0..1000 {
        let seq = ATOMIC_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{name}.tmp-{pid}-{seq}"));
        match File::create_new(&candidate) {
            Ok(mut file) => {
                let tmp = TempFileGuard::new(candidate);
                file.write_all(bytes)
                    .map_err(|e| format!("write {}: {e}", tmp.path().display()))?;
                file.flush()
                    .map_err(|e| format!("flush {}: {e}", tmp.path().display()))?;
                drop(file);
                guard = Some(tmp);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(format!("create temp file {}: {e}", candidate.display()));
            }
        }
    }
    let mut tmp = guard.ok_or_else(|| {
        format!(
            "failed to allocate unique temp file under {}",
            parent.display()
        )
    })?;
    reject_symlink_or_non_file(dest)?;
    fs::rename(tmp.path(), dest).map_err(|e| format!("commit {}: {e}", dest.display()))?;
    tmp.disarm();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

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

    fn write_verified_facts_dir(
        dir: &Path,
        patch: &str,
        files: &[(&str, Vec<u8>)],
    ) -> VerifiedFacts {
        let mut files_map = Map::new();
        for (rel, bytes) in files {
            let p = dir.join(rel);
            if let Some(parent) = p.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(&p, bytes).unwrap();
            files_map.insert(
                (*rel).to_owned(),
                json!({
                    "bytes": bytes.len(),
                    "sha256": sha256_hex(bytes),
                }),
            );
        }
        let manifest = json!({
            "format": "repoe-native-facts/v4",
            "source_identity": {
                "game": "poe2",
                "game_patch": patch,
                "realm": "international"
            },
            "files": Value::Object(files_map),
        });
        fs::write(
            dir.join("manifest.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        reader::open_dir(dir).unwrap()
    }

    fn minimal_table_doc(name: &str, columns: Value, fields: &[&str], rows: Vec<Value>) -> Vec<u8> {
        let wrapped: Vec<Value> = rows
            .into_iter()
            .enumerate()
            .map(|(i, values)| json!({"_row": i, "values": values}))
            .collect();
        let count = wrapped.len();
        serde_json::to_vec(&json!({
            "table": name,
            "raw_resource": format!("Data/Balance/{name}.datc64"),
            "row_key": "Physical row",
            "physical_fields": fields,
            "columns": columns,
            "rows": wrapped,
            "validation": {"rows": count, "warnings": [], "schema_row_bytes": 1, "actual_row_bytes": 1},
        }))
        .unwrap()
    }

    #[test]
    fn resolve_crafting_source_handles_explicit_unified_standalone_and_embedded_facts() {
        let tmp = TempDir::new("crafting");
        let facts_root = tmp.0.join("archive");
        let facts_dir = facts_root.join("facts");
        let explicit = tmp.0.join("explicit-crafting");
        fs::create_dir_all(&facts_dir).unwrap();
        fs::create_dir_all(&explicit).unwrap();

        let empty_facts = write_verified_facts_dir(&facts_dir, "1.0.0.4.3", &[]);
        assert!(resolve_crafting_source(None, &facts_root, &facts_dir, &empty_facts).is_err());

        // Embedded crafting.json inside facts/ resolves to EmbeddedInFacts (not Standalone(facts_dir)).
        fs::write(facts_dir.join("crafting.json"), b"{}").unwrap();
        assert_eq!(
            resolve_crafting_source(None, &facts_root, &facts_dir, &empty_facts).unwrap(),
            CraftingSource::EmbeddedInFacts
        );

        // Flat layout where facts_root == facts_dir also resolves to EmbeddedInFacts.
        assert_eq!(
            resolve_crafting_source(None, &facts_dir, &facts_dir, &empty_facts).unwrap(),
            CraftingSource::EmbeddedInFacts
        );

        // Archive-root crafting.json (distinct from facts_dir) falls back to Standalone(facts_root).
        fs::write(facts_root.join("crafting.json"), b"{}").unwrap();
        assert_eq!(
            resolve_crafting_source(None, &facts_root, &facts_dir, &empty_facts).unwrap(),
            CraftingSource::Standalone(facts_root.clone())
        );

        let unified = facts_root.join("crafting");
        fs::create_dir_all(&unified).unwrap();
        assert_eq!(
            resolve_crafting_source(None, &facts_root, &facts_dir, &empty_facts).unwrap(),
            CraftingSource::Standalone(unified)
        );

        assert_eq!(
            resolve_crafting_source(Some(&explicit), &facts_root, &facts_dir, &empty_facts)
                .unwrap(),
            CraftingSource::Standalone(explicit)
        );
    }

    #[test]
    fn project_crafting_embedded_in_facts_verifies_via_facts_manifest() {
        let tmp = TempDir::new("crafting-embedded");
        let facts_dir = tmp.0.join("facts");
        fs::create_dir_all(&facts_dir).unwrap();
        let crafting_doc = serde_json::to_vec(&json!({
            "format": "repoe-native-crafting-facts/v1",
            "summary": {
                "tables": {
                    "BaseItemTypes": 0,
                    "ItemClasses": 0,
                    "Mods": 0,
                    "Stats": 0,
                    "Essences": 0,
                    "EssenceTargetItemCategories": 0,
                    "EssenceMods": 0
                }
            },
            "mods": [],
            "essences": [],
            "categories": [],
            "essence_mods": []
        }))
        .unwrap();

        let mut facts =
            write_verified_facts_dir(&facts_dir, "1.0.0.4.3", &[("crafting.json", crafting_doc)]);
        let source = resolve_crafting_source(None, &tmp.0, &facts_dir, &facts).unwrap();
        assert_eq!(source, CraftingSource::EmbeddedInFacts);
        let facts_sha = sha256_hex(&facts.manifest_bytes);
        let out = project_crafting(
            &source,
            &mut facts,
            &facts_sha,
            "1.0.0.4.3",
            "international",
        )
        .expect("embedded crafting.json in facts must project");
        let parsed: Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(parsed["mods"], json!([]));

        // Tampering with embedded crafting.json fails closed via facts.ensure_file.
        fs::write(facts_dir.join("crafting.json"), b"{}").unwrap();
        let mut tampered = reader::open_dir(&facts_dir).unwrap();
        let tampered_sha = sha256_hex(&tampered.manifest_bytes);
        let err = project_crafting(
            &CraftingSource::EmbeddedInFacts,
            &mut tampered,
            &tampered_sha,
            "1.0.0.4.3",
            "international",
        )
        .expect_err("tampered embedded crafting.json must fail");
        assert!(err.contains("fingerprint mismatch"), "unexpected: {err}");
    }

    #[test]
    fn unified_facts_open_supplement_loads_monster_categories_for_actors_prepared() {
        let tmp = TempDir::new("unified-actors");
        let facts_root = tmp.0.join("unified");
        let facts_dir = facts_root.join("facts");
        fs::create_dir_all(&facts_dir).unwrap();

        let col = |i: usize, field: &str, ty: &str, array: bool, target: Option<&str>| {
            json!({
                "source_column": i,
                "physical_fields": [field],
                "schema": {
                    "name": field,
                    "type": ty,
                    "array": array,
                    "interval": false,
                    "references": target.map(|t| json!({"table": t}))
                }
            })
        };

        let files = vec![
            (
                "tables/MonsterVarieties.json",
                minimal_table_doc(
                    "MonsterVarieties",
                    json!([
                        col(0, "Id", "string", false, None),
                        col(
                            1,
                            "MainHand_ItemClass",
                            "foreignrow",
                            false,
                            Some("ItemClasses")
                        ),
                        col(
                            2,
                            "OffHand_ItemClass",
                            "foreignrow",
                            false,
                            Some("ItemClasses")
                        ),
                        col(
                            3,
                            "MonsterCategory",
                            "foreignrow",
                            false,
                            Some("MonsterCategories")
                        ),
                        col(4, "MonsterType", "foreignrow", false, Some("MonsterTypes")),
                    ]),
                    &[
                        "Id",
                        "MainHand_ItemClass",
                        "OffHand_ItemClass",
                        "MonsterCategory",
                        "MonsterType",
                    ],
                    vec![json!({
                        "Id": "Metadata/Monsters/Test/Wolf",
                        "MainHand_ItemClass": 0,
                        "OffHand_ItemClass": null,
                        "MonsterCategory": 0,
                        "MonsterType": 0,
                    })],
                ),
            ),
            (
                "tables/MonsterTypes.json",
                minimal_table_doc(
                    "MonsterTypes",
                    json!([
                        col(0, "Id", "string", false, None),
                        col(1, "Pad1", "i32", false, None),
                        col(2, "Pad2", "i32", false, None),
                        col(3, "Pad3", "i32", false, None),
                        col(4, "Pad4", "i32", false, None),
                        col(5, "Pad5", "i32", false, None),
                        col(6, "Pad6", "i32", false, None),
                        col(7, "Pad7", "i32", false, None),
                        col(8, "BaseDamageIgnoresAttackSpeed", "bool", false, None),
                    ]),
                    &[
                        "Id",
                        "Pad1",
                        "Pad2",
                        "Pad3",
                        "Pad4",
                        "Pad5",
                        "Pad6",
                        "Pad7",
                        "BaseDamageIgnoresAttackSpeed",
                    ],
                    vec![json!({
                        "Id": "WolfType",
                        "Pad1": 0,
                        "Pad2": 0,
                        "Pad3": 0,
                        "Pad4": 0,
                        "Pad5": 0,
                        "Pad6": 0,
                        "Pad7": 0,
                        "BaseDamageIgnoresAttackSpeed": false
                    })],
                ),
            ),
            (
                "tables/MonsterResistances.json",
                minimal_table_doc(
                    "MonsterResistances",
                    json!([col(0, "Id", "string", false, None)]),
                    &["Id"],
                    vec![json!({"Id": "DefaultRes"})],
                ),
            ),
            (
                "tables/Tags.json",
                minimal_table_doc(
                    "Tags",
                    json!([col(0, "Id", "string", false, None)]),
                    &["Id"],
                    vec![json!({"Id": "beast"})],
                ),
            ),
            (
                "tables/GrantedEffects.json",
                minimal_table_doc(
                    "GrantedEffects",
                    json!([col(0, "Id", "string", false, None)]),
                    &["Id"],
                    vec![json!({"Id": "Melee"})],
                ),
            ),
            (
                "tables/ItemClasses.json",
                minimal_table_doc(
                    "ItemClasses",
                    json!([col(0, "Id", "string", false, None)]),
                    &["Id"],
                    vec![json!({"Id": "Claw"})],
                ),
            ),
            (
                "tables/MonsterCategories.json",
                minimal_table_doc(
                    "MonsterCategories",
                    json!([
                        col(0, "Tag", "foreignrow", false, Some("Tags")),
                        {
                            "source_column": 1,
                            "physical_fields": ["Name"],
                            "schema": {
                                "name": "Name",
                                "type": "string",
                                "array": false,
                                "interval": false,
                                "references": null,
                                "localized": true
                            }
                        }
                    ]),
                    &["Tag", "Name"],
                    vec![json!({"Tag": 0, "Name": "Beast"})],
                ),
            ),
        ];

        let mut facts = write_verified_facts_dir(&facts_dir, "1.0.0.4.3", &files);
        facts
            .ensure_tables(&[
                "MonsterVarieties",
                "MonsterTypes",
                "MonsterResistances",
                "Tags",
                "GrantedEffects",
                "ItemClasses",
            ])
            .unwrap();

        // No legacy minions/supplement/manifest.json directory exists under facts_root.
        let supp = open_supplement(
            &mut facts,
            &facts_root,
            "minions/supplement",
            &ACTOR_SUPPLEMENT_TABLES,
            &[],
        )
        .expect("unified open_supplement must load MonsterCategories");
        let projected = ordinary_facts::project_prepared_actor_for_test(&facts, &supp, 0)
            .expect("actors::prepared must succeed with unified MonsterCategories");
        assert_eq!(projected["monster_category"], json!("Beast"));
        assert_eq!(projected["weapon_type1"], json!("Claw"));
    }

    #[test]
    fn resolve_tree_reference_path_discovers_versioned_official_tree() {
        let tmp = TempDir::new("tree-ref");
        let facts_root = tmp.0.join("facts");
        let tree_dir = facts_root.join("passive-tree/tree-reference");
        fs::create_dir_all(&tree_dir).unwrap();

        assert!(resolve_tree_reference_path(None, &facts_root).is_err());

        let tree_1_0 = tree_dir.join("official-tree-73854d1d.json");
        fs::write(&tree_1_0, b"{}").unwrap();
        assert_eq!(
            resolve_tree_reference_path(None, &facts_root).unwrap(),
            tree_1_0
        );

        fs::write(tree_dir.join("official-tree-bd87e651.json"), b"{}").unwrap();
        assert!(resolve_tree_reference_path(None, &facts_root).is_err());
    }

    #[test]
    fn tree_version_for_patch_maps_valid_patches_and_rejects_forged_prefixes() {
        assert_eq!(tree_version_for_patch("0.5.5.10"), Some("0_5"));
        assert_eq!(tree_version_for_patch("1.0"), Some("1_0"));
        assert_eq!(tree_version_for_patch("1.0.0.1"), Some("1_0"));
        assert_eq!(tree_version_for_patch("1.0.0.1b"), Some("1_0"));
        assert_eq!(tree_version_for_patch("1.0.0.4.3"), Some("1_0"));
        assert_eq!(tree_version_for_patch("9.9.0"), None);

        // Path traversal and forged suffixes must never bypass tree_version_for_patch.
        for bad in [
            "1.0./../../../tmp/pwn",
            "1.0.",
            "1.0..1",
            "1.0.evil",
            "../1.0.0",
            "1.0/foo",
            "1.0\\foo",
            ".1.0",
            "",
        ] {
            assert_eq!(
                tree_version_for_patch(bad),
                None,
                "must reject forged patch {bad:?}"
            );
        }
    }

    #[test]
    fn atomic_writes_replace_cleanly_preserve_old_on_failure_and_reject_traversal_or_symlinks() {
        let tmp = TempDir::new("atomic");
        let target_dir = tmp.0.join("1.0.0.4.3");

        // Initial atomic write.
        let v1 = BTreeMap::from([
            ("manifest.json".to_owned(), b"{\"v\":1}\n".to_vec()),
            ("base/stats.json".to_owned(), b"[]\n".to_vec()),
            ("i18n/old-locale/x.json".to_owned(), b"{}\n".to_vec()),
        ]);
        write_tree_atomic(&target_dir, &v1).unwrap();
        assert!(target_dir.join("i18n/old-locale/x.json").is_file());

        // Overwrite cleans stale leftover files (i18n/old-locale/x.json gone).
        let v2 = BTreeMap::from([
            ("manifest.json".to_owned(), b"{\"v\":2}\n".to_vec()),
            ("base/stats.json".to_owned(), b"[1]\n".to_vec()),
        ]);
        write_tree_atomic(&target_dir, &v2).unwrap();
        assert_eq!(
            fs::read(target_dir.join("manifest.json")).unwrap(),
            b"{\"v\":2}\n"
        );
        assert!(!target_dir.join("i18n/old-locale/x.json").exists());

        // Traversal path fails before modifying existing snapshot and leaves no staging dirs.
        let bad_traversal = BTreeMap::from([("../escape.json".to_owned(), b"pwn".to_vec())]);
        let err = write_tree_atomic(&target_dir, &bad_traversal).unwrap_err();
        assert!(err.contains("invalid relative path"), "unexpected: {err}");
        assert_eq!(
            fs::read(target_dir.join("manifest.json")).unwrap(),
            b"{\"v\":2}\n"
        );

        // Staging error (file/directory collision) preserves old snapshot and leaves no temp dirs.
        let bad_collision = BTreeMap::from([
            ("base".to_owned(), b"file".to_vec()),
            ("base/nested.json".to_owned(), b"nested".to_vec()),
        ]);
        assert!(write_tree_atomic(&target_dir, &bad_collision).is_err());
        assert_eq!(
            fs::read(target_dir.join("manifest.json")).unwrap(),
            b"{\"v\":2}\n"
        );
        let leftovers: Vec<_> = fs::read_dir(&tmp.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.starts_with('.'))
            .collect();
        assert!(leftovers.is_empty(), "leftover temp dirs: {leftovers:?}");

        // Atomic CURRENT update.
        let current = tmp.0.join("CURRENT");
        write_file_atomic(&current, b"1.0.0.4.3\n").unwrap();
        assert_eq!(fs::read(&current).unwrap(), b"1.0.0.4.3\n");
        write_file_atomic(&current, b"1.0.0.5\n").unwrap();
        assert_eq!(fs::read(&current).unwrap(), b"1.0.0.5\n");

        // Symlink targets (both directory and file) are refused without modifying link target.
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;

            let outside_dir = tmp.0.join("outside-dir");
            fs::create_dir(&outside_dir).unwrap();
            fs::write(outside_dir.join("sentinel.txt"), b"untouched").unwrap();
            let dir_link = tmp.0.join("link-dir");
            symlink(&outside_dir, &dir_link).unwrap();
            let err = write_tree_atomic(&dir_link, &v2).unwrap_err();
            assert!(err.contains("non-symlink directory"), "unexpected: {err}");
            assert_eq!(
                fs::read(outside_dir.join("sentinel.txt")).unwrap(),
                b"untouched"
            );

            let outside_file = tmp.0.join("outside-file.txt");
            fs::write(&outside_file, b"untouched").unwrap();
            let file_link = tmp.0.join("CURRENT-link");
            symlink(&outside_file, &file_link).unwrap();
            let err = write_file_atomic(&file_link, b"pwn\n").unwrap_err();
            assert!(err.contains("non-symlink file"), "unexpected: {err}");
            assert_eq!(fs::read(&outside_file).unwrap(), b"untouched");
        }
    }

    #[test]
    fn verified_legacy_checks_compat_seed_manifest_sha256_and_bytes() {
        let tmp = TempDir::new("legacy");
        let data_dir = tmp.0.join("data/0.5.5.4.2");
        fs::create_dir_all(data_dir.join("generated")).unwrap();
        fs::create_dir_all(data_dir.join("overlay")).unwrap();

        let vendor_bytes = br#"{"entries":[]}"#;
        let uniques_bytes = br#"{"uniques":[]}"#;
        fs::write(data_dir.join("generated/special_vendor.json"), vendor_bytes).unwrap();
        fs::write(data_dir.join("overlay/uniques.json"), uniques_bytes).unwrap();

        let snap_manifest = serde_json::to_vec(&json!({
            "schema_version": 3,
            "poe_version": "0.5.5.4.2",
            "files": {
                "generated/special_vendor.json": sha256_hex(vendor_bytes),
                "overlay/uniques.json": sha256_hex(uniques_bytes)
            }
        }))
        .unwrap();
        fs::write(data_dir.join("manifest.json"), &snap_manifest).unwrap();

        let part_manifest = serde_json::to_vec(&json!({
            "schema": "pobr-build-data-part/v1",
            "kind": "game",
            "target": {"game": "poe2", "game_patch": "0.5.5.4.2", "realm": "international"},
            "files": {
                "data/0.5.5.4.2/manifest.json": {
                    "bytes": snap_manifest.len(),
                    "sha256": sha256_hex(&snap_manifest)
                },
                "data/0.5.5.4.2/generated/special_vendor.json": {
                    "bytes": vendor_bytes.len(),
                    "sha256": sha256_hex(vendor_bytes)
                },
                "data/0.5.5.4.2/overlay/uniques.json": {
                    "bytes": uniques_bytes.len(),
                    "sha256": sha256_hex(uniques_bytes)
                }
            }
        }))
        .unwrap();
        fs::write(tmp.0.join("manifest.json"), &part_manifest).unwrap();

        let verified = VerifiedLegacy::open(&tmp.0).unwrap();
        assert_eq!(
            verified
                .read_verified("generated/special_vendor.json")
                .unwrap(),
            vendor_bytes
        );
        assert_eq!(
            verified.read_verified("overlay/uniques.json").unwrap(),
            uniques_bytes
        );

        // Tampering with a file must fail SHA-256 verification.
        fs::write(
            data_dir.join("generated/special_vendor.json"),
            br#"{"entries":[1]}"#,
        )
        .unwrap();
        let err = verified
            .read_verified("generated/special_vendor.json")
            .unwrap_err();
        assert!(err.contains("sha256 mismatch"), "unexpected: {err}");

        // Unlisted file in compat-seed must fail.
        fs::write(data_dir.join("overlay/extra.json"), b"{}").unwrap();
        let err = verified.read_verified("overlay/extra.json").unwrap_err();
        assert!(
            err.contains("missing overlay/extra.json"),
            "unexpected: {err}"
        );
    }

    #[test]
    fn collect_locale_files_validates_version_bcp47_json_display_texts_and_manifest() {
        let make_display = |patch: &str, realm: &str, lang: &str| {
            serde_json::to_vec(&json!({
                "schema": "pobr-native-display-texts/v1",
                "game_patch": patch,
                "realm": realm,
                "locale": lang,
                "entries": {}
            }))
            .unwrap()
        };

        // Valid versioned locale package with manifest.json passes.
        {
            let tmp = TempDir::new("locale-ok");
            let zh_dir = tmp.0.join("data/1.0.0.4.3/i18n/zh-CN");
            fs::create_dir_all(&zh_dir).unwrap();
            let display = make_display("1.0.0.4.3", "international", "zh-CN");
            let mods = br#"{"a":"b"}"#.to_vec();
            fs::write(zh_dir.join("display_texts.json"), &display).unwrap();
            fs::write(zh_dir.join("mods.json"), &mods).unwrap();
            let part = json!({
                "schema": "pobr-build-data-part/v1",
                "kind": "language",
                "target": {"game": "poe2", "game_patch": "1.0.0.4.3", "realm": "international"},
                "files": {
                    "data/1.0.0.4.3/i18n/zh-CN/display_texts.json": {
                        "bytes": display.len(),
                        "sha256": sha256_hex(&display)
                    },
                    "data/1.0.0.4.3/i18n/zh-CN/mods.json": {
                        "bytes": mods.len(),
                        "sha256": sha256_hex(&mods)
                    }
                }
            });
            fs::write(
                tmp.0.join("manifest.json"),
                serde_json::to_vec(&part).unwrap(),
            )
            .unwrap();

            let mut snap = BTreeMap::new();
            let mut locales = BTreeSet::new();
            collect_locale_files(
                &tmp.0,
                "1.0.0.4.3",
                "international",
                &mut snap,
                &mut locales,
            )
            .expect("valid locale package must pass");
            assert_eq!(locales, BTreeSet::from(["zh-CN".to_owned()]));
            assert!(snap.contains_key("i18n/zh-CN/display_texts.json"));
            assert!(snap.contains_key("i18n/zh-CN/mods.json"));

            // Tampering with mods.json fails manifest fingerprint verification.
            fs::write(zh_dir.join("mods.json"), br#"{"a":"tampered"}"#).unwrap();
            let mut snap2 = BTreeMap::new();
            let mut locales2 = BTreeSet::new();
            let err = collect_locale_files(
                &tmp.0,
                "1.0.0.4.3",
                "international",
                &mut snap2,
                &mut locales2,
            )
            .unwrap_err();
            assert!(err.contains("fingerprint mismatch"), "unexpected: {err}");
        }

        // Wrong version under data/ must fail closed (never silently yield 0 locales).
        {
            let tmp = TempDir::new("locale-wrong-ver");
            let wrong = tmp.0.join("data/0.5.5.8/i18n/zh-CN");
            fs::create_dir_all(&wrong).unwrap();
            fs::write(
                wrong.join("display_texts.json"),
                make_display("0.5.5.8", "international", "zh-CN"),
            )
            .unwrap();
            let mut snap = BTreeMap::new();
            let mut locales = BTreeSet::new();
            let err = collect_locale_files(
                &tmp.0,
                "1.0.0.4.3",
                "international",
                &mut snap,
                &mut locales,
            )
            .unwrap_err();
            assert!(
                err.contains("missing data/1.0.0.4.3/i18n"),
                "unexpected: {err}"
            );
        }

        // Empty locale directory must fail closed.
        {
            let tmp = TempDir::new("locale-empty");
            let mut snap = BTreeMap::new();
            let mut locales = BTreeSet::new();
            let err = collect_locale_files(
                &tmp.0,
                "1.0.0.4.3",
                "international",
                &mut snap,
                &mut locales,
            )
            .unwrap_err();
            assert!(err.contains("no locale overlays"), "unexpected: {err}");
        }

        // Invalid BCP-47 language directory name rejected.
        {
            let tmp = TempDir::new("locale-bad-tag");
            let bad = tmp.0.join("i18n/not_a_tag");
            fs::create_dir_all(&bad).unwrap();
            fs::write(
                bad.join("display_texts.json"),
                make_display("1.0.0.4.3", "international", "not_a_tag"),
            )
            .unwrap();
            let mut snap = BTreeMap::new();
            let mut locales = BTreeSet::new();
            let err = collect_locale_files(
                &tmp.0,
                "1.0.0.4.3",
                "international",
                &mut snap,
                &mut locales,
            )
            .unwrap_err();
            assert!(err.contains("BCP-47"), "unexpected: {err}");
        }

        // Invalid JSON (or duplicate key) in locale file rejected even without --web-pack-out.
        {
            let tmp = TempDir::new("locale-bad-json");
            let zh = tmp.0.join("i18n/zh-CN");
            fs::create_dir_all(&zh).unwrap();
            fs::write(
                zh.join("display_texts.json"),
                make_display("1.0.0.4.3", "international", "zh-CN"),
            )
            .unwrap();
            fs::write(zh.join("mods.json"), br#"{"dup":1,"dup":2}"#).unwrap();
            let mut snap = BTreeMap::new();
            let mut locales = BTreeSet::new();
            let err = collect_locale_files(
                &tmp.0,
                "1.0.0.4.3",
                "international",
                &mut snap,
                &mut locales,
            )
            .unwrap_err();
            assert!(err.contains("duplicate JSON key"), "unexpected: {err}");
        }

        // Mismatched display_texts.json target patch/realm/locale rejected.
        {
            let tmp = TempDir::new("locale-bad-display");
            let zh = tmp.0.join("i18n/zh-CN");
            fs::create_dir_all(&zh).unwrap();
            fs::write(
                zh.join("display_texts.json"),
                make_display("1.0.0.4.3", "china", "zh-CN"),
            )
            .unwrap();
            let mut snap = BTreeMap::new();
            let mut locales = BTreeSet::new();
            let err = collect_locale_files(
                &tmp.0,
                "1.0.0.4.3",
                "international",
                &mut snap,
                &mut locales,
            )
            .unwrap_err();
            assert!(err.contains("target/locale mismatch"), "unexpected: {err}");
        }

        // Missing display_texts.json rejected.
        {
            let tmp = TempDir::new("locale-no-display");
            let zh = tmp.0.join("i18n/zh-CN");
            fs::create_dir_all(&zh).unwrap();
            fs::write(zh.join("mods.json"), b"{}").unwrap();
            let mut snap = BTreeMap::new();
            let mut locales = BTreeSet::new();
            let err = collect_locale_files(
                &tmp.0,
                "1.0.0.4.3",
                "international",
                &mut snap,
                &mut locales,
            )
            .unwrap_err();
            assert!(
                err.contains("missing required display_texts.json"),
                "unexpected: {err}"
            );
        }
    }

    #[test]
    fn record_domain_preserves_detailed_forward_coverage_issues_for_report() {
        let mut snapshot = BTreeMap::new();
        let mut acc = coverage::Coverage::new(AdapterMode::Forward, "build");

        let mut tree_cov = coverage::Coverage::new(AdapterMode::Forward, "passive-tree");
        tree_cov
            .decide(
                CoverageIssue::new(
                    "reference-context-changed",
                    "official-tree",
                    coverage::Action::Quarantined,
                    "reference context SHA256 mismatch",
                )
                .observed("actual_sha256", "abc123"),
            )
            .unwrap();
        let mut sock_cov = coverage::Coverage::new(AdapterMode::Forward, "socketables");
        sock_cov
            .decide(CoverageIssue::new(
                "excluded-socketable-changed",
                "Metadata/Items/SoulCores/RuneFoo",
                coverage::Action::Quarantined,
                "excluded socketable changed",
            ))
            .unwrap();
        sock_cov.note(CoverageIssue::new(
            "unused-socketable-exclusion",
            "Metadata/Items/SoulCores/RuneOld",
            coverage::Action::Listed,
            "unused exclusion",
        ));

        record_domain(
            &mut snapshot,
            &mut acc,
            "passive-tree",
            ordinary_facts::DomainOutput {
                files: BTreeMap::from([("base/passive_tree.json".into(), b"{}\n".to_vec())]),
                issues: tree_cov.into_issues(),
            },
        )
        .unwrap();
        record_domain(
            &mut snapshot,
            &mut acc,
            "socketables",
            ordinary_facts::DomainOutput {
                files: BTreeMap::from([("overlay/runes.json".into(), b"[]\n".to_vec())]),
                issues: sock_cov.into_issues(),
            },
        )
        .unwrap();

        let report = acc.summary();
        let by_domain = acc.counts_by_domain();
        let details = acc.into_issues();
        assert_eq!(
            by_domain,
            BTreeMap::from([
                ("passive-tree".to_owned(), 1),
                ("socketables".to_owned(), 2),
            ])
        );
        assert_eq!(details.len(), 3);
        assert_eq!(report["format"], coverage::FORMAT);
        assert_eq!(report["mode"], "forward");
        assert_eq!(report["total_issues"], 3);
        assert_eq!(report["counts"]["quarantined"], 2);
        assert_eq!(report["counts"]["listed"], 1);
        assert_eq!(report["counts"]["emitted-with-gap"], 0);
        assert_eq!(report["issues"][0]["domain"], "passive-tree");
        assert_eq!(report["issues"][0]["observed"]["actual_sha256"], "abc123");
        assert_eq!(report["issues"][1]["domain"], "socketables");
        assert_eq!(report["issues"][1]["kind"], "excluded-socketable-changed");
        assert_eq!(report["issues"][2]["kind"], "unused-socketable-exclusion");

        // Snapshot files remain strictly domain outputs (no report leaked into snapshot).
        assert_eq!(
            snapshot.keys().cloned().collect::<Vec<_>>(),
            vec!["base/passive_tree.json", "overlay/runes.json"]
        );

        let tmp = TempDir::new("cov-report");
        let report_path = tmp.0.join("coverage-report.json");
        let bytes = ordinary_facts::pretty_bytes(&report).unwrap();
        write_file_atomic(&report_path, &bytes).unwrap();
        let parsed: Value = serde_json::from_slice(&fs::read(&report_path).unwrap()).unwrap();
        assert_eq!(parsed, report);
    }
}
