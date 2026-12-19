//! Per-class unarmed weapon base projection (`base/unarmed_data.json`).
//!
//! Derives target class entries from `facts/tables/Characters.json` (`IntegerId`,
//! `Name`, `MinDamage`, `MaxDamage`, `WeaponSpeed`) paired with the intrinsic
//! `unarmed_base_critical_strike_chance` stat in `characters/metadata/metadata.json`
//! (`Metadata/Characters/Character.ot`), then appends explicit historical import
//! fallback rows declared in `rules/policies/unarmed-data.json`.

use std::collections::BTreeSet;
use std::path::Path;

use pobr_data::catalog::UnarmedWeaponDef;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::facts::reader::{Tables, VerifiedFacts};
use crate::facts::trust::{read_regular, read_regular_under, require, strict_json};
use crate::ordinary_facts::compact_bytes;
use crate::raw_source::sha256_hex;

const TABLE: &str = "Characters";
const POLICY_SCHEMA: &str = "pobr-ordinary-unarmed-policy/v1";
const CHARACTER_OT: &str = "Metadata/Characters/Character.ot";
const UNARMED_CRIT_KEY: &str = "unarmed_base_critical_strike_chance";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyUnarmedSpec {
    class_id: u32,
    class_name: String,
    weapon_type: String,
    attack_rate: f64,
    crit_chance: f64,
    physical_min: f64,
    physical_max: f64,
}

