//! Authenticated physical identities, complete stat slots, and whole-row context.

use super::policy::{Policy, VARIABLES};
use crate::facts::reader::{self, Tables, VerifiedFacts};
use crate::ordinary_facts::coverage::{Action, Coverage, Issue};
use crate::raw_source::sha256_hex;
use pobr_data::native_stat::{NativeStat, NativeStatProvenance, NativeStatReference};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct ClassOverrideRelation {
    pub character_name: String,
    pub base_row: usize,
    pub target_row: usize,
}

pub(super) struct Facts<'a> {
    pub tables: Tables<'a>,
    pub graph_id_to_row: BTreeMap<u32, Vec<usize>>,
    pub involved: BTreeMap<usize, Vec<usize>>,
    pub class_overrides: Vec<ClassOverrideRelation>,
    pub reference_row: usize,
    pub reference_context_verified: bool,
    pub slots: Vec<String>,
}

impl<'a> Facts<'a> {
    #[cfg(test)]
    pub fn read(input: &'a VerifiedFacts, policy: &Policy) -> Result<Self, String> {
        let mut strict = Coverage::new(
            crate::ordinary_facts::coverage::AdapterMode::Strict,
            "passive-tree",
        );
        Self::read_with_coverage(input, policy, &mut strict)
    }

    pub fn read_with_coverage(
        input: &'a VerifiedFacts,
        policy: &Policy,
        coverage: &mut Coverage,
    ) -> Result<Self, String> {
        let tables = Tables::selected(input, &super::TABLES)?;
        for (table, field, kind, array, target) in [
            ("PassiveSkills", "Id", "string", false, None),
            ("PassiveSkills", "Name", "string", false, None),
            ("PassiveSkills", "Icon_DDSFile", "string", false, None),
            ("PassiveSkills", "PassiveSkillGraphId", "u16", false, None),
            ("PassiveSkills", "Stats", "foreignrow", true, Some("Stats")),
            ("Stats", "Id", "string", false, None),
            ("Characters", "Id", "string", false, None),
            ("Characters", "Name", "string", false, None),
            ("Characters", "IntegerId", "i32", false, None),
            ("Characters", "BaseStrength", "i32", false, None),
            ("Characters", "BaseDexterity", "i32", false, None),
            ("Characters", "BaseIntelligence", "i32", false, None),
            (
                "ClassPassiveSkillOverrides",
                "CharacterToOverrideFor",
                "foreignrow",
                false,
                Some("Characters"),
            ),
            (
                "ClassPassiveSkillOverrides",
                "SkillToOverride",
                "foreignrow",
                false,
                Some("PassiveSkills"),
            ),
            (
                "ClassPassiveSkillOverrides",
                "Override",
                "foreignrow",
                false,
                Some("PassiveSkills"),
            ),
        ] {
            column(input, table, field, kind, array, target)?;
        }
        let fields = input
            .documents
            .get("tables/PassiveSkills.json")
            .ok_or("unverified physical table: PassiveSkills")?["physical_fields"]
            .as_array()
            .ok_or("missing passive fields")?;
        let mut indexed = BTreeMap::new();
        for f in fields {
            let name = f.as_str().ok_or("invalid field name")?;
            if let Some(slot) = name
                .strip_prefix("Stat")
                .and_then(|s| s.strip_suffix("Value"))
            {
                let n = slot
                    .parse::<usize>()
                    .map_err(|_| "invalid stat value slot column")?;
                if n == 0 || slot != n.to_string() || indexed.insert(n, name.to_owned()).is_some() {
                    return Err("invalid/duplicate stat value slot column".into());
                }
                column(input, "PassiveSkills", name, "i32", false, None)?;
            }
        }
        if indexed.is_empty() || indexed.keys().copied().ne(1..=indexed.len()) {
            return Err("missing/noncontiguous stat value slots".into());
        }
        let slots: Vec<_> = indexed.into_values().collect();
        let passives = identities(&tables, "PassiveSkills", "Id")?;
        let _characters = identities(&tables, "Characters", "Name")?;
        for row in 0..tables.len("Characters") {
            let raw = tables.row("Characters", row)?;
            for f in [
                "IntegerId",
                "BaseStrength",
                "BaseDexterity",
                "BaseIntelligence",
            ] {
                integer(&raw[f], f)?;
            }
        }
        let mut graph_id_to_row: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
        for &row in passives.values() {
            let raw = tables.row("PassiveSkills", row)?;
            let gid = graph_id(raw).map_err(|e| format!("PassiveSkills/{row}: {e}"))?;
            graph_id_to_row.entry(gid).or_default().push(row);
        }
        let mut involved: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        let mut class_overrides = Vec::new();
        for row in 0..tables.len("ClassPassiveSkillOverrides") {
            let raw = tables.row("ClassPassiveSkillOverrides", row)?;
            let character = reference(&tables, "Characters", &raw["CharacterToOverrideFor"])?;
            let base_row = reference(&tables, "PassiveSkills", &raw["SkillToOverride"])?;
            let target_row = reference(&tables, "PassiveSkills", &raw["Override"])?;
            let character_name = tables.row("Characters", character)?["Name"]
                .as_str()
                .ok_or("invalid character name")?
                .to_owned();
            involved.entry(base_row).or_default().push(row);
            involved.entry(target_row).or_default().push(row);
            class_overrides.push(ClassOverrideRelation {
                character_name,
                base_row,
                target_row,
            });
        }
        let &reference_row = passives
            .get(&policy.qualification.reference_passive_id)
            .ok_or("missing reviewed passive reference")?;
        let raw = tables.row("PassiveSkills", reference_row)?;
        let reference_context = context(raw)?;
        let actual_context_sha256 = sha256_hex(&reader::json_bytes(&reference_context)?);
        let reference_context_verified =
            actual_context_sha256 == policy.qualification.context_sha256;
        if !reference_context_verified {
            coverage.decide(
                Issue::new(
                    "reference-context-changed",
                    &policy.qualification.reference_passive_id,
                    Action::EmittedWithGap,
                    "reference context SHA256 mismatch",
                )
                .observed(
                    "expected_context_sha256",
                    policy.qualification.context_sha256.clone(),
                )
                .observed("actual_context_sha256", actual_context_sha256),
            )?;
        }
        let out = Self {
            tables,
            graph_id_to_row,
            involved,
            class_overrides,
            reference_row,
            reference_context_verified,
            slots,
        };
        let stats = out.stats(input, reference_row)?;
        if stats.len() != 1 || stats[0].id != "base_fire_damage_resistance_%" {
            return Err("reference must have the complete one fire-resistance stat".into());
        }
        Ok(out)
    }

