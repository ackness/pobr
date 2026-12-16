//! Physical quality facts through the existing ordinary effect-wide conversion.

mod policy;
mod publication;

use crate::schema_id;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::facts::reader::{Tables, VerifiedFacts};
use crate::raw_source::sha256_hex;
use crate::skills::quality::{self, IndexedId, RawQuality};

pub(super) use policy::{Args, read as read_policy};

pub(super) fn validate_policy_doc(doc: Value) -> Result<(), String> {
    policy::validate_doc(doc)?;
    Ok(())
}
pub(super) const TABLES: [&str; 3] = ["GrantedEffects", "Stats", "GrantedEffectQualityStats"];
const FIELDS: [&str; 7] = [
    "GrantedEffect",
    "Stats",
    "StatsValuesPermille",
    "ApplyToStatSets",
    "AltStats",
    "AltStatValuesPermille",
    "AltApplyToStatSets",
];

#[expect(
    dead_code,
    reason = "sidecar provenance retained from adapter converter"
)]
pub(super) struct Converted {
    pub overlay: BTreeMap<String, Vec<u8>>,
    pub receipt: Value,
    pub policy_bytes: Vec<u8>,
    pub policy_parent: PathBuf,
}

pub(super) fn convert(
    input: &VerifiedFacts,
    pinned: policy::Pinned,
    coverage: &mut super::coverage::Coverage,
) -> Result<Converted, String> {
    let selected = pinned.tables();
    let tables = super::gem_effects::gem_tables(input, selected)?;
    check_columns(input)?;
    let effects = identities(&tables, "GrantedEffects")?;
    let stats = identities(&tables, "Stats")?;
    let mut rows = Vec::new();
    let mut owners = Vec::new();
    let mut raw_rows = Vec::new();
    let mut source_owners = BTreeSet::new();
    for source_row in 0..tables.len("GrantedEffectQualityStats") {
        let raw = tables.row("GrantedEffectQualityStats", source_row)?;
        let row: RawQuality = serde_json::from_value(raw.clone())
            .map_err(|e| format!("GrantedEffectQualityStats/{source_row}: {e}"))?;
        // The physical schema declares signed i32 scopes; the existing quality
        // metadata uses u32 positions. Zero is valid, null/negative is not a position.
        for scope in row.sets.iter().chain(&row.alt_sets) {
            i32::try_from(*scope)
                .map_err(|_| format!("quality/{source_row}: scope exceeds source i32"))?;
        }
        let id = effects.get(&row.effect).ok_or_else(|| {
            format!(
                "quality/{source_row}: dangling GrantedEffect {}",
                row.effect
            )
        })?;
        owners
            .push(json!({"effect_id":id, "source_row":source_row, "effect_source_row":row.effect}));
        source_owners.insert(id.clone());
        raw_rows.push((source_row, row.effect, id.clone(), raw));
        rows.push(row);
    }
    let (effective_compatibility, publication) = if selected == publication::TABLES {
        let partition = publication::validate_and_partition(
            input,
            &tables,
            &pinned.policy.compatibility,
            &source_owners,
            coverage,
        )?;
        (partition.compatibility, Some(partition.receipt))
    } else {
        (pinned.policy.compatibility.clone(), None)
    };
    let mut excluded = Vec::new();
    for (source_row, effect_row, id, raw) in raw_rows {
        if let Some(reason) = effective_compatibility.excluded_effects.get(&id) {
            // Preserve excluded raw values as evidence, not as runtime quality.
            let facts: BTreeMap<_, _> = FIELDS.iter().map(|name| (*name, &raw[*name])).collect();
            excluded.push(json!({
                "effect_id":id, "source_row":source_row, "effect_source_row":effect_row,
                "reason":reason, "raw_fields":facts,
                "status":"compatibility-excluded; not a claim of no effect"
            }));
        }
    }
    // Validates both channels, including excluded owners: no unresolved references,
    // duplicate owners or missing decisions can be hidden by policy filtering.
    let converted =
        quality::convert_rows(&effects, &stats, rows, &effective_compatibility, coverage)?;
    let mut inputs = BTreeMap::new();
    for table in selected {
        let path = format!("tables/{table}.json");
        let entry = if let Some(bytes) = input.bytes.get(&path) {
            json!({"bytes": bytes.len(), "sha256": sha256_hex(bytes)})
        } else {
            let fp = &input.manifest["files"][&path];
            let len = fp["bytes"]
                .as_u64()
                .ok_or_else(|| format!("missing verified payload bytes for {path}"))?;
            let sha = fp["sha256"]
                .as_str()
                .ok_or_else(|| format!("missing verified payload sha256 for {path}"))?;
            json!({"bytes": len, "sha256": sha})
        };
        inputs.insert(path, entry);
    }
    let mut doc = json!({
        "_meta": {
            "schema":schema_id::GEM_QUALITY_STATS,
            "generator":"pobr-data-adapter --ordinary-domain gem-quality",
            "poe_version":input.manifest["source_identity"]["game_patch"],
            "source_manifest_sha256":sha256_hex(&input.manifest_bytes),
            "quality_policy_sha256":pinned.sha256,
            "target_source":input.manifest["source_identity"],
            "inputs":inputs,
            "compatibility":effective_compatibility,
            "target_applicability":pinned.policy.target_applicability,
            "unapplied_stat_set_scopes":converted.scopes
        },
        "effects":converted.effects
    });
    let mut receipt = json!({
        "enabled_effects":converted.effects.len(),
        "source_quality_rows":tables.len("GrantedEffectQualityStats"),
        "quality_policy":{"file":"quality-policy.json", "bytes":pinned.bytes.len(), "sha256":pinned.sha256},
        "target_applicability":pinned.policy.target_applicability,
        "owners":owners,
        "excluded_effects":excluded,
        "unapplied_stat_set_scopes":converted.scopes,
        "unmapped_source_columns":unmapped(input, &tables)?,
        "mapping": {
            "identity":"GrantedEffect -> GrantedEffects.Id; Stats/AltStats -> Stats.Id via verified physical rows, not values._index, names or stable-ID sorting",
            "rates":"StatsValuesPermille/AltStatValuesPermille signed i32 / 1000.0; main then alt, preserving zero, negative values, order and repeated stats",
            "scope":"ApplyToStatSets/AltApplyToStatSets preserved unapplied under the existing effect-wide model policy; positions are not foreign keys",
            "classification":"complete policy enabled/excluded owner partition; IsSupport and gem membership do not filter quality",
            "consumer":"unchanged alt/Gemling gating and trunc(rate * quality); no AddTypes/AddMinionTypes or set application mechanism"
        },
        "pending":[
            "Unapplied scope positions and unconsumed columns remain target facts, not globally effectless.",
            "Other skill compatibility assets, minion mappings and complete ordinary runtime assembly/adoption remain outside this domain.",
            "Target applicability is reuse of the existing model policy for the pinned F; it is not independent game-rule proof or source acquisition approval."
        ]
    });
    if let Some(publication) = publication {
        doc["_meta"]["publication"] = json!({"rule":publication["rule"], "published_owners":converted.effects.len(), "excluded_owners":excluded.len()});
        receipt["publication"] = publication;
        for entry in receipt["excluded_effects"]
            .as_array_mut()
            .ok_or("missing exclusion evidence")?
        {
            entry["status"] = json!(
                "DNT-only gem relationships; raw quality preserved as evidence, not a claim of no effect"
            );
        }
        receipt["pending"][2] = json!(
            "Publication membership is checked against target gem facts; it does not certify consumer calculation support or source acquisition."
        );
        receipt["mapping"]["classification"] = json!(
            "all source quality owners except verified DNT-only gem owners; explicit complete partition checked against primary/additional gem facts"
        );
    }
    Ok(Converted {
        overlay: BTreeMap::from([("gem_quality_stats.json".into(), super::pretty_bytes(&doc)?)]),
        receipt,
        policy_bytes: pinned.bytes,
        policy_parent: pinned.parent,
    })
}

