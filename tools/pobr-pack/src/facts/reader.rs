//! Selected physical facts for ordinary domain producers; shared in memory across domains.

use std::path::Path;

use serde::Deserialize;

use super::trust;

pub(crate) mod selected;

pub(crate) use super::model::InstanceInput;
pub(crate) use super::physical::Tables;
pub(crate) use super::trust::VerifiedInput as VerifiedFacts;

/// Load the authenticated passive tree graph payloads (`graph.json`, `passives.json`)
/// into the shared facts store if not already loaded.
pub(crate) fn read_tree(facts: &mut VerifiedFacts) -> Result<(), String> {
    facts.ensure_file("graph.json")?;
    facts.ensure_file("passives.json")?;
    Ok(())
}

/// Validate physical passive-tree identity and topology, returning the default graph instances.
pub(crate) fn tree(facts: &VerifiedFacts) -> Result<Vec<InstanceInput>, String> {
    let passives_val = facts
        .documents
        .get("passives.json")
        .ok_or("unverified physical document: passives.json")?;
    let graph_val = facts
        .documents
        .get("graph.json")
        .ok_or("unverified physical document: graph.json")?;
    let passives =
        super::model::PassiveInput::deserialize(passives_val).map_err(|e| e.to_string())?;
    let graph = super::model::GraphInput::deserialize(graph_val).map_err(|e| e.to_string())?;
    let tables = Tables::selected(facts, &["PassiveSkills", "PassiveSkillTrees"])?;
    super::physical::validate_graph(&graph, &passives, &tables, facts)?;
    Ok(passives.default_graph_instances)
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