    pub fn stats(&self, input: &VerifiedFacts, row: usize) -> Result<Vec<NativeStat>, String> {
        let raw = self.tables.row("PassiveSkills", row)?;
        graph_id(raw)?;
        for field in ["Name", "Icon_DDSFile"] {
            raw[field]
                .as_str()
                .ok_or_else(|| format!("PassiveSkills/{row}.{field}: string required"))?;
        }
        for field in &self.slots {
            integer(&raw[field], field)?;
        }
        let refs = raw["Stats"].as_array().ok_or("Stats must be an array")?;
        if refs.len() > self.slots.len() {
            return Err("stat/value slot cardinality exceeds declared columns".into());
        }
        let patch = input.manifest["source_identity"]["game_patch"]
            .as_str()
            .ok_or("missing game patch")?;
        refs.iter()
            .enumerate()
            .map(|(position, value)| {
                let stat_row = reference(&self.tables, "Stats", value)?;
                let id = self.tables.row("Stats", stat_row)?["Id"]
                    .as_str()
                    .ok_or("invalid stat Id")?;
                let value = i64::from(integer(&raw[&self.slots[position]], &self.slots[position])?);
                Ok(NativeStat {
                    id: id.into(),
                    value,
                    provenance: NativeStatProvenance {
                        game_patch: patch.into(),
                        source_manifest_sha256: sha256_hex(&input.manifest_bytes),
                        passive_id: raw["Id"].as_str().ok_or("invalid passive Id")?.into(),
                        passive_row: u32::try_from(row).map_err(|e| e.to_string())?,
                        stat_row: u32::try_from(stat_row).map_err(|e| e.to_string())?,
                        references: vec![
                            address(
                                input,
                                "PassiveSkills",
                                format!("/rows/{row}/values/{}", self.slots[position]),
                            )?,
                            address(input, "Stats", format!("/rows/{stat_row}/values/Id"))?,
                        ],
                    },
                })
            })
            .collect()
    }

    pub fn differences(&self, raw: &Value) -> Result<Vec<String>, String> {
        let reference = self
            .tables
            .row("PassiveSkills", self.reference_row)?
            .as_object()
            .ok_or("invalid reference context")?;
        let raw = raw.as_object().ok_or("invalid passive context")?;
        // Whole-row rule: identical keys; only the six declared fields vary.
        let keys: BTreeSet<_> = raw.keys().chain(reference.keys()).collect();
        Ok(keys
            .into_iter()
            .filter(|key| {
                !raw.contains_key(*key)
                    || !reference.contains_key(*key)
                    || (!VARIABLES.contains(&key.as_str()) && raw.get(*key) != reference.get(*key))
            })
            .cloned()
            .collect())
    }
}

