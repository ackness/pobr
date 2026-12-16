//! Added Attack Time from the PoE2 1.x+ `GrantedEffectsPerLevel` DAT layout.

use std::collections::BTreeMap;

use serde_json::json;

use crate::facts::reader::{Tables, VerifiedFacts};

use super::super::convert::column;
use super::validation::index;

const TABLE: &str = "GrantedEffectsPerLevel";
const PRE_1_0_ROW_BYTES: u64 = 116;
const V1_0_ROW_BYTES: u64 = 120;
const NAMED_FIELDS: [&str; 3] = [
    "AddedAttackTime",
    "AdditionalAttackTime",
    "AddedAttackTimeMs",
];
const ANONYMOUS_FIELD: &str = "Unknown6";

pub(super) struct AddedAttackTimes<'a> {
    pub field: &'static str,
    pub values: BTreeMap<&'a str, i32>,
}

fn parse_major_version(patch: &str) -> Result<u32, String> {
    let mut parts = patch.split('.');
    let major = parts
        .next()
        .and_then(|part| part.parse::<u32>().ok())
        .ok_or_else(|| format!("{TABLE}: invalid game_patch {patch:?}"))?;
    if parts.any(|part| part.is_empty() || part.parse::<u32>().is_err()) {
        return Err(format!("{TABLE}: invalid game_patch {patch:?}"));
    }
    Ok(major)
}

/// Resolve the Added Attack Time column for `GrantedEffectsPerLevel`.
///
/// Pre-1.0 (`0.x`) 116-byte tables predate Added Attack Time and return `Ok(None)`.
/// PoE2 `1.x+` tables (any realm) resolve either a formally named column or the
/// verified anonymous `Unknown6` scalar immediately following `ReservationMultiplier`
/// in the 120-byte layout, failing closed on any unrecognized layout drift instead
/// of silently dropping `additional_weapon_base_attack_time_ms`.
fn resolve_column(input: &VerifiedFacts) -> Result<Option<&'static str>, String> {
    let identity = &input.manifest["source_identity"];
    if identity["game"] != "poe2" {
        return Err(format!(
            "{TABLE}: Added Attack Time unsupported for game {}",
            identity["game"]
        ));
    }
    if !identity["realm"]
        .as_str()
        .is_some_and(|realm| matches!(realm, "international" | "china"))
    {
        return Err(format!(
            "{TABLE}: Added Attack Time unsupported for realm {}",
            identity["realm"]
        ));
    }
    let patch = identity["game_patch"]
        .as_str()
        .ok_or_else(|| format!("{TABLE}: missing source_identity.game_patch"))?;
    let major = parse_major_version(patch)?;

    let doc = input
        .documents
        .get("tables/GrantedEffectsPerLevel.json")
        .ok_or_else(|| format!("unverified physical table: {TABLE}"))?;
    if doc["raw_resource"] != "Data/Balance/GrantedEffectsPerLevel.datc64" {
        return Err(format!(
            "{TABLE}: unexpected raw_resource {}",
            doc["raw_resource"]
        ));
    }
    let validation = &doc["validation"];
    let schema_row_bytes = validation["schema_row_bytes"]
        .as_u64()
        .ok_or_else(|| format!("{TABLE}: missing validation.schema_row_bytes"))?;
    let actual_row_bytes = validation["actual_row_bytes"]
        .as_u64()
        .ok_or_else(|| format!("{TABLE}: missing validation.actual_row_bytes"))?;
    let row_count = validation["rows"]
        .as_u64()
        .ok_or_else(|| format!("{TABLE}: missing validation.rows"))?;
    let matching_named: Vec<&'static str> = NAMED_FIELDS
        .into_iter()
        .filter(|&field| {
            column(
                input,
                TABLE,
                &[field],
                &json!({"name":field,"type":"i32","array":false,"interval":false,"references":null}),
            )
            .is_ok()
        })
        .collect();

    if major == 0 {
        if matching_named.is_empty()
            && schema_row_bytes == PRE_1_0_ROW_BYTES
            && (row_count == 0 || actual_row_bytes == PRE_1_0_ROW_BYTES)
        {
            return Ok(None);
        }
        return Err(format!(
            "{TABLE}: unexpected 0.x Added Attack Time layout for patch {patch} (schema_row_bytes={schema_row_bytes}, actual_row_bytes={actual_row_bytes})"
        ));
    }

    if matching_named.len() > 1 {
        return Err(format!(
            "{TABLE}: ambiguous named Added Attack Time columns {matching_named:?}"
        ));
    }
    if let Some(&field) = matching_named.first() {
        return Ok(Some(field));
    }

    let columns = doc["columns"]
        .as_array()
        .ok_or_else(|| format!("{TABLE}: missing columns metadata"))?;
    let reservation_idx = columns
        .iter()
        .position(|c| c["physical_fields"] == json!(["ReservationMultiplier"]));
    let has_anonymous_layout = schema_row_bytes == V1_0_ROW_BYTES
        && (row_count == 0 || actual_row_bytes == V1_0_ROW_BYTES)
        && reservation_idx.is_some_and(|idx| {
            let next_idx = idx + 1;
            columns[idx]["source_column"] == idx
                && columns.get(next_idx).is_some_and(|next| {
                    next["physical_fields"] == json!([ANONYMOUS_FIELD])
                        && next["source_column"] == next_idx
                })
        })
        && column(
            input,
            TABLE,
            &[ANONYMOUS_FIELD],
            &json!({"name":null,"type":"i32","array":false,"interval":false,"references":null}),
        )
        .is_ok();
    if has_anonymous_layout {
        return Ok(Some(ANONYMOUS_FIELD));
    }

    Err(format!(
        "{TABLE}: PoE2 {patch} requires a recognized Added Attack Time column ({NAMED_FIELDS:?} or 120-byte anonymous {ANONYMOUS_FIELD} after ReservationMultiplier; got schema_row_bytes={schema_row_bytes}, actual_row_bytes={actual_row_bytes}, columns={})",
        columns.len()
    ))
}

