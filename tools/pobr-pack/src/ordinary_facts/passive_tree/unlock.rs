//! Physical prerequisite identities in the existing all-prerequisites DTO.

use super::{ascendancy, source};
use crate::facts::reader::VerifiedFacts;
use pobr_data::catalog::PassiveUnlockConstraint;
use serde_json::Value;

pub(super) fn validate(input: &VerifiedFacts) -> Result<(), String> {
    for (field, kind, array, target) in [
        ("UnlockedBy", "row", true, "PassiveSkills"),
        ("VisibleForAscendancy", "foreignrow", false, "Ascendancy"),
    ] {
        source::column(input, "PassiveSkills", field, kind, array, Some(target))?;
    }
    Ok(())
}

pub(super) fn project(
    facts: &source::Facts<'_>,
    ascendancy: &ascendancy::Source,
    row: usize,
) -> Result<Option<PassiveUnlockConstraint>, String> {
    let raw = facts.tables.row("PassiveSkills", row)?;
    let refs = raw["UnlockedBy"]
        .as_array()
        .ok_or("UnlockedBy must be an array")?;
    let mut nodes = Vec::with_capacity(refs.len());
    for reference in refs {
        let target = index(reference)?;
        let definition = facts.tables.row("PassiveSkills", target)?;
        nodes.push(source::graph_id(definition)?);
    }
    let visibility = raw
        .get("VisibleForAscendancy")
        .ok_or("missing VisibleForAscendancy")?;
    let visible = if visibility.is_null() {
        None
    } else {
        let target = index(visibility)?;
        Some(
            ascendancy
                .entries
                .get(&target)
                .ok_or("unlock targets unavailable ascendancy")?
                .id
                .clone(),
        )
    };
    if nodes.is_empty() && visible.is_none() {
        Ok(None)
    } else {
        Ok(Some(PassiveUnlockConstraint {
            nodes,
            ascendancy: visible,
        }))
    }
}

pub(super) fn validate_variant(raw: &Value) -> Result<(), String> {
    let nodes = raw["UnlockedBy"]
        .as_array()
        .ok_or("variant UnlockedBy must be an array")?;
    let visibility = raw
        .get("VisibleForAscendancy")
        .ok_or("missing variant VisibleForAscendancy")?;
    if !nodes.is_empty() || !visibility.is_null() {
        return Err(format!(
            "variant {}: unlock context cannot be represented by PassiveNodeVariant",
            raw["Id"]
        ));
    }
    Ok(())
}

fn index(value: &Value) -> Result<usize, String> {
    value
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .ok_or("invalid unlock physical reference".into())
}
