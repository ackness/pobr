//! English item class names (`overlay/item_class_names.json`, schema `repoe-item-class-names/v1`).
//!
//! Direct port of `RePoE/release/item_class_names.py`.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

use crate::facts::reader::{Tables, VerifiedFacts};
use crate::facts::trust::require;
use crate::ordinary_facts::pretty_bytes;

const SCHEMA: &str = "repoe-item-class-names/v1";
const TABLE: &str = "ItemClasses";
const SCOPE: &str = "ItemClasses.Name";

pub(crate) fn project(facts: &mut VerifiedFacts) -> Result<Vec<u8>, String> {
    facts.ensure_tables(&[TABLE])?;
    let tables = Tables::selected(facts, &[TABLE])?;

    let mut ids = BTreeSet::new();
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    for row_idx in 0..tables.len(TABLE) {
        let values = tables.row(TABLE, row_idx)?;
        let key = values
            .get("Id")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or("ItemClasses: Id must be a nonblank string")?;
        require(
            ids.insert(key.to_owned()),
            &format!("ItemClasses: duplicate Id {key:?}"),
        )?;
        let name = values
            .get("Name")
            .and_then(Value::as_str)
            .ok_or("ItemClasses: Name must be a string")?;
        if !name.trim().is_empty() {
            names.insert(key.to_owned(), name.to_owned());
        }
    }

    let mut scope_map = Map::new();
    scope_map.insert(
        SCOPE.into(),
        Value::Object(
            names
                .into_iter()
                .map(|(k, v)| (k, Value::String(v)))
                .collect(),
        ),
    );
    let doc = json!({
        "_meta": {
            "schema": SCHEMA,
            "game": "poe2",
            "game_patch": facts.game_patch()?,
            "realm": facts.realm()?,
        },
        "scopes": Value::Object(scope_map),
    });
    pretty_bytes(&doc)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn item_classes_facts(warnings: Value, row_index: usize) -> VerifiedFacts {
        let doc = json!({
            "table": "ItemClasses",
            "raw_resource": "Data/Balance/ItemClasses.datc64",
            "row_key": "Physical row",
            "physical_fields": ["Id", "Name"],
            "columns": [
                {"source_column": 0, "physical_fields": ["Id"], "schema": {"type": "string"}},
                {"source_column": 1, "physical_fields": ["Name"], "schema": {"type": "string"}},
            ],
            "rows": [
                {"_row": row_index, "values": {"Id": "Bow", "Name": "Bows"}}
            ],
            "validation": {
                "rows": 1,
                "warnings": warnings,
                "schema_row_bytes": 16,
                "actual_row_bytes": 16,
            }
        });
        VerifiedFacts {
            root: PathBuf::new(),
            manifest: json!({
                "source_identity": {
                    "game": "poe2",
                    "game_patch": "1.0.0.4.3",
                    "realm": "international"
                }
            }),
            manifest_bytes: Vec::new(),
            documents: BTreeMap::from([("tables/ItemClasses.json".into(), doc)]),
            bytes: BTreeMap::new(),
        }
    }

    #[test]
    fn projects_validated_rows_and_rejects_table_validation_failures() {
        let mut valid = item_classes_facts(json!([]), 0);
        let bytes = project(&mut valid).unwrap();
        let parsed: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(parsed["scopes"][SCOPE]["Bow"], "Bows");

        let mut warned = item_classes_facts(json!(["truncated row"]), 0);
        assert!(project(&mut warned).is_err());

        let mut bad_order = item_classes_facts(json!([]), 1);
        assert!(project(&mut bad_order).is_err());
    }
}
