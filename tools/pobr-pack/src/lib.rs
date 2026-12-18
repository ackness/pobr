//! `pobr-pack`: offline compiler from neutral RePoE facts + evergreen PoBR `rules/`
//! to runtime `data/<patch>/` snapshots, compact 3-block Web packs, and `configGameRelevance.json`.

pub(crate) mod facts;
pub(crate) mod monsters;
pub(crate) mod ordinary_facts;
pub(crate) mod pack;
pub(crate) mod projections;
pub(crate) mod raw_source;
pub(crate) mod schema_id;
pub(crate) mod skills;
pub(crate) mod special_derived;

use std::path::Path;

pub(crate) fn resolve(lookup: &[String], idx: usize) -> Option<String> {
    lookup.get(idx).filter(|s| !s.is_empty()).cloned()
}

/// Dev-only placeholder / unreleased entry excluded from skill & gem catalogs.
pub(crate) fn is_placeholder(name: &str) -> bool {
    name.is_empty() || name.contains("[DNT") || name.contains("[UNUSED") || name.contains("[OLD")
}

pub use ordinary_facts::coverage::{
    Action as CoverageAction, FORMAT as COVERAGE_FORMAT, Issue as CoverageIssue,
};
pub use pack::config_relevance::{ConfigRelevanceArgs, ConfigRelevanceMode};
pub use pack::pipeline::{BuildArgs, BuildSummary};

pub fn run_build(args: &BuildArgs) -> Result<BuildSummary, String> {
    pack::pipeline::build(args)
}

pub fn run_config_relevance(args: &ConfigRelevanceArgs) -> Result<Vec<u8>, String> {
    pack::config_relevance::run(args)
}

pub fn run_verify_rules(rules_dir: &Path) -> Result<String, String> {
    pack::verify_rules::verify_rules_dir(rules_dir)
}
