//! Evergreen policy schema for `base/game_constants.json` and
//! `base/character_constants.json`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub(super) const FILES: [&str; 2] = ["game_constants.json", "character_constants.json"];
const POLICY_SCHEMA: &str = "pobr-ordinary-runtime-constants-policy/v2";
const NORMALIZATION: &str = "value_over_divisor_then_divide_in_order/v1";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Policy {
    schema: String,
    normalization: String,
    pub defaults: BTreeMap<String, Value>,
    pub bindings: Vec<GameConstantBinding>,
    pub character_ot_bindings: Vec<CharacterOtBinding>,
    pub statement: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GameConstantBinding {
    pub file: String,
    pub source_id: String,
    pub target_pointer: String,
    pub additional_divisors: Vec<f64>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CharacterOtBinding {
    pub file: String,
    pub source_key: String,
    pub target_pointer: String,
    pub additional_divisors: Vec<f64>,
}

impl Policy {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != POLICY_SCHEMA || self.normalization != NORMALIZATION {
            return Err("unsupported runtime-constants policy schema/normalization".into());
        }
        let expected_files: BTreeSet<&str> = FILES.into_iter().collect();
        let actual_files: BTreeSet<&str> = self.defaults.keys().map(String::as_str).collect();
        if actual_files != expected_files {
            return Err(format!(
                "runtime-constants policy defaults files mismatch: expected {expected_files:?}, got {actual_files:?}"
            ));
        }
        for (file, doc) in &self.defaults {
            if !doc.is_object() {
                return Err(format!(
                    "runtime-constants policy defaults[{file:?}] must be a JSON object"
                ));
            }
        }
        if self.bindings.is_empty() {
            return Err("empty runtime-constants GameConstants bindings".into());
        }
        let mut destinations = BTreeSet::new();
        for b in &self.bindings {
            if !expected_files.contains(b.file.as_str())
                || b.source_id.trim().is_empty()
                || !b.target_pointer.starts_with('/')
                || !destinations.insert((b.file.as_str(), b.target_pointer.as_str()))
            {
                return Err(format!(
                    "invalid/duplicate GameConstants binding destination {:?}{:?}",
                    b.file, b.target_pointer
                ));
            }
            validate_divisors(&b.additional_divisors)?;
        }
        for b in &self.character_ot_bindings {
            if !expected_files.contains(b.file.as_str())
                || b.source_key.trim().is_empty()
                || !b.target_pointer.starts_with('/')
                || !destinations.insert((b.file.as_str(), b.target_pointer.as_str()))
            {
                return Err(format!(
                    "invalid/duplicate Character.ot binding destination {:?}{:?}",
                    b.file, b.target_pointer
                ));
            }
            validate_divisors(&b.additional_divisors)?;
        }
        if self.statement.trim().is_empty() {
            return Err("empty runtime-constants policy statement".into());
        }
        Ok(())
    }
}

fn validate_divisors(divisors: &[f64]) -> Result<(), String> {
    if divisors.iter().any(|v| !v.is_finite() || *v == 0.0) {
        return Err("additional divisors must be finite and nonzero".into());
    }
    Ok(())
}
