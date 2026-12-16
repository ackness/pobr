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
mod skills;
mod socketables;
mod stat_descriptions;
mod stat_set_codec;
mod totem_varieties;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::facts::reader::{self, VerifiedFacts};
use crate::facts::trust::read_regular;
use crate::raw_source::sha256_hex;
use coverage::{AdapterMode, Coverage};

#[cfg(test)]
pub(crate) use actors::project_prepared_actor_for_test;
pub(crate) use convert::column as check_column;
pub(crate) use passive_tree::render::Renderer as CsdRenderer;
pub(crate) use stat_descriptions::{
    VerifiedDescriptions, load_descriptions as load_item_descriptions,
};

/// Deserialize and validate one `rules/policies/*.json` document owned by `ordinary_facts`.
/// Returns `Ok(true)` if `name` is an `ordinary_facts` policy, `Ok(false)` otherwise.
pub(crate) fn validate_policy_doc(name: &str, doc: serde_json::Value) -> Result<bool, String> {
    match name {
        "actors-minion-links.json" => minion_links::validate_policy_doc(doc)?,
        "actors-minions.json" => actors::validate_policy_doc(doc, actors::Catalog::Minions)?,
        "actors-spectres.json" => actors::validate_policy_doc(doc, actors::Catalog::Spectres)?,
        "base-items-inherited-tags.json" => base_items::compatibility::validate_policy_doc(doc)?,
        "boss-poise.json" => boss_poise::validate_policy_doc(doc)?,
        "gem-effects.json" => gem_effects::validate_policy_doc(doc)?,
        "gem-quality.json" => quality::validate_policy_doc(doc)?,
        "passive-tree.json" => passive_tree::validate_policy_doc(doc)?,
        "runtime-constants.json" => runtime_constants::validate_policy_doc(doc)?,
        "skill-overrides.json" => skill_overrides::validate_policy_doc(doc)?,
        "socketables.json" => socketables::validate_policy_doc(doc)?,
        "stat-descriptions.json" => stat_descriptions::validate_policy_doc(doc)?,
        "stat-set-codec.json" => stat_set_codec::validate_policy_doc(doc)?,
        _ => return Ok(false),
    }
    Ok(true)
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
}

pub(crate) fn pretty_bytes(value: &impl Serialize) -> Result<Vec<u8>, String> {
    let mut bytes = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn finish_coverage(coverage: Coverage, receipt: &mut serde_json::Value) -> Result<usize, String> {
    coverage.finish(receipt)?;
    let count = receipt
        .get("coverage")
        .and_then(|c| c.get("issues"))
        .and_then(|v| v.as_array())
        .map_or(0, Vec::len);
    Ok(count)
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
    })
}

pub(crate) fn run_skills(
    facts: &mut VerifiedFacts,
    mode: AdapterMode,
) -> Result<DomainOutput, String> {
    facts.ensure_tables(&skills::TABLES)?;
    let mut coverage = Coverage::new(mode, "skills");
    let mut converted = skills::convert(facts, &mut coverage)?;
    let issue_count = finish_coverage(coverage, &mut converted.receipt)?;
    let files = converted
        .base
        .into_iter()
        .map(|(k, v)| (format!("base/{k}"), v))
        .collect();
    Ok(DomainOutput { files, issue_count })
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
    let issue_count = finish_coverage(coverage, &mut converted.receipt)?;
    let files = converted
        .overlay
        .into_iter()
        .map(|(k, v)| (format!("overlay/{k}"), v))
        .collect();
    Ok(DomainOutput { files, issue_count })
}

pub(crate) fn run_stat_set_codec(
    facts: &mut VerifiedFacts,
    policy_path: &Path,
) -> Result<DomainOutput, String> {
    facts.ensure_tables(&stat_set_codec::TABLES)?;
    let converted = stat_set_codec::convert(facts, policy_path)?;
    let files = converted
        .overlay
        .into_iter()
        .map(|(k, v)| (format!("overlay/{k}"), v))
        .collect();
    Ok(DomainOutput {
        files,
        issue_count: 0,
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
    let issue_count = finish_coverage(coverage, &mut converted.receipt)?;
    let files = converted
        .overlay
        .into_iter()
        .map(|(k, v)| (format!("overlay/{k}"), v))
        .collect();
    Ok(DomainOutput { files, issue_count })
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
    })
}

