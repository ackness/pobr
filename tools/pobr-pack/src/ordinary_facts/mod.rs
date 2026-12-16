//! In-memory ordinary domain converters backed by verified neutral facts and evergreen policies.

mod actors;
mod base_items;
mod boss_poise;
mod convert;
pub(crate) mod coverage;
mod gem_effects;
mod minion_links;
mod monster_resistances;
mod monster_scaling;
mod passive_tree;
mod quality;
mod runtime_constants;
mod skill_overrides;
mod skill_stat_map;
mod skills;
mod socketables;
mod stat_descriptions;
mod stat_set_codec;
mod totem_varieties;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::facts::reader::{self, VerifiedFacts};
use crate::facts::trust::read_regular;
use crate::raw_source::sha256_hex;
use coverage::{AdapterMode, Coverage};

pub(crate) use convert::column as check_column;
pub(crate) use passive_tree::RefreshArgs as PassiveTreeRefreshArgs;
pub(crate) use passive_tree::render::Renderer as CsdRenderer;
pub(crate) use stat_descriptions::{
    VerifiedDescriptions, load_descriptions as load_item_descriptions,
};

#[derive(Debug, Clone)]
pub(crate) struct CodecArgs {
    pub source: PathBuf,
    pub source_sha256: String,
    pub policy: PathBuf,
    pub policy_sha256: String,
}

impl CodecArgs {
    pub(crate) fn from_paths(source: PathBuf, policy: PathBuf) -> Result<Self, String> {
        let source_sha256 = sha256_hex(&read_regular(&source)?);
        let policy_sha256 = sha256_hex(&read_regular(&policy)?);
        Ok(Self {
            source,
            source_sha256,
            policy,
            policy_sha256,
        })
    }
}

#[derive(Debug, Clone)]
pub(crate) struct BranchCodecArgs {
    pub path: PathBuf,
    pub sha256: String,
}

impl BranchCodecArgs {
    pub(crate) fn from_file(path: PathBuf) -> Result<Self, String> {
        let sha256 = sha256_hex(&read_regular(&path)?);
        Ok(Self { path, sha256 })
    }

    pub(crate) fn from_dir_or_file(path: PathBuf) -> Result<Self, String> {
        let target = if path.is_dir() {
            path.join("manifest.json")
        } else {
            path.clone()
        };
        let sha256 = sha256_hex(&read_regular(&target)?);
        Ok(Self { path, sha256 })
    }
}

/// Output bytes emitted by one domain run (paths relative to `data/<patch>/`, e.g. `base/stats.json`).
pub(crate) struct DomainOutput {
    pub files: BTreeMap<String, Vec<u8>>,
    pub issue_count: usize,
    pub issue_kinds: BTreeSet<String>,
}

