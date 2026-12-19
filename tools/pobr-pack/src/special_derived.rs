//! Generates the keystone-derived special table.
//!
//! Deterministically derives `generated/special_derived.json` (schema =
//! `special_derived/v1`, the same structure as `special_mods/v1`) from the
//! keystone nodes in `data/<patch>/base/passive_tree.json`: each keystone
//! name becomes one whole-line-anchored special entry that produces a
//! `Keystone LIST` mod (literal value = the node's canonical name, kept in
//! proper case — matching field-for-field with
//! `pobr-core::mod_parser::parse_keystone_grant`'s generic path, avoiding a
//! case mismatch; the keystone's actual mods get expanded via
//! `env_finalize`'s `merge_keystones` lookup table).
//!
//! Cross-referenced against vendor `ModParser.lua:6151-6158`: each name in
//! `data.keystones` is registered as a whole-line specialModList key. This
//! step treats passive_tree.json's keystone nodes as the full set (a
//! superset is harmless — it just recognizes a few extra lines; any discrepancy is noted in `_meta`).
//!
//! **byte-stable discipline**: entries are sorted lexicographically by
//! keystone name, and serialization goes through the uniform pretty writer
//! (`ordinary_facts::compact_bytes`); rerunning with the same input produces zero byte-diff.
//!
//! **Downstream note**: when this step's output migrates into
//! `tools/precompile-mods`, the keystone segment must stay byte-equivalent.

use std::collections::BTreeMap;

use pobr_data::catalog::{PassiveNodeDef, PassiveNodeKind};
use serde::Serialize;

// -- Output schema (serialization side; same structure as pobr-data's
//    SpecialModsDef, defined independently to avoid coupling the pure-data crate to a serialization dependency) --

#[derive(Serialize)]
struct DerivedDoc {
    #[serde(rename = "_meta")]
    meta: DerivedMeta,
    entries: Vec<DerivedEntry>,
}

#[derive(Serialize)]
struct DerivedMeta {
    schema: &'static str,
    generator: &'static str,
    note: String,
}

#[derive(Serialize)]
struct DerivedEntry {
    id: String,
    pattern: String,
    mods: Vec<DerivedMod>,
    verified: bool,
    batch: &'static str,
    source_note: String,
}

#[derive(Serialize)]
struct DerivedMod {
    name: &'static str,
    #[serde(rename = "type")]
    mod_type: &'static str,
    value: String,
}

/// Snake-cases a keystone name into a stable id (matching the existing special_mods.json id style).
fn slug(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut prev_us = false;
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            prev_us = false;
        } else if !prev_us {
            out.push('_');
            prev_us = true;
        }
    }
    out.trim_matches('_').to_string()
}

/// Escapes regex metacharacters (keystone names contain `'`/spaces/etc.; whole-line anchoring is added by the interpreter with `^...$`).
fn regex_escape_lower(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    let mut out = String::with_capacity(lower.len());
    for c in lower.chars() {
        if "\\.+*?()|[]{}^$".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

pub(crate) fn project(tree_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let nodes: Vec<PassiveNodeDef> = serde_json::from_slice(tree_bytes)
        .map_err(|e| format!("invalid passive_tree.json: {e}"))?;

    let mut keystones: BTreeMap<String, &str> = BTreeMap::new();
    for node in nodes.iter().filter(|n| n.kind == PassiveNodeKind::Keystone) {
        let Some(name) = node.name.as_deref() else {
            continue;
        };
        let node_slug = slug(name);
        if node_slug.is_empty() {
            return Err(format!("keystone {name:?} produced an empty slug"));
        }
        let id = format!("keystone_{node_slug}");
        if let Some(&existing) = keystones.get(&id) {
            if existing != name {
                return Err(format!(
                    "keystone slug collision for {id}: {existing:?} vs {name:?}"
                ));
            }
            continue;
        }
        keystones.insert(id, name);
    }

    let entries: Vec<DerivedEntry> = keystones
        .into_iter()
        .map(|(id, name)| DerivedEntry {
            id,
            // The whole line, lowercased and escaped; the interpreter wraps
            // it in ^...$ at compile time (cross-referenced against vendor :6155-6158).
            pattern: regex_escape_lower(name),
            mods: vec![DerivedMod {
                name: "Keystone",
                mod_type: "LIST",
                // A proper-case literal value — matches the generic parse_keystone_grant field-for-field.
                value: name.to_string(),
            }],
            verified: false,
            batch: "S2",
            source_note: format!("passive_tree keystone「{name}」（C-1 派生）"),
        })
        .collect();

    // BTreeMap keys are already sorted lexicographically by id.
    let count = entries.len();

    let doc = DerivedDoc {
        meta: DerivedMeta {
            schema: "special_derived/v1",
            generator: "pobr-data-adapter --emit-special-derived",
            note: format!(
                "{count} 个 keystone（passive_tree kind=Keystone）派生；\
                 对照 vendor ModParser.lua:6151-6158 data.keystones（超集无害）"
            ),
        },
        entries,
    };

    crate::ordinary_facts::compact_bytes(&doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_normalizes() {
        assert_eq!(slug("Unwavering Stance"), "unwavering_stance");
        assert_eq!(slug("Zealot's Oath"), "zealot_s_oath");
        assert_eq!(slug("Mind Over Matter"), "mind_over_matter");
    }

    #[test]
    fn escape_lowers_and_escapes() {
        assert_eq!(regex_escape_lower("Zealot's Oath"), "zealot's oath");
        assert_eq!(regex_escape_lower("Eldritch Battery"), "eldritch battery");
    }

    #[test]
    fn deduplicates_identical_keystones_and_rejects_slug_collisions() {
        let make_tree = |names: &[&str]| {
            let nodes: Vec<serde_json::Value> = names
                .iter()
                .enumerate()
                .map(|(idx, name)| {
                    serde_json::json!({
                        "skill": idx + 1,
                        "id": format!("ks_{idx}"),
                        "name": name,
                        "kind": "keystone",
                        "stats": [],
                    })
                })
                .collect();
            serde_json::to_vec(&nodes).unwrap()
        };

        let deduped = project(&make_tree(&[
            "Mind Over Matter",
            "Mind Over Matter",
            "Blood Magic",
        ]))
        .unwrap();
        let parsed: serde_json::Value = serde_json::from_slice(&deduped).unwrap();
        let ids: Vec<&str> = parsed["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["id"].as_str().unwrap())
            .collect();
        assert_eq!(
            ids,
            vec!["keystone_blood_magic", "keystone_mind_over_matter"]
        );

        let err = project(&make_tree(&["Blood Magic", "Blood-Magic"]))
            .expect_err("colliding keystone slugs must fail");
        assert!(err.contains("keystone slug collision"), "unexpected: {err}");

        let err = project(&make_tree(&["---"])).expect_err("empty keystone slug must fail");
        assert!(err.contains("empty slug"), "unexpected: {err}");
    }
}
