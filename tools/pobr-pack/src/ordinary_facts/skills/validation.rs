//! Strict physical-input checks before using the deliberately tolerant raw converters.

use std::collections::BTreeSet;

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::facts::reader::{Tables, VerifiedFacts};
use crate::skills::SkillTables;

use super::super::convert::column;
use super::super::coverage::{Action, Coverage, Issue};

pub(super) const FIELDS: [(&str, &str); 18] = [
    ("BaseItemTypes", "Id Name"),
    (
        "SkillGems",
        "BaseItemType GemType GemColour MinLevelReq StrengthRequirementPercent DexterityRequirementPercent IntelligenceRequirementPercent GemEffects ItemExperienceType",
    ),
    (
        "GemEffects",
        "Id GrantedEffect AdditionalGrantedEffects GemTags",
    ),
    ("GemTags", "Id"),
    ("ItemExperienceTypes", "Id"),
    (
        "ItemExperiencePerLevel",
        "ItemExperienceType ItemCurrentLevel Level",
    ),
    (
        "GrantedEffects",
        "Id IsSupport ActiveSkill CastTime AllowedActiveSkillTypes AddedActiveSkillTypes ExcludedActiveSkillTypes CannotBeSupported SupportsGemsOnly IgnoreMinionTypes StatSet AdditionalStatSets CostTypes SupportWeaponRestrictions",
    ),
    (
        "ActiveSkills",
        "Id DisplayedName ActiveSkillTypes WeaponRequirements",
    ),
    ("ActiveSkillType", "Id"),
    (
        "GrantedEffectsPerLevel",
        "GrantedEffect Level Cooldown AttackTime CostAmounts AttackSpeedMultiplier CostMultiplier Reservation StoredUses",
    ),
    (
        "GrantedEffectStatSets",
        "Id Label BaseEffectiveness IncrementalEffectiveness DamageIncrementalEffectiveness ImplicitStats ConstantStats ConstantStatsValues IgnoredStats",
    ),
    (
        "GrantedEffectStatSetsPerLevel",
        "StatSet GemLevel FloatStats BaseResolvedValues FloatStatsValues AdditionalStats AdditionalStatsValues AdditionalFlags BaseMultiplier SpellCritChance AttackCritChance",
    ),
    ("GrantedEffectLabels", "Text"),
    ("Stats", "Id"),
    ("CostTypes", "Id Divisor PerMinute"),
    ("ItemClasses", "Id"),
    ("WieldableClasses", "ItemClass"),
    ("ActiveSkillWeaponRequirement", "WieldableClasses"),
];

pub(super) struct PhysicalSkills<'a> {
    pub tables: Tables<'a>,
    pub reservation_multiplier_field: &'static str,
    pub optional_level_multiplier: bool,
    pub isolated_gems: BTreeSet<usize>,
}