pub(super) fn column(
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
        &json!({"name":field,"type":kind,"array":array,"interval":false,"references":target.map(|t|json!({"table":t}))}),
    )
}

fn identities(
    tables: &Tables<'_>,
    table: &str,
    field: &str,
) -> Result<BTreeMap<String, usize>, String> {
    let mut out = BTreeMap::new();
    for row in 0..tables.len(table) {
        let id = tables.row(table, row)?[field]
            .as_str()
            .ok_or("invalid source identity")?;
        if id.is_empty() || out.insert(id.into(), row).is_some() {
            return Err(format!("empty/duplicate {table}.{field}"));
        }
    }
    Ok(out)
}

pub(super) fn integer(v: &Value, field: &str) -> Result<i32, String> {
    v.as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .ok_or_else(|| format!("{field}: exact i32 required"))
}

pub(super) fn graph_id(raw: &Value) -> Result<u32, String> {
    raw["PassiveSkillGraphId"]
        .as_u64()
        .and_then(|n| u16::try_from(n).ok())
        .map(u32::from)
        .ok_or("PassiveSkillGraphId: exact u16 required".into())
}

fn reference(tables: &Tables<'_>, table: &str, v: &Value) -> Result<usize, String> {
    let row = physical_index(v)?;
    tables.row(table, row)?;
    Ok(row)
}

pub(super) fn physical_index(v: &Value) -> Result<usize, String> {
    v.as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or("required physical FK must be usize".into())
}

pub(super) fn context(raw: &Value) -> Result<Value, String> {
    let mut out = raw.as_object().ok_or("invalid raw context")?.clone();
    out.retain(|field, _| !VARIABLES.contains(&field.as_str()));
    Ok(Value::Object(out))
}

