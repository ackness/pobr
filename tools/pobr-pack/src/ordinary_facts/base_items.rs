//! Physical base-item facts joined into the existing ordinary item DTOs.

pub(super) mod compatibility;
pub(super) mod inheritance;

use std::collections::BTreeMap;

use pobr_data::catalog::{ArmourBaseStats, BaseItemDef, UtilityBaseStats, WeaponBaseStats};
use serde_json::{Value, json};

use super::convert::{column, resolve, resolve_list, text, u32_value};
use crate::facts::reader::{Tables, VerifiedFacts};

pub(super) const TABLES: [&str; 11] = [
    "BaseItemTypes",
    "ItemClasses",
    "Tags",
    "Mods",
    "WeaponTypes",
    "ArmourTypes",
    "ShieldTypes",
    "ItemSpirit",
    "AttributeRequirements",
    "Flasks",
    "ComponentCharges",
];

const FIELDS: [(&str, &[&str]); 11] = [
    (
        "BaseItemTypes",
        &[
            "Id",
            "Name",
            "ItemClass",
            "DropLevel",
            "Width",
            "Height",
            "Tags",
            "Implicit_Mods",
            "ModDomain",
        ],
    ),
    ("ItemClasses", &["Id"]),
    ("Tags", &["Id"]),
    ("Mods", &["Id"]),
    (
        "WeaponTypes",
        &[
            "BaseItemType",
            "DamageMin",
            "DamageMax",
            "Speed",
            "CritChance",
            "RangeMax",
            "ReloadTime",
        ],
    ),
    (
        "ArmourTypes",
        &[
            "BaseItemType",
            "Armour",
            "Evasion",
            "EnergyShield",
            "Ward",
            "IncreasedMovementSpeed",
        ],
    ),
    ("ShieldTypes", &["BaseItemType", "Block"]),
    ("ItemSpirit", &["BaseItemType", "SpiritGranted"]),
    (
        "AttributeRequirements",
        &["BaseItemType", "ReqStr", "ReqDex", "ReqInt"],
    ),
    (
        "Flasks",
        &["BaseItemType", "RecoveryTime", "LifePerUse", "ManaPerUse"],
    ),
    (
        "ComponentCharges",
        &["BaseItemTypesKey", "MaxCharges", "PerCharge"],
    ),
];

pub(super) fn convert(input: &VerifiedFacts) -> Result<Vec<BaseItemDef>, String> {
    let tables = Tables::selected(input, &TABLES)?;
    check_columns(input)?;
    let weapons = components(&tables, "WeaponTypes", |row| {
        let min = number(row, "DamageMin")?;
        let max = number(row, "DamageMax")?;
        if min > max {
            return Err(format!("bad damage range {min}..{max}"));
        }
        let reload = number(row, "ReloadTime")?;
        Ok(WeaponBaseStats {
            physical_min: min,
            physical_max: max,
            speed_ms: number(row, "Speed")?,
            crit_chance: number(row, "CritChance")?,
            range: number(row, "RangeMax")?,
            reload_time_ms: (reload != 0).then_some(reload),
        })
    })?;
    let mut armours = components(&tables, "ArmourTypes", |row| {
        let movement = row["IncreasedMovementSpeed"]
            .as_i64()
            .and_then(|value| i32::try_from(value).ok())
            .ok_or("IncreasedMovementSpeed must be signed i32")?;
        Ok(ArmourBaseStats {
            armour: number(row, "Armour")?,
            evasion: number(row, "Evasion")?,
            energy_shield: number(row, "EnergyShield")?,
            ward: number(row, "Ward")?,
            block_chance: None,
            movement_penalty: (movement != 0).then(|| -f64::from(movement) / 10000.0),
        })
    })?;
    let shields = components(&tables, "ShieldTypes", |row| number(row, "Block"))?;
    for (base, block) in &shields {
        // All 203 shield rows in the pinned F have ArmourTypes. A future unmatched
        // row cannot prove zero defences, so it must not manufacture an armour shell.
        let armour = armours
            .get_mut(base)
            .ok_or_else(|| format!("ShieldTypes: BaseItemTypes/{base} has no ArmourTypes row"))?;
        armour.block_chance = Some(f64::from(*block));
    }
    let spirits = components(&tables, "ItemSpirit", |row| number(row, "SpiritGranted"))?;
    let requirements = components(&tables, "AttributeRequirements", |row| {
        Ok([
            number(row, "ReqStr")?,
            number(row, "ReqDex")?,
            number(row, "ReqInt")?,
        ])
    })?;
    let utility = utilities(&tables)?;
    let mut bases = Vec::new();
    for source_row in 0..tables.len("BaseItemTypes") {
        let raw = tables.row("BaseItemTypes", source_row)?;
        let base = (|| {
            let id = text(&raw["Id"])?;
            // The existing RawBaseItem contract requires a string. F has no null
            // names; null must fail rather than becoming a fabricated empty name.
            let name = text(&raw["Name"]).map_err(|e| format!("Name: {e}"))?;
            let item_class = resolve(&tables, "ItemClasses", &raw["ItemClass"], "Id")?;
            // Existing BaseItemDef semantics: no requirement row means no base requirement.
            let [req_str, req_dex, req_int] =
                requirements.get(&source_row).copied().unwrap_or([0; 3]);
            Ok(BaseItemDef {
                id: id.into(),
                name: name.into(),
                item_class,
                drop_level: number(raw, "DropLevel")?,
                width: u8::try_from(number(raw, "Width")?).map_err(|_| "Width exceeds u8")?,
                height: u8::try_from(number(raw, "Height")?).map_err(|_| "Height exceeds u8")?,
                tags: resolve_list(&tables, "Tags", &raw["Tags"])
                    .map_err(|e| format!("Tags: {e}"))?,
                implicits: resolve_list(&tables, "Mods", &raw["Implicit_Mods"])
                    .map_err(|e| format!("Implicit_Mods: {e}"))?,
                mod_domain: number(raw, "ModDomain")?,
                weapon: weapons.get(&source_row).cloned(),
                armour: armours.get(&source_row).cloned(),
                spirit: spirits.get(&source_row).copied(),
                utility: utility.get(&source_row).cloned(),
                charm_buff: Vec::new(),
                req_str,
                req_dex,
                req_int,
            })
        })()
        .map_err(|error: String| format!("BaseItemTypes/{source_row} ({}): {error}", raw["Id"]))?;
        if !crate::is_placeholder(&base.name) {
            bases.push(base);
        }
    }
    bases.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(bases)
}

