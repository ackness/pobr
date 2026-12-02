//! Bind the target and archival catalog to the supported field projection.

use std::collections::BTreeSet;

use serde::Deserialize;

use super::{Catalog, prepared, projection::OWNED_FIELDS};
use crate::ordinary_facts::skill_stat_map::policy::{Source, identity};

pub(super) const PROJECTION: &str = "pobr-actor-fields/legacy-bb52-v1";
const SKILL_PROJECTION: &str = "pobr-actor-fields/target-skills-v2";
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Policy {
    schema: String,
    catalog: CatalogSpec,
    pub source: Source,
    pub projection_schema: String,
    owned_fields: Vec<String>,
    pub retained_compatibility_fields_observed: Vec<String>,
    #[serde(default)]
    skill_list: Option<SkillList>,
    #[serde(default)]
    pub prepared_fields: Option<prepared::Policy>,
    pub statement: String,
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
    pub fn target_skills(&self) -> bool {
        self.skill_list.is_some()
    }

    pub fn owned_fields(&self) -> Vec<&'static str> {
        let mut fields = OWNED_FIELDS.to_vec();
        if self.target_skills() {
            fields.push("skill_list");
        }
        if self.prepared_fields.is_some() {
            fields.extend(prepared::FIELDS);
        }
        fields
    }

    pub fn validate(&self, catalog: Catalog) -> Result<(), String> {
        let v1 = self.schema == "pobr-ordinary-actor-catalog-policy/v1"
            && self.projection_schema == PROJECTION
            && self.skill_list.is_none()
            && self.prepared_fields.is_none();
        let v2 = self.schema == "pobr-ordinary-actor-catalog-policy/v2"
            && self.projection_schema == SKILL_PROJECTION
            && self.skill_list.is_some()
            && self.prepared_fields.is_none();
        let v3 = self.schema == "pobr-ordinary-actor-catalog-policy/v3"
            && self.projection_schema == "pobr-actor-fields/target-prepared-v3"
            && self.skill_list.is_some()
            && self.prepared_fields.is_some();
        if !v1 && !v2 && !v3 {
            return Err("unsupported actor policy/projection schema".into());
        }
        if let Some(prepared) = &self.prepared_fields {
            prepared.validate()?;
        }
        if let Some(skills) = &self.skill_list
            && (skills.projection != "MonsterVarieties.GrantedEffects/ordered-v1"
                || !skills.authored_additions.is_empty())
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
        self.source.validate(catalog.file(), catalog.schema())?;
        let owned: BTreeSet<_> = self.owned_fields.iter().map(String::as_str).collect();
        if owned.len() != self.owned_fields.len()
            || owned != self.owned_fields().into_iter().collect()
        {
            return Err("actor policy owned fields differ from the supported projection".into());
        }
        let mut retained = BTreeSet::new();
        for field in &self.retained_compatibility_fields_observed {
            identity(field, "retained field name")?;
            if owned.contains(field.as_str()) || !retained.insert(field) {
                return Err("invalid/duplicate retained compatibility field".into());
            }
        }
        if self.statement.trim().is_empty() {
            return Err("empty compatibility statement".into());
        }
        Ok(())
    }
}
