//! Target skin-zero totem objects, with unresolved source selectors kept explicit.

use crate::schema_id;
use std::collections::BTreeMap;

use pobr_data::catalog::totem_varieties::{TotemVarietiesDef, TotemVarietyDef};
use serde_json::{Value, json};

use crate::facts::reader::{Tables, VerifiedFacts};
use crate::raw_source::sha256_hex;

pub(super) const TABLES: [&str; 6] = [
    "GrantedEffects",
    "ActiveSkills",
    "ActiveSkillType",
    "SkillTotemVariations",
    "MonsterVarieties",
    "MonsterTypes",
];

pub(super) struct Converted {
    pub overlay: BTreeMap<String, Vec<u8>>,
}

struct Reference {
    source_row: usize,
    id: String,
}

struct Variation {
    variety_id: String,
    life_multiplier: i32,
    armour: i32,
    evasion: i32,
    energy_shield_from_life: i32,
}

pub(super) fn convert(input: &VerifiedFacts) -> Result<Converted, String> {
    let tables = Tables::selected(input, &TABLES)?;
    check_columns(input)?;
    // Validate consumed signed physical values and references even on unused rows.
    // Unsigned DTO constraints apply only to emitted objects, not unrelated facts.
    for row in 0..tables.len("MonsterTypes") {
        for field in ["Armour", "Evasion", "EnergyShieldFromLife"] {
            signed(tables.row("MonsterTypes", row)?, field)
                .map_err(|e| format!("MonsterTypes/{row}: {e}"))?;
        }
    }
    for row in 0..tables.len("MonsterVarieties") {
        let values = tables.row("MonsterVarieties", row)?;
        signed(values, "LifeMultiplier").map_err(|e| format!("MonsterVarieties/{row}: {e}"))?;
        resolve(&tables, "MonsterTypes", &values["MonsterType"])
            .map_err(|e| format!("MonsterVarieties/{row}.MonsterType: {e}"))?;
    }
    let mut skin_zero = BTreeMap::new();
    for source_row in 0..tables.len("SkillTotemVariations") {
        let values = tables.row("SkillTotemVariations", source_row)?;
        let resolved = (|| {
            let selector = unsigned(&values["SkillTotemsKey"], "SkillTotemsKey selector")?;
            let skin_id = signed(values, "TotemSkinId")?;
            if values["MonsterVarietiesKey"].is_null() {
                return Ok::<_, String>(None);
            }
            let variety = resolve(&tables, "MonsterVarieties", &values["MonsterVarietiesKey"])?;
            let variety_values = tables.row("MonsterVarieties", variety.source_row)?;
            let monster_type = resolve(&tables, "MonsterTypes", &variety_values["MonsterType"])?;
            let type_values = tables.row("MonsterTypes", monster_type.source_row)?;
            let variation = Variation {
                variety_id: variety.id,
                life_multiplier: signed(variety_values, "LifeMultiplier")?,
                armour: signed(type_values, "Armour")?,
                evasion: signed(type_values, "Evasion")?,
                energy_shield_from_life: signed(type_values, "EnergyShieldFromLife")?,
            };
            Ok((skin_id == 0).then_some((selector, variation)))
        })()
        .map_err(|e| format!("SkillTotemVariations/{source_row}: {e}"))?;
        if let Some((selector, variation)) = resolved
            && skin_zero.insert(selector, variation).is_some()
        {
            return Err(format!(
                "ambiguous skin-zero variations for selector {selector}"
            ));
        }
    }
    let mut active_selectors = Vec::new();
    for row in 0..tables.len("ActiveSkills") {
        let values = tables.row("ActiveSkills", row)?;
        let selector = unsigned(&values["SkillTotemId"], "SkillTotemId selector")
            .map_err(|e| format!("ActiveSkills/{row}: {e}"))?;
        for (position, v) in values["ActiveSkillTypes"]
            .as_array()
            .ok_or_else(|| format!("ActiveSkills/{row}.ActiveSkillTypes: array required"))?
            .iter()
            .enumerate()
        {
            resolve(&tables, "ActiveSkillType", v)
                .map_err(|e| format!("ActiveSkills/{row}.ActiveSkillTypes[{position}]: {e}"))?;
        }
        active_selectors.push(selector);
    }

    let mut totems = Vec::new();
    for row in 0..tables.len("GrantedEffects") {
        let values = tables.row("GrantedEffects", row)?;
        if values["ActiveSkill"].is_null() {
            continue;
        }
        let active_ref = resolve(&tables, "ActiveSkills", &values["ActiveSkill"])
            .map_err(|e| format!("GrantedEffects/{row}.ActiveSkill: {e}"))?;
        let selector = active_selectors[active_ref.source_row];
        let effect_id = values["Id"].as_str().ok_or("invalid effect Id")?;
        let Some(variation) = skin_zero.get(&selector) else {
            continue;
        };
        let dto_value = |field: &str, value: i32| {
            u32::try_from(value).map_err(|_| {
                format!(
                    "GrantedEffects/{row} ({effect_id}): \
                     selected {field} is outside u32 range: {value}"
                )
            })
        };
        totems.push(TotemVarietyDef {
            granted_effect: effect_id.into(),
            active_skill: active_ref.id,
            skill_totem_id: selector,
            monster_variety: variation.variety_id.clone(),
            life_multiplier: dto_value("LifeMultiplier", variation.life_multiplier)?,
            armour: dto_value("Armour", variation.armour)?,
            evasion: dto_value("Evasion", variation.evasion)?,
            energy_shield_from_life: dto_value(
                "EnergyShieldFromLife",
                variation.energy_shield_from_life,
            )?,
        });
    }
    // GrantedEffects identity was checked by Tables; aliases sharing an active row
    // retain their own effect key and are all emitted.
    totems.sort_by(|a, b| a.granted_effect.cmp(&b.granted_effect));
    let data = TotemVarietiesDef { totems };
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
        "_meta":{"schema":schema_id::TOTEM_VARIETIES,"generator":"pobr-data-adapter ordinary-facts totem-varieties",
            "poe_version":input.manifest["source_identity"]["game_patch"],"source_identity":input.manifest["source_identity"],
            "facts_manifest_sha256":sha256_hex(&input.manifest_bytes),"inputs":inputs},
        "totems":data.totems
    });
    Ok(Converted {
        overlay: BTreeMap::from([(
            "totem_varieties.json".into(),
            super::compact_bytes(&document)?,
        )]),
    })
}

