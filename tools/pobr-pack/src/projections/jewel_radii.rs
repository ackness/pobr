//! Radius-jewel ring-band projection (`base/jewel_radii.json`).
//!
//! Derives `distance_multiplier` from `facts/tables/GameConstants.json`
//! (`PassiveTreeJewelDistanceMultiplier`) and all circular/ring radii directly
//! from `passive-tree/supplement`'s `PassiveJewelRadii` table, pairing them
//! with the evergreen display-colour and band-selection policy in
//! `rules/policies/jewel-radii.json`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use pobr_data::catalog::jewel_radii::{JewelRadiiDef, JewelRadiusBandDef};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::facts::reader::{Tables, VerifiedFacts, selected};
use crate::facts::trust::{read_regular, require, strict_json};
use crate::ordinary_facts::compact_bytes;

const POLICY_SCHEMA: &str = "pobr-jewel-radii-policy/v1";
const FACTS_TABLES: [&str; 1] = ["GameConstants"];
const SUPP_TABLES: [&str; 1] = ["PassiveJewelRadii"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NamedBandSpec {
    radius_id: String,
    label: String,
    colour: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RingBandSpec {
    radius_id: String,
    colour: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    schema: String,
    statement: String,
    distance_multiplier_constant_id: String,
    tree_version: String,
    named_bands: Vec<NamedBandSpec>,
    ring_label: String,
    ring_bands: Vec<RingBandSpec>,
}

struct RadiusRow {
    radius: u32,
    ring_inner: u32,
    ring_outer: u32,
}

pub(crate) fn validate_policy_doc(doc: Value) -> Result<(), String> {
    let policy: Policy =
        serde_json::from_value(doc).map_err(|e| format!("jewel-radii policy: {e}"))?;
    validate_policy(&policy)
}

pub(crate) fn project(
    facts: &mut VerifiedFacts,
    supplement: &selected::Input,
    policy_path: &Path,
) -> Result<Vec<u8>, String> {
    let policy_bytes = read_regular(policy_path)?;
    let policy: Policy = serde_json::from_value(strict_json(&policy_bytes)?)
        .map_err(|e| format!("jewel-radii policy: {e}"))?;
    validate_policy(&policy)?;

    facts.ensure_tables(&FACTS_TABLES)?;
    validate_supplement_columns(supplement)?;

    let facts_tables = Tables::selected(facts, &FACTS_TABLES)?;
    let supp_tables = supplement.tables(&SUPP_TABLES)?;
    let radii = project_tables(&facts_tables, &supp_tables, &policy)?;
    compact_bytes(&radii)
}

fn validate_colour(colour: &str, context: &str) -> Result<(), String> {
    let valid = colour
        .strip_prefix("^x")
        .is_some_and(|hex| hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()));
    require(
        valid,
        &format!("jewel-radii policy: {context} has invalid ^xRRGGBB colour {colour:?}"),
    )
}

fn validate_policy(policy: &Policy) -> Result<(), String> {
    require(
        policy.schema == POLICY_SCHEMA && !policy.statement.trim().is_empty(),
        "jewel-radii policy identity mismatch",
    )?;
    require(
        !policy.distance_multiplier_constant_id.trim().is_empty()
            && !policy.tree_version.trim().is_empty()
            && !policy.ring_label.trim().is_empty(),
        "jewel-radii policy missing constant id, tree_version, or ring_label",
    )?;
    require(
        !policy.named_bands.is_empty() && !policy.ring_bands.is_empty(),
        "jewel-radii policy named_bands and ring_bands must be non-empty",
    )?;

    let mut named_ids = BTreeSet::new();
    let mut named_labels = BTreeSet::new();
    for band in &policy.named_bands {
        require(
            !band.radius_id.trim().is_empty() && !band.label.trim().is_empty(),
            "jewel-radii policy named_bands requires non-empty radius_id and label",
        )?;
        require(
            named_ids.insert(band.radius_id.as_str()),
            &format!(
                "jewel-radii policy duplicate named band radius_id {:?}",
                band.radius_id
            ),
        )?;
        require(
            named_labels.insert(band.label.as_str()),
            &format!(
                "jewel-radii policy duplicate named band label {:?}",
                band.label
            ),
        )?;
        validate_colour(&band.colour, &format!("named band {:?}", band.label))?;
    }

    let mut ring_ids = BTreeSet::new();
    for band in &policy.ring_bands {
        require(
            !band.radius_id.trim().is_empty(),
            "jewel-radii policy ring_bands requires non-empty radius_id",
        )?;
        require(
            ring_ids.insert(band.radius_id.as_str()),
            &format!(
                "jewel-radii policy duplicate ring band radius_id {:?}",
                band.radius_id
            ),
        )?;
        validate_colour(&band.colour, &format!("ring band {:?}", band.radius_id))?;
    }

    Ok(())
}

fn validate_supplement_columns(supplement: &selected::Input) -> Result<(), String> {
    for (field, schema) in [
        ("ID", json!({"type": "string", "array": false})),
        ("Radius", json!({"type": "i32", "array": false})),
        ("RingInnerRadius", json!({"type": "i32", "array": false})),
        ("RingOuterRadius", json!({"type": "i32", "array": false})),
    ] {
        supplement.column("PassiveJewelRadii", field, &schema)?;
    }
    Ok(())
}

fn positive_u32(v: &Value, context: &str) -> Result<u32, String> {
    let n = v
        .as_i64()
        .and_then(|x| u32::try_from(x).ok())
        .filter(|&x| x > 0)
        .ok_or_else(|| format!("jewel_radii: {context} must be a positive integer"))?;
    Ok(n)
}

fn resolve_distance_multiplier(
    facts_tables: &Tables<'_>,
    constant_id: &str,
) -> Result<f64, String> {
    let mut found = None;
    for row_idx in 0..facts_tables.len("GameConstants") {
        let row = facts_tables.row("GameConstants", row_idx)?;
        if row["Id"].as_str() == Some(constant_id) {
            require(
                found.is_none(),
                &format!("jewel_radii: duplicate GameConstants Id {constant_id:?}"),
            )?;
            let value = row["Value"]
                .as_i64()
                .and_then(|v| i32::try_from(v).ok())
                .ok_or_else(|| format!("jewel_radii: {constant_id}.Value must be i32"))?;
            let divisor = row["Divisor"]
                .as_i64()
                .and_then(|v| i32::try_from(v).ok())
                .filter(|&d| d != 0)
                .ok_or_else(|| format!("jewel_radii: {constant_id}.Divisor must be nonzero i32"))?;
            let multiplier = f64::from(value) / f64::from(divisor);
            require(
                multiplier.is_finite() && multiplier > 0.0,
                &format!("jewel_radii: {constant_id} normalized multiplier must be finite > 0"),
            )?;
            found = Some(multiplier);
        }
    }
    found.ok_or_else(|| format!("jewel_radii: missing GameConstants Id {constant_id:?}"))
}

fn project_tables(
    facts_tables: &Tables<'_>,
    supp_tables: &Tables<'_>,
    policy: &Policy,
) -> Result<JewelRadiiDef, String> {
    let distance_multiplier =
        resolve_distance_multiplier(facts_tables, &policy.distance_multiplier_constant_id)?;

    let mut by_id: BTreeMap<String, RadiusRow> = BTreeMap::new();
    for row_idx in 0..supp_tables.len("PassiveJewelRadii") {
        let row = supp_tables.row("PassiveJewelRadii", row_idx)?;
        let id = row["ID"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                format!("jewel_radii: PassiveJewelRadii[{row_idx}].ID must be non-empty string")
            })?;
        let radius = positive_u32(&row["Radius"], &format!("{id}.Radius"))?;
        let ring_inner = positive_u32(&row["RingInnerRadius"], &format!("{id}.RingInnerRadius"))?;
        let ring_outer = positive_u32(&row["RingOuterRadius"], &format!("{id}.RingOuterRadius"))?;
        require(
            ring_outer > ring_inner,
            &format!(
                "jewel_radii: {id} RingOuterRadius ({ring_outer}) must exceed RingInnerRadius ({ring_inner})"
            ),
        )?;
        require(
            by_id
                .insert(
                    id.to_owned(),
                    RadiusRow {
                        radius,
                        ring_inner,
                        ring_outer,
                    },
                )
                .is_none(),
            &format!("jewel_radii: duplicate PassiveJewelRadii.ID {id:?}"),
        )?;
    }

    let policy_ring_ids: BTreeSet<&str> = policy
        .ring_bands
        .iter()
        .map(|b| b.radius_id.as_str())
        .collect();
    for id in by_id.keys() {
        require(
            policy_ring_ids.contains(id.as_str()),
            &format!("jewel_radii: PassiveJewelRadii.ID {id:?} missing from policy ring_bands"),
        )?;
    }

    let mut bands = Vec::with_capacity(policy.named_bands.len() + policy.ring_bands.len());
    for spec in &policy.named_bands {
        let row = by_id.get(&spec.radius_id).ok_or_else(|| {
            format!(
                "jewel_radii: policy named band {:?} absent from PassiveJewelRadii",
                spec.radius_id
            )
        })?;
        bands.push(JewelRadiusBandDef {
            label: spec.label.clone(),
            inner: 0,
            outer: row.radius,
            colour: spec.colour.clone(),
        });
    }
    for spec in &policy.ring_bands {
        let row = by_id.get(&spec.radius_id).ok_or_else(|| {
            format!(
                "jewel_radii: policy ring band {:?} absent from PassiveJewelRadii",
                spec.radius_id
            )
        })?;
        bands.push(JewelRadiusBandDef {
            label: policy.ring_label.clone(),
            inner: row.ring_inner,
            outer: row.ring_outer,
            colour: spec.colour.clone(),
        });
    }

    Ok(JewelRadiiDef {
        distance_multiplier,
        tree_versions: BTreeMap::from([(policy.tree_version.clone(), bands)]),
    })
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

    fn sample_policy() -> Policy {
        Policy {
            schema: POLICY_SCHEMA.into(),
            statement: "test policy".into(),
            distance_multiplier_constant_id: "PassiveTreeJewelDistanceMultiplier".into(),
            tree_version: "0_1".into(),
            named_bands: vec![
                NamedBandSpec {
                    radius_id: "Small".into(),
                    label: "Small".into(),
                    colour: "^xBB6600".into(),
                },
                NamedBandSpec {
                    radius_id: "Large".into(),
                    label: "Large".into(),
                    colour: "^x2222CC".into(),
                },
            ],
            ring_label: "Variable".into(),
            ring_bands: vec![
                RingBandSpec {
                    radius_id: "Small".into(),
                    colour: "^x66FFCC".into(),
                },
                RingBandSpec {
                    radius_id: "Large".into(),
                    colour: "^xFFCC00".into(),
                },
            ],
        }
    }

    #[test]
    fn projects_multiplier_named_circles_and_rings_from_facts() {
        let facts_docs = BTreeMap::from([(
            "tables/GameConstants.json".to_owned(),
            table_doc(
                "GameConstants",
                &["Id", "Value", "Divisor"],
                vec![
                    json!({"Id": "PassiveTreeJewelDistanceMultiplier", "Value": 84, "Divisor": 100}),
                ],
            ),
        )]);
        let supp_docs = BTreeMap::from([(
            "tables/PassiveJewelRadii.json".to_owned(),
            table_doc(
                "PassiveJewelRadii",
                &["ID", "Radius", "RingInnerRadius", "RingOuterRadius"],
                vec![
                    json!({"ID": "Small", "Radius": 1000, "RingInnerRadius": 800, "RingOuterRadius": 1100}),
                    json!({"ID": "Large", "Radius": 1300, "RingInnerRadius": 1400, "RingOuterRadius": 1700}),
                ],
            ),
        )]);

        let facts_tables = Tables::selected_documents(&facts_docs, &FACTS_TABLES).unwrap();
        let supp_tables = Tables::selected_documents(&supp_docs, &SUPP_TABLES).unwrap();
        let policy = sample_policy();
        validate_policy(&policy).unwrap();
        let out = project_tables(&facts_tables, &supp_tables, &policy).unwrap();

        assert_eq!(out.distance_multiplier, 0.84);
        assert_eq!(
            out.tree_versions["0_1"],
            vec![
                JewelRadiusBandDef {
                    label: "Small".into(),
                    inner: 0,
                    outer: 1000,
                    colour: "^xBB6600".into(),
                },
                JewelRadiusBandDef {
                    label: "Large".into(),
                    inner: 0,
                    outer: 1300,
                    colour: "^x2222CC".into(),
                },
                JewelRadiusBandDef {
                    label: "Variable".into(),
                    inner: 800,
                    outer: 1100,
                    colour: "^x66FFCC".into(),
                },
                JewelRadiusBandDef {
                    label: "Variable".into(),
                    inner: 1400,
                    outer: 1700,
                    colour: "^xFFCC00".into(),
                },
            ]
        );
    }

    #[test]
    fn rejects_unmapped_game_radius_row_and_missing_constant() {
        let facts_docs = BTreeMap::from([(
            "tables/GameConstants.json".to_owned(),
            table_doc(
                "GameConstants",
                &["Id", "Value", "Divisor"],
                vec![
                    json!({"Id": "PassiveTreeJewelDistanceMultiplier", "Value": 84, "Divisor": 100}),
                ],
            ),
        )]);
        let extra_row_docs = BTreeMap::from([(
            "tables/PassiveJewelRadii.json".to_owned(),
            table_doc(
                "PassiveJewelRadii",
                &["ID", "Radius", "RingInnerRadius", "RingOuterRadius"],
                vec![
                    json!({"ID": "Small", "Radius": 1000, "RingInnerRadius": 800, "RingOuterRadius": 1100}),
                    json!({"ID": "Large", "Radius": 1300, "RingInnerRadius": 1400, "RingOuterRadius": 1700}),
                    json!({"ID": "Colossal", "Radius": 3000, "RingInnerRadius": 2200, "RingOuterRadius": 2600}),
                ],
            ),
        )]);

        let facts_tables = Tables::selected_documents(&facts_docs, &FACTS_TABLES).unwrap();
        let extra_tables = Tables::selected_documents(&extra_row_docs, &SUPP_TABLES).unwrap();
        let policy = sample_policy();
        assert!(
            project_tables(&facts_tables, &extra_tables, &policy)
                .unwrap_err()
                .contains("Colossal")
        );

        let empty_gc = BTreeMap::from([(
            "tables/GameConstants.json".to_owned(),
            table_doc(
                "GameConstants",
                &["Id", "Value", "Divisor"],
                vec![json!({"Id": "UnrelatedConstant", "Value": 1, "Divisor": 1})],
            ),
        )]);
        let empty_tables = Tables::selected_documents(&empty_gc, &FACTS_TABLES).unwrap();
        assert!(
            project_tables(&empty_tables, &extra_tables, &policy)
                .unwrap_err()
                .contains("missing GameConstants Id")
        );
    }
}