fn address(
    input: &VerifiedFacts,
    table: &str,
    pointer: String,
) -> Result<NativeStatReference, String> {
    let resource = format!("tables/{table}.json");
    let sha256 = input.manifest["files"][&resource]["sha256"]
        .as_str()
        .ok_or("missing payload hash")?
        .into();
    Ok(NativeStatReference {
        resource,
        sha256,
        pointer,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn table_doc(table: &str, columns: Value, rows: Value) -> Value {
        let fields: Vec<String> = columns
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["physical_fields"][0].as_str().unwrap().to_owned())
            .collect();
        let rows_wrapped: Vec<Value> = rows
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(i, values)| json!({"_row": i, "values": values}))
            .collect();
        json!({
            "table": table,
            "raw_resource": format!("Data/Balance/{table}.datc64"),
            "row_key": "_row",
            "physical_fields": fields,
            "columns": columns,
            "rows": rows_wrapped,
            "validation": {
                "rows": rows_wrapped.len(),
                "warnings": [],
                "schema_row_bytes": 1,
                "actual_row_bytes": usize::from(!rows_wrapped.is_empty()),
            }
        })
    }

    fn col(index: usize, name: &str, kind: &str, array: bool, target: Option<&str>) -> Value {
        json!({
            "source_column": index,
            "physical_fields": [name],
            "schema": {
                "name": name,
                "type": kind,
                "array": array,
                "interval": false,
                "references": target.map(|t| json!({"table": t}))
            }
        })
    }

    fn synthetic_facts(passive_row: Value) -> VerifiedFacts {
        let passive_doc = table_doc(
            "PassiveSkills",
            json!([
                col(0, "Id", "string", false, None),
                col(1, "Name", "string", false, None),
                col(2, "Icon_DDSFile", "string", false, None),
                col(3, "PassiveSkillGraphId", "u16", false, None),
                col(4, "Stats", "foreignrow", true, Some("Stats")),
                col(5, "Stat1Value", "i32", false, None),
                col(6, "IsNotable", "bool", false, None),
                col(7, "Requirement", "string", false, None),
            ]),
            json!([passive_row]),
        );
        let stats_doc = table_doc(
            "Stats",
            json!([col(0, "Id", "string", false, None)]),
            json!([{"Id": "base_fire_damage_resistance_%"}]),
        );
        let chars_doc = table_doc(
            "Characters",
            json!([
                col(0, "Id", "string", false, None),
                col(1, "Name", "string", false, None),
                col(2, "IntegerId", "i32", false, None),
                col(3, "BaseStrength", "i32", false, None),
                col(4, "BaseDexterity", "i32", false, None),
                col(5, "BaseIntelligence", "i32", false, None),
            ]),
            json!([]),
        );
        let overrides_doc = table_doc(
            "ClassPassiveSkillOverrides",
            json!([
                col(
                    0,
                    "CharacterToOverrideFor",
                    "foreignrow",
                    false,
                    Some("Characters")
                ),
                col(
                    1,
                    "SkillToOverride",
                    "foreignrow",
                    false,
                    Some("PassiveSkills")
                ),
                col(2, "Override", "foreignrow", false, Some("PassiveSkills")),
            ]),
            json!([]),
        );
        let mut documents = BTreeMap::new();
        let mut files = serde_json::Map::new();
        for (name, doc) in [
            ("tables/PassiveSkills.json", passive_doc),
            ("tables/Stats.json", stats_doc),
            ("tables/Characters.json", chars_doc),
            ("tables/ClassPassiveSkillOverrides.json", overrides_doc),
        ] {
            let bytes = reader::json_bytes(&doc).unwrap();
            files.insert(
                name.into(),
                json!({"bytes": bytes.len(), "sha256": sha256_hex(&bytes)}),
            );
            documents.insert(name.into(), doc);
        }
        let manifest = json!({
            "format": "repoe-native-facts/v4",
            "source_identity": {"game": "poe2", "game_patch": "1.0.0.4.3", "realm": "international"},
            "files": Value::Object(files),
        });
        let manifest_bytes = reader::json_bytes(&manifest).unwrap();
        VerifiedFacts {
            root: PathBuf::new(),
            manifest,
            manifest_bytes,
            documents,
            bytes: BTreeMap::new(),
        }
    }

    fn policy_with_context_sha(ctx_sha: String) -> Policy {
        let val = json!({
            "schema": "pobr-ordinary-passive-tree-policy/v2",
            "catalog": {
                "domain": "passive-tree",
                "tree_file": "passive_tree.json",
                "meta_file": "passive_tree_meta.json"
            },
            "apply_to_armour_stat": "base_physical_damage_reduction_rating_no_display",
            "qualification": {
                "schema": "pobr-ordinary-passive-native-context/whole-row-reference-v1",
                "reference_passive_id": "maximum_resistances1",
                "variable_fields": VARIABLES,
                "context_sha256": ctx_sha
            },
            "statement": "test"
        });
        let policy: Policy = serde_json::from_value(val).unwrap();
        policy.validate().unwrap();
        policy
    }

    #[test]
    fn reference_passive_context_mutation_is_rejected() {
        let base_row = json!({
            "Id": "maximum_resistances1",
            "Name": "Fire Resistance",
            "Icon_DDSFile": "icon.dds",
            "PassiveSkillGraphId": 42,
            "Stats": [0],
            "Stat1Value": 8,
            "IsNotable": false,
            "Requirement": ""
        });
        let expected_sha = sha256_hex(&reader::json_bytes(&context(&base_row).unwrap()).unwrap());
        let policy = policy_with_context_sha(expected_sha);

        // Clean reference row passes qualification and marks context verified.
        let clean = synthetic_facts(base_row.clone());
        let clean_facts = Facts::read(&clean, &policy).expect("clean reference row must pass");
        assert!(clean_facts.reference_context_verified);
        assert_eq!(clean_facts.graph_id_to_row.get(&42), Some(&vec![0]));

        // Keeping Id and single fire-resistance stat while mutating a non-variable
        // context field MUST be rejected so unconditional native_stats cannot silently drift.
        let mut mutated_row = base_row.clone();
        mutated_row["Requirement"] = json!("While affected by a Shrine");
        let mutated = synthetic_facts(mutated_row);
        let err = Facts::read(&mutated, &policy)
            .err()
            .expect("mutated reference context must fail");
        assert!(
            err.contains("reference context SHA256 mismatch"),
            "unexpected error: {err}"
        );

        // Forward mode records the reference-context drift as a coverage issue and
        // marks reference_context_verified = false so native_stats cannot be emitted.
        let mut forward = Coverage::new(
            crate::ordinary_facts::coverage::AdapterMode::Forward,
            "passive-tree",
        );
        let forward_facts = Facts::read_with_coverage(&mutated, &policy, &mut forward)
            .expect("forward mode should record reference context drift instead of aborting");
        assert!(!forward_facts.reference_context_verified);
        let mut receipt = json!({});
        forward.finish(&mut receipt).unwrap();
        assert_eq!(receipt["coverage"]["issues"].as_array().unwrap().len(), 1);
        assert_eq!(
            receipt["coverage"]["issues"][0]["kind"],
            "reference-context-changed"
        );

        // Corrupted PassiveSkillGraphId must fail instead of being silently dropped.
        let mut bad_gid_row = base_row;
        bad_gid_row["PassiveSkillGraphId"] = json!(70000);
        let bad_gid = synthetic_facts(bad_gid_row);
        let err = Facts::read(&bad_gid, &policy)
            .err()
            .expect("corrupted PassiveSkillGraphId must fail");
        assert!(
            err.contains("PassiveSkillGraphId: exact u16 required"),
            "unexpected error: {err}"
        );
    }
}
