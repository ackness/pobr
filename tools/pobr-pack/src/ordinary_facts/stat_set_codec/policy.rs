//! Evergreen thin `vendor_set_index` override policy and shared legacy helpers.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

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

pub(in crate::ordinary_facts) fn validate_extraction_metadata(
    meta: &Value,
    schema: &str,
) -> Result<(), String> {
    if meta["schema"] != schema
        || meta["generator"] != "sync-pob-catalog extract-lua"
        || meta["vendor"] != "PathOfBuilding-PoE2"
    {
        return Err("unsupported codec source metadata schema/generator/vendor".into());
    }
    hex(
        meta["vendor_commit"]
            .as_str()
            .ok_or("missing codec vendor commit")?,
        40,
        "codec vendor commit",
    )?;
    for field in ["vendor_commit_subject", "regen_command"] {
        if !meta[field].as_str().is_some_and(|v| !v.trim().is_empty()) {
            return Err(format!("codec metadata needs {field}"));
        }
    }
    let files = meta["extracted_files"]
        .as_array()
        .ok_or("codec metadata needs extracted_files")?;
    if files.is_empty()
        || files
            .iter()
            .any(|v| !v.as_str().is_some_and(|s| !s.is_empty()))
    {
        return Err("invalid codec metadata extracted_files".into());
    }
    Ok(())
}

pub(in crate::ordinary_facts) fn hex(
    value: &str,
    length: usize,
    field: &str,
) -> Result<(), String> {
    if value.len() != length
        || !value
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return Err(format!(
            "{field}: expected {length} lowercase hexadecimal characters"
        ));
    }
    Ok(())
}