fn identities(tables: &Tables<'_>, table: &str) -> Result<BTreeMap<usize, String>, String> {
    let rows = (0..tables.len(table))
        .map(|index| {
            let raw = tables.row(table, index)?;
            Ok(IndexedId {
                // Tables::selected has already checked _row == index in these bytes.
                index,
                id: raw["Id"].as_str().ok_or("invalid stable Id")?.into(),
            })
        })
        .collect::<Result<_, String>>()?;
    quality::index(rows, table)
}

fn check_columns(input: &VerifiedFacts) -> Result<(), String> {
    for (table, name, kind, array, target) in [
        ("GrantedEffects", "Id", "string", false, None),
        ("Stats", "Id", "string", false, None),
        (
            "GrantedEffectQualityStats",
            "GrantedEffect",
            "foreignrow",
            false,
            Some("GrantedEffects"),
        ),
        (
            "GrantedEffectQualityStats",
            "Stats",
            "foreignrow",
            true,
            Some("Stats"),
        ),
        (
            "GrantedEffectQualityStats",
            "StatsValuesPermille",
            "i32",
            true,
            None,
        ),
        (
            "GrantedEffectQualityStats",
            "ApplyToStatSets",
            "i32",
            true,
            None,
        ),
        (
            "GrantedEffectQualityStats",
            "AltStats",
            "foreignrow",
            true,
            Some("Stats"),
        ),
        (
            "GrantedEffectQualityStats",
            "AltStatValuesPermille",
            "i32",
            true,
            None,
        ),
        (
            "GrantedEffectQualityStats",
            "AltApplyToStatSets",
            "i32",
            true,
            None,
        ),
    ] {
        super::convert::column(
            input,
            table,
            &[name],
            &json!({
                "name":name, "type":kind, "array":array, "interval":false,
                "references":target.map(|table| json!({"table":table}))
            }),
        )?;
    }
    Ok(())
}

