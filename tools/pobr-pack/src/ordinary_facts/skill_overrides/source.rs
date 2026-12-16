//! Checked primary-set levels and effect-level pairing from target facts.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::super::skill_stat_map::policy::identity;
use crate::facts::reader::{Tables, VerifiedFacts};

pub(super) struct Facts {
    pub stats: BTreeMap<String, usize>,
    pub effects: BTreeMap<String, usize>,
    pub effect_primary_set: BTreeMap<usize, usize>,
    pub set_levels: BTreeMap<usize, BTreeMap<i32, i32>>,
    pub effect_levels: BTreeMap<usize, BTreeMap<i32, usize>>,
}

pub(super) fn read(input: &VerifiedFacts, tables: &Tables<'_>) -> Result<Facts, String> {
    super::super::stat_set_codec::check_columns(input)?;
    for (table, field, kind, target) in [
        ("Stats", "Id", "string", None),
        (
            "GrantedEffectStatSetsPerLevel",
            "StatSet",
            "foreignrow",
            Some("GrantedEffectStatSets"),
        ),
        ("GrantedEffectStatSetsPerLevel", "GemLevel", "i32", None),
        (
            "GrantedEffectStatSetsPerLevel",
            "BaseMultiplier",
            "i32",
            None,
        ),
        (
            "GrantedEffectsPerLevel",
            "GrantedEffect",
            "foreignrow",
            Some("GrantedEffects"),
        ),
        ("GrantedEffectsPerLevel", "Level", "i32", None),
    ] {
        super::super::convert::column(
            input,
            table,
            &[field],
            &json!({
                "name":field,"type":kind,"array":false,"interval":false,
                "references":target.map(|table|json!({"table":table}))
            }),
        )?;
    }

    let stats = identities(tables, "Stats")?;
    let effects = identities(tables, "GrantedEffects")?;
    let mut effect_primary_set = BTreeMap::new();
    for &effect_row in effects.values() {
        let stat_set_val = &tables.row("GrantedEffects", effect_row)?["StatSet"];
        if stat_set_val.is_null() {
            continue;
        }
        let primary_set = reference(tables, "GrantedEffectStatSets", stat_set_val)
            .map_err(|e| format!("GrantedEffects/{effect_row}.StatSet: {e}"))?;
        effect_primary_set.insert(effect_row, primary_set);
    }

    let mut set_levels: BTreeMap<usize, BTreeMap<i32, i32>> = BTreeMap::new();
    for source_row in 0..tables.len("GrantedEffectStatSetsPerLevel") {
        let row = tables.row("GrantedEffectStatSetsPerLevel", source_row)?;
        let read = || -> Result<_, String> {
            let set = reference(tables, "GrantedEffectStatSets", &row["StatSet"])?;
            let level = integer(&row["GemLevel"])?;
            let raw_multiplier = integer(&row["BaseMultiplier"])?;
            Ok((set, level, raw_multiplier))
        };
        let (set, level, raw_multiplier) =
            read().map_err(|e| format!("GrantedEffectStatSetsPerLevel/{source_row}: {e}"))?;
        if set_levels
            .entry(set)
            .or_default()
            .insert(level, raw_multiplier)
            .is_some()
        {
            return Err(format!("duplicate stat-set/level key: {set}/{level}"));
        }
    }

    let mut effect_levels: BTreeMap<usize, BTreeMap<i32, usize>> = BTreeMap::new();
    for source_row in 0..tables.len("GrantedEffectsPerLevel") {
        let row = tables.row("GrantedEffectsPerLevel", source_row)?;
        let read = || -> Result<_, String> {
            Ok((
                reference(tables, "GrantedEffects", &row["GrantedEffect"])?,
                integer(&row["Level"])?,
            ))
        };
        let (effect, level) =
            read().map_err(|e| format!("GrantedEffectsPerLevel/{source_row}: {e}"))?;
        if effect_levels
            .entry(effect)
            .or_default()
            .insert(level, source_row)
            .is_some()
        {
            return Err(format!("duplicate effect/level key: {effect}/{level}"));
        }
    }

    Ok(Facts {
        stats,
        effects,
        effect_primary_set,
        set_levels,
        effect_levels,
    })
}

fn identities(tables: &Tables<'_>, table: &str) -> Result<BTreeMap<String, usize>, String> {
    (0..tables.len(table))
        .map(|row| {
            let id = tables.row(table, row)?["Id"]
                .as_str()
                .ok_or("invalid source Id")?;
            identity(id, &format!("{table}/{row}.Id"))?;
            Ok((id.into(), row))
        })
        .collect()
}

fn reference(tables: &Tables<'_>, table: &str, value: &Value) -> Result<usize, String> {
    let row = value
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .ok_or("required physical FK must be usize")?;
    tables.row(table, row)?;
    Ok(row)
}

fn integer(value: &Value) -> Result<i32, String> {
    value
        .as_i64()
        .and_then(|v| i32::try_from(v).ok())
        .ok_or_else(|| "exact i32 source value required".into())
}
