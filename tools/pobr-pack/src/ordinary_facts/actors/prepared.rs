//! Existing actor fields from target relationships and explicitly declared vocabulary.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::projection::Projected;
use crate::facts::reader::{Tables, VerifiedFacts, selected};
use crate::ordinary_facts::convert::column;
use crate::raw_source::sha256_hex;

pub(super) const FIELDS: [&str; 4] = [
    "monster_category",
    "weapon_type1",
    "weapon_type2",
    "base_damage_ignores_attack_speed",
];
const FLAG_MEANING: &str = "bb52-MonsterTypes-column8-Flag0-as-BaseDamageIgnoresAttackSpeed/v1";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Policy {
    category_vocabulary: BTreeMap<String, String>,
    weapon_vocabulary: BTreeMap<String, String>,
    non_weapon_classes: Vec<String>,
    damage_flag_interpretation: String,
}

impl Policy {
    pub fn validate(&self) -> Result<(), String> {
        let category: BTreeMap<String, String> = [
            ("eldritch", "Eldritch"),
            ("demon", "Demon"),
            ("construct", "Construct"),
            ("undead", "Undead"),
            ("beast", "Beast"),
            ("humanoid", "Humanoid"),
        ]
        .into_iter()
        .map(|(a, b)| (a.into(), b.into()))
        .collect();
        let mut weapon: BTreeMap<String, String> = [
            "Claw",
            "Dagger",
            "Wand",
            "One Hand Sword",
            "One Hand Axe",
            "One Hand Mace",
            "Crossbow",
            "Bow",
            "Staff",
            "Warstaff",
            "Two Hand Sword",
            "Two Hand Axe",
            "Two Hand Mace",
            "Shield",
            "Flail",
            "Spear",
            "Talisman",
        ]
        .into_iter()
        .map(|s| (s.into(), s.into()))
        .collect();
        weapon.extend([
            ("Buckler".into(), "Shield".into()),
            ("CrestShield".into(), "Shield".into()),
            ("FishingRod".into(), "Fishing Rod".into()),
            ("Sceptre".into(), "One Hand Mace".into()),
            ("Targe".into(), "Shield".into()),
            ("TowerShield".into(), "Shield".into()),
            ("Unarmed".into(), "None".into()),
        ]);
        if self.category_vocabulary != category
            || self.weapon_vocabulary != weapon
            || self.non_weapon_classes
                != [
                    "Quiver",
                    "VisualBowArrow",
                    "VisualCrossbowBolt",
                    "VisualTrapDetonator",
                ]
            || self.damage_flag_interpretation != FLAG_MEANING
        {
            return Err("unsupported prepared actor vocabulary/flag interpretation".into());
        }
        Ok(())
    }
}

pub(super) struct Source<'a> {
    categories: Tables<'a>,
    category_rows: Vec<Value>,
    damage_flag_field: &'static str,
    category_manifest: &'a Value,
    category_manifest_sha256: String,
}