pub(super) fn read<'a>(
    input: &VerifiedFacts,
    tables: &Tables<'a>,
) -> Result<Option<AddedAttackTimes<'a>>, String> {
    let Some(field) = resolve_column(input)? else {
        return Ok(None);
    };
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
        let value = level[field]
            .as_i64()
            .and_then(|value| i32::try_from(value).ok())
            .filter(|&value| value >= 0)
            .ok_or_else(|| format!("{TABLE}/{row}.{field}: expected nonnegative milliseconds"))?;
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
    Ok(Some(AddedAttackTimes {
        field,
        values: times,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn table_with_bytes(name: &str, fields: &[&str], rows: &[Value], row_bytes: u64) -> Value {
        let schema = |field| {
            json!({
                "name": if field == ANONYMOUS_FIELD { Value::Null } else { json!(field) },
                "type":"i32","array":false,"interval":false,"references":null
            })
        };
        let columns: Vec<_> = fields
            .iter()
            .enumerate()
            .map(|(i, &field)| {
                json!({"physical_fields":[field], "source_column":i, "schema":schema(field)})
            })
            .collect();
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
            "validation":{"rows":rows.len(),"actual_row_bytes":row_bytes,"schema_row_bytes":row_bytes,"warnings":[]}})
    }

    fn table(name: &str, fields: &[&str], rows: &[Value]) -> Value {
        table_with_bytes(name, fields, rows, V1_0_ROW_BYTES)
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
        fields[22..].copy_from_slice(&["ReservationMultiplier", ANONYMOUS_FIELD]);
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
    fn resolves_1_x_minor_patches_china_realm_named_columns_and_fails_closed_on_drift() {
        let mut input = facts([700, 700]);
        assert_eq!(resolve_column(&input), Ok(Some(ANONYMOUS_FIELD)));

        // Minor/major 1.x+ updates and china realm continue resolving instead of dropping.
        for (field, value, original) in [
            ("game_patch", "1.0.1", "1.0.0.2.5"),
            ("game_patch", "1.1.0", "1.0.0.2.5"),
            ("game_patch", "2.0.0", "1.0.0.2.5"),
            ("realm", "china", "international"),
        ] {
            input.manifest["source_identity"][field] = json!(value);
            assert_eq!(
                resolve_column(&input),
                Ok(Some(ANONYMOUS_FIELD)),
                "{field}={value}"
            );
            input.manifest["source_identity"][field] = json!(original);
        }

        // Unsupported game fails closed.
        input.manifest["source_identity"]["game"] = json!("poe1");
        assert!(resolve_column(&input).is_err());
        input.manifest["source_identity"]["game"] = json!("poe2");

        // Layout drift (wrong type or grown row bytes with anonymous column) fails closed.
        let mut bad_type = facts([700, 700]);
        bad_type
            .documents
            .get_mut("tables/GrantedEffectsPerLevel.json")
            .unwrap()["columns"][23]["schema"]["type"] = json!("f32");
        assert!(resolve_column(&bad_type).is_err());

        let mut grown_anon = facts([700, 700]);
        let gpl = grown_anon
            .documents
            .get_mut("tables/GrantedEffectsPerLevel.json")
            .unwrap();
        gpl["validation"]["schema_row_bytes"] = json!(124);
        gpl["validation"]["actual_row_bytes"] = json!(124);
        assert!(resolve_column(&grown_anon).is_err());

        // Formal named column works across row byte / column-count growth on 1.x+.
        let mut named = facts([700, 700]);
        named.manifest["source_identity"]["game_patch"] = json!("1.1.0");
        let named_fields = [
            "GrantedEffect",
            "Level",
            "AttackSpeedMultiplier",
            "AttackTime",
            "ReservationMultiplier",
            "AddedAttackTime",
            "FutureColumn",
        ];
        named.documents.insert(
            "tables/GrantedEffectsPerLevel.json".into(),
            table_with_bytes(
                TABLE,
                &named_fields,
                &[
                    json!({"GrantedEffect":0,"Level":1,"AddedAttackTime":650,"AttackSpeedMultiplier":-10}),
                    json!({"GrantedEffect":0,"Level":2,"AddedAttackTime":650,"AttackSpeedMultiplier":-10}),
                    json!({"GrantedEffect":1,"Level":1,"AddedAttackTime":0}),
                ],
                124,
            ),
        );
        let tables = Tables::selected(
            &named,
            &[TABLE, "GrantedEffects", "ActiveSkills", "ActiveSkillType"],
        )
        .unwrap();
        let parsed = read(&named, &tables).unwrap().expect("named column");
        assert_eq!(parsed.field, "AddedAttackTime");
        assert_eq!(parsed.values.get("ExampleAttack"), Some(&650));
    }

    #[test]
    fn historical_0_x_116_byte_tables_return_none_and_reject_unexpected_0_x_sizes() {
        let mut legacy = facts([0, 0]);
        legacy.manifest["source_identity"]["game_patch"] = json!("0.5.5.10");
        let gpl = legacy
            .documents
            .get_mut("tables/GrantedEffectsPerLevel.json")
            .unwrap();
        gpl["validation"]["schema_row_bytes"] = json!(PRE_1_0_ROW_BYTES);
        gpl["validation"]["actual_row_bytes"] = json!(PRE_1_0_ROW_BYTES);
        assert_eq!(resolve_column(&legacy), Ok(None));

        let tables = Tables::selected(
            &legacy,
            &[TABLE, "GrantedEffects", "ActiveSkills", "ActiveSkillType"],
        )
        .unwrap();
        assert!(read(&legacy, &tables).unwrap().is_none());

        // 0.x with unexpected 120-byte layout fails closed instead of silently dropping.
        let mut unexpected = facts([0, 0]);
        unexpected.manifest["source_identity"]["game_patch"] = json!("0.5.5.10");
        assert!(resolve_column(&unexpected).is_err());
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
                .map(|times| times.map(|times| times.values.values().copied().collect::<Vec<_>>()))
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
