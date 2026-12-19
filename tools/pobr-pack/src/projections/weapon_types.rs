//! Weapon type table projection (`base/weapon_types.json`).
//!
//! Derives `one_hand` (`!WieldableClasses.TwoWeaponSlots`) and `melee`
//! (`WeaponClasses.RangeMax < ranged_min_range_max`) directly from target
//! `facts/tables/{ItemClasses,WeaponClasses,WieldableClasses}.json`, paired
//! with the evergreen keyspace/flag/label mapping policy in
//! `rules/policies/weapon-types.json`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use pobr_data::catalog::WeaponTypeDef;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::facts::reader::{Tables, VerifiedFacts};
use crate::facts::trust::{read_regular, require, strict_json};
use crate::ordinary_facts::{check_column, compact_bytes};

const POLICY_SCHEMA: &str = "pobr-weapon-types-policy/v1";
const TABLES: [&str; 3] = ["ItemClasses", "WeaponClasses", "WieldableClasses"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WeaponClassMapping {
    item_class_id: String,
    id: String,
    flag: String,
    #[serde(default)]
    label: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WieldableOnlySpec {
    item_class_id: String,
    id: String,
    flag: String,
    melee: bool,
    #[serde(default)]
    label: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyWeaponTypeSpec {
    id: String,
    one_hand: bool,
    melee: bool,
    flag: String,
    #[serde(default)]
    label: Option<String>,
}

impl LegacyWeaponTypeSpec {
    fn to_def(&self) -> WeaponTypeDef {
        WeaponTypeDef {
            id: self.id.clone(),
            one_hand: self.one_hand,
            melee: self.melee,
            flag: self.flag.clone(),
            label: self.label.clone(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    schema: String,
    statement: String,
    ranged_min_range_max: i32,
    weapon_class_mappings: Vec<WeaponClassMapping>,
    #[serde(default)]
    excluded_weapon_classes: Vec<String>,
    #[serde(default)]
    wieldable_only: Vec<WieldableOnlySpec>,
    #[serde(default)]
    legacy_only: Vec<LegacyWeaponTypeSpec>,
}

pub(crate) fn validate_policy_doc(doc: Value) -> Result<(), String> {
    let policy: Policy =
        serde_json::from_value(doc).map_err(|e| format!("weapon-types policy: {e}"))?;
    validate_policy(&policy)
}

pub(crate) fn project(facts: &mut VerifiedFacts, policy_path: &Path) -> Result<Vec<u8>, String> {
    let policy_bytes = read_regular(policy_path)?;
    let policy: Policy = serde_json::from_value(strict_json(&policy_bytes)?)
        .map_err(|e| format!("weapon-types policy: {e}"))?;
    validate_policy(&policy)?;

    facts.ensure_tables(&TABLES)?;
    validate_columns(facts)?;

    let tables = Tables::selected(facts, &TABLES)?;
    let entries = project_tables(&tables, &policy)?;
    compact_bytes(&entries)
}

fn validate_columns(facts: &VerifiedFacts) -> Result<(), String> {
    check_column(
        facts,
        "ItemClasses",
        &["Id"],
        &json!({"name": "Id", "type": "string", "array": false, "interval": false, "references": null}),
    )?;
    check_column(
        facts,
        "WeaponClasses",
        &["ItemClass"],
        &json!({"name": "ItemClass", "type": "foreignrow", "array": false, "interval": false, "references": {"table": "ItemClasses"}}),
    )?;
    check_column(
        facts,
        "WeaponClasses",
        &["RangeMax"],
        &json!({"name": "RangeMax", "type": "i32", "array": false, "interval": false, "references": null}),
    )?;
    check_column(
        facts,
        "WieldableClasses",
        &["ItemClass"],
        &json!({"name": "ItemClass", "type": "foreignrow", "array": false, "interval": false, "references": {"table": "ItemClasses"}}),
    )?;
    check_column(
        facts,
        "WieldableClasses",
        &["TwoWeaponSlots"],
        &json!({"name": "TwoWeaponSlots", "type": "bool", "array": false, "interval": false, "references": null}),
    )?;
    Ok(())
}

fn validate_policy(policy: &Policy) -> Result<(), String> {
    require(
        policy.schema == POLICY_SCHEMA && !policy.statement.trim().is_empty(),
        "weapon-types policy identity mismatch",
    )?;
    require(
        policy.ranged_min_range_max > 0,
        "weapon-types policy ranged_min_range_max must be > 0",
    )?;
    require(
        !policy.weapon_class_mappings.is_empty(),
        "weapon-types policy weapon_class_mappings must be non-empty",
    )?;

    let mut seen_ids = BTreeSet::new();
    let mut mapped_classes = BTreeSet::new();
    for m in &policy.weapon_class_mappings {
        require(
            !m.item_class_id.trim().is_empty()
                && !m.id.trim().is_empty()
                && !m.flag.trim().is_empty(),
            "weapon-types policy weapon_class_mappings requires non-empty item_class_id/id/flag",
        )?;
        require(
            seen_ids.insert(m.id.as_str()),
            &format!("weapon-types policy duplicate output id {:?}", m.id),
        )?;
        mapped_classes.insert(m.item_class_id.as_str());
    }

    let mut excluded = BTreeSet::new();
    for cls in &policy.excluded_weapon_classes {
        require(
            !cls.trim().is_empty() && excluded.insert(cls.as_str()),
            &format!("weapon-types policy empty/duplicate excluded_weapon_classes {cls:?}"),
        )?;
        require(
            !mapped_classes.contains(cls.as_str()),
            &format!("weapon-types policy {cls:?} cannot be both mapped and excluded"),
        )?;
    }

    let mut wieldable_classes = BTreeSet::new();
    for w in &policy.wieldable_only {
        require(
            !w.item_class_id.trim().is_empty()
                && !w.id.trim().is_empty()
                && !w.flag.trim().is_empty(),
            "weapon-types policy wieldable_only requires non-empty item_class_id/id/flag",
        )?;
        require(
            wieldable_classes.insert(w.item_class_id.as_str()),
            &format!(
                "weapon-types policy duplicate wieldable_only item_class_id {:?}",
                w.item_class_id
            ),
        )?;
        require(
            !mapped_classes.contains(w.item_class_id.as_str())
                && !excluded.contains(w.item_class_id.as_str()),
            &format!(
                "weapon-types policy wieldable_only {:?} overlaps WeaponClasses entries",
                w.item_class_id
            ),
        )?;
        require(
            seen_ids.insert(w.id.as_str()),
            &format!("weapon-types policy duplicate output id {:?}", w.id),
        )?;
    }

    for legacy in &policy.legacy_only {
        require(
            !legacy.id.trim().is_empty() && !legacy.flag.trim().is_empty(),
            "weapon-types policy legacy_only requires non-empty id and flag",
        )?;
        require(
            seen_ids.insert(legacy.id.as_str()),
            &format!(
                "weapon-types policy duplicate output id {:?} in legacy_only",
                legacy.id
            ),
        )?;
    }

    Ok(())
}

fn foreign_row(v: &Value, context: &str) -> Result<usize, String> {
    v.as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| format!("weapon_types: {context} must be a non-negative row index"))
}

fn project_tables(tables: &Tables<'_>, policy: &Policy) -> Result<Vec<WeaponTypeDef>, String> {
    let mut item_class_id_by_row: BTreeMap<usize, String> = BTreeMap::new();
    let mut known_item_classes: BTreeSet<String> = BTreeSet::new();
    for row_idx in 0..tables.len("ItemClasses") {
        let id = tables.row("ItemClasses", row_idx)?["Id"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| format!("weapon_types: ItemClasses[{row_idx}].Id must be non-empty"))?;
        item_class_id_by_row.insert(row_idx, id.to_owned());
        known_item_classes.insert(id.to_owned());
    }

    let mut two_weapon_slots_by_class: BTreeMap<String, bool> = BTreeMap::new();
    for row_idx in 0..tables.len("WieldableClasses") {
        let row = tables.row("WieldableClasses", row_idx)?;
        let ic_row = foreign_row(
            &row["ItemClass"],
            &format!("WieldableClasses[{row_idx}].ItemClass"),
        )?;
        let ic_id = item_class_id_by_row.get(&ic_row).ok_or_else(|| {
            format!("weapon_types: WieldableClasses[{row_idx}] invalid ItemClasses FK {ic_row}")
        })?;
        let two_slots = row["TwoWeaponSlots"].as_bool().ok_or_else(|| {
            format!("weapon_types: WieldableClasses[{row_idx}].TwoWeaponSlots must be bool")
        })?;
        require(
            two_weapon_slots_by_class
                .insert(ic_id.clone(), two_slots)
                .is_none(),
            &format!("weapon_types: duplicate WieldableClasses row for ItemClass {ic_id:?}"),
        )?;
    }

    let mut range_max_by_class: BTreeMap<String, i32> = BTreeMap::new();
    for row_idx in 0..tables.len("WeaponClasses") {
        let row = tables.row("WeaponClasses", row_idx)?;
        let ic_row = foreign_row(
            &row["ItemClass"],
            &format!("WeaponClasses[{row_idx}].ItemClass"),
        )?;
        let ic_id = item_class_id_by_row.get(&ic_row).ok_or_else(|| {
            format!("weapon_types: WeaponClasses[{row_idx}] invalid ItemClasses FK {ic_row}")
        })?;
        let range_max = row["RangeMax"]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .filter(|&n| n > 0)
            .ok_or_else(|| {
                format!("weapon_types: WeaponClasses[{row_idx}].RangeMax must be positive i32")
            })?;
        require(
            range_max_by_class
                .insert(ic_id.clone(), range_max)
                .is_none(),
            &format!("weapon_types: duplicate WeaponClasses row for ItemClass {ic_id:?}"),
        )?;
    }

    let mapped_classes: BTreeSet<&str> = policy
        .weapon_class_mappings
        .iter()
        .map(|m| m.item_class_id.as_str())
        .collect();
    let excluded_classes: BTreeSet<&str> = policy
        .excluded_weapon_classes
        .iter()
        .map(String::as_str)
        .collect();

    for ic_id in range_max_by_class.keys() {
        require(
            mapped_classes.contains(ic_id.as_str()) || excluded_classes.contains(ic_id.as_str()),
            &format!("weapon_types: unmapped WeaponClasses ItemClass {ic_id:?}"),
        )?;
    }
    for &ic_id in &excluded_classes {
        require(
            range_max_by_class.contains_key(ic_id),
            &format!(
                "weapon_types: excluded_weapon_classes entry {ic_id:?} absent from WeaponClasses"
            ),
        )?;
    }

    let mut entries = Vec::with_capacity(
        policy.weapon_class_mappings.len() + policy.wieldable_only.len() + policy.legacy_only.len(),
    );

    for m in &policy.weapon_class_mappings {
        let &range_max = range_max_by_class.get(&m.item_class_id).ok_or_else(|| {
            format!(
                "weapon_types: policy mapping {:?} absent from WeaponClasses",
                m.item_class_id
            )
        })?;
        let &two_slots = two_weapon_slots_by_class
            .get(&m.item_class_id)
            .ok_or_else(|| {
                format!(
                    "weapon_types: policy mapping {:?} absent from WieldableClasses",
                    m.item_class_id
                )
            })?;
        entries.push(WeaponTypeDef {
            id: m.id.clone(),
            one_hand: !two_slots,
            melee: range_max < policy.ranged_min_range_max,
            flag: m.flag.clone(),
            label: m.label.clone(),
        });
    }

    for w in &policy.wieldable_only {
        require(
            !range_max_by_class.contains_key(&w.item_class_id),
            &format!(
                "weapon_types: wieldable_only {:?} now exists in WeaponClasses; move to weapon_class_mappings",
                w.item_class_id
            ),
        )?;
        let &two_slots = two_weapon_slots_by_class
            .get(&w.item_class_id)
            .ok_or_else(|| {
                format!(
                    "weapon_types: wieldable_only {:?} absent from WieldableClasses",
                    w.item_class_id
                )
            })?;
        entries.push(WeaponTypeDef {
            id: w.id.clone(),
            one_hand: !two_slots,
            melee: w.melee,
            flag: w.flag.clone(),
            label: w.label.clone(),
        });
    }

    for legacy in &policy.legacy_only {
        require(
            !known_item_classes.contains(&legacy.id),
            &format!(
                "weapon_types: legacy_only {:?} now exists in ItemClasses; migrate out of legacy_only",
                legacy.id
            ),
        )?;
        entries.push(legacy.to_def());
    }

    entries.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(entries)
}

#[cfg(test)]
mod tests {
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

    fn synthetic_inputs() -> (BTreeMap<String, Value>, Policy) {
        let docs = BTreeMap::from([
            (
                "tables/ItemClasses.json".to_owned(),
                table_doc(
                    "ItemClasses",
                    &["Id"],
                    vec![
                        json!({"Id": "Bow"}),
                        json!({"Id": "Warstaff"}),
                        json!({"Id": "TrapTool"}),
                        json!({"Id": "Unarmed"}),
                        json!({"Id": "Wand"}),
                    ],
                ),
            ),
            (
                "tables/WeaponClasses.json".to_owned(),
                table_doc(
                    "WeaponClasses",
                    &["ItemClass", "RangeMax"],
                    vec![
                        json!({"ItemClass": 0, "RangeMax": 120}),
                        json!({"ItemClass": 1, "RangeMax": 14}),
                        json!({"ItemClass": 2, "RangeMax": 120}),
                    ],
                ),
            ),
            (
                "tables/WieldableClasses.json".to_owned(),
                table_doc(
                    "WieldableClasses",
                    &["ItemClass", "TwoWeaponSlots"],
                    vec![
                        json!({"ItemClass": 0, "TwoWeaponSlots": true}),
                        json!({"ItemClass": 1, "TwoWeaponSlots": true}),
                        json!({"ItemClass": 2, "TwoWeaponSlots": true}),
                        json!({"ItemClass": 3, "TwoWeaponSlots": false}),
                        json!({"ItemClass": 4, "TwoWeaponSlots": false}),
                    ],
                ),
            ),
        ]);
        let policy = Policy {
            schema: POLICY_SCHEMA.into(),
            statement: "test policy".into(),
            ranged_min_range_max: 120,
            weapon_class_mappings: vec![
                WeaponClassMapping {
                    item_class_id: "Bow".into(),
                    id: "Bow".into(),
                    flag: "Bow".into(),
                    label: None,
                },
                WeaponClassMapping {
                    item_class_id: "Warstaff".into(),
                    id: "Staff".into(),
                    flag: "Staff".into(),
                    label: Some("Quarterstaff".into()),
                },
                WeaponClassMapping {
                    item_class_id: "Warstaff".into(),
                    id: "Warstaff".into(),
                    flag: "Warstaff".into(),
                    label: None,
                },
            ],
            excluded_weapon_classes: vec!["TrapTool".into()],
            wieldable_only: vec![
                WieldableOnlySpec {
                    item_class_id: "Unarmed".into(),
                    id: "None".into(),
                    flag: "Unarmed".into(),
                    melee: true,
                    label: None,
                },
                WieldableOnlySpec {
                    item_class_id: "Wand".into(),
                    id: "Wand".into(),
                    flag: "Wand".into(),
                    melee: false,
                    label: None,
                },
            ],
            legacy_only: vec![LegacyWeaponTypeSpec {
                id: "Thrusting One Hand Sword".into(),
                one_hand: true,
                melee: true,
                flag: "Sword".into(),
                label: Some("One Hand Sword".into()),
            }],
        };
        (docs, policy)
    }

    #[test]
    fn projects_weapon_types_sorted_by_id_from_facts() {
        let (docs, policy) = synthetic_inputs();
        validate_policy(&policy).unwrap();
        let tables = Tables::selected_documents(&docs, &TABLES).unwrap();
        let entries = project_tables(&tables, &policy).unwrap();

        assert_eq!(
            entries,
            vec![
                WeaponTypeDef {
                    id: "Bow".into(),
                    one_hand: false,
                    melee: false,
                    flag: "Bow".into(),
                    label: None,
                },
                WeaponTypeDef {
                    id: "None".into(),
                    one_hand: true,
                    melee: true,
                    flag: "Unarmed".into(),
                    label: None,
                },
                WeaponTypeDef {
                    id: "Staff".into(),
                    one_hand: false,
                    melee: true,
                    flag: "Staff".into(),
                    label: Some("Quarterstaff".into()),
                },
                WeaponTypeDef {
                    id: "Thrusting One Hand Sword".into(),
                    one_hand: true,
                    melee: true,
                    flag: "Sword".into(),
                    label: Some("One Hand Sword".into()),
                },
                WeaponTypeDef {
                    id: "Wand".into(),
                    one_hand: true,
                    melee: false,
                    flag: "Wand".into(),
                    label: None,
                },
                WeaponTypeDef {
                    id: "Warstaff".into(),
                    one_hand: false,
                    melee: true,
                    flag: "Warstaff".into(),
                    label: None,
                },
            ]
        );
    }

    #[test]
    fn rejects_unmapped_weapon_class_and_colliding_legacy_entry() {
        let (docs, mut policy) = synthetic_inputs();
        let tables = Tables::selected_documents(&docs, &TABLES).unwrap();

        policy.excluded_weapon_classes.clear();
        assert!(
            project_tables(&tables, &policy)
                .unwrap_err()
                .contains("unmapped WeaponClasses ItemClass \"TrapTool\"")
        );

        let (docs, mut policy) = synthetic_inputs();
        let tables = Tables::selected_documents(&docs, &TABLES).unwrap();
        policy.legacy_only[0].id = "Wand".into();
        assert!(
            project_tables(&tables, &policy)
                .unwrap_err()
                .contains("now exists in ItemClasses")
        );
    }

    #[test]
    fn policy_rejects_unknown_field_in_legacy_only() {
        let doc = json!({
            "schema": POLICY_SCHEMA,
            "statement": "test",
            "ranged_min_range_max": 120,
            "weapon_class_mappings": [{
                "item_class_id": "Bow",
                "id": "Bow",
                "flag": "Bow"
            }],
            "legacy_only": [{
                "id": "Thrusting One Hand Sword",
                "one_hand": true,
                "melee": true,
                "flag": "Sword",
                "labels": "One Hand Sword"
            }]
        });
        let err = validate_policy_doc(doc).expect_err("unknown field in legacy_only must fail");
        assert!(err.contains("unknown field"), "unexpected: {err}");
    }
}
