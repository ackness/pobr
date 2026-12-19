//! Runtime numeric constants (`base/game_constants.json` and
//! `base/character_constants.json`) assembled directly from target
//! `facts/tables/GameConstants.json` and `Metadata/Characters/Character.ot`
//! plain-Stats bindings layered over PoBR-owned defaults in
//! `rules/policies/runtime-constants.json` (no `compat_seed` dependency).

mod policy;

use crate::facts::reader::{Tables, VerifiedFacts};
use crate::facts::trust::{read_regular, require, strict_json};
use crate::projections::unarmed_data::extract_plain_character_ot_i32;
use pobr_data::catalog::character_constants::CharacterConstantsDef;
use pobr_data::catalog::game_constants::GameConstantsDef;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(super) const TABLES: [&str; 1] = ["GameConstants"];
const TABLE: &str = TABLES[0];

pub(super) struct Converted {
    pub base: BTreeMap<String, Vec<u8>>,
}

pub(super) fn validate_policy_doc(doc: Value) -> Result<(), String> {
    let p: policy::Policy =
        serde_json::from_value(doc).map_err(|e| format!("runtime-constants policy: {e}"))?;
    p.validate()?;
    let expected_shapes: BTreeMap<&str, BTreeSet<String>> = policy::FILES
        .into_iter()
        .map(|file| Ok((file, expected_dto_fields(file)?)))
        .collect::<Result<_, String>>()?;
    let mut populated_by_file: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for (file, default_doc) in &p.defaults {
        let default_leaves = collect_numeric_leaves(default_doc)?;
        for ptr in &default_leaves {
            require(
                expected_shapes[file.as_str()].contains(ptr),
                &format!("runtime-constants policy defaults has unknown DTO leaf {file}{ptr}"),
            )?;
        }
        populated_by_file.insert(file.as_str(), default_leaves);
    }
    for (file, ptr) in p
        .bindings
        .iter()
        .map(|b| (b.file.as_str(), b.target_pointer.as_str()))
        .chain(
            p.character_ot_bindings
                .iter()
                .map(|b| (b.file.as_str(), b.target_pointer.as_str())),
        )
    {
        require(
            expected_shapes[file].contains(ptr),
            &format!("runtime-constants: unknown/non-numeric DTO field {file}{ptr}"),
        )?;
        require(
            populated_by_file
                .get_mut(file)
                .ok_or("missing selected document")?
                .insert(ptr.to_owned()),
            &format!(
                "runtime-constants: {file}{ptr} cannot be declared in both defaults and bindings"
            ),
        )?;
    }
    for file in policy::FILES {
        let populated = &populated_by_file[file];
        let expected = &expected_shapes[file];
        require(
            populated == expected,
            &format!(
                "runtime-constants: {file} field coverage mismatch (missing={:?}, extra={:?})",
                expected.difference(populated).collect::<Vec<_>>(),
                populated.difference(expected).collect::<Vec<_>>(),
            ),
        )?;
    }
    Ok(())
}

pub(super) fn convert(
    input: &VerifiedFacts,
    metadata_doc: &Value,
    policy_path: &Path,
) -> Result<Converted, String> {
    let policy_bytes = read_regular(policy_path)?;
    let p: policy::Policy = serde_json::from_value(strict_json(&policy_bytes)?)
        .map_err(|e| format!("runtime-constants policy: {e}"))?;
    p.validate()?;

    for (field, kind) in [("Id", "string"), ("Value", "i32"), ("Divisor", "i32")] {
        super::convert::column(
            input,
            TABLE,
            &[field],
            &json!({"name": field, "type": kind, "array": false, "interval": false, "references": null}),
        )?;
    }

    let tables = Tables::selected(input, &TABLES)?;
    let base = assemble_documents(&tables, metadata_doc, &p)?;
    Ok(Converted { base })
}

