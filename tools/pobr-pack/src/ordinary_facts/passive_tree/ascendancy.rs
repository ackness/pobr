//! Source-owned ascendancy membership, tree metadata, and ascendancy overrides.

use super::source::{self, Facts};
use crate::facts::reader::{VerifiedFacts, selected};
use crate::raw_source::sha256_hex;
use pobr_data::catalog::{PassiveAscendancy, PassiveClass, PassiveTreeMeta};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Entry {
    pub id: String,
    pub name: String,
    pub character: String,
    pub row: usize,
}

pub(super) struct Link {
    pub target: usize,
    pub selector: String,
}

pub(super) struct Source {
    pub entries: BTreeMap<usize, Entry>,
    pub excluded_rows: BTreeSet<usize>,
    pub links: BTreeMap<String, Vec<Link>>,
    pub receipt: Value,
}

fn index(value: &Value) -> Result<usize, String> {
    value
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .ok_or("invalid ascendancy reference".into())
}

fn text(value: &Value) -> Result<&str, String> {
    value
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("empty ascendancy identity/name".into())
}

pub(super) fn is_placeholder_name(name: &str) -> bool {
    name.trim().is_empty() || name.starts_with("[DNT")
}

impl Source {
    pub fn read(
        input: &VerifiedFacts,
        facts: &Facts<'_>,
        extra: &selected::Input,
    ) -> Result<Self, String> {
        source::column(
            input,
            "PassiveSkills",
            "Ascendancy",
            "foreignrow",
            false,
            Some("Ascendancy"),
        )?;
        let tables = extra.tables(&["Ascendancy", "AscendancyPassiveSkillOverrides"])?;
        for (table, field, kind, target) in [
            ("Ascendancy", "Id", "string", None),
            ("Ascendancy", "Name", "string", None),
            ("Ascendancy", "Character", "foreignrow", Some("Characters")),
            ("Ascendancy", "Disabled", "bool", None),
            ("Ascendancy", "BaseAscendancy", "row", Some("Ascendancy")),
            (
                "AscendancyPassiveSkillOverrides",
                "AscendancyToOverrideFor",
                "foreignrow",
                Some("Ascendancy"),
            ),
            (
                "AscendancyPassiveSkillOverrides",
                "SkillToOverride",
                "foreignrow",
                Some("PassiveSkills"),
            ),
            (
                "AscendancyPassiveSkillOverrides",
                "Override",
                "foreignrow",
                Some("PassiveSkills"),
            ),
        ] {
            let column = extra.documents[&format!("tables/{table}.json")]["columns"]
                .as_array()
                .ok_or("missing ascendancy columns")?
                .iter()
                .find(|c| c["physical_fields"] == json!([field]))
                .ok_or("missing ascendancy column")?;
            if column["schema"]["type"] != kind
                || column["schema"]["array"] != false
                || column["schema"]["references"]
                    != target.map(|t| json!({"table": t})).unwrap_or(Value::Null)
            {
                return Err("ascendancy column schema mismatch".into());
            }
        }

        let mut entries = BTreeMap::new();
        let mut excluded_rows = BTreeSet::new();
        let mut names = BTreeSet::new();
        let mut records = Vec::new();
        for row in 0..tables.len("Ascendancy") {
            let raw = tables.row("Ascendancy", row)?;
            let id = text(&raw["Id"])?;
            let character_row = index(&raw["Character"])?;
            let character = text(&facts.tables.row("Characters", character_row)?["Name"])?;
            if !raw["BaseAscendancy"].is_null() {
                let base = index(&raw["BaseAscendancy"])?;
                tables.row("Ascendancy", base)?;
                if base == row {
                    return Err("self-referential base ascendancy".into());
                }
            }
            let disabled = raw["Disabled"]
                .as_bool()
                .ok_or("invalid ascendancy Disabled")?;
            let name = raw["Name"].as_str().ok_or("invalid ascendancy Name")?;
            let is_excluded = disabled || is_placeholder_name(name);
            records.push(json!({
                "source_row": row,
                "id": id,
                "name": name,
                "character_row": character_row,
                "character": character,
                "disabled": disabled,
                "excluded": is_excluded,
            }));
            if is_excluded {
                excluded_rows.insert(row);
                continue;
            }
            if !names.insert(name.to_owned()) {
                return Err(format!("duplicate active ascendancy name {name}"));
            }
            entries.insert(
                row,
                Entry {
                    id: id.into(),
                    name: name.into(),
                    character: character.into(),
                    row,
                },
            );
        }

        let mut links: BTreeMap<String, Vec<Link>> = BTreeMap::new();
        let mut keys = BTreeSet::new();
        let mut relations = Vec::new();
        for row in 0..tables.len("AscendancyPassiveSkillOverrides") {
            let raw = tables.row("AscendancyPassiveSkillOverrides", row)?;
            let owner = index(&raw["AscendancyToOverrideFor"])?;
            if excluded_rows.contains(&owner) {
                continue;
            }
            let asc = entries
                .get(&owner)
                .ok_or("override targets unavailable ascendancy")?;
            let base = index(&raw["SkillToOverride"])?;
            let target = index(&raw["Override"])?;
            let base_raw = facts.tables.row("PassiveSkills", base)?;
            let target_raw = facts.tables.row("PassiveSkills", target)?;
            let base_id = text(&base_raw["Id"])?;
            if !keys.insert((base, owner)) {
                return Err("duplicate ascendancy replacement owner".into());
            }
            links.entry(base_id.into()).or_default().push(Link {
                target,
                selector: asc.name.clone(),
            });
            relations.push(json!({
                "source_row": row,
                "ascendancy_id": asc.id,
                "selector": asc.name,
                "base_id": base_id,
                "target_id": target_raw["Id"],
            }));
        }

        let receipt = json!({
            "manifest_sha256": sha256_hex(&extra.manifest_bytes),
            "active_ascendancies": entries.len(),
            "excluded_ascendancies": excluded_rows.len(),
            "ascendancies": records,
            "relationships": relations,
        });
        Ok(Self {
            entries,
            excluded_rows,
            links,
            receipt,
        })
    }

