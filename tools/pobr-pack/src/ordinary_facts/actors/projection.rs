//! The archived actor-field recipe, applied exclusively to verified target values.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::facts::reader::{Tables, VerifiedFacts};

pub(super) const OWNED_FIELDS: [&str; 22] = [
    "name",
    "monster_tags",
    "life",
    "damage",
    "damage_spread",
    "attack_time",
    "attack_range",
    "crit_chance",
    "base_movement_speed",
    "armour",
    "evasion",
    "energy_shield",
    "fire_resist",
    "cold_resist",
    "lightning_resist",
    "chaos_resist",
    "companion_fire_resist",
    "companion_cold_resist",
    "companion_lightning_resist",
    "companion_chaos_resist",
    "spectre_reservation",
    "companion_reservation",
];
const RESISTANCES: [(&str, &str); 8] = [
    ("Fire1", "fire_resist"),
    ("Cold1", "cold_resist"),
    ("Lightning1", "lightning_resist"),
    ("Chaos1", "chaos_resist"),
    ("Fire3", "companion_fire_resist"),
    ("Cold3", "companion_cold_resist"),
    ("Lightning3", "companion_lightning_resist"),
    ("Chaos3", "companion_chaos_resist"),
];

pub(super) fn check_columns(input: &VerifiedFacts) -> Result<(), String> {
    for table in super::TABLES {
        column(input, table, "Id", "string", false, None)?;
    }
    column(input, "MonsterVarieties", "Name", "string", false, None)?;
    column(input, "MonsterVarieties", "AttackCrit", "f32", false, None)?;
    for field in [
        "LifeMultiplier",
        "DamageMultiplier",
        "AttackSpeed",
        "MaximumAttackDistance",
        "MovementSpeed",
        "ExperienceMultiplier",
    ] {
        column(input, "MonsterVarieties", field, "i32", false, None)?;
    }
    for field in ["DamageSpread", "Armour", "Evasion", "EnergyShieldFromLife"] {
        column(input, "MonsterTypes", field, "i32", false, None)?;
    }
    for (field, _) in RESISTANCES {
        column(input, "MonsterResistances", field, "i32", true, None)?;
    }
    for (table, field, array, target) in [
        ("MonsterVarieties", "MonsterType", false, "MonsterTypes"),
        ("MonsterVarieties", "Tags", true, "Tags"),
        ("MonsterVarieties", "GrantedEffects", true, "GrantedEffects"),
        (
            "MonsterTypes",
            "MonsterResistances",
            true,
            "MonsterResistances",
        ),
    ] {
        column(input, table, field, "foreignrow", array, Some(target))?;
    }
    for (field, description) in [
        ("AttackSpeed", "in ms"),
        ("LifeMultiplier", "in percent"),
        ("DamageMultiplier", "in percent"),
        ("ExperienceMultiplier", "in percent"),
    ] {
        super::super::convert::column(
            input,
            "MonsterVarieties",
            &[field],
            &json!({"description":description}),
        )?;
    }
    Ok(())
}

fn column(
    input: &VerifiedFacts,
    table: &str,
    field: &str,
    kind: &str,
    array: bool,
    target: Option<&str>,
) -> Result<(), String> {
    super::super::convert::column(
        input,
        table,
        &[field],
        &json!({"name":field,"type":kind,"array":array,"interval":false,
        "references":target.map(|table|json!({"table":table}))}),
    )
}

pub(super) fn identities(
    tables: &Tables<'_>,
    table: &str,
) -> Result<BTreeMap<String, usize>, String> {
    (0..tables.len(table))
        .map(|source_row| {
            let id = tables.row(table, source_row)?["Id"]
                .as_str()
                .ok_or("invalid source Id")?;
            // Tables already enforces nonempty, unique IDs. These are exact source
            // identities, including any whitespace, not canonical policy tokens.
            Ok((id.into(), source_row))
        })
        .collect()
}