impl<'a> Source<'a> {
    pub(super) fn open(
        input: &VerifiedFacts,
        tables: &Tables<'_>,
        extra: &'a selected::Input,
    ) -> Result<Self, String> {
        let categories = extra.tables(&["MonsterCategories"])?;
        for field in ["MainHand_ItemClass", "OffHand_ItemClass"] {
            column(
                input,
                "MonsterVarieties",
                &[field],
                &json!({"name":field,"type":"foreignrow","array":false,"interval":false,"references":{"table":"ItemClasses"}}),
            )?;
        }
        column(
            input,
            "ItemClasses",
            &["Id"],
            &json!({"name":"Id","type":"string","array":false,"interval":false,"references":null}),
        )?;
        column(
            input,
            "MonsterVarieties",
            &["MonsterCategory"],
            &json!({"name":"MonsterCategory","type":"foreignrow","array":false,"interval":false,"references":{"table":"MonsterCategories"}}),
        )?;
        let damage_flag_field = resolve_damage_flag_column(input)?;
        extra.column(
            "MonsterCategories",
            "Tag",
            &json!({"name":"Tag","type":"foreignrow","array":false,"interval":false,"references":{"table":"Tags"}}),
        )?;
        // Name is retained for display provenance, never used as an engine category ID.
        extra.column(
            "MonsterCategories",
            "Name",
            &json!({"name":"Name","type":"string","array":false,"interval":false,"references":null,"localized":true}),
        )?;
        let mut category_rows = Vec::with_capacity(categories.len("MonsterCategories"));
        for row in 0..categories.len("MonsterCategories") {
            let raw = categories.row("MonsterCategories", row)?;
            let tag_row = reference(tables, "Tags", &raw["Tag"])?;
            let tag = tables.row("Tags", tag_row)?["Id"]
                .as_str()
                .ok_or("category tag Id must be string")?;
            if !raw["Name"].is_string() {
                return Err("category Name must retain its source string".into());
            }
            category_rows
                .push(json!({"source_row":row,"tag_source_row":tag_row,"tag_id":tag,"raw":raw}));
        }
        let category_manifest_sha256 = sha256_hex(&extra.manifest_bytes);
        Ok(Self {
            categories,
            category_rows,
            damage_flag_field,
            category_manifest: &extra.manifest,
            category_manifest_sha256,
        })
    }

    pub(super) fn project(
        &self,
        tables: &Tables<'_>,
        variety_row: usize,
        policy: &Policy,
    ) -> Result<Projected, String> {
        let variety = tables.row("MonsterVarieties", variety_row)?;
        let mut values = serde_json::Map::new();
        let mut weapons = Vec::new();
        for (field, output) in [
            ("MainHand_ItemClass", "weapon_type1"),
            ("OffHand_ItemClass", "weapon_type2"),
        ] {
            let mut evidence = json!({"field":field,"raw":variety[field],"output_field":output});
            if !variety[field].is_null() {
                let row = reference(tables, "ItemClasses", &variety[field])?;
                let id = tables.row("ItemClasses", row)?["Id"]
                    .as_str()
                    .ok_or("item class Id must be string")?;
                evidence["source_row"] = json!(row);
                evidence["id"] = json!(id);
                if let Some(name) = policy.weapon_vocabulary.get(id) {
                    values.insert(output.into(), json!(name));
                    evidence["status"] = json!("explicit-engine-weapon-vocabulary");
                } else if policy.non_weapon_classes.iter().any(|s| s == id) {
                    evidence["status"] = json!("declared-non-weapon-class; raw identity retained");
                } else {
                    return Err(format!(
                        "unmapped actor item class {id}; explicit vocabulary adaptation required"
                    ));
                }
            } else {
                evidence["status"] = json!("source-absent");
            }
            weapons.push(evidence);
        }
        let category = if variety["MonsterCategory"].is_null() {
            json!({"status":"source-absent","raw":null})
        } else {
            let row = reference(
                &self.categories,
                "MonsterCategories",
                &variety["MonsterCategory"],
            )?;
            let evidence = &self.category_rows[row];
            let tag = evidence["tag_id"]
                .as_str()
                .ok_or("missing category tag Id")?;
            let output = policy
                .category_vocabulary
                .get(tag)
                .map(String::as_str)
                .unwrap_or(tag);
            values.insert("monster_category".into(), json!(output));
            json!({"status":if policy.category_vocabulary.contains_key(tag){"explicit-engine-category-vocabulary"}else{"unknown-stable-tag-retained-as-other"},
                "raw_reference":variety["MonsterCategory"],"source":evidence,"output":output})
        };
        let type_row = reference(tables, "MonsterTypes", &variety["MonsterType"])?;
        let flag = tables.row("MonsterTypes", type_row)?[self.damage_flag_field]
            .as_bool()
            .ok_or_else(|| format!("MonsterTypes.{} must be a boolean", self.damage_flag_field))?;
        if flag {
            values.insert("base_damage_ignores_attack_speed".into(), json!(true));
        }
        Ok(Projected {
            values,
            receipt: json!({"weapons":weapons,"category":category,"category_rows":self.category_rows,
            "category_manifest":self.category_manifest,"category_manifest_sha256":self.category_manifest_sha256,
            "damage_flag":{"table":"MonsterTypes","source_row":type_row,"raw_column":self.damage_flag_field,"source_column":8,"raw":flag,
                "interpretation":policy.damage_flag_interpretation,"authority":"fixed-community-schema-interpretation","official_semantics_certified":false,
                "schema_source":"vendor/PathOfBuilding-PoE2/src/Export/spec.lua"},
            "scope":"Name/Icon/Unknown0 stay raw. Engine category/weapon strings are explicit representation conversion, not client field names. The boolean uses a separately disclosed community interpretation; no actor OT/AI/summoning rules are inferred."}),
        })
    }
}

