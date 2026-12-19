//! Catalyst quality-tag projection (`overlay/catalysts.json`, schema `catalysts/v1`).
//!
//! Derives catalyst names, quality descriptors, and mod tags directly from target
//! `AlternateQualityTypes`, `ModEffectStats`, `BaseItemTypes`, `Tags`, and
//! `ItemClasses`, keeping only the stable quality ID -> historical PoB XML
//! Catalyst ordinal (`1..=N`) mapping in `rules/policies/catalysts.json`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use pobr_data::catalog::CatalystDef;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::facts::reader::{Tables, VerifiedFacts, selected};
use crate::facts::trust::{read_regular, require, strict_json};
use crate::ordinary_facts::compact_bytes;
use crate::raw_source::sha256_hex;

const SCHEMA: &str = "catalysts/v1";
const GENERATOR: &str = "pobr-pack catalysts";
const POLICY_SCHEMA: &str = "pobr-ordinary-catalyst-policy/v1";
const FACTS_TABLES: [&str; 3] = ["BaseItemTypes", "ItemClasses", "Tags"];
const SUPP_TABLES: [&str; 2] = ["AlternateQualityTypes", "ModEffectStats"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    schema: String,
    statement: String,
    import_ids: BTreeMap<String, u8>,
}

#[derive(Serialize)]
struct CatalystsDocument {
    _meta: Value,
    catalysts: Vec<CatalystDef>,
}

pub(crate) fn validate_policy_doc(doc: Value) -> Result<(), String> {
    let policy: Policy =
        serde_json::from_value(doc).map_err(|e| format!("catalysts policy: {e}"))?;
    validate_policy(&policy)
}

pub(crate) fn project(
    facts: &mut VerifiedFacts,
    supplement: &selected::Input,
    policy_path: &Path,
) -> Result<Vec<u8>, String> {
    let policy_bytes = read_regular(policy_path)?;
    let policy_sha256 = sha256_hex(&policy_bytes);
    let policy: Policy = serde_json::from_value(strict_json(&policy_bytes)?)
        .map_err(|e| format!("catalysts policy: {e}"))?;
    validate_policy(&policy)?;

    facts.ensure_tables(&FACTS_TABLES)?;
    validate_supplement_columns(supplement)?;

    let facts_tables = Tables::selected(facts, &FACTS_TABLES)?;
    let supp_tables = supplement.tables(&SUPP_TABLES)?;
    let catalysts = project_tables(&facts_tables, &supp_tables, &policy)?;

    let doc = CatalystsDocument {
        _meta: json!({
            "schema": SCHEMA,
            "generator": GENERATOR,
            "game": "poe2",
            "game_patch": facts.game_patch()?,
            "realm": facts.realm()?,
            "facts_manifest_sha256": sha256_hex(&facts.manifest_bytes),
            "supplement_manifest_sha256": sha256_hex(&supplement.manifest_bytes),
            "policy_sha256": policy_sha256,
        }),
        catalysts,
    };
    compact_bytes(&doc)
}

fn validate_policy(policy: &Policy) -> Result<(), String> {
    require(
        policy.schema == POLICY_SCHEMA && !policy.statement.trim().is_empty(),
        "catalysts policy identity mismatch",
    )?;
    require(
        !policy.import_ids.is_empty(),
        "catalysts policy import_ids must be non-empty",
    )?;
    let mut seen_ids = BTreeSet::new();
    for (key, &ordinal) in &policy.import_ids {
        require(
            !key.trim().is_empty(),
            "catalysts policy contains empty quality id",
        )?;
        require(
            ordinal >= 1,
            &format!("catalysts policy ordinal for {key:?} must be >= 1"),
        )?;
        require(
            seen_ids.insert(ordinal),
            &format!("catalysts policy duplicate ordinal {ordinal}"),
        )?;
    }
    let expected: BTreeSet<u8> = (1..=(policy.import_ids.len() as u8)).collect();
    require(
        seen_ids == expected,
        "catalysts policy import_ids ordinals must be contiguous 1..=N",
    )?;
    Ok(())
}