pub(crate) fn pretty_bytes(value: &impl Serialize) -> Result<Vec<u8>, String> {
    let mut bytes = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn finish_coverage(
    coverage: Coverage,
    receipt: &mut serde_json::Value,
) -> Result<(usize, BTreeSet<String>), String> {
    coverage.finish(receipt)?;
    let mut kinds = BTreeSet::new();
    let count = receipt
        .get("coverage")
        .and_then(|c| c.get("issues"))
        .and_then(|v| v.as_array())
        .map_or(0, |issues| {
            for issue in issues {
                if let Some(kind) = issue.get("kind").and_then(|k| k.as_str()) {
                    kinds.insert(kind.to_owned());
                }
            }
            issues.len()
        });
    Ok((count, kinds))
}

pub(crate) fn run_stats_mods(facts: &mut VerifiedFacts) -> Result<DomainOutput, String> {
    facts.ensure_tables(&convert::TABLES)?;
    let converted = convert::convert(facts)?;
    let files = BTreeMap::from([
        ("base/stats.json".into(), pretty_bytes(&converted.stats)?),
        ("base/mods.json".into(), pretty_bytes(&converted.mods)?),
    ]);
    Ok(DomainOutput {
        files,
        issue_count: 0,
        issue_kinds: BTreeSet::new(),
    })
}

pub(crate) fn run_base_items(
    facts: &mut VerifiedFacts,
    inheritance: Option<&BranchCodecArgs>,
) -> Result<(DomainOutput, Vec<pobr_data::catalog::BaseItemDef>, bool), String> {
    facts.ensure_tables(&base_items::TABLES)?;
    let mut converted = base_items::convert(facts)?;
    let inherited = inheritance
        .map(|args| base_items::inheritance::convert(facts, &mut converted.bases, args))
        .transpose()?;
    let files = BTreeMap::from([(
        "base/base_items.json".into(),
        pretty_bytes(&converted.bases)?,
    )]);
    Ok((
        DomainOutput {
            files,
            issue_count: 0,
            issue_kinds: BTreeSet::new(),
        },
        converted.bases,
        inherited.is_some(),
    ))
}

pub(crate) fn run_base_item_overrides(
    facts: &mut VerifiedFacts,
    bases: &[pobr_data::catalog::BaseItemDef],
    has_inheritance: bool,
    descriptions: &VerifiedDescriptions,
    policy_path: &Path,
) -> Result<DomainOutput, String> {
    facts.ensure_tables(&base_items::compatibility::OVERRIDE_TABLES)?;
    let compat = base_items::compatibility::convert(
        facts,
        bases,
        has_inheritance,
        descriptions,
        policy_path,
    )?;
    let files = compat
        .overlay
        .into_iter()
        .map(|(name, bytes)| (format!("overlay/{name}"), bytes))
        .collect();
    Ok(DomainOutput {
        files,
        issue_count: 0,
        issue_kinds: BTreeSet::new(),
    })
}

pub(crate) fn run_skills(
    facts: &mut VerifiedFacts,
    mode: AdapterMode,
) -> Result<DomainOutput, String> {
    facts.ensure_tables(&skills::TABLES)?;
    let mut coverage = Coverage::new(mode, "skills");
    let mut converted = skills::convert(facts, &mut coverage)?;
    let (issue_count, issue_kinds) = finish_coverage(coverage, &mut converted.receipt)?;
    let files = converted
        .base
        .into_iter()
        .map(|(k, v)| (format!("base/{k}"), v))
        .collect();
    Ok(DomainOutput {
        files,
        issue_count,
        issue_kinds,
    })
}

pub(crate) fn run_gem_quality(
    facts: &mut VerifiedFacts,
    policy_path: &Path,
    mode: AdapterMode,
) -> Result<DomainOutput, String> {
    let policy = quality::read_policy(&quality::Args {
        path: policy_path.to_path_buf(),
    })?;
    facts.ensure_tables(policy.tables())?;
    let mut coverage = Coverage::new(mode, "gem-quality");
    let mut converted = quality::convert(facts, policy, &mut coverage)?;
    let (issue_count, issue_kinds) = finish_coverage(coverage, &mut converted.receipt)?;
    let files = converted
        .overlay
        .into_iter()
        .map(|(k, v)| (format!("overlay/{k}"), v))
        .collect();
    Ok(DomainOutput {
        files,
        issue_count,
        issue_kinds,
    })
}

pub(crate) fn run_stat_set_codec(
    facts: &mut VerifiedFacts,
    codec: &CodecArgs,
    mode: AdapterMode,
) -> Result<DomainOutput, String> {
    facts.ensure_tables(&stat_set_codec::TABLES)?;
    let mut coverage = Coverage::new(mode, "stat-set-codec");
    let mut converted = stat_set_codec::convert(facts, codec, &mut coverage)?;
    let (issue_count, issue_kinds) = finish_coverage(coverage, &mut converted.receipt)?;
    let files = converted
        .overlay
        .into_iter()
        .map(|(k, v)| (format!("overlay/{k}"), v))
        .collect();
    Ok(DomainOutput {
        files,
        issue_count,
        issue_kinds,
    })
}

pub(crate) fn run_gem_effects(
    facts: &mut VerifiedFacts,
    policy_path: &Path,
    mode: AdapterMode,
) -> Result<DomainOutput, String> {
    facts.ensure_tables(&gem_effects::TABLES)?;
    let mut coverage = Coverage::new(mode, "gem-effects");
    let mut converted = gem_effects::convert(facts, policy_path, &mut coverage)?;
    let (issue_count, issue_kinds) = finish_coverage(coverage, &mut converted.receipt)?;
    let files = converted
        .overlay
        .into_iter()
        .map(|(k, v)| (format!("overlay/{k}"), v))
        .collect();
    Ok(DomainOutput {
        files,
        issue_count,
        issue_kinds,
    })
}

pub(crate) fn run_monster_resistances(facts: &mut VerifiedFacts) -> Result<DomainOutput, String> {
    facts.ensure_tables(&monster_resistances::TABLES)?;
    let converted = monster_resistances::convert(facts)?;
    let files = converted
        .base
        .into_iter()
        .map(|(k, v)| (format!("base/{k}"), v))
        .collect();
    Ok(DomainOutput {
        files,
        issue_count: 0,
        issue_kinds: BTreeSet::new(),
    })
}

pub(crate) fn run_totem_varieties(facts: &mut VerifiedFacts) -> Result<DomainOutput, String> {
    facts.ensure_tables(&totem_varieties::TABLES)?;
    let converted = totem_varieties::convert(facts)?;
    let files = converted
        .overlay
        .into_iter()
        .map(|(k, v)| (format!("overlay/{k}"), v))
        .collect();
    Ok(DomainOutput {
        files,
        issue_count: 0,
        issue_kinds: BTreeSet::new(),
    })
}

pub(crate) fn run_monster_scaling(facts: &mut VerifiedFacts) -> Result<DomainOutput, String> {
    facts.ensure_tables(&monster_scaling::TABLES)?;
    let converted = monster_scaling::convert(facts)?;
    let files = converted
        .base
        .into_iter()
        .map(|(k, v)| (format!("base/{k}"), v))
        .collect();
    Ok(DomainOutput {
        files,
        issue_count: 0,
        issue_kinds: BTreeSet::new(),
    })
}

pub(crate) fn run_skill_stat_map(
    facts: &mut VerifiedFacts,
    codec: &CodecArgs,
    branch: &BranchCodecArgs,
    mode: AdapterMode,
) -> Result<DomainOutput, String> {
    facts.ensure_tables(&skill_stat_map::TABLES)?;
    let mut coverage = Coverage::new(mode, "skill-stat-map");
    let mut converted = skill_stat_map::convert(facts, codec, branch, &mut coverage)?;
    let (issue_count, issue_kinds) = finish_coverage(coverage, &mut converted.receipt)?;
    let files = converted
        .overlay
        .into_iter()
        .map(|(k, v)| (format!("overlay/{k}"), v))
        .collect();
    Ok(DomainOutput {
        files,
        issue_count,
        issue_kinds,
    })
}

pub(crate) fn run_skill_overrides(
    facts: &mut VerifiedFacts,
    policy_path: &Path,
) -> Result<DomainOutput, String> {
    facts.ensure_tables(&skill_overrides::TABLES)?;
    let converted = skill_overrides::convert(facts, policy_path)?;
    let files = converted
        .overlay
        .into_iter()
        .map(|(k, v)| (format!("overlay/{k}"), v))
        .collect();
    Ok(DomainOutput {
        files,
        issue_count: 0,
        issue_kinds: BTreeSet::new(),
    })
}

pub(crate) fn run_minions(
    facts: &mut VerifiedFacts,
    codec: &CodecArgs,
    supplement: Option<&reader::selected::Input>,
    mode: AdapterMode,
) -> Result<DomainOutput, String> {
    if supplement.is_some() {
        facts.ensure_tables(&actors::PREPARED_TABLES)?;
    } else {
        facts.ensure_tables(&actors::TABLES)?;
    }
    let mut coverage = Coverage::new(mode, "minions");
    let mut converted = actors::convert_with_prepared(
        facts,
        codec,
        actors::Catalog::Minions,
        supplement,
        &mut coverage,
    )?;
    let (issue_count, issue_kinds) = finish_coverage(coverage, &mut converted.receipt)?;
    let files = converted
        .overlay
        .into_iter()
        .map(|(k, v)| (format!("overlay/{k}"), v))
        .collect();
    Ok(DomainOutput {
        files,
        issue_count,
        issue_kinds,
    })
}

pub(crate) fn run_spectres(
    facts: &mut VerifiedFacts,
    codec: &CodecArgs,
    supplement: Option<&reader::selected::Input>,
    mode: AdapterMode,
) -> Result<DomainOutput, String> {
    if supplement.is_some() {
        facts.ensure_tables(&actors::PREPARED_TABLES)?;
    } else {
        facts.ensure_tables(&actors::TABLES)?;
    }
    let mut coverage = Coverage::new(mode, "spectres");
    let mut converted = actors::convert_with_prepared(
        facts,
        codec,
        actors::Catalog::Spectres,
        supplement,
        &mut coverage,
    )?;
    let (issue_count, issue_kinds) = finish_coverage(coverage, &mut converted.receipt)?;
    let files = converted
        .overlay
        .into_iter()
        .map(|(k, v)| (format!("overlay/{k}"), v))
        .collect();
    Ok(DomainOutput {
        files,
        issue_count,
        issue_kinds,
    })
}

pub(crate) fn run_granted_effect_minions(
    facts: &mut VerifiedFacts,
    codec: &CodecArgs,
    mode: AdapterMode,
) -> Result<DomainOutput, String> {
    facts.ensure_tables(&minion_links::TABLES)?;
    let mut coverage = Coverage::new(mode, "granted-effect-minions");
    let mut converted = minion_links::convert(facts, codec, &mut coverage)?;
    let (issue_count, issue_kinds) = finish_coverage(coverage, &mut converted.receipt)?;
    let files = converted
        .overlay
        .into_iter()
        .map(|(k, v)| (format!("overlay/{k}"), v))
        .collect();
    Ok(DomainOutput {
        files,
        issue_count,
        issue_kinds,
    })
}

pub(crate) fn run_boss_poise(
    facts: &mut VerifiedFacts,
    policy: &BranchCodecArgs,
) -> Result<DomainOutput, String> {
    facts.ensure_tables(&boss_poise::TABLES)?;
    let converted = boss_poise::convert(facts, policy)?;
    let files = BTreeMap::from([("overlay/boss_poise_thresholds.json".into(), converted.bytes)]);
    Ok(DomainOutput {
        files,
        issue_count: 0,
        issue_kinds: BTreeSet::new(),
    })
}

pub(crate) fn run_runtime_constants(
    facts: &mut VerifiedFacts,
    character_metadata_path: &Path,
    policy_path: &Path,
) -> Result<DomainOutput, String> {
    facts.ensure_tables(&runtime_constants::TABLES)?;
    let converted = runtime_constants::convert(facts, character_metadata_path, policy_path)?;
    let files = converted
        .base
        .into_iter()
        .map(|(k, v)| (format!("base/{k}"), v))
        .collect();
    Ok(DomainOutput {
        files,
        issue_count: 0,
        issue_kinds: BTreeSet::new(),
    })
}

pub(crate) fn run_passive_tree(
    facts: &mut VerifiedFacts,
    codec: &CodecArgs,
    refresh: &PassiveTreeRefreshArgs,
    supplement: Option<&reader::selected::Input>,
    mode: AdapterMode,
) -> Result<DomainOutput, String> {
    facts.ensure_tables(&passive_tree::REFRESH_TABLES)?;
    reader::read_tree(facts)?;
    let mut coverage = Coverage::new(mode, "passive-tree");
    let mut converted =
        passive_tree::convert_with_refresh(facts, codec, Some(refresh), supplement, &mut coverage)?;
    let (issue_count, issue_kinds) = finish_coverage(coverage, &mut converted.receipt)?;
    let files = converted
        .base
        .into_iter()
        .map(|(k, v)| (format!("base/{k}"), v))
        .collect();
    Ok(DomainOutput {
        files,
        issue_count,
        issue_kinds,
    })
}

pub(crate) fn run_socketables(
    facts: &mut VerifiedFacts,
    policy_path: &Path,
    descriptions: &Path,
    mode: AdapterMode,
) -> Result<DomainOutput, String> {
    facts.ensure_tables(&socketables::TABLES)?;
    let mut coverage = Coverage::new(mode, "socketables");
    let mut converted = socketables::convert(facts, policy_path, descriptions, &mut coverage)?;
    let (issue_count, issue_kinds) = finish_coverage(coverage, &mut converted.receipt)?;
    let files = converted
        .overlay
        .into_iter()
        .map(|(k, v)| (format!("overlay/{k}"), v))
        .collect();
    Ok(DomainOutput {
        files,
        issue_count,
        issue_kinds,
    })
}

pub(crate) fn run_stat_descriptions(
    facts: &mut VerifiedFacts,
    codec: &CodecArgs,
    descriptions: &VerifiedDescriptions,
    supplement: Option<&reader::selected::Input>,
) -> Result<DomainOutput, String> {
    facts.ensure_tables(&stat_descriptions::TABLES)?;
    let converted = stat_descriptions::convert(facts, codec, descriptions, supplement)?;
    let files = BTreeMap::from([("overlay/stat_descriptions.json".into(), converted.bytes)]);
    Ok(DomainOutput {
        files,
        issue_count: 0,
        issue_kinds: BTreeSet::new(),
    })
}