pub(super) fn resolve_damage_flag_column(input: &VerifiedFacts) -> Result<&'static str, String> {
    let doc = input
        .documents
        .get("tables/MonsterTypes.json")
        .ok_or("unverified physical table: MonsterTypes")?;
    let flags = doc["columns"]
        .as_array()
        .ok_or("missing monster type columns")?;
    for (field, schema_name) in [
        (
            "BaseDamageIgnoresAttackSpeed",
            json!("BaseDamageIgnoresAttackSpeed"),
        ),
        ("Flag0", json!(null)),
    ] {
        let contract = json!({"name":schema_name,"type":"bool","array":false,"interval":false,"references":null});
        if column(input, "MonsterTypes", &[field], &contract).is_ok()
            && flags
                .iter()
                .any(|c| c["source_column"] == 8 && c["physical_fields"] == json!([field]))
        {
            return Ok(field);
        }
    }
    Err("MonsterTypes.BaseDamageIgnoresAttackSpeed/Flag0 no longer occupies declared community boolean position".into())
}

fn reference(tables: &Tables<'_>, table: &str, value: &Value) -> Result<usize, String> {
    let row = value
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or("actor physical reference must be usize")?;
    tables.row(table, row)?;
    Ok(row)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    use serde_json::{Value, json};

    use super::resolve_damage_flag_column;
    use crate::facts::reader::VerifiedFacts;

    fn facts_with_col(source_column: usize, field: &str, name: Value, ty: &str) -> VerifiedFacts {
        let mut documents = BTreeMap::new();
        documents.insert(
            "tables/MonsterTypes.json".into(),
            json!({
                "columns": [{
                    "source_column": source_column,
                    "physical_fields": [field],
                    "schema": {
                        "name": name,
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
    }

    #[test]
    fn damage_flag_column_accepts_1_0_name_and_legacy_flag0_at_column_8() {
        assert_eq!(
            resolve_damage_flag_column(&facts_with_col(
                8,
                "BaseDamageIgnoresAttackSpeed",
                json!("BaseDamageIgnoresAttackSpeed"),
                "bool",
            )),
            Ok("BaseDamageIgnoresAttackSpeed")
        );
        assert_eq!(
            resolve_damage_flag_column(&facts_with_col(8, "Flag0", json!(null), "bool")),
            Ok("Flag0")
        );
        assert!(
            resolve_damage_flag_column(&facts_with_col(
                7,
                "BaseDamageIgnoresAttackSpeed",
                json!("BaseDamageIgnoresAttackSpeed"),
                "bool",
            ))
            .is_err()
        );
        assert!(
            resolve_damage_flag_column(&facts_with_col(8, "Flag0", json!(null), "i32")).is_err()
        );
        let empty = VerifiedFacts {
            root: PathBuf::new(),
            manifest: json!({}),
            manifest_bytes: Vec::new(),
            documents: BTreeMap::new(),
            bytes: BTreeMap::new(),
        };
        assert!(
            resolve_damage_flag_column(&empty)
                .expect_err("missing MonsterTypes table must return Err")
                .contains("unverified physical table: MonsterTypes")
        );
    }
}
