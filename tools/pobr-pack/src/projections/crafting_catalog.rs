//! Special-currency crafting catalog (`overlay/trade_crafting_sources.json`).
//!
//! Direct port of `RePoE/release/crafting_catalog.py`: validates `crafting.json`
//! (`repoe-native-crafting-facts/v1`) and emits `pobr-trade-crafting-catalog/v1`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::{Value, json};

use crate::facts::reader::VerifiedFacts;
use crate::facts::trust::{read_regular_under, require, strict_json};
use crate::ordinary_facts::pretty_bytes;
use crate::raw_source::sha256_hex;

const FORMAT: &str = "repoe-native-crafting-facts/v1";
const POLICY: &str = "pobr-trade-crafting-catalog/v1";
const TABLES: [&str; 7] = [
    "BaseItemTypes",
    "ItemClasses",
    "Mods",
    "Stats",
    "Essences",
    "EssenceTargetItemCategories",
    "EssenceMods",
];

pub(crate) fn project(
    crafting_dir: &Path,
    facts_manifest_sha256: &str,
    game_patch: &str,
    realm: &str,
) -> Result<Vec<u8>, String> {
    let mbytes = read_regular_under(crafting_dir, "manifest.json")
        .map_err(|e| format!("crafting manifest.json required: {e}"))?;
    let manifest = strict_json(&mbytes)?;
    require(
        manifest["format"] == FORMAT,
        "Unknown crafting manifest format",
    )?;
    let identity = &manifest["source_identity"];
    require(
        identity["game"] == "poe2"
            && identity["game_patch"] == game_patch
            && identity["realm"] == realm,
        "Crafting manifest source_identity mismatch",
    )?;
    let raw_crafting = read_regular_under(crafting_dir, "crafting.json")?;
    let pin = &manifest["files"]["crafting.json"];
    require(
        pin["bytes"].as_u64() == Some(raw_crafting.len() as u64)
            && pin["sha256"].as_str() == Some(sha256_hex(&raw_crafting).as_str()),
        "crafting.json fingerprint mismatch",
    )?;
    let facts = strict_json(&raw_crafting)?;
    project_doc(
        &facts,
        &sha256_hex(&mbytes),
        facts_manifest_sha256,
        game_patch,
        realm,
    )
}

/// Project an embedded `crafting.json` verified through the main facts manifest.
#[allow(dead_code)]
pub(crate) fn project_embedded(facts: &mut VerifiedFacts) -> Result<Vec<u8>, String> {
    facts.ensure_file("crafting.json")?;
    let doc = facts
        .documents
        .get("crafting.json")
        .ok_or("missing verified crafting.json")?;
    let facts_manifest_sha256 = sha256_hex(&facts.manifest_bytes);
    let game_patch = facts.game_patch()?.to_owned();
    let realm = facts.realm()?.to_owned();
    project_doc(
        doc,
        &facts_manifest_sha256,
        &facts_manifest_sha256,
        &game_patch,
        &realm,
    )
}

fn check_ref<'a>(
    counts: &BTreeMap<&str, usize>,
    value: &'a Value,
    table: &str,
    nullable: bool,
) -> Result<Option<&'a Value>, String> {
    if value.is_null() {
        require(nullable, &format!("Selected {table} reference is null"))?;
        return Ok(None);
    }
    let obj = value
        .as_object()
        .ok_or_else(|| format!("Invalid {table} reference"))?;
    let row = obj
        .get("row")
        .and_then(Value::as_u64)
        .and_then(|u| usize::try_from(u).ok())
        .ok_or_else(|| format!("Invalid {table} row"))?;
    require(
        obj.get("table").and_then(Value::as_str) == Some(table)
            && counts.get(table).is_some_and(|&n| row < n),
        &format!("Invalid {table} reference"),
    )?;
    if !matches!(table, "Essences" | "EssenceMods") {
        require(
            obj.get("id")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty()),
            &format!("Missing {table} string ID"),
        )?;
    }
    Ok(Some(value))
}

fn ordered<'a>(
    counts: &BTreeMap<&str, usize>,
    values: &'a Value,
    table: &str,
) -> Result<Vec<Option<&'a Value>>, String> {
    let arr = values
        .as_array()
        .ok_or_else(|| format!("Expected ordered {table} references"))?;
    let mut out = Vec::with_capacity(arr.len());
    for (index, item) in arr.iter().enumerate() {
        require(
            item["source_slot"].as_u64() == Some(index as u64),
            "Changed reference array order",
        )?;
        out.push(check_ref(counts, &item["target"], table, true)?);
    }
    Ok(out)
}

