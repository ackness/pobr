//! Evergreen passive-tree policy schema (`rules/policies/passive-tree.json`).

use serde::{Deserialize, Serialize};

pub(super) const SCHEMA: &str = "pobr-ordinary-passive-tree-policy/v2";
pub(super) const QUALIFICATION_SCHEMA: &str =
    "pobr-ordinary-passive-native-context/whole-row-reference-v1";
pub(super) const VARIABLES: [&str; 6] = [
    "Id",
    "Name",
    "Icon_DDSFile",
    "PassiveSkillGraphId",
    "Stats",
    "Stat1Value",
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Policy {
    pub schema: String,
    pub catalog: Catalog,
    pub apply_to_armour_stat: String,
    pub qualification: Qualification,
    pub statement: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Catalog {
    pub domain: String,
    pub tree_file: String,
    pub meta_file: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Qualification {
    pub schema: String,
    pub reference_passive_id: String,
    pub variable_fields: Vec<String>,
    pub context_sha256: String,
    #[serde(default)]
    pub accepted_context_sha256: Vec<String>,
}

fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

impl Qualification {
    pub fn matches_context(&self, actual: &str) -> bool {
        actual == self.context_sha256
            || self
                .accepted_context_sha256
                .iter()
                .any(|hash| hash == actual)
    }
}

impl Policy {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != SCHEMA {
            return Err(format!("unsupported passive-tree policy {}", self.schema));
        }
        if self.catalog.domain != "passive-tree"
            || self.catalog.tree_file != "passive_tree.json"
            || self.catalog.meta_file != "passive_tree_meta.json"
        {
            return Err("unexpected passive-tree catalog identity".into());
        }
        if self.apply_to_armour_stat.trim().is_empty() {
            return Err("empty passive-tree apply_to_armour_stat".into());
        }
        if self.qualification.schema != QUALIFICATION_SCHEMA
            || self.qualification.reference_passive_id.trim().is_empty()
            || self.qualification.variable_fields.len() != VARIABLES.len()
            || self
                .qualification
                .variable_fields
                .iter()
                .map(String::as_str)
                .ne(VARIABLES)
        {
            return Err("invalid passive-tree qualification policy".into());
        }
        if !is_sha256_hex(&self.qualification.context_sha256)
            || !self
                .qualification
                .accepted_context_sha256
                .iter()
                .all(|hash| is_sha256_hex(hash))
        {
            return Err("invalid passive-tree qualification context_sha256".into());
        }
        if self.statement.trim().is_empty() {
            return Err("empty passive-tree policy statement".into());
        }
        Ok(())
    }
}
