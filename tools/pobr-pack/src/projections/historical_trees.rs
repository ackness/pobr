//! Historical attribute-selector repair (`base/passive_trees/0_1..0_4.json`).
//!
//! Direct port of `RePoE/release/historical_trees.py`: verifies the pinned legacy tree
//! bytes and reviewed selector IDs against `rules/policies/historical-trees.json`,
//! rewrites `+5 to Strength` -> `+5 to any Attribute` on verified `Attribute` selector
//! nodes, and preserves insertion order and raw JSON number tokens.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::Deserialize;

use crate::facts::trust::{read_regular, require, strict_json};
use crate::pack::lossless::LosslessValue;
use crate::raw_source::sha256_hex;

const POLICY_SCHEMA: &str = "pobr-historical-attribute-selectors/v1";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Policy {
    pub schema: String,
    pub versions: BTreeMap<String, Binding>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Binding {
    pub input: BytePin,
    pub nodes: usize,
    pub selectors: usize,
    pub selector_ids: BytePin,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BytePin {
    pub bytes: usize,
    pub sha256: String,
}

impl Policy {
    pub(crate) fn load(path: &Path) -> Result<Self, String> {
        let bytes = read_regular(path)?;
        let value = strict_json(&bytes)?;
        let policy: Self =
            serde_json::from_value(value).map_err(|e| format!("historical-trees policy: {e}"))?;
        require(
            policy.schema == POLICY_SCHEMA,
            "unsupported historical-trees policy schema",
        )?;
        Ok(policy)
    }
}

pub(crate) fn project_all(
    policy_path: &Path,
    legacy_trees_dir: &Path,
) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let policy = Policy::load(policy_path)?;
    let mut outputs = BTreeMap::new();
    for (version, binding) in &policy.versions {
        let raw = read_regular(&legacy_trees_dir.join(format!("{version}.json")))?;
        let projected = project_one(&raw, binding)?;
        outputs.insert(format!("base/passive_trees/{version}.json"), projected);
    }
    Ok(outputs)
}

fn check_pin(raw: &[u8], expected: &BytePin, label: &str) -> Result<(), String> {
    require(
        raw.len() == expected.bytes && sha256_hex(raw) == expected.sha256,
        &format!("historical-trees byte pin mismatch: {label}"),
    )
}

fn project_one(raw: &[u8], binding: &Binding) -> Result<Vec<u8>, String> {
    check_pin(raw, &binding.input, "input")?;
    let mut root = LosslessValue::parse(raw)?;
    let nodes = root
        .as_array()
        .ok_or("historical tree must be a JSON array")?;
    require(
        nodes.len() == binding.nodes,
        "Historical node inventory changed",
    )?;

    let mut seen = BTreeSet::new();
    let mut selectors: Vec<u64> = Vec::new();
    for node in nodes {
        require(node.as_object().is_some(), "Invalid historical node")?;
        let skill = node
            .get("skill")
            .and_then(LosslessValue::as_u64)
            .filter(|&v| v <= u64::from(u32::MAX))
            .ok_or("Invalid historical skill id")?;
        require(seen.insert(skill), "Duplicate historical skill id")?;
        if node.get("name").and_then(LosslessValue::as_str) != Some("Attribute") {
            continue;
        }
        let id_ok =
            node.get("id").and_then(LosslessValue::as_str) == Some(skill.to_string().as_str());
        let kind_ok = node.get("kind").and_then(LosslessValue::as_str) == Some("normal");
        let stats_ok = matches!(
            node.get("stats").and_then(LosslessValue::as_array),
            Some([LosslessValue::String(s)]) if s == "+5 to Strength"
        );
        let native_ok = matches!(node.get("native_stats"), None | Some(LosslessValue::Null));
        let variants_ok = match node.get("variants") {
            None | Some(LosslessValue::Null) => true,
            Some(LosslessValue::Array(v)) => v.is_empty(),
            _ => false,
        };
        let asc_ok = matches!(node.get("ascendancy_id"), None | Some(LosslessValue::Null));
        let armour_ok = !node
            .get("apply_to_armour")
            .and_then(LosslessValue::as_bool)
            .unwrap_or(false);
        require(
            id_ok && kind_ok && stats_ok && native_ok && variants_ok && asc_ok && armour_ok,
            &format!("Unreviewed attribute selector shape: {skill}"),
        )?;
        selectors.push(skill);
    }

    selectors.sort_unstable();
    require(
        selectors.len() == binding.selectors,
        "Historical selector count changed",
    )?;
    let mut ids_bytes = serde_json::to_vec(&selectors).map_err(|e| e.to_string())?;
    ids_bytes.push(b'\n');
    check_pin(&ids_bytes, &binding.selector_ids, "selector_ids")?;

    let selected: BTreeSet<u64> = selectors.into_iter().collect();
    for node in root
        .as_array_mut()
        .ok_or("historical tree must be a JSON array")?
    {
        let skill = node
            .get("skill")
            .and_then(LosslessValue::as_u64)
            .ok_or("missing skill")?;
        if selected.contains(&skill) {
            let stats = node
                .get_mut("stats")
                .ok_or("missing stats on attribute selector")?;
            *stats =
                LosslessValue::Array(vec![LosslessValue::String("+5 to any Attribute".into())]);
        }
    }
    Ok(root.to_pretty_bytes())
}