impl<'a> PhysicalSkills<'a> {
    pub fn checked_with_coverage(
        input: &'a VerifiedFacts,
        coverage: &mut Coverage,
    ) -> Result<Self, String> {
        let tables = Tables::selected(input, &super::TABLES)?;
        let mut isolated_gems = BTreeSet::new();
        for (table, fields) in FIELDS {
            for field in fields.split_whitespace() {
                let (mut kind, array, target) = schema(field);
                if table == "SkillGems" && field == "GemType" {
                    kind = super::super::convert::check_gem_type_column(input)?;
                } else {
                    let references = target.map(|table| json!({"table":table}));
                    column(
                        input,
                        table,
                        &[field],
                        &json!({
                            "name":field, "type":kind, "array":array,
                            "interval":false, "references":references
                        }),
                    )?;
                }
                for row in 0..tables.len(table) {
                    let value = &tables.row(table, row)?[field];
                    let mut invalid_reference = false;
                    let mut check_scalar = |value: &Value| {
                        scalar(&tables, field, kind, target, value).inspect_err(|_| {
                            invalid_reference = kind == "foreignrow" && index(value).is_err();
                        })
                    };
                    let checked = if array {
                        list(value).and_then(|values| values.iter().try_for_each(&mut check_scalar))
                    } else {
                        check_scalar(value)
                    };
                    if let Err(error) = checked {
                        let message = format!("{table}/{row}.{field}: {error}");
                        // Missing foreign-key targets stay fatal, even on isolated gems.
                        if table == "SkillGems"
                            && (target.is_none()
                                || (field != "BaseItemType" && invalid_reference)
                                || (array && !value.is_array()))
                        {
                            coverage.decide(
                                gem_issue(&tables, row, "gem-invalid-field", message)?
                                    .observed("field", field)
                                    .observed("value", value.clone()),
                            )?;
                            isolated_gems.insert(row);
                            // A malformed link must not hide a later dangling reference.
                            if array {
                                for link in value
                                    .as_array()
                                    .into_iter()
                                    .flatten()
                                    .filter(|link| index(link).is_ok())
                                {
                                    scalar(&tables, field, kind, target, link).map_err(
                                        |error| format!("{table}/{row}.{field}: {error}"),
                                    )?;
                                }
                            }
                        } else {
                            return Err(message);
                        }
                    }
                }
            }
        }
        // PoE2 1.0 renamed GrantedEffectsPerLevel.EffectOnPlayer -> ReservationMultiplier.
        let reservation_multiplier_field = check_reservation_multiplier_column(input)?;
        for row in 0..tables.len("GrantedEffectsPerLevel") {
            let value = &tables.row("GrantedEffectsPerLevel", row)?[reservation_multiplier_field];
            scalar(&tables, reservation_multiplier_field, "i32", None, value).map_err(|e| {
                format!("GrantedEffectsPerLevel/{row}.{reservation_multiplier_field}: {e}")
            })?;
        }
        // Legacy GPL snapshots may carry this optional fallback. F does not.
        // Check it when declared rather than requiring an invented column or
        // allowing an unvalidated value to reach the shared serde row.
        let doc = &input.documents["tables/GrantedEffectsPerLevel.json"];
        let optional = doc["columns"]
            .as_array()
            .ok_or("missing columns")?
            .iter()
            .find(|c| c["physical_fields"] == json!(["BaseMultiplier"]));
        if list(&doc["physical_fields"])?.contains(&json!("BaseMultiplier")) && optional.is_none() {
            return Err("GrantedEffectsPerLevel: invalid BaseMultiplier column mapping".into());
        }
        if let Some(c) = optional {
            let kind = c["schema"]["type"]
                .as_str()
                .ok_or("invalid BaseMultiplier type")?;
            if !matches!(kind, "i32" | "f32") {
                return Err("GrantedEffectsPerLevel.BaseMultiplier must be numeric".into());
            }
            column(
                input,
                "GrantedEffectsPerLevel",
                &["BaseMultiplier"],
                &json!({
                    "name":"BaseMultiplier", "type":kind, "array":false,
                    "interval":false, "references":null
                }),
            )?;
            for row in 0..tables.len("GrantedEffectsPerLevel") {
                let value = &tables.row("GrantedEffectsPerLevel", row)?["BaseMultiplier"];
                if !value.is_null() {
                    scalar(&tables, "BaseMultiplier", kind, None, value)
                        .map_err(|e| format!("GrantedEffectsPerLevel/{row}.BaseMultiplier: {e}"))?;
                }
            }
        }
        validate_joins(&tables, coverage, &mut isolated_gems)?;
        Ok(Self {
            tables,
            reservation_multiplier_field,
            optional_level_multiplier: optional.is_some(),
            isolated_gems,
        })
    }
}

