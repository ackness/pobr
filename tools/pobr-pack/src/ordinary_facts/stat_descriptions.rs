//! Source-owned ordinary scope catalogs with complete branch and unit metadata.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use pobr_data::catalog::stat_descriptions::StatDescriptionsDef;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::passive_tree::render::Renderer;
use super::stat_set_codec::{Pinned, read_json};
use crate::facts::reader::{self, VerifiedFacts};
use crate::raw_source::sha256_hex;
use crate::schema_id;

mod lookups;

pub(crate) const TABLES: [&str; 1] = ["Stats"];
const GLOBAL: &str = "Data/StatDescriptions/stat_descriptions.csd";
const SCOPE: &str = "stat_descriptions";

pub(crate) struct VerifiedDescriptions {
    pub(super) csd: Pinned,
    pub(super) manifest: Pinned,
    pub(super) descriptions_sha256: String,
    pub(super) descriptions_manifest_sha256: String,
}

impl VerifiedDescriptions {
    pub(crate) fn csd_document(&self) -> &Value {
        &self.csd.document
    }

    pub(crate) fn descriptions_sha256(&self) -> &str {
        &self.descriptions_sha256
    }

    pub(crate) fn descriptions_manifest_sha256(&self) -> &str {
        &self.descriptions_manifest_sha256
    }

    #[cfg(test)]
    pub(crate) fn for_test(document: Value) -> Self {
        let bytes = serde_json::to_vec(&document).expect("serialize test csd");
        let sha = sha256_hex(&bytes);
        Self {
            csd: Pinned {
                document,
                bytes,
                parent: PathBuf::new(),
            },
            manifest: Pinned {
                document: json!({}),
                bytes: b"{}".to_vec(),
                parent: PathBuf::new(),
            },
            descriptions_sha256: sha.clone(),
            descriptions_manifest_sha256: sha,
        }
    }
}

