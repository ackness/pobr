//! Special-currency crafting catalog (`overlay/trade_crafting_sources.json`).
//!
//! Direct port of `RePoE/release/crafting_catalog.py`: validates `crafting.json`
//! (`repoe-native-crafting-facts/v1`) and emits `pobr-trade-crafting-catalog/v1`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::{Value, json};

use crate::facts::trust::{read_regular, require, strict_json};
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
    let manifest_path = crafting_dir.join("manifest.json");
    let source_manifest_sha256 = if manifest_path.is_file() {
        let mbytes = read_regular(&manifest_path)?;
        let manifest = strict_json(&mbytes)?;
        require(
            manifest["format"] == FORMAT,
            "Unknown crafting manifest format",
        )?;
        let raw_crafting = read_regular(&crafting_dir.join("crafting.json"))?;
        let pin = &manifest["files"]["crafting.json"];
        require(
            pin["bytes"] == raw_crafting.len() && pin["sha256"] == sha256_hex(&raw_crafting),
            "crafting.json fingerprint mismatch",
        )?;
        let facts = strict_json(&raw_crafting)?;
        return project_doc(
            &facts,
            &sha256_hex(&mbytes),
            facts_manifest_sha256,
            game_patch,
            realm,
        );
    } else {
        facts_manifest_sha256.to_owned()
    };
    let raw_crafting = read_regular(&crafting_dir.join("crafting.json"))?;
    let facts = strict_json(&raw_crafting)?;
    project_doc(
        &facts,
        &source_manifest_sha256,
        facts_manifest_sha256,
        game_patch,
        realm,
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
        obj.get("table").and_then(Value::as_str) == Some(table) && row < counts[table],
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