fn project_doc(
    facts: &Value,
    source_manifest_sha256: &str,
    facts_manifest_sha256: &str,
    game_patch: &str,
    realm: &str,
) -> Result<Vec<u8>, String> {
    require(facts["format"] == FORMAT, "Unknown crafting facts format")?;
    let counts_obj = facts["summary"]["tables"]
        .as_object()
        .ok_or("Invalid crafting table inventory")?;
    let expected_tables: BTreeSet<&str> = TABLES.into_iter().collect();
    let actual_tables: BTreeSet<&str> = counts_obj.keys().map(String::as_str).collect();
    require(
        actual_tables == expected_tables,
        "Invalid crafting table inventory",
    )?;
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for (k, v) in counts_obj {
        let n = v
            .as_u64()
            .and_then(|u| usize::try_from(u).ok())
            .ok_or("Invalid crafting table count")?;
        counts.insert(k.as_str(), n);
    }

    let mods = facts["mods"].as_array().ok_or("Invalid Mods collection")?;
    require(mods.len() == counts["Mods"], "Incomplete Mods collection")?;
    let mut mod_ids = BTreeSet::new();
    for (index, m) in mods.iter().enumerate() {
        let identity = check_ref(&counts, &m["mod"], "Mods", false)?.unwrap();
        let row = identity["row"].as_u64().unwrap() as usize;
        let id = identity["id"].as_str().unwrap();
        require(
            row == index && mod_ids.insert(id),
            "Duplicate/changed Mods identity",
        )?;
        require(
            m["level_raw"].as_i64().is_some() && m["has_hardmode_values_raw"].is_boolean(),
            "Invalid raw mod level/hardmode flag",
        )?;
        let slots = m["slots"]
            .as_array()
            .ok_or("Eight ordered stat slots required")?;
        require(slots.len() == 8, "Eight ordered stat slots required")?;
        for (i, slot) in slots.iter().enumerate() {
            require(
                slot["slot"].as_u64() == Some((i + 1) as u64),
                "Eight ordered stat slots required",
            )?;
            check_ref(&counts, &slot["stat"], "Stats", true)?;
            for key in ["min_raw", "max_raw", "min_hardmode_raw", "max_hardmode_raw"] {
                require(
                    slot[key].is_null() || slot[key].as_i64().is_some(),
                    "Invalid raw stat endpoints",
                )?;
            }
        }
    }

    let essences = facts["essences"]
        .as_array()
        .ok_or("Incomplete crafting join owners")?;
    let categories = facts["categories"]
        .as_array()
        .ok_or("Incomplete crafting join owners")?;
    require(
        essences.len() == counts["Essences"]
            && categories.len() == counts["EssenceTargetItemCategories"],
        "Incomplete crafting join owners",
    )?;
    for (index, row) in essences.iter().enumerate() {
        let r = check_ref(&counts, &row["essence"], "Essences", false)?.unwrap();
        require(
            r["row"].as_u64() == Some(index as u64),
            "Changed essence identity",
        )?;
        check_ref(&counts, &row["currency"], "BaseItemTypes", true)?;
    }
    for (index, row) in categories.iter().enumerate() {
        let r = check_ref(
            &counts,
            &row["category"],
            "EssenceTargetItemCategories",
            false,
        )?
        .unwrap();
        require(
            r["row"].as_u64() == Some(index as u64),
            "Changed category identity",
        )?;
        ordered(&counts, &row["item_classes"], "ItemClasses")?;
    }

    let rows = facts["essence_mods"]
        .as_array()
        .ok_or("Incomplete EssenceMods collection")?;
    require(
        rows.len() == counts["EssenceMods"],
        "Incomplete EssenceMods collection",
    )?;

    let mut result: BTreeMap<(&'static str, String), (&Value, BTreeSet<String>)> = BTreeMap::new();
    for (index, row) in rows.iter().enumerate() {
        let src = check_ref(&counts, &row["source"], "EssenceMods", false)?.unwrap();
        require(
            src["row"].as_u64() == Some(index as u64),
            "Changed recipe row identity",
        )?;
        let essence = check_ref(&counts, &row["essence"], "Essences", true)?;
        let category = check_ref(
            &counts,
            &row["target_category"],
            "EssenceTargetItemCategories",
            true,
        )?;
        let currency = check_ref(&counts, &row["currency"], "BaseItemTypes", true)?;

        let expected_currency = match essence {
            None => &Value::Null,
            Some(e) => &essences[e["row"].as_u64().unwrap() as usize]["currency"],
        };
        require(
            &row["currency"] == expected_currency,
            "Recipe currency differs from essence owner",
        )?;
        let expected_classes = match category {
            None => &Value::Null,
            Some(c) => &categories[c["row"].as_u64().unwrap() as usize]["item_classes"],
        };
        require(
            &row["item_classes"] == expected_classes,
            "Recipe classes differ from category owner",
        )?;

        let direct = check_ref(&counts, &row["mod"], "Mods", true)?;
        let display = check_ref(&counts, &row["display_mod"], "Mods", true)?;
        let outcomes = ordered(&counts, &row["outcome_mods"], "Mods")?;
        for v in [direct, display]
            .into_iter()
            .chain(outcomes.iter().copied())
            .flatten()
        {
            let mrow = v["row"].as_u64().unwrap() as usize;
            require(v == &mods[mrow]["mod"], "Changed joined Mods identity")?;
        }
        let weights = row["outcome_mod_weights_raw"]
            .as_array()
            .ok_or("Invalid raw outcome weights")?;
        require(
            weights.iter().all(|w| w.is_null() || w.as_i64().is_some()),
            "Invalid raw outcome weights",
        )?;

        let currency_name = currency
            .and_then(|c| c["id"].as_str())
            .map(|id| id.rsplit('/').next().unwrap_or(id))
            .unwrap_or("");
        let source = if currency_name.starts_with("CurrencyVerisiumAlloy") {
            "alloy"
        } else {
            "essence"
        };
        if source != "alloy"
            && !currency_name.starts_with("CurrencyPerfectEssence")
            && !currency_name.starts_with("CurrencyCorruptedEssence")
        {
            continue;
        }
        require(category.is_some(), "Selected category owner is null")?;
        let classes = ordered(&counts, &row["item_classes"], "ItemClasses")?;
        require(
            classes.iter().all(Option::is_some),
            "Selected item class is null",
        )?;
        let choices: Vec<&Value> = if !outcomes.is_empty() {
            require(
                outcomes.iter().all(Option::is_some),
                "Selected recipe has no identified outcome",
            )?;
            outcomes.into_iter().flatten().collect()
        } else if let Some(d) = direct {
            vec![d]
        } else {
            return Err("Selected recipe has no identified outcome".into());
        };
        require(
            !choices.is_empty(),
            "Selected recipe has no identified outcome",
        )?;

        for choice in choices {
            let mod_id = choice["id"].as_str().unwrap().to_owned();
            let mod_row = choice["row"].as_u64().unwrap() as usize;
            let entry = result
                .entry((source, mod_id))
                .or_insert_with(|| (&mods[mod_row], BTreeSet::new()));
            for cls in &classes {
                entry
                    .1
                    .insert(cls.unwrap()["id"].as_str().unwrap().to_owned());
            }
        }
    }

    let mut recipes = Vec::with_capacity(result.len());
    for ((source, identity), (mod_row, types)) in result {
        let mut stats = Vec::new();
        for slot in mod_row["slots"].as_array().unwrap() {
            if slot["stat"].is_null() {
                continue;
            }
            let low = slot["min_raw"]
                .as_i64()
                .ok_or("Selected identified stat lacks a regular interval")?;
            let high = slot["max_raw"]
                .as_i64()
                .ok_or("Selected identified stat lacks a regular interval")?;
            require(
                low <= high,
                "Selected identified stat lacks a regular interval",
            )?;
            stats.push(json!({
                "id": slot["stat"]["id"],
                "min": low,
                "max": high,
            }));
        }
        let item_types: Vec<String> = types.into_iter().collect();
        recipes.push(json!({
            "source": source,
            "id": identity,
            "item_types": item_types,
            "level": mod_row["level_raw"],
            "stats": stats,
        }));
    }

    let doc = json!({
        "_meta": {
            "schema": POLICY,
            "source": FORMAT,
            "source_manifest_sha256": source_manifest_sha256,
            "input_manifest_sha256": facts_manifest_sha256,
            "declared_target": {
                "game": "poe2",
                "game_patch": game_patch,
                "realm": realm,
            },
            "scope": "Selected special-currency categories and identified regular-stat ranges; not complete effects, eligibility or probabilities.",
            "client_identity_independently_observed": false,
        },
        "mods": recipes,
    });
    pretty_bytes(&doc)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TestDir(PathBuf);

    impl TestDir {
        fn new(label: &str) -> Self {
            let pid = std::process::id();
            for _ in 0..1000 {
                let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
                let path = std::env::temp_dir().join(format!("pobr-crafting-{label}-{pid}-{seq}"));
                if fs::create_dir(&path).is_ok() {
                    return Self(path);
                }
            }
            panic!("failed to allocate temp dir");
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn minimal_crafting_doc() -> Value {
        json!({
            "format": FORMAT,
            "summary": {
                "tables": {
                    "BaseItemTypes": 0,
                    "ItemClasses": 0,
                    "Mods": 0,
                    "Stats": 0,
                    "Essences": 0,
                    "EssenceTargetItemCategories": 0,
                    "EssenceMods": 0
                }
            },
            "mods": [],
            "essences": [],
            "categories": [],
            "essence_mods": []
        })
    }

    fn write_crafting_package(
        dir: &Path,
        game: &str,
        game_patch: &str,
        realm: &str,
        crafting_bytes: &[u8],
    ) {
        fs::write(dir.join("crafting.json"), crafting_bytes).unwrap();
        let manifest = json!({
            "format": FORMAT,
            "source_identity": {
                "game": game,
                "game_patch": game_patch,
                "realm": realm
            },
            "files": {
                "crafting.json": {
                    "bytes": crafting_bytes.len(),
                    "sha256": sha256_hex(crafting_bytes)
                }
            }
        });
        fs::write(
            dir.join("manifest.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn standalone_project_requires_manifest_identity_and_digest() {
        let bytes = serde_json::to_vec(&minimal_crafting_doc()).unwrap();

        // Missing manifest.json must fail (no raw fallback).
        let no_manifest = TestDir::new("no-manifest");
        fs::write(no_manifest.path().join("crafting.json"), &bytes).unwrap();
        let err = project(
            no_manifest.path(),
            "facts_sha",
            "1.0.0.4.3",
            "international",
        )
        .expect_err("missing manifest must fail");
        assert!(err.contains("manifest.json required"), "unexpected: {err}");

        // Valid manifest + matching identity passes.
        let valid = TestDir::new("valid");
        write_crafting_package(valid.path(), "poe2", "1.0.0.4.3", "international", &bytes);
        let out = project(valid.path(), "facts_sha", "1.0.0.4.3", "international").unwrap();
        let parsed: Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(
            parsed["_meta"]["declared_target"]["game_patch"],
            "1.0.0.4.3"
        );
        assert_eq!(parsed["mods"], json!([]));

        // Wrong patch or realm must fail.
        for (g, p, r) in [
            ("poe1", "1.0.0.4.3", "international"),
            ("poe2", "0.5.5.8", "international"),
            ("poe2", "1.0.0.4.3", "china"),
        ] {
            let mismatch = TestDir::new("mismatch");
            write_crafting_package(mismatch.path(), g, p, r, &bytes);
            let err = project(mismatch.path(), "facts_sha", "1.0.0.4.3", "international")
                .expect_err("mismatched identity must fail");
            assert!(
                err.contains("source_identity mismatch"),
                "unexpected for ({g}, {p}, {r}): {err}"
            );
        }

        // Tampered crafting.json fails fingerprint check.
        let tampered = TestDir::new("tampered");
        write_crafting_package(
            tampered.path(),
            "poe2",
            "1.0.0.4.3",
            "international",
            &bytes,
        );
        fs::write(tampered.path().join("crafting.json"), b"{}").unwrap();
        let err = project(tampered.path(), "facts_sha", "1.0.0.4.3", "international")
            .expect_err("tampered crafting.json must fail");
        assert!(err.contains("fingerprint mismatch"), "unexpected: {err}");
    }

    #[test]
    fn embedded_project_verifies_via_main_facts_manifest() {
        let dir = TestDir::new("embedded");
        let crafting_bytes = serde_json::to_vec(&minimal_crafting_doc()).unwrap();
        fs::write(dir.path().join("crafting.json"), &crafting_bytes).unwrap();
        let manifest = json!({
            "format": "repoe-native-facts/v4",
            "source_identity": {
                "game": "poe2",
                "game_patch": "1.0.0.4.3",
                "realm": "international"
            },
            "files": {
                "crafting.json": {
                    "bytes": crafting_bytes.len(),
                    "sha256": sha256_hex(&crafting_bytes)
                }
            }
        });
        fs::write(
            dir.path().join("manifest.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();

        let mut verified = VerifiedFacts::open(dir.path()).unwrap();
        let out = project_embedded(&mut verified).unwrap();
        let parsed: Value = serde_json::from_slice(&out).unwrap();
        let expected_sha = sha256_hex(&verified.manifest_bytes);
        assert_eq!(parsed["_meta"]["source_manifest_sha256"], expected_sha);
        assert_eq!(parsed["_meta"]["input_manifest_sha256"], expected_sha);

        // Tampering with embedded crafting.json fails ensure_file verification.
        fs::write(dir.path().join("crafting.json"), b"{}").unwrap();
        let mut tampered = VerifiedFacts::open(dir.path()).unwrap();
        let err =
            project_embedded(&mut tampered).expect_err("tampered embedded crafting.json must fail");
        assert!(err.contains("fingerprint mismatch"), "unexpected: {err}");
    }
}