pub(crate) fn load_descriptions(
    input: &VerifiedFacts,
    descriptions: &Path,
) -> Result<VerifiedDescriptions, String> {
    let dir = descriptions.parent().ok_or_else(|| {
        format!(
            "descriptions path has no parent: {}",
            descriptions.display()
        )
    })?;
    let file_name = descriptions
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| format!("invalid descriptions file name: {}", descriptions.display()))?;
    let csd_bytes = crate::facts::trust::read_regular_under(dir, file_name)
        .map_err(|e| format!("descriptions: {e}"))?;
    let csd_doc =
        crate::facts::trust::strict_json(&csd_bytes).map_err(|e| format!("descriptions: {e}"))?;
    let manifest_bytes = crate::facts::trust::read_regular_under(dir, "manifest.json")
        .map_err(|e| format!("description manifest: {e}"))?;
    let manifest_doc = crate::facts::trust::strict_json(&manifest_bytes)
        .map_err(|e| format!("description manifest: {e}"))?;
    let descriptions_sha256 = sha256_hex(&csd_bytes);
    let descriptions_manifest_sha256 = sha256_hex(&manifest_bytes);
    if csd_doc["format"] != "repoe-native-description-branches/v1"
        || manifest_doc["format"] != "repoe-native-descriptions/v1"
        || manifest_doc["files"]["descriptions.json"]["sha256"] != descriptions_sha256
        || manifest_doc["files"]["descriptions.json"]["bytes"] != csd_bytes.len()
        || manifest_doc["source_identity"]["game"] != input.manifest["source_identity"]["game"]
        || manifest_doc["source_identity"]["game_patch"]
            != input.manifest["source_identity"]["game_patch"]
        || manifest_doc["source_identity"]["realm"] != input.manifest["source_identity"]["realm"]
    {
        return Err("description source identity mismatch".into());
    }
    Ok(VerifiedDescriptions {
        csd: Pinned {
            bytes: csd_bytes,
            document: csd_doc,
            parent: dir.to_path_buf(),
        },
        manifest: Pinned {
            bytes: manifest_bytes,
            document: manifest_doc,
            parent: dir.to_path_buf(),
        },
        descriptions_sha256,
        descriptions_manifest_sha256,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    schema: String,
    scopes: Vec<String>,
    statement: String,
    #[serde(default)]
    diagnostic_ownership: Option<DiagnosticOwnership>,
    #[serde(default)]
    descriptor_equivalence: Option<DescriptorEquivalence>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
enum DiagnosticOwnership {
    #[serde(rename = "explicit-no-description/v1")]
    ExplicitNoDescription,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
enum DescriptorEquivalence {
    #[serde(rename = "ordinary-plain-display/v1")]
    PlainDisplay,
}

#[expect(
    dead_code,
    reason = "domain receipt and sidecar provenance retained from adapter converter"
)]
pub(super) struct Converted {
    pub bytes: Vec<u8>,
    pub sidecars: BTreeMap<String, Vec<u8>>,
    pub protected_parents: Vec<PathBuf>,
    pub receipt: Value,
}

pub(super) fn validate_policy_doc(doc: Value) -> Result<(), String> {
    let policy: Policy =
        serde_json::from_value(doc).map_err(|e| format!("description policy: {e}"))?;
    validate_policy(&policy)
}

pub(super) fn convert(
    input: &VerifiedFacts,
    policy_path: &Path,
    loaded: &VerifiedDescriptions,
    supplement: Option<&reader::selected::Input>,
) -> Result<Converted, String> {
    let policy_input = read_json(policy_path, "description policy")?;
    let policy_sha256 = sha256_hex(&policy_input.bytes);
    let policy: Policy =
        serde_json::from_value(policy_input.document).map_err(|e| e.to_string())?;
    validate_policy(&policy)?;

    let csd = &loaded.csd;
    let manifest = &loaded.manifest;
    let descriptions_sha256 = &loaded.descriptions_sha256;
    let descriptions_manifest_sha256 = &loaded.descriptions_manifest_sha256;
    let lookup_manifest_sha256 = supplement.map(|extra| sha256_hex(&extra.manifest_bytes));
    let lookup_source = supplement.map(lookups::read).transpose()?;
    let empty = BTreeMap::new();
    let values = lookup_source.as_ref().map(|l| &l.values).unwrap_or(&empty);
    let mut projection = project_with_lookups(
        &policy.scopes,
        &csd.document,
        values,
        policy.diagnostic_ownership,
        policy.descriptor_equivalence,
    )?;
    projection.document["_meta"] = json!({
        "schema": schema_id::STAT_DESCRIPTIONS,
        "generator": "pobr-pack ordinary stat-descriptions",
        "facts_manifest_sha256": sha256_hex(&input.manifest_bytes),
        "source_identity": input.manifest["source_identity"],
        "lookup_manifest_sha256": lookup_manifest_sha256,
        "descriptions_sha256": descriptions_sha256,
        "descriptions_manifest_sha256": descriptions_manifest_sha256,
        "policy_sha256": policy_sha256,
    });
    let mut receipt = json!({
        "owned": "Own global/passive/aura CSD descriptors, ordered ordinary branches, representative single/compound templates, and explicit unrendered diagnostics without compat_seed",
        "target": projection.target,
        "unsupported": projection.unsupported,
        "lookups": lookup_source.as_ref().map(|l| &l.receipt),
        "statement": policy.statement,
        "descriptions": {
            "sha256": descriptions_sha256,
            "manifest_sha256": descriptions_manifest_sha256,
            "source_identity": manifest.document["source_identity"]
        },
        "limits": "Representative numeric 1 remains a capture marker. Optional raw-unit branch/format metadata owns reverse tier matching; ambiguous/unknown records remain diagnostics in receipt, never effectless approval."
    });
    if let Some(ownership) = policy.diagnostic_ownership {
        receipt["diagnostic_ownership"] = json!(ownership);
        receipt["diagnostic_limits"] = json!(
            "Own unique explicit no_description entries as unrendered diagnostics only; no rendered text is removed and no stat is accepted as effectless or omitted from complete effect packets."
        );
        projection.document["_meta"]["diagnostic_ownership"] = json!(ownership);
    }
    if let Some(equivalence) = policy.descriptor_equivalence {
        receipt["descriptor_equivalence"] = json!(equivalence);
        projection.document["_meta"]["descriptor_equivalence"] = json!(equivalence);
    }
    let _: StatDescriptionsDef = serde_json::from_value(projection.document.clone())
        .map_err(|e| format!("stat_descriptions: output DTO validation failed: {e}"))?;
    let mut sidecars = BTreeMap::from([
        ("description-policy.json".into(), policy_input.bytes),
        ("description-manifest.json".into(), manifest.bytes.clone()),
    ]);
    if let Some(extra) = supplement {
        sidecars.insert("lookup-manifest.json".into(), extra.manifest_bytes.clone());
        sidecars.insert(
            "lookup-tables.json".into(),
            reader::json_bytes(&extra.documents)?,
        );
    }
    Ok(Converted {
        bytes: super::pretty_bytes(&projection.document)?,
        sidecars,
        protected_parents: vec![
            policy_input.parent,
            csd.parent.clone(),
            manifest.parent.clone(),
        ],
        receipt,
    })
}

fn validate_policy(policy: &Policy) -> Result<(), String> {
    if policy.schema != "pobr-ordinary-stat-descriptions-policy/v2"
        || policy.statement.trim().is_empty()
    {
        return Err("description policy identity mismatch".into());
    }
    if policy.scopes.is_empty()
        || policy.scopes.iter().any(|s| s.trim().is_empty())
        || !policy.scopes.iter().any(|s| s == SCOPE)
    {
        return Err(
            "description policy must declare non-empty scopes including global scope".into(),
        );
    }
    let unique: BTreeSet<&str> = policy.scopes.iter().map(String::as_str).collect();
    if unique.len() != policy.scopes.len() {
        return Err("description policy contains duplicate scope names".into());
    }
    Ok(())
}

struct Projection {
    document: Value,
    target: BTreeMap<String, Value>,
    unsupported: BTreeMap<String, Value>,
}

fn entry_key(scope: &str, id: &str) -> String {
    if scope == SCOPE {
        id.into()
    } else {
        format!("{scope}::{id}")
    }
}

fn project_with_lookups(
    declared_scopes: &[String],
    csd: &Value,
    lookup_values: &super::passive_tree::render::LookupValues,
    diagnostic_ownership: Option<DiagnosticOwnership>,
    descriptor_equivalence: Option<DescriptorEquivalence>,
) -> Result<Projection, String> {
    let mut scopes_map = serde_json::Map::new();
    let mut target = BTreeMap::new();
    let mut unsupported = BTreeMap::new();
    let ordered_scopes: BTreeSet<&str> = declared_scopes.iter().map(String::as_str).collect();

    for name in ordered_scopes {
        let path = if name == SCOPE {
            GLOBAL.to_owned()
        } else {
            format!("Data/StatDescriptions/{name}.csd")
        };
        let records = csd["files"][&path]["records"]
            .as_array()
            .ok_or_else(|| format!("stat_descriptions: missing declared CSD scope {path}"))?;

        let renderer = Renderer::scope(csd, &path)?.with_lookup_values(lookup_values);
        let renderer = match descriptor_equivalence {
            Some(DescriptorEquivalence::PlainDisplay) => {
                renderer.with_plain_display_equivalence()?
            }
            None => renderer,
        };
        let mut owners: BTreeMap<String, Vec<&Value>> = BTreeMap::new();
        for record in records
            .iter()
            .filter(|r| r["kind"] == "description" || r["kind"] == "no_description")
        {
            let ids = record["ids"].as_array().ok_or("missing descriptor ids")?;
            if ids.is_empty() {
                return Err("empty descriptor ids".into());
            }
            for id in ids {
                let id = id
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or("invalid descriptor id")?;
                owners.entry(id.into()).or_default().push(record);
            }
        }

        let mut completed = BTreeSet::new();
        let mut unrendered = BTreeSet::new();
        let mut single = serde_json::Map::new();
        let mut compound = serde_json::Map::new();
        let mut descriptors = serde_json::Map::new();

        for (id, source) in &owners {
            if completed.contains(id) {
                continue;
            }
            // This set is a display diagnostic, not an effectless-stat allowlist.
            // An explicit directive may own it without authorizing Renderer::render
            // to omit that member from a complete passive/socketable effect packet.
            if diagnostic_ownership.is_some()
                && matches!(source.as_slice(), [record]
                    if record["kind"] == "no_description" && record["ids"] == json!([id]))
            {
                completed.insert(id.clone());
                unrendered.insert(id.clone());
                target.insert(
                    entry_key(name, id),
                    json!({
                        "scope": name,
                        "ownership": "unrendered-diagnostic",
                        "source_records_sha256": sha256_hex(&reader::json_bytes(source)?),
                        "effectless": false
                    }),
                );
                continue;
            }
            match renderer.catalog(id) {
                Ok((descriptor, evidence)) => {
                    let first = descriptor
                        .member_stats
                        .first()
                        .ok_or("empty descriptor ids")?;
                    if descriptor.member_stats.len() == 1 {
                        // The old single channel uses numeric 1 as a capture, not
                        // the actual scaled display of raw=1. Metadata owns units.
                        if let Some(branch) = descriptor.branches.iter().find(|b| {
                            b.conditions.iter().all(|c| {
                                c.min.is_none_or(|m| m <= 1)
                                    && c.max.is_none_or(|m| m >= 1)
                                    && c.not != Some(1)
                            })
                        }) {
                            let text =
                                super::passive_tree::render::representative(&branch.template, 1)?;
                            single.insert(first.clone(), json!([text]));
                        } else {
                            unrendered.insert(first.clone());
                        }
                    } else {
                        compound.insert(
                            first.clone(),
                            json!({
                                "member_stats": descriptor.member_stats,
                                "template": descriptor.branches[0].template,
                            }),
                        );
                    }
                    descriptors.insert(
                        first.clone(),
                        serde_json::to_value(&descriptor).map_err(|e| e.to_string())?,
                    );
                    for member in &descriptor.member_stats {
                        completed.insert(member.clone());
                        target.insert(
                            entry_key(name, member),
                            json!({"scope": name, "descriptor": first, "evidence": evidence}),
                        );
                    }
                }
                Err(reason) => {
                    unsupported.insert(
                        entry_key(name, id),
                        json!({
                            "scope": name,
                            "reason": reason,
                            "source_records_sha256": sha256_hex(&reader::json_bytes(source)?),
                        }),
                    );
                }
            }
        }

        let used: BTreeSet<_> = descriptors
            .values()
            .flat_map(|d| d["branches"].as_array().into_iter().flatten())
            .flat_map(|b| b["lookups"].as_array().into_iter().flatten())
            .filter_map(Value::as_str)
            .collect();
        let mut scope_obj = serde_json::Map::new();
        scope_obj.insert("single".into(), Value::Object(single));
        scope_obj.insert("compound".into(), Value::Object(compound));
        scope_obj.insert(
            "unrendered".into(),
            Value::Array(unrendered.into_iter().map(Value::String).collect()),
        );
        if !used.is_empty() {
            scope_obj.insert(
                "lookup_values".into(),
                serde_json::to_value(
                    lookup_values
                        .iter()
                        .filter(|(k, _)| used.contains(k.as_str()))
                        .collect::<BTreeMap<_, _>>(),
                )
                .map_err(|e| e.to_string())?,
            );
        }
        scope_obj.insert("descriptors".into(), Value::Object(descriptors));
        scopes_map.insert(name.to_owned(), Value::Object(scope_obj));
    }

    Ok(Projection {
        document: json!({ "scopes": Value::Object(scopes_map) }),
        target,
        unsupported,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_csd() -> Value {
        json!({
            "files": {
                "Data/StatDescriptions/stat_descriptions.csd": {
                    "path": "Data/StatDescriptions/stat_descriptions.csd",
                    "records": [
                        {
                            "kind": "description",
                            "ids": ["base_maximum_life"],
                            "groups": [{
                                "language_origin": "implicit-default",
                                "declared_language": null,
                                "branches": [{
                                    "restrictions_raw": [],
                                    "template_syntax_diagnostics": [],
                                    "condition_tokens_raw": ["#"],
                                    "quantifiers_lexical": [],
                                    "quantifier_tokens_raw": [],
                                    "template_raw": "{0:+d} to maximum [Life]"
                                }]
                            }]
                        },
                        {
                            "kind": "description",
                            "ids": ["min_fire", "max_fire"],
                            "groups": [{
                                "language_origin": "implicit-default",
                                "declared_language": null,
                                "branches": [{
                                    "restrictions_raw": [],
                                    "template_syntax_diagnostics": [],
                                    "condition_tokens_raw": ["#", "#"],
                                    "quantifiers_lexical": [],
                                    "quantifier_tokens_raw": [],
                                    "template_raw": "Adds {0} to {1} Fire Damage"
                                }]
                            }]
                        },
                        {
                            "kind": "no_description",
                            "ids": ["internal_flag"],
                            "groups": []
                        }
                    ]
                },
                "Data/StatDescriptions/passive_skill_stat_descriptions.csd": {
                    "path": "Data/StatDescriptions/passive_skill_stat_descriptions.csd",
                    "records": [
                        {
                            "kind": "no_description",
                            "ids": ["damage_taken_+%_from_hits"],
                            "groups": []
                        }
                    ]
                }
            }
        })
    }

    #[test]
    fn projects_single_compound_and_unrendered_without_compat_seed() {
        let scopes = vec![
            "stat_descriptions".to_owned(),
            "passive_skill_stat_descriptions".to_owned(),
        ];
        let proj = project_with_lookups(
            &scopes,
            &sample_csd(),
            &BTreeMap::new(),
            Some(DiagnosticOwnership::ExplicitNoDescription),
            Some(DescriptorEquivalence::PlainDisplay),
        )
        .unwrap();
        let typed: StatDescriptionsDef = serde_json::from_value(proj.document).unwrap();
        let global = &typed.scopes["stat_descriptions"];
        assert_eq!(global.single["base_maximum_life"], ["+1 to maximum Life"]);
        assert_eq!(
            global.compound["min_fire"].member_stats,
            ["min_fire", "max_fire"]
        );
        assert_eq!(global.unrendered, BTreeSet::from(["internal_flag".into()]));
        assert!(global.descriptors.contains_key("base_maximum_life"));
        assert!(global.descriptors.contains_key("min_fire"));
        assert_eq!(
            typed.scopes["passive_skill_stat_descriptions"].unrendered,
            BTreeSet::from(["damage_taken_+%_from_hits".into()])
        );
    }

    #[test]
    fn rejects_missing_declared_scope() {
        let scopes = vec!["stat_descriptions".to_owned(), "missing_scope".to_owned()];
        let err = project_with_lookups(
            &scopes,
            &sample_csd(),
            &BTreeMap::new(),
            Some(DiagnosticOwnership::ExplicitNoDescription),
            Some(DescriptorEquivalence::PlainDisplay),
        )
        .err()
        .expect("must fail closed on missing scope");
        assert!(
            err.contains("missing declared CSD scope"),
            "unexpected: {err}"
        );
    }

    #[test]
    fn repo_policy_validates_without_compat_seed() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../rules/policies/stat-descriptions.json");
        let pinned = read_json(&path, "repo stat-descriptions policy").unwrap();
        let policy: Policy = serde_json::from_value(pinned.document).unwrap();
        validate_policy(&policy).unwrap();
        assert_eq!(policy.scopes.len(), 3);
    }

    #[test]
    fn load_descriptions_verifies_format_manifest_digest_and_identity() {
        use std::fs;
        use std::sync::atomic::{AtomicU64, Ordering};

        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "pobr-desc-test-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();

        let facts = VerifiedFacts {
            root: PathBuf::new(),
            manifest: json!({
                "source_identity": {
                    "game": "poe2",
                    "game_patch": "1.0.0.4.3",
                    "realm": "international"
                }
            }),
            manifest_bytes: Vec::new(),
            documents: BTreeMap::new(),
            bytes: BTreeMap::new(),
        };

        let write_pair = |csd_format: &str, game_patch: &str, realm: &str| {
            let csd_bytes = serde_json::to_vec(&json!({
                "format": csd_format,
                "files": {}
            }))
            .unwrap();
            let manifest_bytes = serde_json::to_vec(&json!({
                "format": "repoe-native-descriptions/v1",
                "source_identity": {
                    "game": "poe2",
                    "game_patch": game_patch,
                    "realm": realm
                },
                "files": {
                    "descriptions.json": {
                        "bytes": csd_bytes.len(),
                        "sha256": sha256_hex(&csd_bytes)
                    }
                }
            }))
            .unwrap();
            fs::write(dir.join("descriptions.json"), &csd_bytes).unwrap();
            fs::write(dir.join("manifest.json"), &manifest_bytes).unwrap();
        };

        write_pair(
            "repoe-native-description-branches/v1",
            "1.0.0.4.3",
            "international",
        );
        assert!(load_descriptions(&facts, &dir.join("descriptions.json")).is_ok());

        write_pair("wrong-csd-format", "1.0.0.4.3", "international");
        assert!(
            load_descriptions(&facts, &dir.join("descriptions.json"))
                .err()
                .expect("wrong CSD format must fail")
                .contains("source identity mismatch")
        );

        write_pair("repoe-native-description-branches/v1", "1.0.0.4.3", "china");
        assert!(
            load_descriptions(&facts, &dir.join("descriptions.json"))
                .err()
                .expect("wrong realm must fail")
                .contains("source identity mismatch")
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
