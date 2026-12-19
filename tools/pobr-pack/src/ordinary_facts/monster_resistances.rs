//! Authenticated monster facts through the original normal-rarity resistance join.

use crate::schema_id;
use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde_json::json;

use crate::facts::reader::{Tables, VerifiedFacts};
use crate::monsters::{self, RawMonsterType, RawResistance, RawVariety};
use crate::raw_source::sha256_hex;

pub(super) const TABLES: [&str; 3] = ["MonsterVarieties", "MonsterTypes", "MonsterResistances"];
const NORMAL_COLUMNS: [&str; 4] = ["Fire1", "Cold1", "Lightning1", "Chaos1"];

pub(super) struct Converted {
    pub base: BTreeMap<String, Vec<u8>>,
}

pub(super) fn convert(input: &VerifiedFacts) -> Result<Converted, String> {
    let tables = Tables::selected(input, &TABLES)?;
    check_columns(input)?;
    // Deserialize the original typed rows in memory, from verified values only.
    // No raw file loader, replacement parser or temporary raw directory is used.
    let varieties: Vec<RawVariety> = rows(&tables, "MonsterVarieties")?;
    let types: Vec<RawMonsterType> = rows(&tables, "MonsterTypes")?;
    let resistances: Vec<RawResistance> = rows(&tables, "MonsterResistances")?;
    // Validate references on unused types too; ordered occurrences are not keys.
    for (source_row, monster_type) in types.iter().enumerate() {
        for (position, &row) in monster_type.resistances.iter().enumerate() {
            tables.row("MonsterResistances", row).map_err(|e| {
                format!("MonsterTypes/{source_row}.MonsterResistances[{position}]: {e}")
            })?;
        }
    }
    for (source_row, variety) in varieties.iter().enumerate() {
        tables
            .row("MonsterTypes", variety.monster_type)
            .map_err(|e| format!("MonsterVarieties/{source_row}.MonsterType: {e}"))?;
    }
    // This is the same join as the old raw wrapper, including singleton checks,
    // all ordered references, signed values and known zeros for empty lists.
    let data = monsters::adapt_rows(varieties, &types, resistances)?;
    let mut inputs = BTreeMap::new();
    for table in TABLES {
        let path = format!("tables/{table}.json");
        let hash = input.manifest["files"][&path]["sha256"]
            .as_str()
            .ok_or_else(|| format!("missing verified payload sha256 for {path}"))?
            .to_owned();
        inputs.insert(path, hash);
    }
    let document = json!({
        "_meta":{
            "schema":schema_id::MONSTER_RESISTANCES,
            "generator":"pobr-data-adapter ordinary-facts monster-resistances",
            "poe_version":input.manifest["source_identity"]["game_patch"],
            "source_identity":input.manifest["source_identity"],
            "facts_manifest_sha256":sha256_hex(&input.manifest_bytes),"inputs":inputs
        },"monsters":data.monsters
    });
    Ok(Converted {
        base: BTreeMap::from([(
            "monster_resistances.json".into(),
            super::compact_bytes(&document)?,
        )]),
    })
}

fn rows<T: DeserializeOwned>(tables: &Tables<'_>, table: &str) -> Result<Vec<T>, String> {
    (0..tables.len(table))
        .map(|row| {
            serde_json::from_value(tables.row(table, row)?.clone())
                .map_err(|e| format!("{table}/{row}: {e}"))
        })
        .collect()
}

fn check_columns(input: &VerifiedFacts) -> Result<(), String> {
    for table in TABLES {
        super::convert::column(
            input,
            table,
            &["Id"],
            &json!({
                "name":"Id","type":"string","array":false,"interval":false,"references":null
            }),
        )?;
    }
    for (table, field, array, target) in [
        ("MonsterVarieties", "MonsterType", false, "MonsterTypes"),
        (
            "MonsterTypes",
            "MonsterResistances",
            true,
            "MonsterResistances",
        ),
    ] {
        super::convert::column(
            input,
            table,
            &[field],
            &json!({
                "name":field,"type":"foreignrow","array":array,"interval":false,"references":{"table":target}
            }),
        )?;
    }
    for field in NORMAL_COLUMNS {
        super::convert::column(
            input,
            "MonsterResistances",
            &[field],
            &json!({
                "name":field,"type":"i32","array":true,"interval":false,"references":null
            }),
        )?;
    }
    Ok(())
}
