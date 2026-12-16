//! Evergreen quality applicability policy, separate from numeric facts.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::raw_source::sha256_hex;
use crate::skills::quality::{Compatibility, validate_compatibility};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Policy {
    schema: String,
    pub compatibility: Compatibility,
    pub target_applicability: Applicability,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Applicability {
    kind: String,
    statement: String,
}

pub(in crate::ordinary_facts) struct Pinned {
    pub(super) policy: Policy,
    pub(super) sha256: String,
}

pub(in crate::ordinary_facts) fn validate_doc(doc: serde_json::Value) -> Result<Policy, String> {
    let policy: Policy = serde_json::from_value(doc).map_err(|e| format!("quality policy: {e}"))?;
    if policy.schema != "pobr-ordinary-quality-policy/v2" {
        return Err("unsupported quality policy schema".into());
    }
    validate_compatibility(&policy.compatibility)?;
    if policy.target_applicability.kind != "complete-quality-owners-except-dnt-only-gems"
        || policy.target_applicability.statement.trim().is_empty()
    {
        return Err("invalid quality target applicability".into());
    }
    Ok(policy)
}

pub(in crate::ordinary_facts) fn read(path: &Path) -> Result<Pinned, String> {
    let input = super::super::stat_set_codec::read_json(path, "quality policy")?;
    let policy = validate_doc(input.document)?;
    Ok(Pinned {
        sha256: sha256_hex(&input.bytes),
        policy,
    })
}