pub(crate) fn run_minions(
    facts: &mut VerifiedFacts,
    policy_path: &Path,
    supplement: &reader::selected::Input,
) -> Result<DomainOutput, String> {
    facts.ensure_tables(&actors::PREPARED_TABLES)?;
    let converted =
        actors::convert_with_prepared(facts, policy_path, actors::Catalog::Minions, supplement)?;
    let files = converted
        .overlay
        .into_iter()
        .map(|(k, v)| (format!("overlay/{k}"), v))
        .collect();
    Ok(DomainOutput {
        files,
        issue_count: 0,
    })
}

pub(crate) fn run_spectres(
    facts: &mut VerifiedFacts,
    policy_path: &Path,
    supplement: &reader::selected::Input,
) -> Result<DomainOutput, String> {
    facts.ensure_tables(&actors::PREPARED_TABLES)?;
    let converted =
        actors::convert_with_prepared(facts, policy_path, actors::Catalog::Spectres, supplement)?;
    let files = converted
        .overlay
        .into_iter()
        .map(|(k, v)| (format!("overlay/{k}"), v))
        .collect();
    Ok(DomainOutput {
        files,
        issue_count: 0,
    })
}

pub(crate) fn run_granted_effect_minions(
    facts: &mut VerifiedFacts,
    policy_path: &Path,
    minions_bytes: &[u8],
) -> Result<DomainOutput, String> {
    facts.ensure_tables(&minion_links::TABLES)?;
    let converted = minion_links::convert(facts, policy_path, minions_bytes)?;
    let files = converted
        .overlay
        .into_iter()
        .map(|(k, v)| (format!("overlay/{k}"), v))
        .collect();
    Ok(DomainOutput {
        files,
        issue_count: 0,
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
    })
}

pub(crate) fn run_runtime_constants(
    facts: &mut VerifiedFacts,
    character_metadata: &serde_json::Value,
    policy_path: &Path,
) -> Result<DomainOutput, String> {
    facts.ensure_tables(&runtime_constants::TABLES)?;
    let converted = runtime_constants::convert(facts, character_metadata, policy_path)?;
    let files = converted
        .base
        .into_iter()
        .map(|(k, v)| (format!("base/{k}"), v))
        .collect();
    Ok(DomainOutput {
        files,
        issue_count: 0,
    })
}

pub(crate) fn run_passive_tree(
    facts: &mut VerifiedFacts,
    policy_path: &Path,
    reference_path: &Path,
    descriptions: &VerifiedDescriptions,
    supplement: &reader::selected::Input,
    mode: AdapterMode,
) -> Result<DomainOutput, String> {
    facts.ensure_tables(&passive_tree::REFRESH_TABLES)?;
    reader::read_tree(facts)?;
    let mut coverage = Coverage::new(mode, "passive-tree");
    let mut converted = passive_tree::convert_with_descriptions(
        facts,
        policy_path,
        reference_path,
        descriptions,
        supplement,
        &mut coverage,
    )?;
    let issue_count = finish_coverage(coverage, &mut converted.receipt)?;
    let files = converted
        .base
        .into_iter()
        .map(|(k, v)| (format!("base/{k}"), v))
        .collect();
    Ok(DomainOutput { files, issue_count })
}

pub(crate) fn run_socketables(
    facts: &mut VerifiedFacts,
    policy_path: &Path,
    descriptions: &VerifiedDescriptions,
    mode: AdapterMode,
) -> Result<DomainOutput, String> {
    facts.ensure_tables(&socketables::TABLES)?;
    let mut coverage = Coverage::new(mode, "socketables");
    let mut converted =
        socketables::convert_with_descriptions(facts, policy_path, descriptions, &mut coverage)?;
    let issue_count = finish_coverage(coverage, &mut converted.receipt)?;
    let files = converted
        .overlay
        .into_iter()
        .map(|(k, v)| (format!("overlay/{k}"), v))
        .collect();
    Ok(DomainOutput { files, issue_count })
}

pub(crate) fn run_stat_descriptions(
    facts: &mut VerifiedFacts,
    policy_path: &Path,
    descriptions: &VerifiedDescriptions,
    supplement: Option<&reader::selected::Input>,
) -> Result<DomainOutput, String> {
    facts.ensure_tables(&stat_descriptions::TABLES)?;
    let converted = stat_descriptions::convert(facts, policy_path, descriptions, supplement)?;
    let files = BTreeMap::from([("overlay/stat_descriptions.json".into(), converted.bytes)]);
    Ok(DomainOutput {
        files,
        issue_count: 0,
    })
}