    pub fn build_metadata(&self, facts: &Facts<'_>) -> Result<PassiveTreeMeta, String> {
        let mut classes = Vec::new();
        let mut used_rows = BTreeSet::new();
        for row in 0..facts.tables.len("Characters") {
            let raw = facts.tables.row("Characters", row)?;
            let name = text(&raw["Name"])?.to_owned();
            let integer_id = u32::try_from(source::integer(&raw["IntegerId"], "IntegerId")?)
                .map_err(|_| format!("Characters/{row}: negative IntegerId"))?;
            let base_str = source::integer(&raw["BaseStrength"], "BaseStrength")?;
            let base_dex = source::integer(&raw["BaseDexterity"], "BaseDexterity")?;
            let base_int = source::integer(&raw["BaseIntelligence"], "BaseIntelligence")?;
            let mut ascendancies: Vec<&Entry> = self
                .entries
                .values()
                .filter(|entry| entry.character == name)
                .collect();
            ascendancies.sort_by_key(|entry| entry.row);
            let ascendancies: Vec<PassiveAscendancy> = ascendancies
                .into_iter()
                .map(|entry| {
                    used_rows.insert(entry.row);
                    PassiveAscendancy {
                        id: entry.id.clone(),
                        name: entry.name.clone(),
                    }
                })
                .collect();
            classes.push(PassiveClass {
                integer_id: Some(integer_id),
                name,
                base_str,
                base_dex,
                base_int,
                ascendancies,
            });
        }
        if used_rows.len() != self.entries.len() {
            return Err("active ascendancy character is absent from Characters table".into());
        }
        classes.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(PassiveTreeMeta {
            tree: "Default".into(),
            classes,
        })
    }
}