impl LegacyUnarmedSpec {
    fn to_def(&self) -> UnarmedWeaponDef {
        UnarmedWeaponDef {
            class_id: self.class_id,
            class_name: self.class_name.clone(),
            weapon_type: self.weapon_type.clone(),
            attack_rate: self.attack_rate,
            crit_chance: self.crit_chance,
            physical_min: self.physical_min,
            physical_max: self.physical_max,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    schema: String,
    statement: String,
    #[serde(default)]
    legacy_only: Vec<LegacyUnarmedSpec>,
}

pub(crate) fn validate_policy_doc(doc: Value) -> Result<(), String> {
    let policy: Policy =
        serde_json::from_value(doc).map_err(|e| format!("unarmed-data policy: {e}"))?;
    validate_policy(&policy)
}

pub(crate) fn project(
    facts: &mut VerifiedFacts,
    metadata_doc: &Value,
    policy_path: &Path,
) -> Result<Vec<u8>, String> {
    let policy_bytes = read_regular(policy_path)?;
    let policy: Policy = serde_json::from_value(strict_json(&policy_bytes)?)
        .map_err(|e| format!("unarmed-data policy: {e}"))?;
    validate_policy(&policy)?;

    let crit_chance = extract_unarmed_crit_fraction(metadata_doc)?;

    facts.ensure_tables(&[TABLE])?;
    let tables = Tables::selected(facts, &[TABLE])?;
    let entries = project_entries(&tables, crit_chance, &policy)?;
    compact_bytes(&entries)
}

fn validate_policy(policy: &Policy) -> Result<(), String> {
    require(
        policy.schema == POLICY_SCHEMA && !policy.statement.trim().is_empty(),
        "unarmed-data policy identity mismatch",
    )?;
    let mut legacy_names = BTreeSet::new();
    for entry in &policy.legacy_only {
        require(
            !entry.class_name.trim().is_empty() && !entry.weapon_type.trim().is_empty(),
            "unarmed-data policy legacy_only requires non-empty class_name and weapon_type",
        )?;
        require(
            legacy_names.insert(entry.class_name.clone()),
            &format!(
                "unarmed-data policy duplicate legacy_only class_name {:?}",
                entry.class_name
            ),
        )?;
        require(
            entry.attack_rate.is_finite()
                && entry.attack_rate > 0.0
                && entry.crit_chance.is_finite()
                && (0.0..=1.0).contains(&entry.crit_chance)
                && entry.physical_min.is_finite()
                && entry.physical_min >= 0.0
                && entry.physical_max.is_finite()
                && entry.physical_max >= entry.physical_min,
            &format!(
                "unarmed-data policy legacy_only {:?} has invalid numeric values",
                entry.class_name
            ),
        )?;
    }
    Ok(())
}

pub(crate) fn load_verified_character_metadata(
    facts: &VerifiedFacts,
    metadata_path: &Path,
) -> Result<Value, String> {
    let dir = metadata_path.parent().ok_or_else(|| {
        format!(
            "character metadata path has no parent: {}",
            metadata_path.display()
        )
    })?;
    let file_name = metadata_path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| {
            format!(
                "invalid character metadata file name: {}",
                metadata_path.display()
            )
        })?;
    let metadata_bytes = read_regular_under(dir, file_name)?;
    let manifest_bytes = read_regular_under(dir, "manifest.json")?;
    let metadata_doc = strict_json(&metadata_bytes)?;
    let manifest_doc = strict_json(&manifest_bytes)?;

    require(
        manifest_doc["format"] == "repoe-native-metadata/v1",
        "character metadata: invalid manifest format",
    )?;
    require(
        metadata_doc["format"] == "repoe-native-metadata-archive/v1",
        "character metadata: invalid archive format",
    )?;
    let fp = &manifest_doc["files"]["metadata.json"];
    require(
        fp["bytes"] == json!(metadata_bytes.len())
            && fp["sha256"] == json!(sha256_hex(&metadata_bytes)),
        "character metadata: metadata.json fingerprint mismatch",
    )?;
    for key in ["game", "game_patch", "realm"] {
        require(
            manifest_doc["source_identity"][key] == facts.manifest["source_identity"][key],
            &format!("character metadata: source identity mismatch on {key}"),
        )?;
    }
    Ok(metadata_doc)
}

pub(crate) fn extract_plain_character_ot_i32(
    metadata_doc: &Value,
    key: &str,
) -> Result<i32, String> {
    let assignments = metadata_doc["files"][CHARACTER_OT]["assignments"]
        .as_array()
        .ok_or_else(|| format!("character metadata: missing {CHARACTER_OT} assignments"))?;
    let matches: Vec<&Value> = assignments
        .iter()
        .filter(|a| {
            a["key_raw"].as_str() == Some(key) && a["plain_stats_scope"].as_bool() == Some(true)
        })
        .collect();
    let [entry] = matches.as_slice() else {
        return Err(format!(
            "character metadata: expected exactly one plain-Stats {key} in {CHARACTER_OT}, found {}",
            matches.len()
        ));
    };
    let raw = entry["value_raw"]
        .as_str()
        .ok_or_else(|| format!("character metadata: {key} missing value_raw string"))?;
    raw.parse::<i32>()
        .map_err(|_| format!("character metadata: invalid integer {key}={raw:?}"))
}

fn extract_unarmed_crit_fraction(metadata_doc: &Value) -> Result<f64, String> {
    let basis_points = extract_plain_character_ot_i32(metadata_doc, UNARMED_CRIT_KEY)?;
    require(
        (0..=10_000).contains(&basis_points),
        &format!("unarmed-data: {UNARMED_CRIT_KEY}={basis_points} out of 0..=10000 basis points"),
    )?;
    Ok(f64::from(basis_points) / 10_000.0)
}

fn project_entries(
    tables: &Tables<'_>,
    crit_chance: f64,
    policy: &Policy,
) -> Result<Vec<UnarmedWeaponDef>, String> {
    let mut entries = Vec::with_capacity(tables.len(TABLE) + policy.legacy_only.len());
    let mut seen_names = BTreeSet::new();

    for row_idx in 0..tables.len(TABLE) {
        let row = tables.row(TABLE, row_idx)?;
        let class_id = u32_field(&row["IntegerId"], "IntegerId", row_idx)?;
        let class_name = row["Name"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| format!("unarmed-data: Characters[{row_idx}].Name must be non-empty"))?;
        require(
            seen_names.insert(class_name.to_owned()),
            &format!("unarmed-data: duplicate Characters.Name {class_name:?}"),
        )?;

        let min_damage = u32_field(&row["MinDamage"], "MinDamage", row_idx)?;
        let max_damage = u32_field(&row["MaxDamage"], "MaxDamage", row_idx)?;
        require(
            max_damage >= min_damage,
            &format!(
                "unarmed-data: Characters[{row_idx}] ({class_name}) MaxDamage {max_damage} < MinDamage {min_damage}"
            ),
        )?;
        let weapon_speed = u32_field(&row["WeaponSpeed"], "WeaponSpeed", row_idx)?;
        require(
            weapon_speed > 0,
            &format!("unarmed-data: Characters[{row_idx}] ({class_name}) WeaponSpeed must be > 0"),
        )?;

        entries.push(UnarmedWeaponDef {
            class_id,
            class_name: class_name.to_owned(),
            weapon_type: "None".to_owned(),
            attack_rate: 1000.0 / f64::from(weapon_speed),
            crit_chance,
            physical_min: f64::from(min_damage),
            physical_max: f64::from(max_damage),
        });
    }

    require(
        !entries.is_empty(),
        "unarmed-data: Characters table is empty",
    )?;

    for legacy in &policy.legacy_only {
        require(
            seen_names.insert(legacy.class_name.clone()),
            &format!(
                "unarmed-data: legacy_only class {:?} collides with target Characters table",
                legacy.class_name
            ),
        )?;
        entries.push(legacy.to_def());
    }

    Ok(entries)
}

fn u32_field(value: &Value, field: &str, row_idx: usize) -> Result<u32, String> {
    value
        .as_u64()
        .and_then(|v| u32::try_from(v).ok())
        .ok_or_else(|| format!("unarmed-data: Characters[{row_idx}].{field} must be u32"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn sample_policy() -> Policy {
        Policy {
            schema: POLICY_SCHEMA.into(),
            statement: "test policy".into(),
            legacy_only: vec![LegacyUnarmedSpec {
                class_id: 0,
                class_name: "Scion".into(),
                weapon_type: "None".into(),
                attack_rate: 1.65,
                crit_chance: 0.05,
                physical_min: 2.0,
                physical_max: 6.0,
            }],
        }
    }

    fn characters_doc(rows: Vec<Value>) -> Value {
        let len = rows.len();
        let fields = ["IntegerId", "Name", "MinDamage", "MaxDamage", "WeaponSpeed"];
        let columns: Vec<Value> = fields
            .iter()
            .enumerate()
            .map(|(i, f)| json!({"source_column": i, "physical_fields": [f], "schema": {}}))
            .collect();
        let rows: Vec<Value> = rows
            .into_iter()
            .enumerate()
            .map(|(i, values)| json!({"_row": i, "values": values}))
            .collect();
        json!({
            "table": TABLE,
            "raw_resource": format!("Data/Balance/{TABLE}.datc64"),
            "row_key": "Physical row",
            "physical_fields": fields,
            "columns": columns,
            "rows": rows,
            "validation": {"rows": len, "warnings": [], "schema_row_bytes": 1, "actual_row_bytes": 1},
        })
    }

    #[test]
    fn extracts_character_ot_crit_and_projects_characters_before_legacy_only() {
        let metadata = json!({
            "format": "repoe-native-metadata-archive/v1",
            "files": {
                CHARACTER_OT: {
                    "assignments": [
                        {"key_raw": "base_evasion_rating", "plain_stats_scope": true, "value_raw": "7"},
                        {"key_raw": UNARMED_CRIT_KEY, "plain_stats_scope": false, "value_raw": "999"},
                        {"key_raw": UNARMED_CRIT_KEY, "plain_stats_scope": true, "value_raw": "500"},
                    ]
                }
            }
        });
        let crit = extract_unarmed_crit_fraction(&metadata).unwrap();
        assert_eq!(crit, 0.05);

        let docs = BTreeMap::from([(
            "tables/Characters.json".into(),
            characters_doc(vec![
                json!({"IntegerId": 0, "Name": "Marauder", "MinDamage": 2, "MaxDamage": 8, "WeaponSpeed": 606}),
                json!({"IntegerId": 1, "Name": "Witch", "MinDamage": 2, "MaxDamage": 5, "WeaponSpeed": 606}),
            ]),
        )]);
        let tables = Tables::selected_documents(&docs, &[TABLE]).unwrap();
        let policy = sample_policy();
        validate_policy(&policy).unwrap();

        let entries = project_entries(&tables, crit, &policy).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].class_name, "Marauder");
        assert_eq!(entries[0].attack_rate, 1000.0 / 606.0);
        assert_eq!(entries[0].crit_chance, 0.05);
        assert_eq!(entries[0].physical_min, 2.0);
        assert_eq!(entries[0].physical_max, 8.0);
        assert_eq!(entries[0].weapon_type, "None");
        assert_eq!(entries[1].class_name, "Witch");
        assert_eq!(entries[1].physical_max, 5.0);
        assert_eq!(entries[2].class_name, "Scion");
        assert_eq!(entries[2].attack_rate, 1.65);

        let bytes = compact_bytes(&entries).unwrap();
        let decoded: Vec<UnarmedWeaponDef> = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(decoded, entries);
    }

    #[test]
    fn rejects_missing_or_duplicate_crit_and_colliding_legacy_class() {
        let missing_crit = json!({
            "files": { CHARACTER_OT: { "assignments": [] } }
        });
        assert!(
            extract_unarmed_crit_fraction(&missing_crit)
                .unwrap_err()
                .contains("expected exactly one")
        );

        let duplicate_crit = json!({
            "files": {
                CHARACTER_OT: {
                    "assignments": [
                        {"key_raw": UNARMED_CRIT_KEY, "plain_stats_scope": true, "value_raw": "500"},
                        {"key_raw": UNARMED_CRIT_KEY, "plain_stats_scope": true, "value_raw": "600"},
                    ]
                }
            }
        });
        assert!(
            extract_unarmed_crit_fraction(&duplicate_crit)
                .unwrap_err()
                .contains("expected exactly one")
        );

        let docs = BTreeMap::from([(
            "tables/Characters.json".into(),
            characters_doc(vec![
                json!({"IntegerId": 0, "Name": "Scion", "MinDamage": 2, "MaxDamage": 6, "WeaponSpeed": 606}),
            ]),
        )]);
        let tables = Tables::selected_documents(&docs, &[TABLE]).unwrap();
        assert!(
            project_entries(&tables, 0.05, &sample_policy())
                .unwrap_err()
                .contains("collides with target Characters table")
        );
    }

    #[test]
    fn policy_rejects_unknown_field_in_legacy_only() {
        let doc = json!({
            "schema": POLICY_SCHEMA,
            "statement": "test",
            "legacy_only": [{
                "class_id": 0,
                "class_name": "Scion",
                "weapon_type": "None",
                "attack_rate": 1.65,
                "crit_chance": 0.05,
                "physical_min": 2.0,
                "physical_max": 6.0,
                "unknown_typo": true
            }]
        });
        let err = validate_policy_doc(doc).expect_err("unknown field in legacy_only must fail");
        assert!(err.contains("unknown field"), "unexpected: {err}");
    }
}
