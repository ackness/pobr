//! Passive jewel socket slot projection (`overlay/passive_jewel_slots.json`,
//! schema `passive_jewel_slots/v1`).
//!
//! Derives `PassiveJewel_<row>` -> passive tree node mappings directly from
//! `passive-tree/supplement`'s `PassiveJewelSlots` table and `facts/tables/PassiveSkills.json`.

use std::collections::BTreeSet;

use pobr_data::catalog::passive_jewel_slots::PassiveJewelSlotDef;
use serde::Serialize;
use serde_json::{Value, json};

use crate::facts::reader::{Tables, VerifiedFacts, selected};
use crate::facts::trust::require;
use crate::ordinary_facts::compact_bytes;
use crate::raw_source::sha256_hex;
use crate::schema_id;

const GENERATOR: &str = "pobr-pack passive_jewel_slots";
const FACTS_TABLES: [&str; 1] = ["PassiveSkills"];
const SUPP_TABLES: [&str; 1] = ["PassiveJewelSlots"];

#[derive(Serialize)]
struct PassiveJewelSlotsDocument {
    _meta: Value,
    slots: Vec<PassiveJewelSlotDef>,
}

pub(crate) fn project(
    facts: &mut VerifiedFacts,
    supplement: &selected::Input,
) -> Result<Vec<u8>, String> {
    facts.ensure_tables(&FACTS_TABLES)?;
    validate_supplement_columns(supplement)?;

    let facts_tables = Tables::selected(facts, &FACTS_TABLES)?;
    let supp_tables = supplement.tables(&SUPP_TABLES)?;
    let slots = project_tables(&facts_tables, &supp_tables)?;

    let doc = PassiveJewelSlotsDocument {
        _meta: json!({
            "schema": schema_id::PASSIVE_JEWEL_SLOTS,
            "generator": GENERATOR,
            "game": "poe2",
            "game_patch": facts.game_patch()?,
            "realm": facts.realm()?,
            "facts_manifest_sha256": sha256_hex(&facts.manifest_bytes),
            "supplement_manifest_sha256": sha256_hex(&supplement.manifest_bytes),
            "import_contract": "PassiveJewel_<n> uses physical row n, as the existing ordinary importer defines; not an independent China-client equivalence claim.",
        }),
        slots,
    };
    compact_bytes(&doc)
}

fn validate_supplement_columns(supplement: &selected::Input) -> Result<(), String> {
    for (field, schema) in [
        (
            "Slot",
            json!({"type": "foreignrow", "array": false, "references": {"table": "PassiveSkills"}}),
        ),
        (
            "SinisterJewelSocket",
            json!({"type": "bool", "array": false}),
        ),
    ] {
        supplement.column("PassiveJewelSlots", field, &schema)?;
    }
    Ok(())
}

