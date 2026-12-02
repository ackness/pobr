//! Selected physical facts for ordinary domain producers; shared in memory across domains.

use std::path::Path;

use super::trust;

pub(crate) mod selected;

pub(crate) use super::model::{Graph, InstanceInput};
pub(crate) use super::physical::Tables;
pub(crate) use super::trust::VerifiedInput as VerifiedFacts;

/// Load the authenticated passive tree graph payloads (`graph.json`, `passives.json`)
/// into the shared facts store if not already loaded.
pub(crate) fn read_tree(facts: &mut VerifiedFacts) -> Result<(), String> {
    facts.ensure_file("graph.json")?;
    facts.ensure_file("passives.json")?;
    Ok(())
}

/// Validate and normalize physical passive-tree identity and topology.
pub(crate) fn tree(facts: &VerifiedFacts) -> Result<(Graph, Vec<InstanceInput>), String> {
    let passives: super::model::PassiveInput =
        serde_json::from_value(facts.documents["passives.json"].clone())
            .map_err(|e| e.to_string())?;
    let graph =
        serde_json::from_value(facts.documents["graph.json"].clone()).map_err(|e| e.to_string())?;
    let tables = Tables::selected(facts, &["PassiveSkills", "PassiveSkillTrees"])?;
    let graph = super::physical::normalize_graph(graph, &passives, &tables, facts)?;
    Ok((graph, passives.default_graph_instances))
}

/// Open a `repoe-native-facts/v4` directory.
pub(crate) fn open_dir(facts_dir: &Path) -> Result<VerifiedFacts, String> {
    VerifiedFacts::open(facts_dir)
}

/// Deterministic compact JSON serialization with trailing newline.
pub(crate) fn json_bytes(value: &impl serde::Serialize) -> Result<Vec<u8>, String> {
    super::json_bytes(value)
}

/// Strict JSON decoder rejecting duplicate keys.
pub(crate) fn strict_json(bytes: &[u8]) -> Result<serde_json::Value, String> {
    trust::strict_json(bytes)
}
