//! Item-granted skill rules projection (`overlay/item_granted_skills.json`,
//! schema `item_granted_skills/v1`).
//!
//! Derives:
//! - `reservation_free_bases` directly from `facts/tables/ItemInherentSkills.json`
//!   (`NoReservation == true`) joined to `BaseItemTypes.Name`;
//! - curated unique `variants` by resolving each policy entry's `game_mod_id`
//!   through `stat-descriptions/supplement`'s `ModGrantedSkills` -> `SkillGems`
//!   -> `GemEffects` -> `GrantedEffects` (`granted_effect_id`) and resolving its
//!   colliding `skill_name` from `exported_effect_id`'s `ActiveSkills.DisplayedName`,
//!   while validating every declared `base_name` against `BaseItemTypes.Name`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use pobr_data::catalog::item_granted_skills::ItemGrantedSkillVariant;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::facts::reader::{Tables, VerifiedFacts, selected};
use crate::facts::trust::{read_regular, require, strict_json};
use crate::ordinary_facts::compact_bytes;
use crate::raw_source::sha256_hex;
use crate::schema_id;

const GENERATOR: &str = "pobr-pack item_granted_skills";
const POLICY_SCHEMA: &str = "pobr-item-granted-skills-policy/v1";
const FACTS_TABLES: [&str; 7] = [
    "ActiveSkills",
    "BaseItemTypes",
    "GemEffects",
    "GrantedEffects",
    "ItemInherentSkills",
    "Mods",
    "SkillGems",
];
const SUPP_TABLES: [&str; 1] = ["ModGrantedSkills"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VariantSpec {
    item_name: String,
    base_names: Vec<String>,
    game_mod_id: String,
    exported_effect_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    schema: String,
    statement: String,
    variants: Vec<VariantSpec>,
}

#[derive(Serialize)]
struct ItemGrantedSkillsDocument {
    _meta: Value,
    reservation_free_bases: Vec<String>,
    variants: Vec<ItemGrantedSkillVariant>,
}

pub(crate) fn validate_policy_doc(doc: Value) -> Result<(), String> {
    let policy: Policy =
        serde_json::from_value(doc).map_err(|e| format!("item-granted-skills policy: {e}"))?;
    validate_policy(&policy)
}

pub(crate) fn project(
    facts: &mut VerifiedFacts,
    supplement: &selected::Input,
    policy_path: &Path,
) -> Result<Vec<u8>, String> {
    let policy_bytes = read_regular(policy_path)?;
    let policy_sha256 = sha256_hex(&policy_bytes);
    let policy: Policy = serde_json::from_value(strict_json(&policy_bytes)?)
        .map_err(|e| format!("item-granted-skills policy: {e}"))?;
    validate_policy(&policy)?;

    facts.ensure_tables(&FACTS_TABLES)?;
    validate_supplement_columns(supplement)?;

    let facts_tables = Tables::selected(facts, &FACTS_TABLES)?;
    let supp_tables = supplement.tables(&SUPP_TABLES)?;
    let (reservation_free_bases, variants) = project_tables(&facts_tables, &supp_tables, &policy)?;

    let doc = ItemGrantedSkillsDocument {
        _meta: json!({
            "schema": schema_id::ITEM_GRANTED_SKILLS,
            "generator": GENERATOR,
            "game": "poe2",
            "game_patch": facts.game_patch()?,
            "realm": facts.realm()?,
            "facts_manifest_sha256": sha256_hex(&facts.manifest_bytes),
            "supplement_manifest_sha256": sha256_hex(&supplement.manifest_bytes),
            "policy_sha256": policy_sha256,
        }),
        reservation_free_bases,
        variants,
    };
    compact_bytes(&doc)
}

fn validate_policy(policy: &Policy) -> Result<(), String> {
    require(
        policy.schema == POLICY_SCHEMA && !policy.statement.trim().is_empty(),
        "item-granted-skills policy identity mismatch",
    )?;
    require(
        !policy.variants.is_empty(),
        "item-granted-skills policy variants must be non-empty",
    )?;
    let mut seen_mods = BTreeSet::new();
    for spec in &policy.variants {
        require(
            !spec.item_name.trim().is_empty()
                && !spec.game_mod_id.trim().is_empty()
                && !spec.exported_effect_id.trim().is_empty()
                && !spec.base_names.is_empty(),
            "item-granted-skills policy variant has empty required field",
        )?;
        require(
            seen_mods.insert(spec.game_mod_id.as_str()),
            &format!(
                "item-granted-skills policy duplicate game_mod_id {:?}",
                spec.game_mod_id
            ),
        )?;
        let mut seen_bases = BTreeSet::new();
        for base in &spec.base_names {
            require(
                !base.trim().is_empty() && seen_bases.insert(base.as_str()),
                &format!(
                    "item-granted-skills policy variant {:?} has empty or duplicate base_name {:?}",
                    spec.game_mod_id, base
                ),
            )?;
        }
    }
    Ok(())
}

fn validate_supplement_columns(supplement: &selected::Input) -> Result<(), String> {
    for (field, schema) in [
        (
            "Mod",
            json!({"type": "foreignrow", "array": false, "references": {"table": "Mods"}}),
        ),
        (
            "Skill",
            json!({"type": "foreignrow", "array": false, "references": {"table": "SkillGems"}}),
        ),
    ] {
        supplement.column("ModGrantedSkills", field, &schema)?;
    }
    Ok(())
}

fn foreign_row(v: &Value, context: &str) -> Result<usize, String> {
    v.as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| format!("item_granted_skills: {context} must be a non-negative row index"))
}

