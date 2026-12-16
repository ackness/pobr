//! Physical passive-tree input shapes decoded strictly against authenticated facts.

use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Root {
    pub graph_id: u64,
    #[expect(
        dead_code,
        reason = "decoded only so that graph.json keeps its exact shape"
    )]
    pub unknown: u64,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Identity {
    pub row: usize,
    pub id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PassiveInput {
    #[expect(
        dead_code,
        reason = "decoded only so that passives.json keeps its exact shape"
    )]
    pub definitions: Vec<DefinitionInput>,
    pub default_graph_instances: Vec<InstanceInput>,
    #[expect(
        dead_code,
        reason = "decoded only so that passives.json keeps its exact shape"
    )]
    pub class_overrides: Vec<ClassInput>,
}

#[expect(
    dead_code,
    reason = "decoded only so that passives.json keeps its exact shape"
)]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DefinitionInput {
    pub definition: Identity,
    pub graph_id: u64,
    pub in_default_graph: bool,
    pub stats: Vec<PassiveStatInput>,
}

#[expect(
    dead_code,
    reason = "decoded only so that passives.json keeps its exact shape"
)]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PassiveStatInput {
    pub slot: usize,
    pub value_field: String,
    pub stat: Identity,
    pub value: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct InstanceInput {
    pub definition: Identity,
    pub graph_id: u64,
    pub group: usize,
    pub radius: u64,
    pub position: u64,
    pub connections: Vec<u64>,
    pub splines: Vec<i64>,
}

#[expect(
    dead_code,
    reason = "decoded only so that passives.json keeps its exact shape"
)]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ClassInput {
    pub row: usize,
    pub character: Identity,
    pub base: Identity,
    pub replacement: Identity,
    pub base_graph_id: u64,
    pub replacement_graph_id: u64,
    pub base_in_default_graph: bool,
    pub replacement_in_default_graph: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GraphInput {
    pub tree: Identity,
    pub raw_resource: String,
    pub header: Vec<u64>,
    #[expect(
        dead_code,
        reason = "decoded only so that graph.json keeps its exact shape"
    )]
    pub skills_per_orbit: Vec<u64>,
    pub roots: Vec<Root>,
    pub groups: Vec<GroupInput>,
    pub parsed_bytes: u64,
    pub radius_semantics: String,
    pub warnings: Vec<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GroupInput {
    pub group: usize,
    #[expect(
        dead_code,
        reason = "decoded only so that graph.json keeps its exact shape"
    )]
    pub x: f64,
    #[expect(
        dead_code,
        reason = "decoded only so that graph.json keeps its exact shape"
    )]
    pub y: f64,
    #[expect(
        dead_code,
        reason = "decoded only so that graph.json keeps its exact shape"
    )]
    pub flag: u64,
    #[expect(
        dead_code,
        reason = "decoded only so that graph.json keeps its exact shape"
    )]
    pub unknown1: u64,
    #[expect(
        dead_code,
        reason = "decoded only so that graph.json keeps its exact shape"
    )]
    pub unknown2: i64,
    pub nodes: Vec<NodeInput>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NodeInput {
    pub graph_id: u64,
    pub radius: u64,
    pub position: u64,
    pub connections: Vec<u64>,
    pub splines: Vec<i64>,
}