fn unmapped(input: &VerifiedFacts, tables: &Tables<'_>) -> Result<Vec<Value>, String> {
    let mut result = Vec::new();
    for table in TABLES {
        let path = format!("tables/{table}.json");
        let doc = input
            .documents
            .get(&path)
            .ok_or_else(|| format!("unverified physical table: {table}"))?;
        let used: &[&str] = if table == "GrantedEffectQualityStats" {
            &FIELDS
        } else {
            &["Id"]
        };
        let columns: Vec<_> = doc["columns"]
            .as_array()
            .ok_or("missing columns")?
            .iter()
            .filter(|c| {
                c["physical_fields"].as_array().is_some_and(|fields| {
                    fields
                        .iter()
                        .any(|f| !used.iter().any(|name| f.as_str() == Some(*name)))
                })
            })
            .collect();
        if columns.is_empty() {
            continue;
        }
        // Owner identities are listed once above. The original pinned table retains
        // all values, including additional-type arrays; do not duplicate whole tables.
        result.push(json!({
            "table":table, "payload":format!("tables/{table}.json"),
            "columns":columns, "source_row_range":{"start":0, "end_exclusive":tables.len(table)},
            "affected_ids":if table == "GrantedEffectQualityStats" {
                "conversion.owners maps every quality row to its effect ID"
            } else {
                "Id in each source row; conversion.owners identifies the quality-owner subset"
            },
            "status":"unconsumed; retained in pinned F, not inferred effectless"
        }));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;
    use crate::ordinary_facts::coverage::{AdapterMode, Coverage};

    fn table_doc(name: &str, cols: Value, rows: Vec<Value>) -> Value {
        let fields: Vec<String> = cols
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["physical_fields"][0].as_str().unwrap().to_owned())
            .collect();
        let wrapped: Vec<Value> = rows
            .into_iter()
            .enumerate()
            .map(|(i, values)| json!({"_row": i, "values": values}))
            .collect();
        let count = wrapped.len();
        json!({
            "table": name,
            "raw_resource": format!("Data/Balance/{name}.datc64"),
            "row_key": "_row",
            "physical_fields": fields,
            "columns": cols,
            "rows": wrapped,
            "validation": {"rows": count, "warnings": [], "schema_row_bytes": 1, "actual_row_bytes": usize::from(count > 0)},
        })
    }

    fn col(index: usize, name: &str, kind: &str, array: bool, target: Option<&str>) -> Value {
        json!({
            "source_column": index,
            "physical_fields": [name],
            "schema": {
                "name": name,
                "type": kind,
                "array": array,
                "interval": false,
                "references": target.map(|t| json!({"table": t}))
            }
        })
    }

    #[test]
    fn writes_effective_compatibility_and_handles_missing_bytes_without_panic() {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "pobr-quality-test-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        let policy_path = dir.join("quality.json");
        fs::write(
            &policy_path,
            serde_json::to_vec(&json!({
                "schema": "pobr-ordinary-quality-policy/v2",
                "compatibility": {
                    "effects": ["StaleOld05Effect"],
                    "excluded_effects": {},
                    "scope_policy": "preserve_effect_wide_quality"
                },
                "target_applicability": {
                    "kind": "complete-quality-owners-except-dnt-only-gems",
                    "statement": "test"
                }
            }))
            .unwrap(),
        )
        .unwrap();

        let docs_list = [
            (
                "tables/GrantedEffects.json",
                table_doc(
                    "GrantedEffects",
                    json!([col(0, "Id", "string", false, None)]),
                    vec![json!({"Id": "LiveSkill"}), json!({"Id": "DntSkill"})],
                ),
            ),
            (
                "tables/Stats.json",
                table_doc(
                    "Stats",
                    json!([col(0, "Id", "string", false, None)]),
                    vec![json!({"Id": "damage_+%"})],
                ),
            ),
            (
                "tables/GrantedEffectQualityStats.json",
                table_doc(
                    "GrantedEffectQualityStats",
                    json!([
                        col(
                            0,
                            "GrantedEffect",
                            "foreignrow",
                            false,
                            Some("GrantedEffects")
                        ),
                        col(1, "Stats", "foreignrow", true, Some("Stats")),
                        col(2, "StatsValuesPermille", "i32", true, None),
                        col(3, "ApplyToStatSets", "i32", true, None),
                        col(4, "AltStats", "foreignrow", true, Some("Stats")),
                        col(5, "AltStatValuesPermille", "i32", true, None),
                        col(6, "AltApplyToStatSets", "i32", true, None),
                    ]),
                    vec![
                        json!({"GrantedEffect": 0, "Stats": [0], "StatsValuesPermille": [1000], "ApplyToStatSets": [], "AltStats": [], "AltStatValuesPermille": [], "AltApplyToStatSets": []}),
                        json!({"GrantedEffect": 1, "Stats": [0], "StatsValuesPermille": [500], "ApplyToStatSets": [], "AltStats": [], "AltStatValuesPermille": [], "AltApplyToStatSets": []}),
                    ],
                ),
            ),
            (
                "tables/BaseItemTypes.json",
                table_doc(
                    "BaseItemTypes",
                    json!([
                        col(0, "Id", "string", false, None),
                        col(1, "Name", "string", false, None),
                    ]),
                    vec![
                        json!({"Id": "GemLive", "Name": "Live Gem"}),
                        json!({"Id": "GemDnt", "Name": "[DNT] Unused Gem"}),
                    ],
                ),
            ),
            (
                "tables/SkillGems.json",
                table_doc(
                    "SkillGems",
                    json!([
                        col(
                            0,
                            "BaseItemType",
                            "foreignrow",
                            false,
                            Some("BaseItemTypes")
                        ),
                        col(1, "GemEffects", "foreignrow", true, Some("GemEffects")),
                        col(2, "GemType", "i32", false, None),
                        col(3, "GemColour", "i32", false, None),
                        col(4, "MinLevelReq", "i32", false, None),
                        col(5, "StrengthRequirementPercent", "i32", false, None),
                        col(6, "DexterityRequirementPercent", "i32", false, None),
                        col(7, "IntelligenceRequirementPercent", "i32", false, None),
                        col(
                            8,
                            "ItemExperienceType",
                            "foreignrow",
                            false,
                            Some("ItemExperienceTypes")
                        ),
                    ]),
                    vec![
                        json!({"BaseItemType": 0, "GemEffects": [0], "GemType": 1, "GemColour": 1, "MinLevelReq": 1, "StrengthRequirementPercent": 100, "DexterityRequirementPercent": 0, "IntelligenceRequirementPercent": 0, "ItemExperienceType": 0}),
                        json!({"BaseItemType": 1, "GemEffects": [1], "GemType": 1, "GemColour": 1, "MinLevelReq": 1, "StrengthRequirementPercent": 100, "DexterityRequirementPercent": 0, "IntelligenceRequirementPercent": 0, "ItemExperienceType": 0}),
                    ],
                ),
            ),
            (
                "tables/GemEffects.json",
                table_doc(
                    "GemEffects",
                    json!([
                        col(0, "Id", "string", false, None),
                        col(
                            1,
                            "GrantedEffect",
                            "foreignrow",
                            false,
                            Some("GrantedEffects")
                        ),
                        col(
                            2,
                            "AdditionalGrantedEffects",
                            "foreignrow",
                            true,
                            Some("GrantedEffects")
                        ),
                    ]),
                    vec![
                        json!({"Id": "LiveVariant", "GrantedEffect": 0, "AdditionalGrantedEffects": []}),
                        json!({"Id": "DntVariant", "GrantedEffect": 1, "AdditionalGrantedEffects": []}),
                    ],
                ),
            ),
        ];

        let mut documents = BTreeMap::new();
        let mut files = serde_json::Map::new();
        for (path, doc) in docs_list {
            let bytes = serde_json::to_vec(&doc).unwrap();
            files.insert(
                path.into(),
                json!({"bytes": bytes.len(), "sha256": sha256_hex(&bytes)}),
            );
            documents.insert(path.into(), doc);
        }
        // Intentionally leave `bytes` empty to verify no bare `input.bytes[&path]` panic.
        let facts = VerifiedFacts {
            root: PathBuf::new(),
            manifest: json!({
                "source_identity": {"game": "poe2", "game_patch": "1.0.0.4.3", "realm": "international"},
                "summary": {"item_experience_types": 1},
                "files": Value::Object(files)
            }),
            manifest_bytes: b"{}".to_vec(),
            documents,
            bytes: BTreeMap::new(),
        };

        let pinned = read_policy(&Args { path: policy_path }).unwrap();
        let mut coverage = Coverage::new(AdapterMode::Strict, "gem-quality");
        let converted = convert(&facts, pinned, &mut coverage).unwrap();
        let out: Value =
            serde_json::from_slice(&converted.overlay["gem_quality_stats.json"]).unwrap();

        // Effective compatibility must contain LiveSkill (published) and DntSkill (excluded),
        // and must NOT retain the stale 0.5 policy effect StaleOld05Effect.
        assert_eq!(
            out["_meta"]["compatibility"]["effects"],
            json!(["LiveSkill"])
        );
        assert!(
            out["_meta"]["compatibility"]["excluded_effects"]
                .as_object()
                .unwrap()
                .contains_key("DntSkill")
        );
        assert_eq!(out["_meta"]["publication"]["published_owners"], 1);
        assert_eq!(out["_meta"]["publication"]["excluded_owners"], 1);

        let _ = fs::remove_dir_all(&dir);
    }
}
