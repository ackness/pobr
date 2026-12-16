//! Fixed relationship/alias curation, with explicitly unprovided authoring evidence.

use crate::schema_id;
use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::super::skill_stat_map::policy::Source;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Policy {
    schema: String,
    catalog: Catalog,
    pub source: Source,
    projection_schema: String,
    owned_fields: Vec<String>,
    pub alias_catalog: AliasCatalog,
    #[serde(default)]
    pub curated_additions: Vec<CuratedLink>,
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AliasCatalog {
    pub aliases: Vec<Alias>,
    pub source_declaration: Declaration,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Alias {
    pub id: String,
    pub monster_variety_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_catalog_row: Option<usize>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Declaration {
    snapshot_version: String,
    path: String,
    metadata: Value,
    role: String,
}

impl Policy {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != "pobr-ordinary-minion-links-policy/v1"
            || self.projection_schema != "pobr-minion-links/target-boolean-fixed-curation-v1"
            || self.catalog.domain != "granted-effect-minions"
            || self.catalog.output_file != super::FILE
            || self.catalog.output_schema != super::SCHEMA
            || self.owned_fields != ["ignore_minion_types"]
        {
            return Err(
                "unsupported minion-links policy schema/domain/projection/owned fields".into(),
            );
        }
        self.source.validate(super::FILE, super::SCHEMA)?;
        let declaration = &self.alias_catalog.source_declaration;
        // Validate declaration shape only: never read the unprovided authoring catalog.
        Source {
            snapshot_version: declaration.snapshot_version.clone(),
            path: declaration.path.clone(),
            sha256: None,
            metadata: declaration.metadata.clone(),
        }
        .validate("minions.json", schema_id::MINIONS)?;
        if declaration.role
            != "parent-verified policy authoring only; not a future producer-read input"
        {
            return Err("unsupported alias authoring declaration role".into());
        }
        let mut ids = BTreeSet::new();
        for alias in &self.alias_catalog.aliases {
            if alias.id.is_empty() || alias.monster_variety_id.is_empty() || !ids.insert(&alias.id)
            {
                return Err("empty/duplicate policy alias or empty variety identity".into());
            }
        }
        let mut curated_effects = BTreeSet::new();
        for addition in &self.curated_additions {
            if addition.effect_id.is_empty() || !curated_effects.insert(addition.effect_id.as_str())
            {
                return Err("empty/duplicate curated minion-links effect_id".into());
            }
            if addition.minion_list.is_empty() && addition.add_minion_list.is_empty() {
                return Err(format!(
                    "curated minion-links {}: requires non-empty minion_list or add_minion_list",
                    addition.effect_id
                ));
            }
            for alias_id in addition
                .minion_list
                .iter()
                .chain(addition.add_minion_list.iter())
            {
                if !ids.contains(alias_id) {
                    return Err(format!(
                        "curated minion-links {}: unknown policy alias {alias_id}",
                        addition.effect_id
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

    fn repo_minion_links_policy() -> serde_json::Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../rules/policies/actors-minion-links.json");
        serde_json::from_slice(&std::fs::read(path).expect("read actors-minion-links.json"))
            .expect("parse actors-minion-links.json")
    }

    #[test]
    fn curated_minion_links_validate_aliases_and_reject_unknown() {
        let mut doc = repo_minion_links_policy();
        doc["alias_catalog"]["aliases"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({
                "id": "TestCuratedMinion",
                "monster_variety_id": "Metadata/Monsters/Test/TestCuratedMinion"
            }));
        doc["curated_additions"] = serde_json::json!([
            {"effect_id": "TestSummonPlayer", "minion_list": ["TestCuratedMinion"]}
        ]);
        let policy: Policy = serde_json::from_value(doc.clone()).expect("deserialize");
        policy.validate().expect("valid curated link");

        // Unknown alias rejected.
        doc["curated_additions"] = serde_json::json!([
            {"effect_id": "TestSummonPlayer", "minion_list": ["NoSuchAlias"]}
        ]);
        let unknown: Policy = serde_json::from_value(doc.clone()).expect("deserialize");
        assert!(unknown.validate().is_err());

        // Empty minion lists rejected.
        doc["curated_additions"] = serde_json::json!([
            {"effect_id": "TestSummonPlayer", "minion_list": []}
        ]);
        let empty: Policy = serde_json::from_value(doc).expect("deserialize");
        assert!(empty.validate().is_err());
    }
}
