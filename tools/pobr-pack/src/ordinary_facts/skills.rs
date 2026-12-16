//! Authenticated physical skill facts through the existing ordinary converters.

mod attack_time;
mod receipt;
mod validation;

use std::collections::BTreeMap;

use serde_json::Value;

use super::coverage::Coverage;
use crate::facts::reader::VerifiedFacts;
use crate::skills;

pub(super) const TABLES: [&str; 18] = [
    "BaseItemTypes",
    "SkillGems",
    "GemEffects",
    "GemTags",
    "ItemExperienceTypes",
    "ItemExperiencePerLevel",
    "GrantedEffects",
    "ActiveSkills",
    "ActiveSkillType",
    "GrantedEffectsPerLevel",
    "GrantedEffectStatSets",
    "GrantedEffectStatSetsPerLevel",
    "GrantedEffectLabels",
    "Stats",
    "CostTypes",
    "ItemClasses",
    "WieldableClasses",
    "ActiveSkillWeaponRequirement",
];

pub(super) struct Converted {
    pub base: BTreeMap<String, Vec<u8>>,
    pub receipt: Value,
}

pub(super) fn convert(
    input: &VerifiedFacts,
    _coverage: &mut Coverage,
) -> Result<Converted, String> {
    let source = validation::PhysicalSkills::checked_with_coverage(input, _coverage)?;
    let mut bundle = skills::adapt_skills_from(&source)?;
    let added_attack_times = attack_time::read(input, &source.tables)?;
    let sets = skills::adapt_stat_sets_from(
        &source,
        added_attack_times.as_ref().map(|added| &added.values),
    )?;
    let costs = skills::adapt_cost_types_from(&source)?;

    let mut item_class_ids = Vec::with_capacity(source.tables.len("ItemClasses"));
    for row in 0..source.tables.len("ItemClasses") {
        let raw = source.tables.row("ItemClasses", row)?;
        let id = raw["Id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or_else(|| format!("ItemClasses/{row}: invalid Id"))?;
        item_class_ids.push(id.to_owned());
    }
    let mut wieldable_classes = Vec::with_capacity(source.tables.len("WieldableClasses"));
    for row in 0..source.tables.len("WieldableClasses") {
        let raw = source.tables.row("WieldableClasses", row)?;
        let item_class_row = validation::index(&raw["ItemClass"])?;
        wieldable_classes.push(item_class_ids[item_class_row].clone());
    }
    let collect_wieldables = |values: &[Value]| -> Result<Vec<String>, String> {
        let mut out = Vec::new();
        for item in values {
            let row = validation::index(item)?;
            let class = &wieldable_classes[row];
            if class != "Any" && !out.iter().any(|existing| existing == class) {
                out.push(class.clone());
            }
        }
        Ok(out)
    };
    let mut weapon_requirements =
        Vec::with_capacity(source.tables.len("ActiveSkillWeaponRequirement"));
    for row in 0..source.tables.len("ActiveSkillWeaponRequirement") {
        let raw = source.tables.row("ActiveSkillWeaponRequirement", row)?;
        weapon_requirements.push(collect_wieldables(validation::list(
            &raw["WieldableClasses"],
        )?)?);
    }
    let mut active_weapon_restrictions = Vec::with_capacity(source.tables.len("ActiveSkills"));
    for row in 0..source.tables.len("ActiveSkills") {
        let raw = source.tables.row("ActiveSkills", row)?;
        let req = &raw["WeaponRequirements"];
        let classes = if req.is_null() {
            Vec::new()
        } else {
            weapon_requirements[validation::index(req)?].clone()
        };
        active_weapon_restrictions.push(classes);
    }

    // Same-purpose existing DTO field, directly available in F. The raw wrapper
    // deliberately keeps its historical overlay/default behavior unchanged.
    let mut ignore_minion_types = BTreeMap::new();
    let mut effect_weapon_restrictions = BTreeMap::new();
    let mut effect_support_weapon_restrictions = BTreeMap::new();
    for row in 0..source.tables.len("GrantedEffects") {
        let raw = source.tables.row("GrantedEffects", row)?;
        let id = raw["Id"].as_str().ok_or("invalid effect Id")?;
        ignore_minion_types.insert(
            id,
            raw["IgnoreMinionTypes"]
                .as_bool()
                .ok_or("invalid IgnoreMinionTypes")?,
        );
        let active_req = if raw["ActiveSkill"].is_null() {
            Vec::new()
        } else {
            active_weapon_restrictions[validation::index(&raw["ActiveSkill"])?].clone()
        };
        let support_req = collect_wieldables(validation::list(&raw["SupportWeaponRestrictions"])?)?;
        effect_weapon_restrictions.insert(id, active_req);
        effect_support_weapon_restrictions.insert(id, support_req);
    }
    for effect in &mut bundle.effects {
        effect.ignore_minion_types = *ignore_minion_types
            .get(effect.id.as_str())
            .ok_or_else(|| format!("converted effect has no source: {}", effect.id))?;
        effect.weapon_restrictions = effect_weapon_restrictions
            .remove(effect.id.as_str())
            .ok_or_else(|| format!("converted effect has no weapon source: {}", effect.id))?;
        effect.support_weapon_restrictions = effect_support_weapon_restrictions
            .remove(effect.id.as_str())
            .ok_or_else(|| {
                format!(
                    "converted effect has no support weapon source: {}",
                    effect.id
                )
            })?;
    }
    let types = active_skill_types(&source.tables)?;
    let receipt = receipt::build(
        input,
        &source,
        &bundle,
        &sets.sets,
        added_attack_times.as_ref().map(|added| added.field),
    )?;
    let base = BTreeMap::from([
        ("skill_gems.json".into(), super::pretty_bytes(&bundle.gems)?),
        (
            "granted_effects.json".into(),
            super::pretty_bytes(&bundle.effects)?,
        ),
        (
            "granted_effect_levels.json".into(),
            super::pretty_bytes(&bundle.levels)?,
        ),
        (
            "granted_effect_stat_sets.json".into(),
            super::pretty_bytes(&sets.sets)?,
        ),
        ("cost_types.json".into(), super::pretty_bytes(&costs)?),
        (
            "active_skill_types.json".into(),
            super::pretty_bytes(&types)?,
        ),
    ]);
    Ok(Converted { base, receipt })
}

/// Every `ActiveSkillType` row in row order: its `Id` and 1-based index
/// (row + 1). The skill type names of rules, skill data and PoB build codes
/// (PoB2's `SkillType` enum is this table).
fn active_skill_types(
    tables: &crate::facts::reader::Tables<'_>,
) -> Result<pobr_data::catalog::skill_types::ActiveSkillTypesDef, String> {
    (0..tables.len("ActiveSkillType"))
        .map(|row| {
            let raw = tables.row("ActiveSkillType", row)?;
            let id = raw["Id"]
                .as_str()
                .filter(|id| !id.is_empty())
                .ok_or_else(|| format!("ActiveSkillType row {row}: invalid Id"))?;
            Ok(pobr_data::catalog::skill_types::ActiveSkillTypeDef {
                id: id.into(),
                index: u32::try_from(row + 1).map_err(|e| e.to_string())?,
            })
        })
        .collect()
}