fn validate_supplement_columns(supplement: &selected::Input) -> Result<(), String> {
    for (table, field, schema) in [
        (
            "AlternateQualityTypes",
            "Id",
            json!({"type": "string", "array": false}),
        ),
        (
            "AlternateQualityTypes",
            "Description",
            json!({"type": "string", "array": false}),
        ),
        (
            "AlternateQualityTypes",
            "Item",
            json!({"type": "foreignrow", "array": false, "references": {"table": "BaseItemTypes"}}),
        ),
        (
            "AlternateQualityTypes",
            "ModEffectStat",
            json!({"type": "foreignrow", "array": false, "references": {"table": "ModEffectStats"}}),
        ),
        (
            "AlternateQualityTypes",
            "ItemClass",
            json!({"type": "foreignrow", "array": true, "references": {"table": "ItemClasses"}}),
        ),
        (
            "ModEffectStats",
            "Tags",
            json!({"type": "foreignrow", "array": true, "references": {"table": "Tags"}}),
        ),
    ] {
        supplement.column(table, field, &schema)?;
    }
    Ok(())
}

fn project_tables(
    facts_tables: &Tables<'_>,
    supp_tables: &Tables<'_>,
    policy: &Policy,
) -> Result<Vec<CatalystDef>, String> {
    let mut seen_quality_ids = BTreeSet::new();
    let mut by_ordinal: BTreeMap<u8, CatalystDef> = BTreeMap::new();
    let mut jewel_rows: Vec<(String, String, Vec<String>)> = Vec::new();

    for row_idx in 0..supp_tables.len("AlternateQualityTypes") {
        let row = supp_tables.row("AlternateQualityTypes", row_idx)?;
        let quality_id = row["Id"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or("catalysts: AlternateQualityTypes.Id must be non-empty string")?;
        require(
            seen_quality_ids.insert(quality_id.to_owned()),
            &format!("catalysts: duplicate AlternateQualityTypes.Id {quality_id:?}"),
        )?;

        let description = row["Description"]
            .as_str()
            .ok_or_else(|| format!("catalysts: {quality_id} missing Description string"))?;
        let descriptor = parse_descriptor(description, quality_id)?;

        let item_row = foreign_row(&row["Item"], quality_id, "Item")?;
        let item_name = facts_tables.row("BaseItemTypes", item_row)?["Name"]
            .as_str()
            .ok_or_else(|| format!("catalysts: {quality_id} BaseItemTypes.Name must be string"))?;
        let name = parse_catalyst_name(item_name, quality_id)?;

        let mod_effect_row = foreign_row(&row["ModEffectStat"], quality_id, "ModEffectStat")?;
        let mod_effect = supp_tables.row("ModEffectStats", mod_effect_row)?;
        let tags = resolve_tags(&mod_effect["Tags"], facts_tables, quality_id)?;

        let item_classes = resolve_item_classes(&row["ItemClass"], facts_tables, quality_id)?;

        if let Some(&ordinal) = policy.import_ids.get(quality_id) {
            require(
                item_classes.iter().any(|c| c == "Ring" || c == "Amulet"),
                &format!(
                    "catalysts: policy-mapped {quality_id:?} expected jewellery ItemClass, got {item_classes:?}"
                ),
            )?;
            by_ordinal.insert(
                ordinal,
                CatalystDef {
                    id: ordinal,
                    name: name.to_owned(),
                    descriptor: descriptor.to_owned(),
                    tags,
                },
            );
        } else if item_classes == ["Jewel"] {
            jewel_rows.push((quality_id.to_owned(), descriptor.to_owned(), tags));
        } else {
            return Err(format!(
                "catalysts: unmapped AlternateQualityTypes row {quality_id:?} (ItemClass={item_classes:?})"
            ));
        }
    }

    for (quality_id, &ordinal) in &policy.import_ids {
        require(
            by_ordinal.contains_key(&ordinal),
            &format!("catalysts: policy key {quality_id:?} absent from AlternateQualityTypes"),
        )?;
    }

    let catalysts: Vec<CatalystDef> = by_ordinal.into_values().collect();
    for (quality_id, descriptor, tags) in jewel_rows {
        let covered = catalysts
            .iter()
            .any(|c| c.descriptor == descriptor && c.tags == tags);
        require(
            covered,
            &format!(
                "catalysts: jewel-scoped {quality_id:?} ({descriptor:?}, {tags:?}) has no matching jewellery descriptor/tags"
            ),
        )?;
    }

    Ok(catalysts)
}

fn parse_descriptor<'a>(description: &'a str, quality_id: &str) -> Result<&'a str, String> {
    let inner = description
        .strip_prefix("Quality (")
        .and_then(|s| s.strip_suffix(" Modifiers)"))
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| {
            format!(
                "catalysts: {quality_id} Description {description:?} does not match 'Quality (<Descriptor> Modifiers)'"
            )
        })?;
    Ok(inner)
}

