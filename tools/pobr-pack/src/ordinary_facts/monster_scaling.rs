//! Original per-level monster arrays, supplied entirely by authenticated target facts.

use crate::schema_id;
use std::collections::BTreeMap;

use pobr_data::catalog::monster_scaling::{MONSTER_SCALING_TABLE_LEN, MonsterScalingTable};
use serde_json::{Value, json};

use crate::facts::reader::{Tables, VerifiedFacts};
use crate::raw_source::sha256_hex;

pub(super) const TABLES: [&str; 1] = ["DefaultMonsterStats"];
const TABLE: &str = TABLES[0];
const PAYLOAD: &str = "tables/DefaultMonsterStats.json";
const INTEGERS: [&str; 7] = [
    "Accuracy",
    "Evasion",
    "Armour",
    "MonsterLife",
    "AllyLife",
    "AilmentThreshold",
    "PoiseThreshold",
];
const FLOATS: [&str; 2] = ["Damage", "MinionDamage"];

pub(super) struct Converted {
    pub base: BTreeMap<String, Vec<u8>>,
}

struct Level {
    integers: [u32; 7],
    damage: f64,
    ally_damage: f64,
}

pub(super) fn convert(input: &VerifiedFacts) -> Result<Converted, String> {
    let tables = Tables::selected(input, &TABLES)?;
    for (field, kind) in std::iter::once(("DisplayLevel", "string"))
        .chain(INTEGERS.iter().map(|field| (*field, "i32")))
        .chain(FLOATS.iter().map(|field| (*field, "f32")))
    {
        super::convert::column(
            input,
            TABLE,
            &[field],
            &json!({
                "name":field,"type":kind,"array":false,"interval":false,"references":null
            }),
        )?;
    }
    let mut levels = BTreeMap::new();
    for source_row in 0..tables.len(TABLE) {
        let raw = tables.row(TABLE, source_row)?;
        let parsed = (|| {
            let level = parse_level(&raw["DisplayLevel"])?;
            let mut integers = [0; 7];
            for (index, field) in INTEGERS.iter().enumerate() {
                integers[index] = integer(&raw[*field]).map_err(|e| format!("{field}: {e}"))?;
            }
            Ok::<_, String>((
                level,
                Level {
                    integers,
                    damage: damage(&raw["Damage"]).map_err(|e| format!("Damage: {e}"))?,
                    ally_damage: damage(&raw["MinionDamage"])
                        .map_err(|e| format!("MinionDamage: {e}"))?,
                },
            ))
        })()
        .map_err(|e| format!("{TABLE}/{source_row}: {e}"))?;
        let (level, row) = parsed;
        if levels.insert(level, row).is_some() {
            return Err(format!("duplicate DisplayLevel: {level}"));
        }
    }
    // Range + uniqueness + this cardinality proves the complete level set.
    if levels.len() != MONSTER_SCALING_TABLE_LEN {
        return Err(format!(
            "incomplete DisplayLevel set: expected 1..={MONSTER_SCALING_TABLE_LEN}, got {} levels",
            levels.len()
        ));
    }
    // Every element comes from a validated row. Never fill holes from Default or zeros.
    let data = MonsterScalingTable {
        accuracy: levels.values().map(|r| r.integers[0]).collect(),
        evasion: levels.values().map(|r| r.integers[1]).collect(),
        armour: levels.values().map(|r| r.integers[2]).collect(),
        life: levels.values().map(|r| r.integers[3]).collect(),
        ally_life: levels.values().map(|r| r.integers[4]).collect(),
        damage: levels.values().map(|r| r.damage).collect(),
        ally_damage: levels.values().map(|r| r.ally_damage).collect(),
        ailment_threshold: levels.values().map(|r| r.integers[5]).collect(),
        poise_threshold: levels.values().map(|r| r.integers[6]).collect(),
    };
    let mut document = serde_json::to_value(data).map_err(|e| e.to_string())?;
    let payload_sha256 = input.manifest["files"][PAYLOAD]["sha256"]
        .as_str()
        .ok_or_else(|| format!("missing verified payload sha256 for {PAYLOAD}"))?
        .to_owned();
    document["_meta"] = json!({
        "schema":schema_id::MONSTER_SCALING,"generator":"pobr-data-adapter ordinary-facts monster-scaling",
        "poe_version":input.manifest["source_identity"]["game_patch"],"source_identity":input.manifest["source_identity"],
        "facts_manifest_sha256":sha256_hex(&input.manifest_bytes),
        "inputs":{PAYLOAD:payload_sha256}
    });
    Ok(Converted {
        base: BTreeMap::from([(
            "monster_scaling.json".into(),
            super::compact_bytes(&document)?,
        )]),
    })
}

fn parse_level(value: &Value) -> Result<usize, String> {
    let text = value
        .as_str()
        .ok_or("DisplayLevel: ASCII decimal string required")?;
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err("DisplayLevel: ASCII decimal string required".into());
    }
    let level = text
        .parse::<usize>()
        .map_err(|_| "DisplayLevel: integer overflow")?;
    if !(1..=MONSTER_SCALING_TABLE_LEN).contains(&level) {
        return Err(format!(
            "DisplayLevel: outside 1..={MONSTER_SCALING_TABLE_LEN}"
        ));
    }
    Ok(level)
}

fn integer(value: &Value) -> Result<u32, String> {
    let raw = value
        .as_i64()
        .and_then(|v| i32::try_from(v).ok())
        .ok_or("exact signed i32 required")?;
    u32::try_from(raw).map_err(|_| "nonnegative u32 required".into())
}

fn damage(value: &Value) -> Result<f64, String> {
    let raw = value.as_f64().ok_or("finite f32-range number required")?;
    if !raw.is_finite() || raw.abs() > f64::from(f32::MAX) {
        return Err("finite f32-range number required".into());
    }
    // f32 bounds keep this multiplication finite in f64. Do not cast to f32 first:
    // valid short JSON decimal spellings need not equal a widened f32 bit pattern.
    Ok((raw * 100.0).round() / 100.0)
}