impl SkillTables for PhysicalSkills<'_> {
    fn read_table<T: DeserializeOwned>(&self, table: &str) -> Result<Vec<T>, String> {
        let fields = FIELDS
            .iter()
            .find(|(name, _)| *name == table)
            .ok_or_else(|| format!("unselected skills table: {table}"))?
            .1;
        (0..self.tables.len(table))
            .filter(|row| table != "SkillGems" || !self.isolated_gems.contains(row))
            .map(|index| {
                let raw = self.tables.row(table, index)?;
                let mut row = serde_json::Map::new();
                for field in fields.split_whitespace() {
                    row.insert(field.into(), raw[field].clone());
                }
                if table == "GrantedEffectsPerLevel" {
                    row.insert(
                        self.reservation_multiplier_field.into(),
                        raw[self.reservation_multiplier_field].clone(),
                    );
                    if self.optional_level_multiplier {
                        row.insert("BaseMultiplier".into(), raw["BaseMultiplier"].clone());
                    }
                }
                // Tables::selected has already proved _row == index. Never copy a
                // values._index over this identity, or use the stable Id as an index.
                row.insert("_index".into(), json!(index));
                serde_json::from_value(Value::Object(row))
                    .map_err(|error| format!("{table}/{index}: typed skill row: {error}"))
            })
            .collect()
    }
}

fn check_reservation_multiplier_column(input: &VerifiedFacts) -> Result<&'static str, String> {
    for name in ["ReservationMultiplier", "EffectOnPlayer"] {
        let contract = json!({
            "name": name,
            "type": "i32",
            "array": false,
            "interval": false,
            "references": null,
        });
        if column(input, "GrantedEffectsPerLevel", &[name], &contract).is_ok() {
            return Ok(name);
        }
    }
    Err(
        "GrantedEffectsPerLevel: source schema mismatch (expected ReservationMultiplier or EffectOnPlayer i32)"
            .into(),
    )
}

fn schema(field: &str) -> (&'static str, bool, Option<&'static str>) {
    match field {
        "Id" | "Name" | "DisplayedName" | "Text" => ("string", false, None),
        "IsSupport" | "CannotBeSupported" | "SupportsGemsOnly" | "IgnoreMinionTypes"
        | "PerMinute" => ("bool", false, None),
        "BaseItemType" => ("foreignrow", false, Some("BaseItemTypes")),
        "GemEffects" => ("foreignrow", true, Some("GemEffects")),
        "ItemExperienceType" => ("foreignrow", false, Some("ItemExperienceTypes")),
        "GrantedEffect" => ("foreignrow", false, Some("GrantedEffects")),
        "AdditionalGrantedEffects" => ("foreignrow", true, Some("GrantedEffects")),
        "GemTags" => ("foreignrow", true, Some("GemTags")),
        "ActiveSkill" => ("foreignrow", false, Some("ActiveSkills")),
        "AllowedActiveSkillTypes"
        | "AddedActiveSkillTypes"
        | "ExcludedActiveSkillTypes"
        | "ActiveSkillTypes" => ("foreignrow", true, Some("ActiveSkillType")),
        "StatSet" => ("foreignrow", false, Some("GrantedEffectStatSets")),
        "AdditionalStatSets" => ("foreignrow", true, Some("GrantedEffectStatSets")),
        "CostTypes" => ("foreignrow", true, Some("CostTypes")),
        "ItemClass" => ("foreignrow", false, Some("ItemClasses")),
        "WieldableClasses" | "SupportWeaponRestrictions" => {
            ("foreignrow", true, Some("WieldableClasses"))
        }
        "WeaponRequirements" => ("foreignrow", false, Some("ActiveSkillWeaponRequirement")),
        "Label" => ("foreignrow", false, Some("GrantedEffectLabels")),
        "ImplicitStats" | "ConstantStats" | "IgnoredStats" | "FloatStats" | "AdditionalStats"
        | "AdditionalFlags" => ("foreignrow", true, Some("Stats")),
        "BaseEffectiveness" | "IncrementalEffectiveness" | "DamageIncrementalEffectiveness" => {
            ("f32", false, None)
        }
        "FloatStatsValues" => ("f32", true, None),
        "CostAmounts" | "ConstantStatsValues" | "BaseResolvedValues" | "AdditionalStatsValues" => {
            ("i32", true, None)
        }
        _ => ("i32", false, None),
    }
}

