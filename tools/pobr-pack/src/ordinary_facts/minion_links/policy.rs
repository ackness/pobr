//! Evergreen curated granted-effect → minion link policy (no `compat_seed` dependency).

use std::collections::BTreeSet;

use serde::Deserialize;

const SCHEMA: &str = "pobr-ordinary-minion-links-policy/v2";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Policy {
    schema: String,
    catalog: Catalog,
    owned_fields: Vec<String>,
    pub entries: Vec<CuratedLink>,
    pub statement: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CuratedLink {
    pub effect_id: String,
    #[serde(default)]
    pub minion_list: Vec<String>,
    #[serde(default)]
    pub add_minion_list: Vec<String>,
    #[serde(default)]
    pub minion_uses: Vec<String>,
    #[serde(default)]
    pub minion_has_item_set: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    domain: String,
    output_file: String,
    output_schema: String,
}

impl Policy {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != SCHEMA
            || self.catalog.domain != "granted-effect-minions"
            || self.catalog.output_file != super::FILE
            || self.catalog.output_schema != super::SCHEMA
            || self.owned_fields != ["ignore_minion_types"]
        {
            return Err("unsupported minion-links policy schema/domain/owned fields".into());
        }
        if self.entries.is_empty() {
            return Err("minion-links policy requires at least one curated entry".into());
        }
        let mut seen_effects = BTreeSet::new();
        for entry in &self.entries {
            if entry.effect_id.is_empty() || !seen_effects.insert(entry.effect_id.as_str()) {
                return Err(format!(
                    "empty or duplicate curated minion-links effect_id {:?}",
                    entry.effect_id
                ));
            }
            if entry.minion_list.is_empty() && entry.add_minion_list.is_empty() {
                return Err(format!(
                    "curated minion-links {}: requires non-empty minion_list or add_minion_list",
                    entry.effect_id
                ));
            }
            for id in entry
                .minion_list
                .iter()
                .chain(entry.add_minion_list.iter())
                .chain(entry.minion_uses.iter())
            {
                if id.is_empty() {
                    return Err(format!(
                        "curated minion-links {}: empty list element",
                        entry.effect_id
                    ));
                }
            }
        }
        if self.statement.trim().is_empty() {
            return Err("empty minion-links compatibility statement".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_policy(name: &str) -> serde_json::Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../rules/policies")
            .join(name);
        serde_json::from_slice(&std::fs::read(&path).expect("read policy")).expect("parse policy")
    }

    #[test]
    fn repo_policy_validates_and_matches_minions_catalog_without_compat_seed() {
        let policy: Policy =
            serde_json::from_value(read_policy("actors-minion-links.json")).expect("parse");
        policy.validate().expect("valid minion-links policy");
        assert_eq!(policy.entries.len(), 41);

        let minions_doc = read_policy("actors-minions.json");
        let known: BTreeSet<&str> = minions_doc["entries"]
            .as_array()
            .expect("minions entries")
            .iter()
            .map(|e| e["id"].as_str().expect("minion id"))
            .collect();
        for entry in &policy.entries {
            for minion_id in entry.minion_list.iter().chain(entry.add_minion_list.iter()) {
                assert!(
                    known.contains(minion_id.as_str()),
                    "effect {} references unknown minion {minion_id}",
                    entry.effect_id
                );
            }
        }
    }

    #[test]
    fn curated_minion_links_reject_empty_or_duplicate() {
        let mut doc = read_policy("actors-minion-links.json");
        doc["entries"] = serde_json::json!([
            {"effect_id": "TestSummonPlayer", "minion_list": ["TestMinion"]},
            {"effect_id": "TestSummonPlayer", "minion_list": ["TestMinion"]}
        ]);
        let dup: Policy = serde_json::from_value(doc.clone()).expect("deserialize");
        assert!(dup.validate().is_err());

        doc["entries"] = serde_json::json!([
            {"effect_id": "TestSummonPlayer", "minion_list": []}
        ]);
        let empty: Policy = serde_json::from_value(doc).expect("deserialize");
        assert!(empty.validate().is_err());
    }
}