fn project_tables(
    facts_tables: &Tables<'_>,
    supp_tables: &Tables<'_>,
) -> Result<Vec<PassiveJewelSlotDef>, String> {
    let row_count = supp_tables.len("PassiveJewelSlots");
    require(
        row_count > 0,
        "passive_jewel_slots: PassiveJewelSlots table must be non-empty",
    )?;

    let mut slots = Vec::with_capacity(row_count);
    let mut seen_passive_ids = BTreeSet::new();

    for row_idx in 0..row_count {
        let row = supp_tables.row("PassiveJewelSlots", row_idx)?;
        let slot_row = row["Slot"]
            .as_u64()
            .and_then(|v| usize::try_from(v).ok())
            .ok_or_else(|| {
                format!("passive_jewel_slots: row {row_idx} Slot must be non-negative row index")
            })?;
        let sinister_jewel_socket = row["SinisterJewelSocket"].as_bool().ok_or_else(|| {
            format!("passive_jewel_slots: row {row_idx} SinisterJewelSocket must be bool")
        })?;

        let passive = facts_tables.row("PassiveSkills", slot_row).map_err(|e| {
            format!("passive_jewel_slots: row {row_idx} invalid PassiveSkills FK {slot_row}: {e}")
        })?;
        let passive_id = passive["Id"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                format!(
                    "passive_jewel_slots: PassiveSkills[{slot_row}].Id must be non-empty string"
                )
            })?;
        let passive_skill_graph_id = passive["PassiveSkillGraphId"]
            .as_u64()
            .and_then(|v| u32::try_from(v).ok())
            .ok_or_else(|| {
                format!(
                    "passive_jewel_slots: PassiveSkills[{slot_row}].PassiveSkillGraphId must be u32"
                )
            })?;

        require(
            seen_passive_ids.insert(passive_id.to_owned()),
            &format!("passive_jewel_slots: duplicate passive_id {passive_id:?} at row {row_idx}"),
        )?;

        let index = u32::try_from(row_idx)
            .map_err(|_| format!("passive_jewel_slots: row index {row_idx} overflows u32"))?;
        slots.push(PassiveJewelSlotDef {
            index,
            passive_id: passive_id.to_owned(),
            passive_skill_graph_id,
            sinister_jewel_socket,
        });
    }

    Ok(slots)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn table_doc(name: &str, fields: &[&str], rows: Vec<Value>) -> Value {
        let wrapped: Vec<Value> = rows
            .into_iter()
            .enumerate()
            .map(|(i, values)| json!({"_row": i, "values": values}))
            .collect();
        let columns: Vec<Value> = fields
            .iter()
            .enumerate()
            .map(|(i, field)| {
                json!({
                    "source_column": i,
                    "physical_fields": [field],
                    "schema": {"type": "string"},
                })
            })
            .collect();
        let count = wrapped.len();
        json!({
            "table": name,
            "raw_resource": format!("Data/Balance/{name}.datc64"),
            "row_key": "Physical row",
            "physical_fields": fields,
            "columns": columns,
            "rows": wrapped,
            "validation": {"rows": count, "warnings": [], "schema_row_bytes": 1, "actual_row_bytes": 1},
        })
    }

    #[test]
    fn projects_physical_rows_preserving_order_and_sinister_flag() {
        let facts_docs = BTreeMap::from([(
            "tables/PassiveSkills.json".to_owned(),
            table_doc(
                "PassiveSkills",
                &["Id", "PassiveSkillGraphId"],
                vec![
                    json!({"Id": "jewel_slot1956", "PassiveSkillGraphId": 26725}),
                    json!({"Id": "voices_jewel_slot1", "PassiveSkillGraphId": 62152}),
                    json!({"Id": "jewel_slot1983", "PassiveSkillGraphId": 36578}),
                ],
            ),
        )]);
        let supp_docs = BTreeMap::from([(
            "tables/PassiveJewelSlots.json".to_owned(),
            table_doc(
                "PassiveJewelSlots",
                &["Slot", "SinisterJewelSocket"],
                vec![
                    json!({"Slot": 0, "SinisterJewelSocket": false}),
                    json!({"Slot": 1, "SinisterJewelSocket": true}),
                    json!({"Slot": 2, "SinisterJewelSocket": false}),
                ],
            ),
        )]);

        let facts_tables = Tables::selected_documents(&facts_docs, &FACTS_TABLES).unwrap();
        let supp_tables = Tables::selected_documents(&supp_docs, &SUPP_TABLES).unwrap();
        let slots = project_tables(&facts_tables, &supp_tables).unwrap();

        assert_eq!(
            slots,
            vec![
                PassiveJewelSlotDef {
                    index: 0,
                    passive_id: "jewel_slot1956".into(),
                    passive_skill_graph_id: 26725,
                    sinister_jewel_socket: false,
                },
                PassiveJewelSlotDef {
                    index: 1,
                    passive_id: "voices_jewel_slot1".into(),
                    passive_skill_graph_id: 62152,
                    sinister_jewel_socket: true,
                },
                PassiveJewelSlotDef {
                    index: 2,
                    passive_id: "jewel_slot1983".into(),
                    passive_skill_graph_id: 36578,
                    sinister_jewel_socket: false,
                },
            ]
        );
    }

    #[test]
    fn rejects_duplicate_passive_id_and_invalid_fk() {
        let facts_docs = BTreeMap::from([(
            "tables/PassiveSkills.json".to_owned(),
            table_doc(
                "PassiveSkills",
                &["Id", "PassiveSkillGraphId"],
                vec![json!({"Id": "jewel_slot1956", "PassiveSkillGraphId": 26725})],
            ),
        )]);
        let dup_docs = BTreeMap::from([(
            "tables/PassiveJewelSlots.json".to_owned(),
            table_doc(
                "PassiveJewelSlots",
                &["Slot", "SinisterJewelSocket"],
                vec![
                    json!({"Slot": 0, "SinisterJewelSocket": false}),
                    json!({"Slot": 0, "SinisterJewelSocket": true}),
                ],
            ),
        )]);
        let facts_tables = Tables::selected_documents(&facts_docs, &FACTS_TABLES).unwrap();
        let dup_tables = Tables::selected_documents(&dup_docs, &SUPP_TABLES).unwrap();
        assert!(
            project_tables(&facts_tables, &dup_tables)
                .unwrap_err()
                .contains("duplicate passive_id")
        );

        let oob_docs = BTreeMap::from([(
            "tables/PassiveJewelSlots.json".to_owned(),
            table_doc(
                "PassiveJewelSlots",
                &["Slot", "SinisterJewelSocket"],
                vec![json!({"Slot": 99, "SinisterJewelSocket": false})],
            ),
        )]);
        let oob_tables = Tables::selected_documents(&oob_docs, &SUPP_TABLES).unwrap();
        assert!(
            project_tables(&facts_tables, &oob_tables)
                .unwrap_err()
                .contains("invalid PassiveSkills FK")
        );
    }
}