fn number(row: &Value, field: &str) -> Result<u32, String> {
    u32_value(&row[field]).map_err(|error| format!("{field}: {error}"))
}

/// Component row order has no relationship to BaseItemTypes physical row order.
fn components<T>(
    tables: &Tables<'_>,
    table: &str,
    convert: impl Fn(&Value) -> Result<T, String>,
) -> Result<BTreeMap<usize, T>, String> {
    let mut values = BTreeMap::new();
    for source_row in 0..tables.len(table) {
        let raw = tables.row(table, source_row)?;
        let base = base_reference(tables, &raw["BaseItemType"])
            .map_err(|error| format!("{table}/{source_row}: {error}"))?;
        let value = convert(raw).map_err(|error| format!("{table}/{source_row}: {error}"))?;
        if values.insert(base, value).is_some() {
            return Err(format!(
                "{table}/{source_row}: duplicate BaseItemTypes/{base} join"
            ));
        }
    }
    Ok(values)
}

fn base_reference(tables: &Tables<'_>, value: &Value) -> Result<usize, String> {
    let base = value
        .as_u64()
        .and_then(|value| usize::try_from(value).ok())
        .ok_or_else(|| format!("invalid BaseItemTypes physical reference: {value}"))?;
    tables.row("BaseItemTypes", base)?;
    Ok(base)
}

fn utilities(tables: &Tables<'_>) -> Result<BTreeMap<usize, UtilityBaseStats>, String> {
    let mut base_ids = BTreeMap::new();
    for row in 0..tables.len("BaseItemTypes") {
        base_ids.insert(text(&tables.row("BaseItemTypes", row)?["Id"])?, row);
    }
    let mut charges = BTreeMap::new();
    for source_row in 0..tables.len("ComponentCharges") {
        let raw = tables.row("ComponentCharges", source_row)?;
        let id = text(&raw["BaseItemTypesKey"])?;
        let base = *base_ids.get(id).ok_or_else(|| {
            format!("ComponentCharges/{source_row}: unresolved BaseItemTypes.Id {id}")
        })?;
        let value = (number(raw, "MaxCharges")?, number(raw, "PerCharge")?);
        if charges.insert(base, value).is_some() {
            return Err(format!(
                "ComponentCharges/{source_row}: duplicate BaseItemTypes.Id {id}"
            ));
        }
    }
    components(tables, "Flasks", |raw| {
        let base = base_reference(tables, &raw["BaseItemType"])?;
        let (maximum, per_use) = charges
            .get(&base)
            .copied()
            .ok_or_else(|| format!("BaseItemTypes/{base}: missing ComponentCharges row"))?;
        Ok(UtilityBaseStats {
            duration: f64::from(number(raw, "RecoveryTime")?) / 10.0,
            life: f64::from(number(raw, "LifePerUse")?),
            mana: f64::from(number(raw, "ManaPerUse")?),
            charges_max: f64::from(maximum),
            charges_used: f64::from(per_use),
        })
    })
}

fn check_columns(input: &VerifiedFacts) -> Result<(), String> {
    for (table, fields) in FIELDS {
        for &field in fields {
            let (kind, array, target) = match (table, field) {
                (_, "Id" | "Name") => ("string", false, None),
                (_, "BaseItemType") => {
                    ("foreignrow", false, Some(json!({"table":"BaseItemTypes"})))
                }
                (_, "BaseItemTypesKey") => (
                    "string",
                    false,
                    Some(json!({"table":"BaseItemTypes","column":"Id"})),
                ),
                (_, "ItemClass") => ("foreignrow", false, Some(json!({"table":"ItemClasses"}))),
                (_, "Tags") => ("foreignrow", true, Some(json!({"table":"Tags"}))),
                (_, "Implicit_Mods") => ("foreignrow", true, Some(json!({"table":"Mods"}))),
                (_, "ModDomain") => ("enumrow", false, Some(json!({"table":"ModDomains"}))),
                _ => ("i32", false, None),
            };
            column(
                input,
                table,
                &[field],
                &json!({"name":field,"type":kind,"array":array,"interval":false,"references":target}),
            )?;
        }
    }
    Ok(())
}