pub(super) fn project(
    tables: &Tables<'_>,
    variety_row: usize,
) -> Result<Map<String, Value>, String> {
    let variety = tables.row("MonsterVarieties", variety_row)?;
    let type_row = reference(tables, "MonsterTypes", &variety["MonsterType"])?;
    let kind = tables.row("MonsterTypes", type_row)?;
    let mut values = Map::new();
    let name = variety["Name"]
        .as_str()
        .ok_or("Name: string required; empty is allowed")?;
    values.insert("name".into(), json!(name));
    let mut tags = Vec::new();
    for value in array(&variety["Tags"], "Tags")? {
        let source_row = reference(tables, "Tags", value)?;
        tags.push(tables.row("Tags", source_row)?["Id"].clone());
    }
    values.insert("monster_tags".into(), json!(tags));
    for (field, output, divisor) in [
        ("LifeMultiplier", "life", 100.0),
        ("DamageMultiplier", "damage", 100.0),
        ("AttackSpeed", "attack_time", 1000.0),
        ("MaximumAttackDistance", "attack_range", 1.0),
        ("MovementSpeed", "base_movement_speed", 1.0),
    ] {
        values.insert(
            output.into(),
            json!(f64::from(integer(&variety[field], field)?) / divisor),
        );
    }
    values.insert(
        "damage_spread".into(),
        json!(f64::from(integer(&kind["DamageSpread"], "DamageSpread")?) / 100.0),
    );
    for (field, output) in [
        ("Armour", "armour"),
        ("Evasion", "evasion"),
        ("EnergyShieldFromLife", "energy_shield"),
    ] {
        let raw = integer(&kind[field], field)?;
        if raw != 0 {
            values.insert(output.into(), json!(f64::from(raw) / 100.0));
        }
    }
    let crit = variety["AttackCrit"]
        .as_f64()
        .filter(|v| v.is_finite() && v.abs() <= f64::from(f32::MAX))
        .ok_or("AttackCrit: finite numeric value within f32 range required")?;
    let percentage = crit * 100.0;
    // Archived round(value, 2) uses floor, including negative halfway values.
    let rounded = (percentage * 100.0 + 0.5).floor() / 100.0;
    values.insert("crit_chance".into(), json!(rounded));
    let xp = integer(&variety["ExperienceMultiplier"], "ExperienceMultiplier")?;
    if xp < 0 {
        return Err("ExperienceMultiplier: nonnegative value required for sqrt/pow".into());
    }
    let x = f64::from(xp) / 100.0;
    let spectre = (x.powf(0.75) * 50.0).floor();
    let companion = ((x.sqrt() * 100.0).floor() / 100.0) * 30.0;
    if !spectre.is_finite() || !companion.is_finite() || !rounded.is_finite() {
        return Err("nonfinite projected actor value".into());
    }
    values.insert("spectre_reservation".into(), json!(spectre));
    values.insert("companion_reservation".into(), json!(companion));
    let refs = array(&kind["MonsterResistances"], "MonsterResistances")?;
    if refs.is_empty() {
        return Err("MonsterResistances: nonempty reference list required".into());
    }
    for (position, value) in refs.iter().enumerate() {
        let source_row = reference(tables, "MonsterResistances", value)?;
        let row = tables.row("MonsterResistances", source_row)?;
        for (field, output) in RESISTANCES {
            let elements = array(&row[field], field)?;
            for value in elements {
                integer(value, field)?;
            }
            if position == 0 {
                let first = elements.first().ok_or_else(|| {
                    format!("{field}: selected resistance array must be nonempty")
                })?;
                values.insert(output.into(), json!(f64::from(integer(first, field)?)));
            }
        }
    }
    Ok(values)
}

/// The catalog selects actors; this source list selects their actual ordered skills.
pub(super) fn skills(tables: &Tables<'_>, variety_row: usize) -> Result<Vec<String>, String> {
    let variety = tables.row("MonsterVarieties", variety_row)?;
    let mut ids = Vec::new();
    for value in array(&variety["GrantedEffects"], "GrantedEffects")? {
        let source_row = reference(tables, "GrantedEffects", value)?;
        let id = tables.row("GrantedEffects", source_row)?["Id"]
            .as_str()
            .ok_or("invalid skill Id")?;
        ids.push(id.to_owned());
    }
    Ok(ids)
}

fn integer(value: &Value, field: &str) -> Result<i32, String> {
    value
        .as_i64()
        .and_then(|v| i32::try_from(v).ok())
        .ok_or_else(|| format!("{field}: exact i32 required"))
}
fn array<'a>(value: &'a Value, field: &str) -> Result<&'a [Value], String> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| format!("{field}: array required"))
}
fn reference(tables: &Tables<'_>, table: &str, value: &Value) -> Result<usize, String> {
    let row = value
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .ok_or_else(|| format!("{table}: required physical reference must be usize"))?;
    tables.row(table, row)?;
    Ok(row)
}