fn assemble_documents(
    tables: &Tables<'_>,
    metadata_doc: &Value,
    p: &policy::Policy,
) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let ids: BTreeMap<String, usize> = (0..tables.len(TABLE))
        .map(|row| {
            let id = tables.row(TABLE, row)?["Id"]
                .as_str()
                .ok_or("invalid GameConstants Id")?
                .to_owned();
            Ok((id, row))
        })
        .collect::<Result<_, String>>()?;

    let mut documents = p.defaults.clone();
    let expected_shapes: BTreeMap<&str, BTreeSet<String>> = policy::FILES
        .into_iter()
        .map(|file| Ok((file, expected_dto_fields(file)?)))
        .collect::<Result<_, String>>()?;

    for (file, doc) in &documents {
        let default_leaves = collect_numeric_leaves(doc)?;
        for ptr in &default_leaves {
            require(
                expected_shapes[file.as_str()].contains(ptr),
                &format!("runtime-constants policy defaults has unknown DTO leaf {file}{ptr}"),
            )?;
        }
    }

    for binding in &p.bindings {
        require(
            expected_shapes[binding.file.as_str()].contains(&binding.target_pointer),
            &format!(
                "runtime-constants: unknown/non-numeric DTO field {}{}",
                binding.file, binding.target_pointer
            ),
        )?;
        let &row = ids
            .get(&binding.source_id)
            .ok_or_else(|| format!("missing GameConstants Id {:?}", binding.source_id))?;
        let raw = tables.row(TABLE, row)?;
        let raw_value = integer(&raw["Value"], "Value")?;
        let divisor = integer(&raw["Divisor"], "Divisor")?;
        let value = normalize(raw_value, divisor, &binding.additional_divisors)?;
        insert_bound_leaf(
            documents
                .get_mut(&binding.file)
                .ok_or("missing selected document")?,
            &binding.file,
            &binding.target_pointer,
            value,
        )?;
    }

    for binding in &p.character_ot_bindings {
        require(
            expected_shapes[binding.file.as_str()].contains(&binding.target_pointer),
            &format!(
                "runtime-constants: unknown/non-numeric DTO field {}{}",
                binding.file, binding.target_pointer
            ),
        )?;
        let raw_value = extract_plain_character_ot_i32(metadata_doc, &binding.source_key)?;
        let value = normalize(raw_value, 1, &binding.additional_divisors)?;
        insert_bound_leaf(
            documents
                .get_mut(&binding.file)
                .ok_or("missing selected document")?,
            &binding.file,
            &binding.target_pointer,
            value,
        )?;
    }

    let mut base = BTreeMap::new();
    for file in policy::FILES {
        let document = &documents[file];
        let populated = collect_numeric_leaves(document)?;
        let expected = &expected_shapes[file];
        require(
            populated == *expected,
            &format!(
                "runtime-constants: {file} field coverage mismatch (missing={:?}, extra={:?})",
                expected.difference(&populated).collect::<Vec<_>>(),
                populated.difference(expected).collect::<Vec<_>>(),
            ),
        )?;
        validate_dto(file, document)?;
        base.insert(file.to_owned(), super::compact_bytes(document)?);
    }

    Ok(base)
}

fn insert_bound_leaf(
    document: &mut Value,
    file: &str,
    pointer: &str,
    value: f64,
) -> Result<(), String> {
    let (parent, leaf) = leaf_parent(document, pointer)?;
    require(
        !parent.contains_key(&leaf),
        &format!(
            "runtime-constants: {file}{pointer} cannot be declared in both defaults and bindings"
        ),
    )?;
    parent.insert(leaf, json!(value));
    Ok(())
}

fn expected_dto_fields(file: &str) -> Result<BTreeSet<String>, String> {
    let shape = match file {
        "game_constants.json" => serde_json::to_value(GameConstantsDef::default()),
        "character_constants.json" => serde_json::to_value(CharacterConstantsDef::default()),
        _ => return Err(format!("unknown runtime-constants DTO file {file:?}")),
    }
    .map_err(|e| format!("{file} DTO shape: {e}"))?;
    collect_numeric_leaves(&shape)
}

fn validate_dto(file: &str, raw: &Value) -> Result<(), String> {
    match file {
        "game_constants.json" => {
            serde_json::from_value::<GameConstantsDef>(raw.clone())
                .map_err(|e| format!("{file} DTO: {e}"))?;
        }
        "character_constants.json" => {
            serde_json::from_value::<CharacterConstantsDef>(raw.clone())
                .map_err(|e| format!("{file} DTO: {e}"))?;
        }
        _ => return Err(format!("unknown runtime-constants DTO file {file:?}")),
    }
    Ok(())
}

fn collect_numeric_leaves(raw: &Value) -> Result<BTreeSet<String>, String> {
    fn visit(value: &Value, path: &str, out: &mut BTreeSet<String>) -> Result<(), String> {
        if let Some(n) = value.as_f64() {
            require(
                n.is_finite(),
                &format!("runtime-constants: non-finite number at {path}"),
            )?;
            out.insert(path.to_owned());
        } else if let Some(object) = value.as_object() {
            require(
                !object.is_empty(),
                &format!("runtime-constants: empty object at {path}"),
            )?;
            for (key, v) in object {
                visit(
                    v,
                    &format!("{path}/{}", key.replace('~', "~0").replace('/', "~1")),
                    out,
                )?;
            }
        } else {
            return Err(format!(
                "runtime-constants: unexpected non-numeric/non-object value at {path}"
            ));
        }
        Ok(())
    }
    let mut out = BTreeSet::new();
    visit(raw, "", &mut out)?;
    Ok(out)
}

fn leaf_parent<'a>(
    document: &'a mut Value,
    pointer: &str,
) -> Result<(&'a mut serde_json::Map<String, Value>, String), String> {
    let (parent, leaf) = pointer
        .rsplit_once('/')
        .ok_or("invalid numeric leaf pointer")?;
    let key = leaf.replace("~1", "/").replace("~0", "~");
    let object = document
        .pointer_mut(parent)
        .and_then(Value::as_object_mut)
        .ok_or("numeric destination requires an existing object parent")?;
    Ok((object, key))
}

