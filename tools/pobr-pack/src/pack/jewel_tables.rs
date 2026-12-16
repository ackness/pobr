//! Physical jewel tables from the stat descriptions and passive tree supplements.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::facts::{reader::selected::Input, validated_rows};
use crate::ordinary_facts::pretty_bytes;

pub(super) const PATH: &str = "base/jewel_tables.json";
pub(super) const AFFINITY_TABLES: &[&str] = &[
    "Affinities",
    "AffinityStats",
    "AffinityTiers",
    "AffinityTypes",
];
pub(super) const TIMELESS_TABLES: &[&str] = &[
    "AlternatePassiveAdditions",
    "AlternatePassiveSkills",
    "AlternateTreeExtraAdditionsFromJewelStats",
    "AlternateTreeExtraPassiveOverridesFromJewelStats",
    "AlternateTreeVersions",
    "PassiveJewelRadii",
    "PassiveJewelSlots",
];

pub(super) fn collect(
    mut supplement: Input,
    names: &[&'static str],
    tables: &mut BTreeMap<&'static str, Value>,
) {
    for &name in names {
        if let Some(document) = supplement.documents.remove(&format!("tables/{name}.json")) {
            tables.insert(name, document);
        }
    }
}

pub(super) fn encode(tables: &BTreeMap<&str, Value>) -> Result<Option<Vec<u8>>, String> {
    if tables.is_empty() {
        return Ok(None);
    }
    for &name in AFFINITY_TABLES.iter().chain(TIMELESS_TABLES) {
        let document = tables
            .get(name)
            .ok_or_else(|| format!("{PATH}: missing physical table {name}"))?;
        validated_rows(name, document).map_err(|error| format!("{PATH}: {name}: {error}"))?;
    }
    // Keep references as physical row ordinals within the source patch.
    pretty_bytes(&json!({
        "schema": "jewel_tables/v1",
        "seed_tables": "unavailable",
        "tables": tables,
    }))
    .map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn supplement(names: &[&str]) -> Input {
        let documents = names
            .iter()
            .map(|&name| {
                let values = json!({
                    "Id": 22824,
                    "Key": 1,
                    "StatMin": -17,
                    "StatMax": -11,
                    "Stats": [42, null, 42, 0],
                });
                let document = json!({
                    "table": name,
                    "raw_resource": format!("Data/Balance/{name}.datc64"),
                    "row_key": "Physical row",
                    "physical_fields": ["Id", "Key", "StatMin", "StatMax", "Stats"],
                    "columns": [
                        {"source_column": 0, "physical_fields": ["Id"], "schema": {"type": "foreignrow"}},
                        {"source_column": 1, "physical_fields": ["Key"], "schema": {"type": "i32"}},
                        {"source_column": 2, "physical_fields": ["StatMin", "StatMax"], "schema": {"type": "i32", "interval": true}},
                        {"source_column": 3, "physical_fields": ["Stats"], "schema": {"type": "foreignrow", "array": true}},
                    ],
                    "rows": [
                        {"_row": 0, "values": values},
                        {"_row": 1, "values": values},
                    ],
                    "validation": {"rows": 2, "warnings": [], "schema_row_bytes": 1, "actual_row_bytes": 1},
                });
                (format!("tables/{name}.json"), document)
            })
            .collect();
        Input {
            manifest: Value::Null,
            manifest_bytes: Vec::new(),
            documents,
        }
    }

    #[test]
    fn jewel_tables_preserve_all_physical_documents() {
        let affinities = supplement(AFFINITY_TABLES);
        let timeless = supplement(TIMELESS_TABLES);
        let mut expected = affinities.documents.clone();
        expected.extend(timeless.documents.clone());

        let mut tables = BTreeMap::new();
        collect(affinities, AFFINITY_TABLES, &mut tables);
        collect(timeless, TIMELESS_TABLES, &mut tables);
        let bytes = encode(&tables).unwrap().unwrap();
        let doc = serde_json::from_slice::<Value>(&bytes).unwrap();
        assert_eq!(doc["schema"], "jewel_tables/v1");
        assert_eq!(doc["seed_tables"], "unavailable");
        assert_eq!(doc["tables"].as_object().unwrap().len(), expected.len());
        for (path, document) in expected {
            let name = path
                .strip_prefix("tables/")
                .unwrap()
                .strip_suffix(".json")
                .unwrap();
            assert_eq!(doc["tables"][name], document);
        }
    }

    #[test]
    fn jewel_tables_omit_absent_and_reject_incomplete_or_reordered_inputs() {
        let mut tables = BTreeMap::new();
        collect(supplement(&["PassiveSkills"]), TIMELESS_TABLES, &mut tables);
        assert!(encode(&tables).unwrap().is_none());
        collect(supplement(AFFINITY_TABLES), AFFINITY_TABLES, &mut tables);
        assert!(
            encode(&tables)
                .unwrap_err()
                .contains("missing physical table")
        );

        let mut timeless = supplement(TIMELESS_TABLES);
        timeless
            .documents
            .get_mut("tables/PassiveJewelSlots.json")
            .unwrap()["rows"][0]["_row"] = json!(1);
        collect(timeless, TIMELESS_TABLES, &mut tables);
        assert!(
            encode(&tables)
                .unwrap_err()
                .contains("PassiveJewelSlots: physical row order mismatch")
        );
    }
}
