//! Project `overlay/granted_effect_minions.json` directly from target
//! `GrantedEffects.IgnoreMinionTypes` plus curated skill-to-minion links
//! validated against the generated `overlay/minions.json` catalog (no
//! `compat_seed` dependency).

mod policy;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use pobr_data::catalog::actors::{GrantedEffectMinionsDef, MinionsDef};
use serde_json::{Value, json};

use super::stat_set_codec::read_json;
use crate::facts::reader::{self, Tables, VerifiedFacts};
use crate::raw_source::sha256_hex;
use crate::schema_id;

pub(super) const TABLES: [&str; 1] = ["GrantedEffects"];
const FILE: &str = "granted_effect_minions.json";
const SCHEMA: &str = schema_id::GRANTED_EFFECT_MINIONS;
const GENERATOR: &str = "pobr-pack granted-effect-minions";
const OWNED: &str = "ignore_minion_types";

#[expect(
    dead_code,
    reason = "domain receipt and sidecar provenance retained from adapter converter"
)]
pub(super) struct Converted {
    pub overlay: BTreeMap<String, Vec<u8>>,
    pub policy_bytes: Vec<u8>,
    pub protected_parents: [PathBuf; 1],
    pub receipt: Value,
}

pub(super) fn validate_policy_doc(doc: Value) -> Result<(), String> {
    let policy: policy::Policy =
        serde_json::from_value(doc).map_err(|e| format!("minion-links policy: {e}"))?;
    policy.validate()
}

