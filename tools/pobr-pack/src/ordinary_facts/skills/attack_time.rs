//! Added Attack Time from the international PoE2 1.0.0 DAT layout.

use std::collections::BTreeMap;

use serde_json::json;

use crate::facts::reader::{Tables, VerifiedFacts};

use super::super::convert::column;
use super::validation::index;

const TABLE: &str = "GrantedEffectsPerLevel";
pub(super) const SOURCE_FIELD: &str = "Unknown6";

/// This release adds one scalar after ReservationMultiplier to the 116-byte
/// pre-1.0 record. The 1.0 notes identify the values for attacks such as Sunder
/// (700 ms), Armour Breaker (150 ms) and Leap Slam (650 ms):
/// https://pathofexile2.com/news/683
fn has_added_attack_time(input: &VerifiedFacts) -> bool {
    let identity = &input.manifest["source_identity"];
    let is_release = identity["game_patch"].as_str().is_some_and(|patch| {
        patch == "1.0.0"
            || patch
                .strip_prefix("1.0.0.")
                .is_some_and(|revision| revision.split('.').all(|part| part.parse::<u32>().is_ok()))
    });
    if identity["game"] != "poe2" || identity["realm"] != "international" || !is_release {
        return false;
    }
    let doc = &input.documents["tables/GrantedEffectsPerLevel.json"];
    let columns = &doc["columns"];
    doc["raw_resource"] == "Data/Balance/GrantedEffectsPerLevel.datc64"
        && doc["validation"]["actual_row_bytes"] == 120
        && doc["validation"]["schema_row_bytes"] == 120
        && columns.as_array().is_some_and(|values| values.len() == 24)
        && columns[22]["physical_fields"] == json!(["ReservationMultiplier"])
        && columns[22]["source_column"] == 22
        && columns[23]["physical_fields"] == json!([SOURCE_FIELD])
        && columns[23]["source_column"] == 23
        && column(
            input,
            TABLE,
            &[SOURCE_FIELD],
            &json!({"name":null,"type":"i32","array":false,"interval":false,"references":null}),
        )
        .is_ok()
}