fn signed(values: &Value, field: &str) -> Result<i32, String> {
    values[field]
        .as_i64()
        .and_then(|v| i32::try_from(v).ok())
        .ok_or_else(|| format!("{field}: signed i32 required"))
}

fn unsigned(value: &Value, field: &str) -> Result<u32, String> {
    value
        .as_u64()
        .and_then(|v| u32::try_from(v).ok())
        .ok_or_else(|| format!("{field}: unsigned u32 required"))
}

fn resolve(tables: &Tables<'_>, table: &str, value: &Value) -> Result<Reference, String> {
    let source_row = value
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .ok_or("required physical reference must be usize")?;
    let id = tables.row(table, source_row)?["Id"]
        .as_str()
        .ok_or("invalid stable Id")?;
    Ok(Reference {
        source_row,
        id: id.into(),
    })
}

fn used(table: &str) -> &'static [&'static str] {
    match table {
        "GrantedEffects" => &["Id", "ActiveSkill"],
        "ActiveSkills" => &["Id", "SkillTotemId", "ActiveSkillTypes"],
        "SkillTotemVariations" => &["SkillTotemsKey", "TotemSkinId", "MonsterVarietiesKey"],
        "MonsterVarieties" => &["Id", "MonsterType", "LifeMultiplier"],
        "MonsterTypes" => &["Id", "Armour", "Evasion", "EnergyShieldFromLife"],
        _ => &["Id"],
    }
}

fn check_columns(input: &VerifiedFacts) -> Result<(), String> {
    for table in TABLES {
        for &field in used(table) {
            let (kind, array, target) = match field {
                "Id" => ("string", false, None),
                "ActiveSkill" => ("foreignrow", false, Some("ActiveSkills")),
                "ActiveSkillTypes" => ("foreignrow", true, Some("ActiveSkillType")),
                "SkillTotemId" | "SkillTotemsKey" => ("enumrow", false, Some("SkillTotems")),
                "MonsterVarietiesKey" => ("foreignrow", false, Some("MonsterVarieties")),
                "MonsterType" => ("foreignrow", false, Some("MonsterTypes")),
                _ => ("i32", false, None),
            };
            super::convert::column(
                input,
                table,
                &[field],
                &json!({"name":field,"type":kind,"array":array,"interval":false,"references":target.map(|t|json!({"table":t}))}),
            )?;
        }
    }
    Ok(())
}