fn scalar(
    tables: &Tables<'_>,
    field: &str,
    kind: &str,
    target: Option<&str>,
    value: &Value,
) -> Result<(), String> {
    if value.is_null()
        && matches!(
            field,
            "ActiveSkill" | "WeaponRequirements" | "Label" | "DisplayedName"
        )
    {
        return Ok(());
    }
    match kind {
        "foreignrow" => {
            let row = index(value)?;
            // All consumed numeric FK DTOs are at most u32.
            u32::try_from(row).map_err(|_| "reference exceeds u32")?;
            tables.row(target.ok_or("missing foreign key target")?, row)?;
        }
        "string" if value.is_string() => (),
        "bool" if value.is_boolean() => (),
        "i32" | "enumrow" => {
            let number = value
                .as_i64()
                .and_then(|v| i32::try_from(v).ok())
                .ok_or("expected signed i32")?;
            if matches!(
                field,
                "GemType"
                    | "GemColour"
                    | "MinLevelReq"
                    | "StrengthRequirementPercent"
                    | "DexterityRequirementPercent"
                    | "IntelligenceRequirementPercent"
                    | "ItemCurrentLevel"
                    | "Level"
                    | "GemLevel"
                    | "CastTime"
                    | "Cooldown"
                    | "AttackTime"
                    | "CostAmounts"
                    | "StoredUses"
            ) && number < 0
            {
                return Err("negative value for unsigned ordinary field".into());
            }
        }
        "f32"
            if value
                .as_f64()
                .is_some_and(|v| v.is_finite() && v.abs() <= f64::from(f32::MAX)) => {}
        _ => return Err(format!("expected {kind}, got {value}")),
    }
    Ok(())
}

pub(super) fn list(value: &Value) -> Result<&[Value], String> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| "expected array".into())
}

pub(super) fn index(value: &Value) -> Result<usize, String> {
    value
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .ok_or_else(|| format!("invalid physical reference: {value}"))
}

fn gem_issue(
    tables: &Tables<'_>,
    row: usize,
    kind: &'static str,
    message: String,
) -> Result<Issue, String> {
    let raw = tables.row("SkillGems", row)?;
    let base_row = index(&raw["BaseItemType"])?;
    let base = tables.row("BaseItemTypes", base_row)?;
    let action = if crate::is_placeholder(base["Name"].as_str().ok_or("invalid base Name")?) {
        Action::Listed
    } else {
        Action::Quarantined
    };
    Ok(Issue::new(
        kind,
        base["Id"].as_str().ok_or("invalid base Id")?,
        action,
        message,
    )
    .observed("source_row", row)
    .observed("base_source_row", base_row))
}