fn resolve_active_skill_name(
    facts_tables: &Tables<'_>,
    granted_effect_row: usize,
    context: &str,
) -> Result<String, String> {
    let ge = facts_tables.row("GrantedEffects", granted_effect_row)?;
    let active_row = foreign_row(&ge["ActiveSkill"], &format!("{context}.ActiveSkill"))?;
    let active = facts_tables.row("ActiveSkills", active_row)?;
    let name = active["DisplayedName"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| {
            format!(
                "item_granted_skills: {context} ActiveSkills[{active_row}].DisplayedName missing"
            )
        })?;
    Ok(name.to_owned())
}

fn project_tables(
    facts_tables: &Tables<'_>,
    supp_tables: &Tables<'_>,
    policy: &Policy,
) -> Result<(Vec<String>, Vec<ItemGrantedSkillVariant>), String> {
    // 1. Collect all valid BaseItemTypes.Name entries and derive reservation_free_bases.
    let mut known_base_names = BTreeSet::new();
    for row_idx in 0..facts_tables.len("BaseItemTypes") {
        if let Some(name) = facts_tables.row("BaseItemTypes", row_idx)?["Name"].as_str()
            && !name.trim().is_empty()
        {
            known_base_names.insert(name.to_owned());
        }
    }

    let mut reservation_free = BTreeSet::new();
    for row_idx in 0..facts_tables.len("ItemInherentSkills") {
        let row = facts_tables.row("ItemInherentSkills", row_idx)?;
        let no_res = row["NoReservation"].as_bool().ok_or_else(|| {
            format!("item_granted_skills: ItemInherentSkills[{row_idx}].NoReservation must be bool")
        })?;
        if !no_res {
            continue;
        }
        let base_row = foreign_row(
            &row["BaseItemType"],
            &format!("ItemInherentSkills[{row_idx}].BaseItemType"),
        )?;
        let base_name = facts_tables.row("BaseItemTypes", base_row)?["Name"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                format!(
                    "item_granted_skills: BaseItemTypes[{base_row}].Name missing for ItemInherentSkills[{row_idx}]"
                )
            })?;
        reservation_free.insert(base_name.to_owned());
    }
    require(
        !reservation_free.is_empty(),
        "item_granted_skills: ItemInherentSkills yielded zero NoReservation bases",
    )?;

    // 2. Index Mods.Id -> ModGrantedSkills.Skill row and GrantedEffects.Id -> row.
    let mut mod_to_skill: BTreeMap<String, usize> = BTreeMap::new();
    for row_idx in 0..supp_tables.len("ModGrantedSkills") {
        let row = supp_tables.row("ModGrantedSkills", row_idx)?;
        let mod_row = foreign_row(&row["Mod"], &format!("ModGrantedSkills[{row_idx}].Mod"))?;
        let skill_row = foreign_row(&row["Skill"], &format!("ModGrantedSkills[{row_idx}].Skill"))?;
        let mod_id = facts_tables.row("Mods", mod_row)?["Id"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                format!("item_granted_skills: Mods[{mod_row}].Id missing for ModGrantedSkills[{row_idx}]")
            })?;
        require(
            mod_to_skill.insert(mod_id.to_owned(), skill_row).is_none(),
            &format!("item_granted_skills: duplicate ModGrantedSkills row for mod {mod_id:?}"),
        )?;
    }

    let mut granted_effect_rows: BTreeMap<String, usize> = BTreeMap::new();
    for row_idx in 0..facts_tables.len("GrantedEffects") {
        if let Some(id) = facts_tables.row("GrantedEffects", row_idx)?["Id"].as_str()
            && !id.trim().is_empty()
        {
            granted_effect_rows.insert(id.to_owned(), row_idx);
        }
    }

    // 3. Resolve each curated variant against target ModGrantedSkills and GrantedEffects.
    let mut variants = Vec::with_capacity(policy.variants.len());
    for spec in &policy.variants {
        for base in &spec.base_names {
            require(
                known_base_names.contains(base.as_str()),
                &format!(
                    "item_granted_skills: variant {:?} base_name {:?} absent from BaseItemTypes",
                    spec.game_mod_id, base
                ),
            )?;
        }

        let &skill_row = mod_to_skill.get(&spec.game_mod_id).ok_or_else(|| {
            format!(
                "item_granted_skills: game_mod_id {:?} absent from ModGrantedSkills",
                spec.game_mod_id
            )
        })?;
        let skill_gem = facts_tables.row("SkillGems", skill_row)?;
        let gem_effects = skill_gem["GemEffects"].as_array().ok_or_else(|| {
            format!(
                "item_granted_skills: SkillGems[{skill_row}].GemEffects must be array for {:?}",
                spec.game_mod_id
            )
        })?;
        require(
            gem_effects.len() == 1,
            &format!(
                "item_granted_skills: expected exactly 1 GemEffects entry for {:?}, got {}",
                spec.game_mod_id,
                gem_effects.len()
            ),
        )?;
        let gem_effect_row = foreign_row(
            &gem_effects[0],
            &format!("SkillGems[{skill_row}].GemEffects[0]"),
        )?;
        let granted_effect_row = foreign_row(
            &facts_tables.row("GemEffects", gem_effect_row)?["GrantedEffect"],
            &format!("GemEffects[{gem_effect_row}].GrantedEffect"),
        )?;
        let granted_effect_id = facts_tables.row("GrantedEffects", granted_effect_row)?["Id"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                format!(
                    "item_granted_skills: GrantedEffects[{granted_effect_row}].Id missing for {:?}",
                    spec.game_mod_id
                )
            })?
            .to_owned();
        // Verify the resolved item-specific GrantedEffect links to a valid ActiveSkill.
        let _native_name = resolve_active_skill_name(
            facts_tables,
            granted_effect_row,
            &format!("native {granted_effect_id}"),
        )?;

        let &exported_row = granted_effect_rows
            .get(&spec.exported_effect_id)
            .ok_or_else(|| {
                format!(
                    "item_granted_skills: exported_effect_id {:?} absent from GrantedEffects",
                    spec.exported_effect_id
                )
            })?;
        let skill_name = resolve_active_skill_name(
            facts_tables,
            exported_row,
            &format!("exported {}", spec.exported_effect_id),
        )?;

        variants.push(ItemGrantedSkillVariant {
            item_name: spec.item_name.clone(),
            base_names: spec.base_names.clone(),
            skill_name,
            granted_effect_id,
            exported_effect_id: spec.exported_effect_id.clone(),
            game_mod_id: spec.game_mod_id.clone(),
        });
    }

    Ok((reservation_free.into_iter().collect(), variants))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table_doc(name: &str, fields: &[&str], rows: Vec<Value>) -> Value {
        let wrapped: Vec<Value> = rows
            .into_iter()
            .enumerate()
            .map(|(i, values)| json!({"_row": i, "values": values}))
            .collect();
        let columns: Vec<Value> = fields
            .iter()
            .enumerate()
            .map(|(i, field)| {
                json!({
                    "source_column": i,
                    "physical_fields": [field],
                    "schema": {"type": "string"},
                })
            })
            .collect();
        let count = wrapped.len();
        json!({
            "table": name,
            "raw_resource": format!("Data/Balance/{name}.datc64"),
            "row_key": "Physical row",
            "physical_fields": fields,
            "columns": columns,
            "rows": wrapped,
            "validation": {"rows": count, "warnings": [], "schema_row_bytes": 1, "actual_row_bytes": 1},
        })
    }

    fn synthetic_facts() -> (BTreeMap<String, Value>, BTreeMap<String, Value>, Policy) {
        let facts_docs = BTreeMap::from([
            (
                "tables/BaseItemTypes.json".to_owned(),
                table_doc(
                    "BaseItemTypes",
                    &["Name"],
                    vec![
                        json!({"Name": "Portent Amulet"}),
                        json!({"Name": "Absent Amulet"}),
                        json!({"Name": "Ordinary Wand"}),
                        json!({"Name": "Shrouded Vest"}),
                        json!({"Name": "Heroic Armour"}),
                    ],
                ),
            ),
            (
                "tables/ItemInherentSkills.json".to_owned(),
                table_doc(
                    "ItemInherentSkills",
                    &["BaseItemType", "NoReservation"],
                    vec![
                        json!({"BaseItemType": 0, "NoReservation": true}),
                        json!({"BaseItemType": 1, "NoReservation": true}),
                        json!({"BaseItemType": 2, "NoReservation": false}),
                    ],
                ),
            ),
            (
                "tables/Mods.json".to_owned(),
                table_doc(
                    "Mods",
                    &["Id"],
                    vec![
                        json!({"Id": "UniqueGrantsBlinkSand1"}),
                        json!({"Id": "UniqueGrantsHeraldOfAsh1"}),
                    ],
                ),
            ),
            (
                "tables/SkillGems.json".to_owned(),
                table_doc(
                    "SkillGems",
                    &["GemEffects"],
                    vec![json!({"GemEffects": [0]}), json!({"GemEffects": [1]})],
                ),
            ),
            (
                "tables/GemEffects.json".to_owned(),
                table_doc(
                    "GemEffects",
                    &["GrantedEffect"],
                    vec![json!({"GrantedEffect": 0}), json!({"GrantedEffect": 2})],
                ),
            ),
            (
                "tables/GrantedEffects.json".to_owned(),
                table_doc(
                    "GrantedEffects",
                    &["Id", "ActiveSkill"],
                    vec![
                        json!({"Id": "BlinkSandPlayer", "ActiveSkill": 0}),
                        json!({"Id": "BlinkReservationPlayer", "ActiveSkill": 1}),
                        json!({"Id": "UniqueHeraldOfAshPlayer", "ActiveSkill": 2}),
                        json!({"Id": "HeraldOfAshPlayer", "ActiveSkill": 2}),
                    ],
                ),
            ),
            (
                "tables/ActiveSkills.json".to_owned(),
                table_doc(
                    "ActiveSkills",
                    &["DisplayedName"],
                    vec![
                        json!({"DisplayedName": "Sand Blink"}),
                        json!({"DisplayedName": "Blink"}),
                        json!({"DisplayedName": "Herald of Ash"}),
                    ],
                ),
            ),
        ]);
        let supp_docs = BTreeMap::from([(
            "tables/ModGrantedSkills.json".to_owned(),
            table_doc(
                "ModGrantedSkills",
                &["Mod", "Skill"],
                vec![json!({"Mod": 0, "Skill": 0}), json!({"Mod": 1, "Skill": 1})],
            ),
        )]);
        let policy = Policy {
            schema: POLICY_SCHEMA.into(),
            statement: "test policy".into(),
            variants: vec![
                VariantSpec {
                    item_name: "The Coming Calamity".into(),
                    base_names: vec!["Heroic Armour".into()],
                    game_mod_id: "UniqueGrantsHeraldOfAsh1".into(),
                    exported_effect_id: "HeraldOfAshPlayer".into(),
                },
                VariantSpec {
                    item_name: "Sands of Silk".into(),
                    base_names: vec!["Shrouded Vest".into()],
                    game_mod_id: "UniqueGrantsBlinkSand1".into(),
                    exported_effect_id: "BlinkReservationPlayer".into(),
                },
            ],
        };
        (facts_docs, supp_docs, policy)
    }

    #[test]
    fn projects_no_reservation_bases_and_curated_variants_from_facts() {
        let (facts_docs, supp_docs, policy) = synthetic_facts();
        validate_policy(&policy).unwrap();
        let facts_tables = Tables::selected_documents(&facts_docs, &FACTS_TABLES).unwrap();
        let supp_tables = Tables::selected_documents(&supp_docs, &SUPP_TABLES).unwrap();

        let (bases, variants) = project_tables(&facts_tables, &supp_tables, &policy).unwrap();
        assert_eq!(bases, vec!["Absent Amulet", "Portent Amulet"]);
        assert_eq!(
            variants,
            vec![
                ItemGrantedSkillVariant {
                    item_name: "The Coming Calamity".into(),
                    base_names: vec!["Heroic Armour".into()],
                    skill_name: "Herald of Ash".into(),
                    granted_effect_id: "UniqueHeraldOfAshPlayer".into(),
                    exported_effect_id: "HeraldOfAshPlayer".into(),
                    game_mod_id: "UniqueGrantsHeraldOfAsh1".into(),
                },
                ItemGrantedSkillVariant {
                    item_name: "Sands of Silk".into(),
                    base_names: vec!["Shrouded Vest".into()],
                    skill_name: "Blink".into(),
                    granted_effect_id: "BlinkSandPlayer".into(),
                    exported_effect_id: "BlinkReservationPlayer".into(),
                    game_mod_id: "UniqueGrantsBlinkSand1".into(),
                },
            ]
        );
    }

    #[test]
    fn rejects_unknown_base_or_unmapped_mod() {
        let (facts_docs, supp_docs, mut policy) = synthetic_facts();
        let facts_tables = Tables::selected_documents(&facts_docs, &FACTS_TABLES).unwrap();
        let supp_tables = Tables::selected_documents(&supp_docs, &SUPP_TABLES).unwrap();

        policy.variants[0].base_names = vec!["Missing Base".into()];
        assert!(
            project_tables(&facts_tables, &supp_tables, &policy)
                .unwrap_err()
                .contains("Missing Base")
        );

        let (facts_docs, supp_docs, mut policy) = synthetic_facts();
        let facts_tables = Tables::selected_documents(&facts_docs, &FACTS_TABLES).unwrap();
        let supp_tables = Tables::selected_documents(&supp_docs, &SUPP_TABLES).unwrap();
        policy.variants[0].game_mod_id = "UnknownMod1".into();
        assert!(
            project_tables(&facts_tables, &supp_tables, &policy)
                .unwrap_err()
                .contains("UnknownMod1")
        );
    }
}
