//! Evergreen skill-overrides interpretation policy (`pobr-ordinary-skill-overrides-policy/v3`).

use std::collections::BTreeSet;

use pobr_data::catalog::skill_overrides::{
    OVERRIDE_STAT_DOT_IS_AREA, OVERRIDE_STAT_EXPLODE_CORPSE, OVERRIDE_STAT_IMPLICIT_STAT,
    OVERRIDE_STAT_SKILL_ATTACK_SPEED_MORE, SkillOverrideEntry,
};
use serde::Deserialize;

pub(super) fn identity(value: &str, field: &str) -> Result<(), String> {
    if value.is_empty() || value.trim() != value || value.chars().any(char::is_control) {
        return Err(format!("{field}: nonempty canonical identity required"));
    }
    Ok(())
}

pub(super) const POLICY_SCHEMA: &str = "pobr-ordinary-skill-overrides-policy/v3";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RetainedEntry {
    pub skill: String,
    pub stat: String,
    pub stat_set: u32,
    #[serde(default)]
    pub value: Option<f64>,
    #[serde(default)]
    pub stat_id: Option<String>,
    #[serde(default)]
    pub virtual_skill: bool,
}

impl RetainedEntry {
    pub(super) fn to_override_entry(&self) -> SkillOverrideEntry {
        SkillOverrideEntry {
            skill: self.skill.clone(),
            stat: self.stat.clone(),
            stat_set: Some(self.stat_set),
            value: self.value,
            per_level: None,
            stat_id: self.stat_id.clone(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Policy {
    pub schema: String,
    pub statement: String,
    pub retained_entries: Vec<RetainedEntry>,
}

impl Policy {
    pub(super) fn validate(&self) -> Result<(), String> {
        if self.schema != POLICY_SCHEMA {
            return Err("unsupported skill-overrides policy schema".into());
        }
        if self.statement.trim().is_empty() {
            return Err("skill-overrides policy needs a statement".into());
        }
        let mut seen = BTreeSet::new();
        for entry in &self.retained_entries {
            identity(&entry.skill, "skill-overrides policy skill")?;
            if entry.stat_set == 0 {
                return Err(format!(
                    "skill-overrides policy {}: stat_set must be >= 1",
                    entry.skill
                ));
            }
            match entry.stat.as_str() {
                OVERRIDE_STAT_IMPLICIT_STAT => {
                    let stat_id = entry.stat_id.as_deref().ok_or_else(|| {
                        format!(
                            "skill-overrides policy {}: implicit_stat requires stat_id",
                            entry.skill
                        )
                    })?;
                    identity(stat_id, "skill-overrides policy stat_id")?;
                    if entry.value.is_some() {
                        return Err(format!(
                            "skill-overrides policy {}: implicit_stat must not set value",
                            entry.skill
                        ));
                    }
                }
                OVERRIDE_STAT_EXPLODE_CORPSE
                | OVERRIDE_STAT_SKILL_ATTACK_SPEED_MORE
                | OVERRIDE_STAT_DOT_IS_AREA => {
                    if !entry.value.is_some_and(f64::is_finite) || entry.stat_id.is_some() {
                        return Err(format!(
                            "skill-overrides policy {} ({}): requires finite value without stat_id",
                            entry.skill, entry.stat
                        ));
                    }
                }
                other => {
                    return Err(format!(
                        "skill-overrides policy {} has unsupported retained stat {other:?}",
                        entry.skill
                    ));
                }
            }
            let key = (
                entry.skill.as_str(),
                entry.stat.as_str(),
                entry.stat_set,
                entry.stat_id.as_deref(),
            );
            if !seen.insert(key) {
                return Err(format!(
                    "skill-overrides policy duplicate retained entry {key:?}"
                ));
            }
        }
        Ok(())
    }
}