fn validate_joins(
    tables: &Tables<'_>,
    coverage: &mut Coverage,
    isolated_gems: &mut BTreeSet<usize>,
) -> Result<(), String> {
    let mut bases = BTreeSet::new();
    for row in 0..tables.len("SkillGems") {
        let raw = tables.row("SkillGems", row)?;
        if !bases.insert(index(&raw["BaseItemType"])?) {
            return Err(format!("SkillGems/{row}: duplicate BaseItemType"));
        }
        // Malformed links were isolated at the field check above.
        if let Some(variants) = raw["GemEffects"].as_array()
            && variants.iter().all(|link| index(link).is_ok())
            && variants.len() != 1
        {
            coverage.decide(
                gem_issue(
                    tables,
                    row,
                    "gem-effects-count",
                    format!("SkillGems/{row}: expected exactly one GemEffects reference"),
                )?
                .observed("count", variants.len())
                .observed("gem_effects", raw["GemEffects"].clone()),
            )?;
            isolated_gems.insert(row);
        }
    }
    for (table, key, level) in [
        (
            "ItemExperiencePerLevel",
            "ItemExperienceType",
            "ItemCurrentLevel",
        ),
        ("GrantedEffectsPerLevel", "GrantedEffect", "Level"),
        ("GrantedEffectStatSetsPerLevel", "StatSet", "GemLevel"),
    ] {
        let mut seen = BTreeSet::new();
        for row in 0..tables.len(table) {
            let raw = tables.row(table, row)?;
            let identity = (index(&raw[key])?, index(&raw[level])?);
            if !seen.insert(identity) {
                return Err(format!("{table}/{row}: duplicate ({key}, {level}) key"));
            }
            if table == "GrantedEffectsPerLevel" {
                let effect = tables.row("GrantedEffects", identity.0)?;
                paired(table, row, &raw["CostAmounts"], &effect["CostTypes"])?;
            }
        }
    }
    for (table, left, right) in [
        (
            "GrantedEffectStatSets",
            "ConstantStats",
            "ConstantStatsValues",
        ),
        (
            "GrantedEffectStatSetsPerLevel",
            "FloatStats",
            "BaseResolvedValues",
        ),
        (
            "GrantedEffectStatSetsPerLevel",
            "FloatStats",
            "FloatStatsValues",
        ),
        (
            "GrantedEffectStatSetsPerLevel",
            "AdditionalStats",
            "AdditionalStatsValues",
        ),
    ] {
        for row in 0..tables.len(table) {
            let raw = tables.row(table, row)?;
            paired(table, row, &raw[left], &raw[right])
                .map_err(|e| format!("{left}/{right}: {e}"))?;
        }
    }
    Ok(())
}

fn paired(table: &str, row: usize, left: &Value, right: &Value) -> Result<(), String> {
    if list(left)?.len() != list(right)?.len() {
        return Err(format!("{table}/{row}: paired array length mismatch"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    use serde_json::json;

    use super::{check_reservation_multiplier_column, scalar};
    use crate::facts::reader::{Tables, VerifiedFacts};

    #[test]
    fn scalar_accepts_non_negative_enumrow_gem_type_and_rejects_invalid_values() {
        let facts = VerifiedFacts {
            root: PathBuf::new(),
            manifest: json!({}),
            manifest_bytes: Vec::new(),
            documents: BTreeMap::new(),
            bytes: BTreeMap::new(),
        };
        let tables = Tables::selected(&facts, &[]).unwrap();
        for good in [json!(0), json!(1), json!(2)] {
            assert!(scalar(&tables, "GemType", "enumrow", None, &good).is_ok());
        }
        for bad in [json!(-1), json!("active"), json!(true), json!(null)] {
            assert!(scalar(&tables, "GemType", "enumrow", None, &bad).is_err());
        }
    }

    #[test]
    fn reservation_multiplier_column_accepts_1_0_and_legacy_names() {
        let make = |field: &str, ty: &str| {
            let mut documents = BTreeMap::new();
            documents.insert(
                "tables/GrantedEffectsPerLevel.json".into(),
                json!({
                    "columns": [{
                        "physical_fields": [field],
                        "schema": {
                            "name": field,
                            "type": ty,
                            "array": false,
                            "interval": false,
                            "references": null,
                        }
                    }]
                }),
            );
            VerifiedFacts {
                root: PathBuf::new(),
                manifest: json!({}),
                manifest_bytes: Vec::new(),
                documents,
                bytes: BTreeMap::new(),
            }
        };
        assert_eq!(
            check_reservation_multiplier_column(&make("ReservationMultiplier", "i32")),
            Ok("ReservationMultiplier")
        );
        assert_eq!(
            check_reservation_multiplier_column(&make("EffectOnPlayer", "i32")),
            Ok("EffectOnPlayer")
        );
        assert!(
            check_reservation_multiplier_column(&make("ReservationMultiplier", "f32")).is_err()
        );
        assert!(check_reservation_multiplier_column(&make("Other", "i32")).is_err());
    }
}
