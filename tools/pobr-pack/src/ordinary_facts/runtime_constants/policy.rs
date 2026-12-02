//! Closed selected-file identities and explicit target numeric bindings.

use super::super::stat_set_codec::policy::hex;
use crate::schema_id::{self, SchemaId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub(super) const FILES: [(&str, SchemaId); 3] = [
    ("game_constants.json", schema_id::GAME_CONSTANTS),
    ("character_constants.json", schema_id::CHARACTER_CONSTANTS),
    ("jewel_radii.json", schema_id::JEWEL_RADII),
];
const OPTIONAL_FILES: [(&str, SchemaId); 1] = [(
    "non_damaging_ailments.json",
    schema_id::NON_DAMAGING_AILMENTS,
)];
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Policy {
    schema: String,
    normalization: String,
    pub source_snapshot: Snapshot,
    pub source_files: Vec<SourceFile>,
    pub bindings: Vec<Binding>,
    pub statement: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Snapshot {
    pub path: String,
    pub schema_version: u32,
    pub sha256: String,
    pub snapshot_version: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SourceFile {
    pub file: String,
    pub relative_path: String,
    pub schema: String,
    pub sha256: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Binding {
    pub file: String,
    pub source_id: String,
    pub target_pointer: String,
    pub additional_divisors: Vec<f64>,
    #[serde(default)]
    pub allow_missing_leaf: bool,
}
impl Policy {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != "pobr-ordinary-runtime-constants-policy/v1"
            || self.normalization != "value_over_divisor_then_divide_in_order/v1"
        {
            return Err("unsupported runtime-constants policy schema/normalization".into());
        }
        let s = &self.source_snapshot;
        if s.schema_version != 3
            || s.snapshot_version.is_empty()
            || s.snapshot_version.trim() != s.snapshot_version
            || s.snapshot_version.contains(['/', '\\'])
            || matches!(s.snapshot_version.as_str(), "." | "..")
            || s.path != format!("data/{}/manifest.json", s.snapshot_version)
        {
            return Err("invalid source snapshot schema/version/path".into());
        }
        hex(&s.sha256, 64, "source snapshot SHA256")?;
        let mut files = BTreeSet::new();
        for f in &self.source_files {
            let schema = FILES
                .iter()
                .chain(OPTIONAL_FILES.iter())
                .find(|(name, _)| *name == f.file)
                .map(|(_, schema)| *schema)
                .ok_or("unknown selected constants file")?;
            if !files.insert(f.file.as_str())
                || f.relative_path != format!("base/{}", f.file)
                || !schema.accepts(&f.schema)
            {
                return Err("duplicate/invalid selected constants path/schema".into());
            }
            hex(&f.sha256, 64, "selected constants SHA256")?;
        }
        if FILES.iter().any(|(name, _)| !files.contains(name)) {
            return Err("incomplete selected constants file set".into());
        }
        let mut destinations = BTreeSet::new();
        if self.bindings.is_empty() {
            return Err("empty constants bindings".into());
        }
        for b in &self.bindings {
            if !files.contains(b.file.as_str())
                || b.source_id.is_empty()
                || !b.target_pointer.starts_with('/')
                || !destinations.insert((&b.file, &b.target_pointer))
            {
                return Err(
                    "invalid/duplicate constants binding destination or source identity".into(),
                );
            }
            if b.additional_divisors
                .iter()
                .any(|v| !v.is_finite() || *v == 0.0)
            {
                return Err("additional divisors must be finite and nonzero".into());
            }
        }
        if self.statement.trim().is_empty() {
            return Err("empty compatibility statement".into());
        }
        Ok(())
    }
}
