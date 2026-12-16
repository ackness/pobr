//! Supplemental physical tables loaded either from a legacy `repoe-native-tables/v1`
//! supplement directory or directly from unified `facts/tables/`.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Value, json};

use super::super::trust;
use super::{Tables, VerifiedFacts};
use crate::raw_source::sha256_hex;

pub(crate) struct Input {
    pub manifest: Value,
    pub manifest_bytes: Vec<u8>,
    pub documents: BTreeMap<String, Value>,
}

impl Input {
    pub fn tables(&self, names: &[&'static str]) -> Result<Tables<'_>, String> {
        Tables::selected_documents(&self.documents, names)
    }

    /// Check a consumed physical column schema contract.
    pub fn column(&self, table: &str, field: &str, schema: &Value) -> Result<(), String> {
        self.column_fields(table, &[field], schema)
    }

    /// Check a consumed physical column schema contract (including interval columns).
    pub fn column_fields(
        &self,
        table: &str,
        fields: &[&str],
        schema: &Value,
    ) -> Result<(), String> {
        let path = format!("tables/{table}.json");
        let doc = self
            .documents
            .get(&path)
            .ok_or_else(|| format!("unverified supplement table: {table}"))?;
        let columns = doc["columns"]
            .as_array()
            .ok_or("missing supplement columns")?;
        let column = columns
            .iter()
            .find(|c| c["physical_fields"] == json!(fields))
            .ok_or_else(|| format!("missing supplement column {table}.{fields:?}"))?;
        for (key, expected) in schema.as_object().ok_or("invalid column contract")? {
            trust::require(
                column["schema"][key] == *expected,
                &format!("supplement column schema mismatch: {table}/{fields:?}/{key}"),
            )?;
        }
        Ok(())
    }
}

/// Open a `repoe-native-tables/v1` supplement directory and check self-consistent
/// payload digests and target identity against the parent facts manifest.
pub(crate) fn open(path: &Path, parent: &Value) -> Result<Input, String> {
    let manifest_bytes = trust::read_regular_under(path, "manifest.json")?;
    let manifest = trust::strict_json(&manifest_bytes)?;
    trust::require(
        manifest["format"] == "repoe-native-tables/v1",
        "invalid selected-table envelope (expected repoe-native-tables/v1)",
    )?;
    let identity = &manifest["source_identity"];
    for key in ["game", "game_patch", "realm"] {
        trust::require(
            identity[key] == parent["source_identity"][key],
            &format!("supplement source identity mismatch: {key}"),
        )?;
    }
    let tables_bytes = trust::read_regular_under(path, "tables.json")?;
    let fp = &manifest["files"]["tables.json"];
    trust::require(
        fp["bytes"] == tables_bytes.len() && fp["sha256"] == sha256_hex(&tables_bytes),
        "supplement tables.json fingerprint mismatch",
    )?;
    let tables_val = trust::strict_json(&tables_bytes)?;
    let tables_obj = tables_val.as_object().ok_or("invalid supplement tables")?;
    let mut documents = BTreeMap::new();
    for (name, doc) in tables_obj {
        let expected_resource = format!("Data/Balance/{name}.datc64");
        trust::require(
            doc["table"] == *name && doc["raw_resource"] == expected_resource,
            &format!("supplement table identity mismatch: {name}"),
        )?;
        documents.insert(format!("tables/{name}.json"), doc.clone());
    }
    Ok(Input {
        manifest,
        manifest_bytes,
        documents,
    })
}

/// Build a supplemental view directly from tables already present in the unified
/// `facts/tables/` package (for single-archive `facts/<patch>-1` inputs).
pub(crate) fn from_facts(facts: &mut VerifiedFacts, tables: &[&str]) -> Result<Input, String> {
    facts.ensure_tables(tables)?;
    let mut documents = BTreeMap::new();
    for table in tables {
        let key = format!("tables/{table}.json");
        let doc = facts
            .documents
            .get(&key)
            .ok_or_else(|| format!("missing table {key} in facts"))?
            .clone();
        documents.insert(key, doc);
    }
    Ok(Input {
        manifest: facts.manifest.clone(),
        manifest_bytes: facts.manifest_bytes.clone(),
        documents,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_fields_returns_err_for_missing_table_without_panicking() {
        let empty = Input {
            manifest: Value::Null,
            manifest_bytes: Vec::new(),
            documents: BTreeMap::new(),
        };
        let err = empty
            .column_fields("Missing", &["Id"], &json!({"type": "string"}))
            .expect_err("missing supplement table must return Err");
        assert!(
            err.contains("unverified supplement table: Missing"),
            "unexpected: {err}"
        );
    }
}
