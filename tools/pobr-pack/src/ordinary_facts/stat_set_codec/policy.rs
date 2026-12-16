//! Evergreen thin `vendor_set_index` override policy and shared legacy helpers.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Policy {
    pub schema: String,
    #[serde(default)]
    pub index_overrides: BTreeMap<String, Vec<String>>,
    pub statement: String,
}

impl Policy {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != "pobr-ordinary-stat-set-codec-policy/v2" {
            return Err("unsupported stat-set codec policy schema".into());
        }
        if self.statement.trim().is_empty() {
            return Err("codec policy needs non-empty statement".into());
        }
        for (skill, set_ids) in &self.index_overrides {
            if skill.trim().is_empty() || set_ids.is_empty() {
                return Err(format!(
                    "codec policy index_overrides entry for {skill:?} must be non-empty"
                ));
            }
            let mut seen = BTreeSet::new();
            for set_id in set_ids {
                if set_id.trim().is_empty() || !seen.insert(set_id.as_str()) {
                    return Err(format!(
                        "codec policy index_overrides for {skill:?} has empty or duplicate set_id {set_id:?}"
                    ));
                }
            }
        }
        Ok(())
    }
}