pub(super) fn read<'a>(
    input: &VerifiedFacts,
    tables: &Tables<'a>,
) -> Result<Option<BTreeMap<&'a str, i32>>, String> {
    if !has_added_attack_time(input) {
        return Ok(None);
    }
    let attack_type = (0..tables.len("ActiveSkillType"))
        .find(|&row| {
            tables
                .row("ActiveSkillType", row)
                .is_ok_and(|v| v["Id"] == "Attack")
        })
        .ok_or("Added Attack Time requires the Attack skill type")?;
    let mut times = BTreeMap::new();
    for row in 0..tables.len(TABLE) {
        let level = tables.row(TABLE, row)?;
        if level["Level"] == 0 {
            continue;
        }
        let value = level[SOURCE_FIELD]
            .as_i64()
            .and_then(|value| i32::try_from(value).ok())
            .filter(|&value| value >= 0)
            .ok_or_else(|| {
                format!("{TABLE}/{row}.{SOURCE_FIELD}: expected nonnegative milliseconds")
            })?;
        let effect = tables.row("GrantedEffects", index(&level["GrantedEffect"])?)?;
        let id = effect["Id"].as_str().ok_or("invalid granted effect Id")?;
        if let Some(previous) = times.insert(id, value)
            && previous != value
        {
            return Err(format!(
                "{TABLE}/{row}: {id} Added Attack Time differs across levels"
            ));
        }
        if value > 0 {
            let active = index(&effect["ActiveSkill"])
                .and_then(|idx| tables.row("ActiveSkills", idx))
                .ok();
            if effect["IsSupport"] != false
                || !active.is_some_and(|skill| {
                    skill["ActiveSkillTypes"].as_array().is_some_and(|types| {
                        types.iter().any(|skill_type| skill_type == attack_type)
                    })
                })
            {
                return Err(format!(
                    "{TABLE}/{row}: {id} has Added Attack Time without an active attack"
                ));
            }
        }
    }
    times.retain(|_, value| *value > 0);
    Ok(Some(times))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn table(name: &str, fields: &[&str], rows: &[Value]) -> Value {
        let schema = |field| {
            json!({
                "name": if field == SOURCE_FIELD { Value::Null } else { json!(field) },
                "type":"i32","array":false,"interval":false,"references":null
            })
        };
        let columns: Vec<_> = fields.iter().enumerate().map(|(i, &field)| {
            json!({"physical_fields":[field], "source_column":i, "schema":schema(field)})
        }).collect();
        let fixtures: Vec<_> = rows
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let values: serde_json::Map<_, _> = fields
                    .iter()
                    .map(|&field| (field.into(), row[field].clone()))
                    .collect();
                json!({"_row":i,"values":values})
            })
            .collect();
        json!({"table": name,"raw_resource":format!("Data/Balance/{name}.datc64"),
            "row_key":"_row","rows":fixtures,"columns":columns,"physical_fields":fields,
            "validation":{"rows":rows.len(),"actual_row_bytes":120,"schema_row_bytes":120,"warnings":[]}})
    }

    fn facts(values: [i32; 2]) -> VerifiedFacts {
        let mut fields = ["Unused"; 24];
        fields[..4].copy_from_slice(&[
            "GrantedEffect",
            "Level",
            "AttackSpeedMultiplier",
            "AttackTime",
        ]);
        fields[4..22].copy_from_slice(&[
            "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12", "F13", "F14", "F15", "F16",
            "F17", "F18", "F19", "F20", "F21",
        ]);
        fields[22..].copy_from_slice(&["ReservationMultiplier", SOURCE_FIELD]);
        let docs = [
            (
                TABLE,
                table(
                    TABLE,
                    &fields,
                    &[
                        json!({"GrantedEffect":0,"Level":1,"Unknown6":values[0],"AttackSpeedMultiplier":-10}),
                        json!({"GrantedEffect":0,"Level":2,"Unknown6":values[1],"AttackSpeedMultiplier":-10}),
                        json!({"GrantedEffect":1,"Level":1,"Unknown6":0}),
                    ],
                ),
            ),
            (
                "GrantedEffects",
                table(
                    "GrantedEffects",
                    &["Id", "IsSupport", "ActiveSkill"],
                    &[
                        json!({"Id":"ExampleAttack","IsSupport":false,"ActiveSkill":0}),
                        json!({"Id":"ExampleSupport","IsSupport":true}),
                    ],
                ),
            ),
            (
                "ActiveSkills",
                table(
                    "ActiveSkills",
                    &["ActiveSkillTypes"],
                    &[json!({"ActiveSkillTypes":[1]})],
                ),
            ),
            (
                "ActiveSkillType",
                table(
                    "ActiveSkillType",
                    &["Id"],
                    &[json!({"Id":"Spell"}), json!({"Id":"Attack"})],
                ),
            ),
        ];
        VerifiedFacts {
            root: Default::default(),
            manifest: json!({"source_identity":{"game":"poe2","realm":"international","game_patch":"1.0.0.2.5"}}),
            manifest_bytes: Vec::new(),
            documents: docs
                .into_iter()
                .map(|(name, doc)| (format!("tables/{name}.json"), doc))
                .collect(),
            bytes: BTreeMap::new(),
        }
    }

    #[test]
    fn added_attack_time_requires_the_release_and_physical_layout() {
        let mut input = facts([700, 700]);
        assert!(has_added_attack_time(&input));
        for (field, invalid, original) in [
            ("game_patch", "0.5.5.10", "1.0.0.2.5"),
            ("game_patch", "1.0.1", "1.0.0.2.5"),
            ("realm", "china", "international"),
            ("game", "poe1", "poe2"),
        ] {
            input.manifest["source_identity"][field] = json!(invalid);
            assert!(!has_added_attack_time(&input), "{field}={invalid}");
            input.manifest["source_identity"][field] = json!(original);
        }
        let doc = input
            .documents
            .get_mut("tables/GrantedEffectsPerLevel.json")
            .unwrap();
        doc["columns"][23]["schema"]["type"] = json!("f32");
        assert!(!has_added_attack_time(&input));
    }

    #[test]
    fn added_attack_time_requires_a_nonnegative_level_invariant_attack_value() {
        let run = |input: &VerifiedFacts| {
            let tables = Tables::selected(
                input,
                &[TABLE, "GrantedEffects", "ActiveSkills", "ActiveSkillType"],
            )
            .unwrap();
            read(input, &tables)
                .map(|times| times.map(|times| times.values().copied().collect::<Vec<_>>()))
        };
        assert_eq!(run(&facts([700, 700])), Ok(Some(vec![700])));
        assert_eq!(run(&facts([0, 0])), Ok(Some(vec![])));
        assert!(run(&facts([-1, -1])).unwrap_err().contains("nonnegative"));
        assert!(
            run(&facts([700, 0]))
                .unwrap_err()
                .contains("differs across levels")
        );
        let mut input = facts([700, 700]);
        let table = input.documents.get_mut("tables/ActiveSkills.json").unwrap();
        table["rows"][0]["values"]["ActiveSkillTypes"] = json!([0]);
        assert!(
            run(&input)
                .unwrap_err()
                .contains("without an active attack")
        );
    }
}
