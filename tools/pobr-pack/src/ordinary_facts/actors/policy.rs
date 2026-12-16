//! Evergreen curated actor catalog policy (no `compat_seed` dependency).

use std::collections::{BTreeMap, BTreeSet};

use pobr_data::catalog::actors::{LuaValueDef, MinionModDef};
use serde::Deserialize;

use super::{Catalog, prepared, projection::OWNED_FIELDS};

const SCHEMA: &str = "pobr-ordinary-actor-catalog-policy/v4";
const PROJECTION_SCHEMA: &str = "pobr-actor-fields/target-prepared-v3";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Policy {
    schema: String,
    catalog: CatalogSpec,
    pub projection_schema: String,
    owned_fields: Vec<String>,
    skill_list: SkillList,
    pub prepared_fields: prepared::Policy,
    pub entries: Vec<CuratedActor>,
    pub statement: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CuratedMinionMod {
    pub name: String,
    #[serde(rename = "type")]
    pub mod_type: String,
    pub value: LuaValueDef,
    #[serde(default)]
    pub flags: Option<LuaValueDef>,
    #[serde(default)]
    pub keyword_flags: Option<LuaValueDef>,
    #[serde(default)]
    pub tags: Vec<BTreeMap<String, LuaValueDef>>,
}

impl CuratedMinionMod {
    pub(super) fn to_def(&self) -> MinionModDef {
        MinionModDef {
            name: self.name.clone(),
            mod_type: self.mod_type.clone(),
            value: self.value.clone(),
            flags: self.flags.clone(),
            keyword_flags: self.keyword_flags.clone(),
            tags: self.tags.clone(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CuratedActor {
    pub id: String,
    #[serde(default)]
    pub monster_variety_id: Option<String>,
    #[serde(default = "default_accuracy")]
    pub accuracy: f64,
    #[serde(default)]
    pub limit: Option<String>,
    #[serde(default)]
    pub mod_list: Vec<CuratedMinionMod>,
    #[serde(default)]
    pub extra_flags: Vec<String>,
    #[serde(default)]
    pub spawn_location: Vec<String>,
}

impl CuratedActor {
    pub(super) fn variety_id(&self, catalog: Catalog) -> Result<&str, String> {
        match catalog {
            Catalog::Minions => self
                .monster_variety_id
                .as_deref()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    format!("minion {}: non-empty monster_variety_id required", self.id)
                }),
            Catalog::Spectres => {
                if let Some(vid) = &self.monster_variety_id
                    && vid != &self.id
                {
                    return Err(format!(
                        "spectre {}: monster_variety_id {vid:?} must match id",
                        self.id
                    ));
                }
                Ok(&self.id)
            }
        }
    }
}

fn default_accuracy() -> f64 {
    1.0
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SkillList {
    projection: String,
    authored_additions: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogSpec {
    domain: String,
    output_file: String,
    output_schema: String,
    variety_identity_field: String,
}

impl Policy {
    pub fn owned_fields(&self) -> Vec<&'static str> {
        let mut fields = OWNED_FIELDS.to_vec();
        fields.push("skill_list");
        fields.extend(prepared::FIELDS);
        fields
    }

    pub fn validate(&self, catalog: Catalog) -> Result<(), String> {
        if self.schema != SCHEMA || self.projection_schema != PROJECTION_SCHEMA {
            return Err("unsupported actor policy/projection schema".into());
        }
        self.prepared_fields.validate()?;
        if self.skill_list.projection != "MonsterVarieties.GrantedEffects/ordered-v1"
            || !self.skill_list.authored_additions.is_empty()
        {
            return Err("unsupported actor skill-list ownership/declaration".into());
        }
        if self.catalog.domain != catalog.name()
            || self.catalog.output_file != catalog.file()
            || self.catalog.output_schema != catalog.schema()
            || self.catalog.variety_identity_field != catalog.identity_field()
        {
            return Err("actor policy catalog domain/file/schema/identity mismatch".into());
        }
        let owned: BTreeSet<_> = self.owned_fields.iter().map(String::as_str).collect();
        if owned.len() != self.owned_fields.len()
            || owned != self.owned_fields().into_iter().collect()
        {
            return Err("actor policy owned fields differ from the supported projection".into());
        }
        if self.statement.trim().is_empty() {
            return Err("empty compatibility statement".into());
        }
        if self.entries.is_empty() {
            return Err("actor policy requires at least one curated entry".into());
        }
        let mut seen_ids = BTreeSet::new();
        for entry in &self.entries {
            if entry.id.is_empty() || !seen_ids.insert(entry.id.as_str()) {
                return Err(format!(
                    "empty or duplicate curated actor id {:?}",
                    entry.id
                ));
            }
            entry.variety_id(catalog)?;
            if !entry.accuracy.is_finite() || entry.accuracy <= 0.0 {
                return Err(format!(
                    "curated actor {}: accuracy must be finite and positive",
                    entry.id
                ));
            }
            if let Some(limit) = &entry.limit
                && limit.is_empty()
            {
                return Err(format!(
                    "curated actor {}: limit must be omitted rather than empty",
                    entry.id
                ));
            }
            let mut seen_flags = BTreeSet::new();
            for flag in &entry.extra_flags {
                if flag.is_empty() || !seen_flags.insert(flag.as_str()) {
                    return Err(format!(
                        "curated actor {}: empty or duplicate extra_flag {flag:?}",
                        entry.id
                    ));
                }
            }
            let mut seen_spawns = BTreeSet::new();
            for loc in &entry.spawn_location {
                if loc.is_empty() || !seen_spawns.insert(loc.as_str()) {
                    return Err(format!(
                        "curated actor {}: empty or duplicate spawn_location {loc:?}",
                        entry.id
                    ));
                }
            }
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
    fn repo_actor_policies_validate_without_compat_seed() {
        let minions: Policy =
            serde_json::from_value(read_policy("actors-minions.json")).expect("parse minions");
        minions.validate(Catalog::Minions).expect("valid minions");
        assert_eq!(minions.entries.len(), 41);

        let spectres: Policy =
            serde_json::from_value(read_policy("actors-spectres.json")).expect("parse spectres");
        spectres
            .validate(Catalog::Spectres)
            .expect("valid spectres");
        assert_eq!(spectres.entries.len(), 609);
    }

    #[test]
    fn curated_entries_validate_and_reject_bad_entries() {
        let mut doc = read_policy("actors-minions.json");
        doc["entries"] = serde_json::json!([
            {
                "id": "TestMinion",
                "monster_variety_id": "Metadata/Monsters/Test/TestMinion",
                "accuracy": 1.0,
                "limit": "ActiveTestLimit"
            }
        ]);
        let policy: Policy = serde_json::from_value(doc.clone()).expect("deserialize");
        policy
            .validate(Catalog::Minions)
            .expect("valid curated entry");

        // Duplicate id rejected.
        doc["entries"] = serde_json::json!([
            {"id": "TestMinion", "monster_variety_id": "Metadata/Monsters/Test/A"},
            {"id": "TestMinion", "monster_variety_id": "Metadata/Monsters/Test/B"}
        ]);
        let dup: Policy = serde_json::from_value(doc.clone()).expect("deserialize");
        assert!(dup.validate(Catalog::Minions).is_err());

        // Missing monster_variety_id rejected for Minions.
        doc["entries"] = serde_json::json!([{"id": "TestMinion"}]);
        let no_vid: Policy = serde_json::from_value(doc.clone()).expect("deserialize");
        assert!(no_vid.validate(Catalog::Minions).is_err());

        // Non-positive accuracy rejected.
        doc["entries"] = serde_json::json!([
            {"id": "TestMinion", "monster_variety_id": "Metadata/Monsters/Test/A", "accuracy": 0.0}
        ]);
        let bad_acc: Policy = serde_json::from_value(doc.clone()).expect("deserialize");
        assert!(bad_acc.validate(Catalog::Minions).is_err());

        // Empty limit string rejected (must omit instead).
        doc["entries"] = serde_json::json!([
            {"id": "TestMinion", "monster_variety_id": "Metadata/Monsters/Test/A", "limit": ""}
        ]);
        let empty_limit: Policy = serde_json::from_value(doc.clone()).expect("deserialize");
        assert!(empty_limit.validate(Catalog::Minions).is_err());

        // Unknown field inside nested mod_list entry rejected by deny_unknown_fields.
        doc["entries"] = serde_json::json!([
            {
                "id": "TestMinion",
                "monster_variety_id": "Metadata/Monsters/Test/A",
                "mod_list": [{
                    "name": "Speed",
                    "type": "INC",
                    "value": 10,
                    "keyword_flag": "Attack"
                }]
            }
        ]);
        let err = serde_json::from_value::<Policy>(doc)
            .err()
            .expect("unknown field in mod_list must fail")
            .to_string();
        assert!(err.contains("unknown field"), "unexpected: {err}");
    }
}