pub(super) fn convert(
    input: &VerifiedFacts,
    policy_path: &Path,
    minions_bytes: &[u8],
) -> Result<Converted, String> {
    let pinned_policy = read_json(policy_path, "minion-links policy")?;
    let policy_sha256 = sha256_hex(&pinned_policy.bytes);
    let policy: policy::Policy = serde_json::from_value(pinned_policy.document)
        .map_err(|e| format!("minion-links policy: {e}"))?;
    policy.validate()?;

    let minions_doc =
        reader::strict_json(minions_bytes).map_err(|e| format!("minions catalog: {e}"))?;
    if minions_doc["_meta"]["schema"] != schema_id::MINIONS {
        return Err("minions catalog schema differs from expected minions/v1".into());
    }
    let minions: MinionsDef =
        serde_json::from_value(minions_doc).map_err(|e| format!("minions catalog: {e}"))?;
    let known_minions: BTreeSet<&str> = minions.minions.iter().map(|m| m.id.as_str()).collect();

    let tables = Tables::selected(input, &TABLES)?;
    for (field, kind) in [("Id", "string"), ("IgnoreMinionTypes", "bool")] {
        super::convert::column(
            input,
            "GrantedEffects",
            &[field],
            &json!({
                "name": field, "type": kind, "array": false, "interval": false, "references": null
            }),
        )?;
    }

    let mut effects: BTreeMap<String, (usize, bool)> = BTreeMap::new();
    for row in 0..tables.len("GrantedEffects") {
        let values = tables.row("GrantedEffects", row)?;
        let id = values["Id"]
            .as_str()
            .ok_or_else(|| format!("GrantedEffects/{row}.Id: string required"))?;
        let ignore = values["IgnoreMinionTypes"]
            .as_bool()
            .ok_or_else(|| format!("GrantedEffects/{row}.IgnoreMinionTypes: bool required"))?;
        effects.insert(id.to_owned(), (row, ignore));
    }

    let mut entries = Vec::new();
    let mut emitted_ids = BTreeSet::new();
    let mut reference_count = 0_usize;

    for link in &policy.entries {
        let &(_, ignore) = effects.get(&link.effect_id).ok_or_else(|| {
            format!(
                "minion-links: curated effect_id {:?} missing from target GrantedEffects",
                link.effect_id
            )
        })?;
        for (field, list) in [
            ("minion_list", &link.minion_list),
            ("add_minion_list", &link.add_minion_list),
        ] {
            for (pos, minion_id) in list.iter().enumerate() {
                if !known_minions.contains(minion_id.as_str()) {
                    return Err(format!(
                        "minion-links: {}.{field}[{pos}] references unknown minion {minion_id:?}",
                        link.effect_id
                    ));
                }
                reference_count += 1;
            }
        }
        let mut object = serde_json::Map::new();
        object.insert("effect_id".into(), json!(link.effect_id));
        if !link.minion_list.is_empty() {
            object.insert("minion_list".into(), json!(link.minion_list));
        }
        if !link.add_minion_list.is_empty() {
            object.insert("add_minion_list".into(), json!(link.add_minion_list));
        }
        if !link.minion_uses.is_empty() {
            object.insert("minion_uses".into(), json!(link.minion_uses));
        }
        if link.minion_has_item_set {
            object.insert("minion_has_item_set".into(), json!(true));
        }
        if ignore {
            object.insert(OWNED.into(), json!(true));
        }
        emitted_ids.insert(link.effect_id.clone());
        entries.push(Value::Object(object));
    }

    let mut target_ignore_only_count = 0_usize;
    for (id, &(_, ignore)) in &effects {
        if ignore && !emitted_ids.contains(id) {
            entries.push(json!({
                "effect_id": id,
                OWNED: true,
            }));
            target_ignore_only_count += 1;
        }
    }

    entries.sort_by(|a, b| a["effect_id"].as_str().cmp(&b["effect_id"].as_str()));

    let document = json!({
        "_meta": {
            "schema": SCHEMA,
            "generator": GENERATOR,
            "facts_manifest_sha256": sha256_hex(&input.manifest_bytes),
            "source_identity": input.manifest["source_identity"],
            "policy_sha256": policy_sha256,
            "minions_sha256": sha256_hex(minions_bytes),
        },
        "entries": entries,
    });
    let _: GrantedEffectMinionsDef = serde_json::from_value(document.clone())
        .map_err(|e| format!("converted minion-links DTO: {e}"))?;

    let receipt = json!({
        "entries": entries.len(),
        "curated_links": policy.entries.len(),
        "target_ignore_only_entries": target_ignore_only_count,
        "reference_occurrences": reference_count,
        "policy_sha256": policy_sha256,
        "minions_sha256": sha256_hex(minions_bytes),
        "facts_manifest_sha256": sha256_hex(&input.manifest_bytes),
        "source_identity": input.manifest["source_identity"],
        "statement": policy.statement,
    });

    Ok(Converted {
        overlay: BTreeMap::from([(FILE.into(), super::pretty_bytes(&document)?)]),
        policy_bytes: pinned_policy.bytes,
        protected_parents: [pinned_policy.parent],
        receipt,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_facts() -> VerifiedFacts {
        let doc = json!({
            "table": "GrantedEffects",
            "raw_resource": "Data/Balance/GrantedEffects.datc64",
            "row_key": "Physical row",
            "physical_fields": ["Id", "IgnoreMinionTypes"],
            "columns": [
                {
                    "source_column": 0,
                    "physical_fields": ["Id"],
                    "schema": {"name": "Id", "type": "string", "array": false, "interval": false, "references": null}
                },
                {
                    "source_column": 1,
                    "physical_fields": ["IgnoreMinionTypes"],
                    "schema": {"name": "IgnoreMinionTypes", "type": "bool", "array": false, "interval": false, "references": null}
                }
            ],
            "rows": [
                {"_row": 0, "values": {"Id": "WerewolfPackPlayer", "IgnoreMinionTypes": false}},
                {"_row": 1, "values": {"Id": "SupportLivingLightningPlayer", "IgnoreMinionTypes": true}},
                {"_row": 2, "values": {"Id": "FireballPlayer", "IgnoreMinionTypes": false}}
            ],
            "validation": {"rows": 3, "warnings": [], "schema_row_bytes": 1, "actual_row_bytes": 1}
        });
        VerifiedFacts {
            root: PathBuf::new(),
            manifest: json!({"source_identity": {"game": "poe2"}}),
            manifest_bytes: b"{}".to_vec(),
            bytes: BTreeMap::new(),
            documents: BTreeMap::from([("tables/GrantedEffects.json".into(), doc)]),
        }
    }

    fn sample_minions_bytes() -> Vec<u8> {
        serde_json::to_vec(&json!({
            "_meta": {"schema": "minions/v1"},
            "minions": [{
                "id": "WerewolfMinion",
                "monster_variety_id": "Metadata/Monsters/Werewolves/WerewolfCompanionPlayerSummoned",
                "name": "Werewolf Companion",
                "life": 1.0,
                "damage": 1.0,
                "damage_spread": 0.2,
                "attack_time": 1.0,
                "attack_range": 10.0,
                "accuracy": 1.0,
                "crit_chance": 5.0,
                "base_movement_speed": 30.0,
                "fire_resist": 0.0,
                "cold_resist": 0.0,
                "lightning_resist": 0.0,
                "chaos_resist": 0.0,
                "spectre_reservation": 0.0,
                "companion_reservation": 0.0
            }]
        }))
        .unwrap()
    }

    #[test]
    fn projects_curated_links_and_facts_ignore_minion_types_without_compat_seed() {
        let dir = std::env::temp_dir().join(format!(
            "pobr-pack-minion-links-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let policy_path = dir.join("policy.json");
        std::fs::write(
            &policy_path,
            serde_json::to_vec(&json!({
                "schema": "pobr-ordinary-minion-links-policy/v2",
                "catalog": {
                    "domain": "granted-effect-minions",
                    "output_file": "granted_effect_minions.json",
                    "output_schema": "granted_effect_minions/v1"
                },
                "owned_fields": ["ignore_minion_types"],
                "entries": [
                    {"effect_id": "WerewolfPackPlayer", "minion_list": ["WerewolfMinion"]}
                ],
                "statement": "test"
            }))
            .unwrap(),
        )
        .unwrap();

        let facts = sample_facts();
        let converted = convert(&facts, &policy_path, &sample_minions_bytes()).unwrap();
        let out: GrantedEffectMinionsDef =
            serde_json::from_slice(&converted.overlay["granted_effect_minions.json"]).unwrap();
        assert_eq!(out.entries.len(), 2);
        assert_eq!(out.entries[0].effect_id, "SupportLivingLightningPlayer");
        assert!(out.entries[0].ignore_minion_types);
        assert!(out.entries[0].minion_list.is_empty());
        assert_eq!(out.entries[1].effect_id, "WerewolfPackPlayer");
        assert_eq!(out.entries[1].minion_list, ["WerewolfMinion"]);
        assert!(!out.entries[1].ignore_minion_types);

        // Fail closed on unknown minion id.
        std::fs::write(
            &policy_path,
            serde_json::to_vec(&json!({
                "schema": "pobr-ordinary-minion-links-policy/v2",
                "catalog": {
                    "domain": "granted-effect-minions",
                    "output_file": "granted_effect_minions.json",
                    "output_schema": "granted_effect_minions/v1"
                },
                "owned_fields": ["ignore_minion_types"],
                "entries": [
                    {"effect_id": "WerewolfPackPlayer", "minion_list": ["NoSuchMinion"]}
                ],
                "statement": "test"
            }))
            .unwrap(),
        )
        .unwrap();
        let err = convert(&facts, &policy_path, &sample_minions_bytes())
            .err()
            .expect("must fail closed on unknown minion");
        assert!(err.contains("unknown minion"), "unexpected error: {err}");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