fn parse_catalyst_name<'a>(item_name: &'a str, quality_id: &str) -> Result<&'a str, String> {
    item_name
        .strip_suffix(" Catalyst")
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| {
            format!("catalysts: {quality_id} item name {item_name:?} does not end with ' Catalyst'")
        })
}

fn foreign_row(value: &Value, quality_id: &str, field: &str) -> Result<usize, String> {
    value
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .ok_or_else(|| format!("catalysts: {quality_id}.{field} must be a non-negative row index"))
}

fn resolve_tags(
    value: &Value,
    facts_tables: &Tables<'_>,
    quality_id: &str,
) -> Result<Vec<String>, String> {
    let raw_tags = value
        .as_array()
        .ok_or_else(|| format!("catalysts: {quality_id} ModEffectStats.Tags must be array"))?;
    let mut tags = Vec::with_capacity(raw_tags.len());
    let mut seen = BTreeSet::new();
    for entry in raw_tags {
        let row_idx = foreign_row(entry, quality_id, "ModEffectStats.Tags[]")?;
        let tag_id = facts_tables.row("Tags", row_idx)?["Id"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| format!("catalysts: {quality_id} Tags.Id must be non-empty string"))?;
        require(
            seen.insert(tag_id.to_owned()),
            &format!("catalysts: {quality_id} duplicate tag {tag_id:?}"),
        )?;
        tags.push(tag_id.to_owned());
    }
    require(
        !tags.is_empty(),
        &format!("catalysts: {quality_id} ModEffectStats.Tags must be non-empty"),
    )?;
    Ok(tags)
}