fn integer(v: &Value, field: &str) -> Result<i32, String> {
    v.as_i64()
        .and_then(|v| i32::try_from(v).ok())
        .ok_or_else(|| format!("GameConstants.{field}: exact i32 required"))
}

fn normalize(value: i32, divisor: i32, additional: &[f64]) -> Result<f64, String> {
    if divisor == 0 {
        return Err("GameConstants.Divisor must be nonzero for a consumed binding".into());
    }
    let mut out = f64::from(value) / f64::from(divisor);
    for &div in additional {
        if !div.is_finite() || div == 0.0 {
            return Err("additional divisor must be finite and nonzero".into());
        }
        out /= div;
        if !out.is_finite() {
            return Err("nonfinite normalized constant".into());
        }
    }
    if !out.is_finite() {
        return Err("nonfinite normalized constant".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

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

    fn repo_policy() -> policy::Policy {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../rules/policies/runtime-constants.json");
        let raw = read_regular(&path).expect("read runtime-constants policy");
        let p: policy::Policy =
            serde_json::from_value(strict_json(&raw).unwrap()).expect("parse policy");
        p.validate().expect("validate policy");
        p
    }

    fn synthetic_inputs(p: &policy::Policy) -> (BTreeMap<String, Value>, Value) {
        let mut seen = BTreeSet::new();
        let mut gc_rows = Vec::new();
        for b in &p.bindings {
            if seen.insert(b.source_id.as_str()) {
                gc_rows.push(json!({"Id": b.source_id, "Value": 120, "Divisor": 2}));
            }
        }
        let facts_docs = BTreeMap::from([(
            "tables/GameConstants.json".to_owned(),
            table_doc("GameConstants", &["Id", "Value", "Divisor"], gc_rows),
        )]);
        let assignments: Vec<Value> = p
            .character_ot_bindings
            .iter()
            .map(|b| {
                json!({
                    "key_raw": b.source_key,
                    "value_raw": "50",
                    "plain_stats_scope": true,
                })
            })
            .collect();
        let metadata_doc = json!({
            "files": {
                "Metadata/Characters/Character.ot": {
                    "assignments": assignments,
                }
            }
        });
        (facts_docs, metadata_doc)
    }

    #[test]
    fn repo_policy_covers_every_dto_leaf_without_compat_seed() {
        let p = repo_policy();
        let (facts_docs, metadata_doc) = synthetic_inputs(&p);
        let tables = Tables::selected_documents(&facts_docs, &TABLES).unwrap();
        let out = assemble_documents(&tables, &metadata_doc, &p).unwrap();

        let game: GameConstantsDef = serde_json::from_slice(&out["game_constants.json"]).unwrap();
        let chars: CharacterConstantsDef =
            serde_json::from_slice(&out["character_constants.json"]).unwrap();
        // GameConstants binding with Value=120, Divisor=2 -> 60.0; additional_divisors=[100] -> 0.6.
        assert_eq!(game.game.base_maximum_rage, 60.0);
        assert_eq!(game.game.shock_default_effect, 0.6);
        assert_eq!(chars.ward_regeneration_per_minute_pct, 60.0);
        // Character.ot binding with value_raw="50"; additional_divisors=[1000] -> 0.05.
        assert_eq!(game.character.base_maximum_all_resistances_pct, 50.0);
        assert_eq!(game.game.stun_base_duration_seconds, 0.05);
        assert_eq!(chars.life_per_level, 50.0);
    }

    #[test]
    fn rejects_overlap_between_defaults_and_bindings_or_missing_source() {
        let mut p = repo_policy();
        let (facts_docs, metadata_doc) = synthetic_inputs(&p);
        let tables = Tables::selected_documents(&facts_docs, &TABLES).unwrap();

        p.defaults
            .get_mut("character_constants.json")
            .unwrap()
            .as_object_mut()
            .unwrap()
            .insert("life_per_level".into(), json!(12.0));
        assert!(
            assemble_documents(&tables, &metadata_doc, &p)
                .unwrap_err()
                .contains("both defaults and bindings")
        );

        let p = repo_policy();
        let empty_metadata = json!({
            "files": {
                "Metadata/Characters/Character.ot": {
                    "assignments": []
                }
            }
        });
        assert!(
            assemble_documents(&tables, &empty_metadata, &p)
                .unwrap_err()
                .contains("expected exactly one plain-Stats")
        );
    }

    #[test]
    fn collect_numeric_leaves_and_policy_validation_reject_empty_objects() {
        let err = collect_numeric_leaves(&json!({"game": {"a": 1.0}, "typo": {}}))
            .expect_err("empty object must fail");
        assert!(err.contains("empty object at /typo"), "unexpected: {err}");

        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../rules/policies/runtime-constants.json");
        let raw = read_regular(&path).expect("read runtime-constants policy");
        let mut doc = strict_json(&raw).unwrap();
        validate_policy_doc(doc.clone()).expect("repo policy must validate");

        doc["defaults"]["game_constants.json"]["typo"] = json!({});
        let err = validate_policy_doc(doc).expect_err("empty object in defaults must fail");
        assert!(err.contains("empty object at /typo"), "unexpected: {err}");
    }
}