fn resolve_item_classes(
    value: &Value,
    facts_tables: &Tables<'_>,
    quality_id: &str,
) -> Result<Vec<String>, String> {
    let raw_classes = value
        .as_array()
        .ok_or_else(|| format!("catalysts: {quality_id}.ItemClass must be array"))?;
    let mut classes = Vec::with_capacity(raw_classes.len());
    for entry in raw_classes {
        let row_idx = foreign_row(entry, quality_id, "ItemClass[]")?;
        let id = facts_tables.row("ItemClasses", row_idx)?["Id"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                format!("catalysts: {quality_id} ItemClasses.Id must be non-empty string")
            })?;
        classes.push(id.to_owned());
    }
    require(
        !classes.is_empty(),
        &format!("catalysts: {quality_id}.ItemClass must be non-empty"),
    )?;
    Ok(classes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pobr_data::catalog::CatalystsDef;

    fn table_doc(name: &str, fields: &[&str], rows: Vec<Value>) -> Value {
        let len = rows.len();
        let rows: Vec<Value> = rows
            .into_iter()
            .enumerate()
            .map(|(i, values)| json!({"_row": i, "values": values}))
            .collect();
        let columns: Vec<Value> = fields
            .iter()
            .enumerate()
            .map(|(i, f)| json!({"source_column": i, "physical_fields": [f], "schema": {}}))
            .collect();
        json!({
            "table": name,
            "raw_resource": format!("Data/Balance/{name}.datc64"),
            "row_key": "Physical row",
            "physical_fields": fields,
            "columns": columns,
            "rows": rows,
            "validation": {"rows": len, "warnings": [], "schema_row_bytes": 1, "actual_row_bytes": 1},
        })
    }

    fn base_facts_docs() -> BTreeMap<String, Value> {
        BTreeMap::from([
            (
                "tables/BaseItemTypes.json".into(),
                table_doc(
                    "BaseItemTypes",
                    &["Name"],
                    vec![
                        json!({"Name": "Flesh Catalyst"}),
                        json!({"Name": "Carapace Catalyst"}),
                        json!({"Name": "Refined Flesh Catalyst"}),
                    ],
                ),
            ),
            (
                "tables/ItemClasses.json".into(),
                table_doc(
                    "ItemClasses",
                    &["Id"],
                    vec![
                        json!({"Id": "Ring"}),
                        json!({"Id": "Amulet"}),
                        json!({"Id": "Jewel"}),
                    ],
                ),
            ),
            (
                "tables/Tags.json".into(),
                table_doc(
                    "Tags",
                    &["Id"],
                    vec![json!({"Id": "life"}), json!({"Id": "defences"})],
                ),
            ),
        ])
    }

    fn sample_policy() -> Policy {
        Policy {
            schema: POLICY_SCHEMA.into(),
            statement: "test policy".into(),
            import_ids: BTreeMap::from([
                ("JewelleryQualityLife".into(), 1),
                ("JewelleryQualityDefence".into(), 2),
            ]),
        }
    }

    #[test]
    fn projects_jewellery_catalysts_and_validates_refined_jewel_rows() {
        let facts_docs = base_facts_docs();
        let supp_docs = BTreeMap::from([
            (
                "tables/ModEffectStats.json".into(),
                table_doc(
                    "ModEffectStats",
                    &["Tags"],
                    vec![json!({"Tags": [0]}), json!({"Tags": [1]})],
                ),
            ),
            (
                "tables/AlternateQualityTypes.json".into(),
                table_doc(
                    "AlternateQualityTypes",
                    &["Id", "Description", "Item", "ModEffectStat", "ItemClass"],
                    vec![
                        json!({
                            "Id": "JewelleryQualityDefence",
                            "Description": "Quality (Defence Modifiers)",
                            "Item": 1,
                            "ModEffectStat": 1,
                            "ItemClass": [0, 1],
                        }),
                        json!({
                            "Id": "JewelleryQualityLife",
                            "Description": "Quality (Life Modifiers)",
                            "Item": 0,
                            "ModEffectStat": 0,
                            "ItemClass": [0, 1],
                        }),
                        json!({
                            "Id": "CurrencyJewelQualityLife",
                            "Description": "Quality (Life Modifiers)",
                            "Item": 2,
                            "ModEffectStat": 0,
                            "ItemClass": [2],
                        }),
                    ],
                ),
            ),
        ]);

        let facts_tables = Tables::selected_documents(&facts_docs, &FACTS_TABLES).unwrap();
        let supp_tables = Tables::selected_documents(&supp_docs, &SUPP_TABLES).unwrap();
        let policy = sample_policy();
        validate_policy(&policy).unwrap();

        let catalysts = project_tables(&facts_tables, &supp_tables, &policy).unwrap();
        let bytes = compact_bytes(&CatalystsDocument {
            _meta: json!({"schema": SCHEMA}),
            catalysts: catalysts.clone(),
        })
        .unwrap();
        let decoded: CatalystsDef = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            decoded.catalysts,
            vec![
                CatalystDef {
                    id: 1,
                    name: "Flesh".into(),
                    descriptor: "Life".into(),
                    tags: vec!["life".into()],
                },
                CatalystDef {
                    id: 2,
                    name: "Carapace".into(),
                    descriptor: "Defence".into(),
                    tags: vec!["defences".into()],
                },
            ]
        );
    }

    #[test]
    fn rejects_unmapped_jewellery_row_and_uncovered_jewel_row() {
        let facts_docs = base_facts_docs();
        let facts_tables = Tables::selected_documents(&facts_docs, &FACTS_TABLES).unwrap();
        let policy = Policy {
            schema: POLICY_SCHEMA.into(),
            statement: "test policy".into(),
            import_ids: BTreeMap::from([("JewelleryQualityLife".into(), 1)]),
        };

        // Unmapped Ring/Amulet row must fail.
        let unmapped_supp = BTreeMap::from([
            (
                "tables/ModEffectStats.json".into(),
                table_doc(
                    "ModEffectStats",
                    &["Tags"],
                    vec![json!({"Tags": [0]}), json!({"Tags": [1]})],
                ),
            ),
            (
                "tables/AlternateQualityTypes.json".into(),
                table_doc(
                    "AlternateQualityTypes",
                    &["Id", "Description", "Item", "ModEffectStat", "ItemClass"],
                    vec![
                        json!({
                            "Id": "JewelleryQualityLife",
                            "Description": "Quality (Life Modifiers)",
                            "Item": 0,
                            "ModEffectStat": 0,
                            "ItemClass": [0, 1],
                        }),
                        json!({
                            "Id": "JewelleryQualityDefence",
                            "Description": "Quality (Defence Modifiers)",
                            "Item": 1,
                            "ModEffectStat": 1,
                            "ItemClass": [0, 1],
                        }),
                    ],
                ),
            ),
        ]);
        let supp_tables = Tables::selected_documents(&unmapped_supp, &SUPP_TABLES).unwrap();
        assert!(
            project_tables(&facts_tables, &supp_tables, &policy)
                .unwrap_err()
                .contains("unmapped AlternateQualityTypes row")
        );

        // Jewel row whose descriptor/tags are not covered by jewellery rows must fail.
        let uncovered_jewel = BTreeMap::from([
            (
                "tables/ModEffectStats.json".into(),
                table_doc(
                    "ModEffectStats",
                    &["Tags"],
                    vec![json!({"Tags": [0]}), json!({"Tags": [1]})],
                ),
            ),
            (
                "tables/AlternateQualityTypes.json".into(),
                table_doc(
                    "AlternateQualityTypes",
                    &["Id", "Description", "Item", "ModEffectStat", "ItemClass"],
                    vec![
                        json!({
                            "Id": "JewelleryQualityLife",
                            "Description": "Quality (Life Modifiers)",
                            "Item": 0,
                            "ModEffectStat": 0,
                            "ItemClass": [0, 1],
                        }),
                        json!({
                            "Id": "CurrencyJewelQualityDefences",
                            "Description": "Quality (Defence Modifiers)",
                            "Item": 1,
                            "ModEffectStat": 1,
                            "ItemClass": [2],
                        }),
                    ],
                ),
            ),
        ]);
        let supp_tables = Tables::selected_documents(&uncovered_jewel, &SUPP_TABLES).unwrap();
        assert!(
            project_tables(&facts_tables, &supp_tables, &policy)
                .unwrap_err()
                .contains("no matching jewellery descriptor/tags")
        );
    }

    #[test]
    fn rejects_non_contiguous_policy_ordinals() {
        let policy = Policy {
            schema: POLICY_SCHEMA.into(),
            statement: "test policy".into(),
            import_ids: BTreeMap::from([
                ("JewelleryQualityLife".into(), 1),
                ("JewelleryQualityDefence".into(), 3),
            ]),
        };
        assert!(validate_policy(&policy).unwrap_err().contains("contiguous"));
    }
}
