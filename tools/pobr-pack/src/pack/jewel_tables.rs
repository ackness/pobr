//! Physical jewel tables from the stat descriptions and passive tree supplements,
//! plus pre-resolved affinity catalog entries validated against `Stats` and `Tags`.

use std::collections::{BTreeMap, BTreeSet};

use pobr_data::catalog::stat_descriptions::{
    DescriptionBranch, StatCondition, StatDescriptionsDef,
};
use pobr_data::catalog::{
    AffinityBonusDef, AffinityEntryDef, AffinityTablesDef, AffinityTierDef, AffinityTypeDef,
};
use serde_json::{Value, json};

use crate::facts::reader::{Tables, VerifiedFacts, selected::Input};
use crate::facts::validated_rows;
use crate::ordinary_facts::pretty_bytes;

pub(super) const PATH: &str = "base/jewel_tables.json";
pub(super) const AFFINITY_TABLES: &[&str] = &[
    "Affinities",
    "AffinityStats",
    "AffinityTiers",
    "AffinityTypes",
];
pub(super) const TIMELESS_TABLES: &[&str] = &[
    "AlternatePassiveAdditions",
    "AlternatePassiveSkills",
    "AlternateTreeExtraAdditionsFromJewelStats",
    "AlternateTreeExtraPassiveOverridesFromJewelStats",
    "AlternateTreeVersions",
    "PassiveJewelRadii",
    "PassiveJewelSlots",
];

const AFFINITY_BONUS_SLOTS: usize = 7;

pub(super) fn collect(
    supplement: &mut Input,
    names: &[&'static str],
    tables: &mut BTreeMap<&'static str, Value>,
) {
    for &name in names {
        if let Some(document) = supplement.documents.remove(&format!("tables/{name}.json")) {
            tables.insert(name, document);
        }
    }
}

pub(super) fn encode(
    tables: &BTreeMap<&str, Value>,
    facts: &mut VerifiedFacts,
    stat_descriptions_bytes: Option<&[u8]>,
) -> Result<Option<Vec<u8>>, String> {
    if tables.is_empty() {
        return Ok(None);
    }
    for &name in AFFINITY_TABLES.iter().chain(TIMELESS_TABLES) {
        let document = tables
            .get(name)
            .ok_or_else(|| format!("{PATH}: missing physical table {name}"))?;
        validated_rows(name, document).map_err(|error| format!("{PATH}: {name}: {error}"))?;
    }
    let descriptions: Option<StatDescriptionsDef> = stat_descriptions_bytes
        .map(|bytes| {
            serde_json::from_slice(bytes)
                .map_err(|e| format!("{PATH}: invalid stat_descriptions.json: {e}"))
        })
        .transpose()?;
    let affinities = resolve_affinities(tables, facts, descriptions.as_ref())?;
    // Keep raw tables with physical row ordinals alongside the resolved affinity catalog.
    pretty_bytes(&json!({
        "schema": "jewel_tables/v1",
        "seed_tables": "unavailable",
        "affinities": affinities,
        "tables": tables,
    }))
    .map(Some)
}

fn resolve_affinities(
    tables: &BTreeMap<&str, Value>,
    facts: &mut VerifiedFacts,
    descriptions: Option<&StatDescriptionsDef>,
) -> Result<AffinityTablesDef, String> {
    facts.ensure_tables(&["Stats", "Tags"])?;
    let physical = Tables::selected(facts, &["Stats", "Tags"])?;

    let tier_rows = rows_of(tables, "AffinityTiers")?;
    let stat_rows = rows_of(tables, "AffinityStats")?;
    let type_rows = rows_of(tables, "AffinityTypes")?;
    let entry_rows = rows_of(tables, "Affinities")?;

    let mut selector_by_tier: BTreeMap<usize, String> = BTreeMap::new();
    for (row_idx, row) in stat_rows.iter().enumerate() {
        let tier_idx = row_index(
            &row["AffinityTier"],
            "AffinityStats",
            row_idx,
            "AffinityTier",
        )?;
        if tier_idx >= tier_rows.len() {
            return Err(format!(
                "{PATH}: AffinityStats/{row_idx}: AffinityTier {tier_idx} out of range"
            ));
        }
        let stat_id = resolve_id(
            &physical,
            "Stats",
            &row["Stat"],
            "AffinityStats",
            row_idx,
            "Stat",
        )?;
        if selector_by_tier.insert(tier_idx, stat_id).is_some() {
            return Err(format!(
                "{PATH}: AffinityStats/{row_idx}: duplicate selector stat for AffinityTier {tier_idx}"
            ));
        }
    }

    let mut tiers = Vec::with_capacity(tier_rows.len());
    for (row_idx, row) in tier_rows.iter().enumerate() {
        let id = req_str(&row["Id"], "AffinityTiers", row_idx, "Id")?.to_owned();
        let bonus_count = req_u32(&row["BonusCount"], "AffinityTiers", row_idx, "BonusCount")?;
        let affinity_count = req_u32(
            &row["AffinityCount"],
            "AffinityTiers",
            row_idx,
            "AffinityCount",
        )?;
        if usize::try_from(bonus_count).unwrap_or(usize::MAX) > AFFINITY_BONUS_SLOTS {
            return Err(format!(
                "{PATH}: AffinityTiers/{row_idx} ({id}): BonusCount {bonus_count} exceeds {AFFINITY_BONUS_SLOTS}"
            ));
        }
        let selector_stat = selector_by_tier.remove(&row_idx).ok_or_else(|| {
            format!("{PATH}: AffinityTiers/{row_idx} ({id}): missing AffinityStats selector")
        })?;
        tiers.push(AffinityTierDef {
            id,
            bonus_count,
            affinity_count,
            selector_stat,
        });
    }

    let mut types = Vec::with_capacity(type_rows.len());
    let mut seen_tags = BTreeSet::new();
    for (row_idx, row) in type_rows.iter().enumerate() {
        let tag = resolve_id(
            &physical,
            "Tags",
            &row["Tag"],
            "AffinityTypes",
            row_idx,
            "Tag",
        )?;
        let item_count_stat = resolve_id(
            &physical,
            "Stats",
            &row["ItemCountStat"],
            "AffinityTypes",
            row_idx,
            "ItemCountStat",
        )?;
        let tracking_stat = resolve_id(
            &physical,
            "Stats",
            &row["TrackingStat"],
            "AffinityTypes",
            row_idx,
            "TrackingStat",
        )?;
        if !seen_tags.insert(tag.clone()) {
            return Err(format!(
                "{PATH}: AffinityTypes/{row_idx}: duplicate Tag {tag}"
            ));
        }
        types.push(AffinityTypeDef {
            tag,
            item_count_stat,
            tracking_stat,
        });
    }

    let mut entries = Vec::with_capacity(entry_rows.len());
    let mut seen_ids = BTreeSet::new();
    let mut seen_tier_keys = BTreeSet::new();
    for (row_idx, row) in entry_rows.iter().enumerate() {
        let tier_idx = row_index(&row["AffinityTier"], "Affinities", row_idx, "AffinityTier")?;
        let tier = tiers.get(tier_idx).ok_or_else(|| {
            format!("{PATH}: Affinities/{row_idx}: AffinityTier {tier_idx} out of range")
        })?;
        let type_idx = row_index(&row["AffinityType"], "Affinities", row_idx, "AffinityType")?;
        let affinity_type = types.get(type_idx).ok_or_else(|| {
            format!("{PATH}: Affinities/{row_idx}: AffinityType {type_idx} out of range")
        })?;
        let key = req_u32(&row["Key"], "Affinities", row_idx, "Key")?;
        let id = req_str(&row["Id"], "Affinities", row_idx, "Id")?.to_owned();
        if !seen_ids.insert(id.clone()) {
            return Err(format!("{PATH}: Affinities/{row_idx}: duplicate Id {id}"));
        }
        if !seen_tier_keys.insert((tier.id.clone(), key)) {
            return Err(format!(
                "{PATH}: Affinities/{row_idx}: duplicate ({}, {key})",
                tier.id
            ));
        }
        let mut bonuses = Vec::with_capacity(tier.bonus_count as usize);
        for slot in 1..=AFFINITY_BONUS_SLOTS {
            let stat_field = format!("Stat{slot}");
            let value_field = format!("Value{slot}");
            let value = req_i32(&row[&value_field], "Affinities", row_idx, &value_field)?;
            if row[&stat_field].is_null() {
                if value != 0 {
                    return Err(format!(
                        "{PATH}: Affinities/{row_idx} ({id}): {stat_field} is null but {value_field}={value}"
                    ));
                }
                continue;
            }
            let stat_id = resolve_id(
                &physical,
                "Stats",
                &row[&stat_field],
                "Affinities",
                row_idx,
                &stat_field,
            )?;
            let text = descriptions
                .and_then(|desc| render_single_stat_text(&stat_id, i64::from(value), desc));
            bonuses.push(AffinityBonusDef {
                stat_id,
                value,
                text,
            });
        }
        if bonuses.len() != tier.bonus_count as usize {
            return Err(format!(
                "{PATH}: Affinities/{row_idx} ({id}): expected {} bonuses for tier {}, found {}",
                tier.bonus_count,
                tier.id,
                bonuses.len()
            ));
        }
        entries.push(AffinityEntryDef {
            id,
            tier: tier.id.clone(),
            key,
            tag: affinity_type.tag.clone(),
            bonuses,
        });
    }

    for tier in &tiers {
        let count = entries.iter().filter(|e| e.tier == tier.id).count();
        if count != tier.affinity_count as usize {
            return Err(format!(
                "{PATH}: tier {} declares AffinityCount={}, found {count} rows",
                tier.id, tier.affinity_count
            ));
        }
    }

    Ok(AffinityTablesDef {
        tiers,
        types,
        entries,
    })
}

fn rows_of<'a>(tables: &'a BTreeMap<&str, Value>, table: &str) -> Result<Vec<&'a Value>, String> {
    let doc = tables
        .get(table)
        .ok_or_else(|| format!("{PATH}: missing physical table {table}"))?;
    let rows = doc["rows"]
        .as_array()
        .ok_or_else(|| format!("{PATH}: {table}: missing rows array"))?;
    rows.iter()
        .enumerate()
        .map(|(i, row)| {
            row.get("values")
                .ok_or_else(|| format!("{PATH}: {table}/{i}: missing values"))
        })
        .collect()
}

fn row_index(value: &Value, table: &str, row: usize, field: &str) -> Result<usize, String> {
    value
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .ok_or_else(|| format!("{PATH}: {table}/{row}: invalid row index for {field}: {value}"))
}

fn resolve_id(
    physical: &Tables<'_>,
    target: &str,
    value: &Value,
    table: &str,
    row: usize,
    field: &str,
) -> Result<String, String> {
    let index = row_index(value, table, row, field)?;
    let target_row = physical
        .row(target, index)
        .map_err(|e| format!("{PATH}: {table}/{row}.{field}: {e}"))?;
    let id = target_row["Id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("{PATH}: {table}/{row}.{field}: empty {target}/{index}/Id"))?;
    Ok(id.to_owned())
}

fn req_str<'a>(value: &'a Value, table: &str, row: usize, field: &str) -> Result<&'a str, String> {
    value
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("{PATH}: {table}/{row}: missing string {field}"))
}

fn req_u32(value: &Value, table: &str, row: usize, field: &str) -> Result<u32, String> {
    value
        .as_u64()
        .and_then(|v| u32::try_from(v).ok())
        .ok_or_else(|| format!("{PATH}: {table}/{row}: invalid u32 {field}: {value}"))
}

fn req_i32(value: &Value, table: &str, row: usize, field: &str) -> Result<i32, String> {
    value
        .as_i64()
        .and_then(|v| i32::try_from(v).ok())
        .ok_or_else(|| format!("{PATH}: {table}/{row}: invalid i32 {field}: {value}"))
}

fn render_single_stat_text(
    stat_id: &str,
    value: i64,
    descriptions: &StatDescriptionsDef,
) -> Option<String> {
    for scope_name in ["stat_descriptions", "passive_skill_stat_descriptions"] {
        let Some(scope) = descriptions.scopes.get(scope_name) else {
            continue;
        };
        let Some(descriptor) = scope.descriptors.get(stat_id) else {
            continue;
        };
        if descriptor.member_stats.len() != 1 || descriptor.member_stats[0] != stat_id {
            continue;
        }
        let Some(branch) = descriptor
            .branches
            .iter()
            .find(|b| b.conditions.len() == 1 && matches_condition(&b.conditions[0], value))
        else {
            continue;
        };
        if let Some(text) = render_branch_single(scope, branch, value) {
            return Some(text);
        }
    }
    None
}

fn matches_condition(c: &StatCondition, value: i64) -> bool {
    c.min.is_none_or(|lo| value >= lo) && c.max.is_none_or(|hi| value <= hi) && c.not != Some(value)
}

fn render_branch_single(
    scope: &pobr_data::catalog::stat_descriptions::ScopeDescriptions,
    branch: &DescriptionBranch,
    value: i64,
) -> Option<String> {
    if branch.formats.len() != 1 {
        return None;
    }
    let template = join_wrapped_template(&branch.template);
    let mut out = String::new();
    let mut rest = template.as_str();
    while let Some((before, after)) = rest.split_once('{') {
        let (token, tail) = after.split_once('}')?;
        let (index, spec) = token.split_once(':').unwrap_or((token, ""));
        if index != "0" {
            return None;
        }
        let positive_sign = match spec {
            "" | "d" | "-d" => false,
            "+d" => true,
            _ => return None,
        };
        out.push_str(before);
        if let Some(handler) = branch.lookups.first().and_then(Option::as_ref) {
            let literal = scope.lookup_values.get(handler)?.get(&value)?;
            out.push_str(literal);
        } else {
            let formatted = branch.formats[0].display(value, positive_sign)?;
            out.push_str(&formatted);
        }
        rest = tail;
    }
    out.push_str(rest);
    Some(out)
}

fn join_wrapped_template(text: &str) -> String {
    let expanded = text.replace("\\n", "\n");
    if !expanded.contains('\n') {
        return expanded;
    }
    let mut result = String::new();
    for line in expanded.lines() {
        if !result.is_empty() {
            let continuation = line
                .trim_start()
                .starts_with(|c: char| c.is_ascii_lowercase())
                || result.ends_with(" on")
                || result.ends_with(" to");
            result.push(if continuation { ' ' } else { '\n' });
        }
        result.push_str(line.trim());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn table_doc(name: &str, fields: &[&str], rows: Vec<Value>) -> Value {
        let columns: Vec<Value> = fields
            .iter()
            .enumerate()
            .map(|(i, f)| {
                json!({
                    "source_column": i,
                    "physical_fields": [f],
                    "schema": {"type": "i32"},
                })
            })
            .collect();
        let row_objs: Vec<Value> = rows
            .into_iter()
            .enumerate()
            .map(|(i, values)| json!({"_row": i, "values": values}))
            .collect();
        let count = row_objs.len();
        json!({
            "table": name,
            "raw_resource": format!("Data/Balance/{name}.datc64"),
            "row_key": "Physical row",
            "physical_fields": fields,
            "columns": columns,
            "rows": row_objs,
            "validation": {"rows": count, "warnings": [], "schema_row_bytes": 1, "actual_row_bytes": 1},
        })
    }

    fn minimal_facts() -> VerifiedFacts {
        let stats_doc = table_doc(
            "Stats",
            &["Id"],
            vec![
                json!({"Id": "unique_jewel_conquerors_demand_lesser_affinity_selection"}),
                json!({"Id": "number_of_equipped_items_with_fire_mods"}),
                json!({"Id": "is_tracking_fire_mod_affinity"}),
                json!({"Id": "fire_damage_+%"}),
                json!({"Id": "base_fire_damage_resistance_%"}),
                json!({"Id": "base_maximum_fire_damage_resistance_%"}),
            ],
        );
        let tags_doc = table_doc("Tags", &["Id"], vec![json!({"Id": "fire"})]);
        let mut documents = BTreeMap::new();
        documents.insert("tables/Stats.json".into(), stats_doc);
        documents.insert("tables/Tags.json".into(), tags_doc);
        VerifiedFacts {
            root: PathBuf::new(),
            manifest: json!({}),
            manifest_bytes: Vec::new(),
            documents,
            bytes: BTreeMap::new(),
        }
    }

    fn affinity_supplement() -> Input {
        let mut documents = BTreeMap::new();
        documents.insert(
            "tables/AffinityTiers.json".into(),
            table_doc(
                "AffinityTiers",
                &["Id", "BonusCount", "AffinityCount"],
                vec![json!({"Id": "Lesser", "BonusCount": 3, "AffinityCount": 1})],
            ),
        );
        documents.insert(
            "tables/AffinityStats.json".into(),
            table_doc(
                "AffinityStats",
                &["Stat", "AffinityTier"],
                vec![json!({"Stat": 0, "AffinityTier": 0})],
            ),
        );
        documents.insert(
            "tables/AffinityTypes.json".into(),
            table_doc(
                "AffinityTypes",
                &["Tag", "ItemCountStat", "TrackingStat"],
                vec![json!({"Tag": 0, "ItemCountStat": 1, "TrackingStat": 2})],
            ),
        );
        documents.insert(
            "tables/Affinities.json".into(),
            table_doc(
                "Affinities",
                &[
                    "AffinityTier",
                    "Key",
                    "Id",
                    "AffinityType",
                    "Stat1",
                    "Stat2",
                    "Stat3",
                    "Stat4",
                    "Stat5",
                    "Stat6",
                    "Stat7",
                    "Value1",
                    "Value2",
                    "Value3",
                    "Value4",
                    "Value5",
                    "Value6",
                    "Value7",
                ],
                vec![json!({
                    "AffinityTier": 0,
                    "Key": 1,
                    "Id": "Lesser Molten Affinity",
                    "AffinityType": 0,
                    "Stat1": 3,
                    "Stat2": 4,
                    "Stat3": 5,
                    "Stat4": null,
                    "Stat5": null,
                    "Stat6": null,
                    "Stat7": null,
                    "Value1": 10,
                    "Value2": 12,
                    "Value3": 1,
                    "Value4": 0,
                    "Value5": 0,
                    "Value6": 0,
                    "Value7": 0,
                })],
            ),
        );
        Input {
            manifest: Value::Null,
            manifest_bytes: Vec::new(),
            documents,
        }
    }

    fn timeless_supplement() -> Input {
        let documents = TIMELESS_TABLES
            .iter()
            .map(|&name| {
                (
                    format!("tables/{name}.json"),
                    table_doc(name, &["Id"], vec![json!({"Id": 1})]),
                )
            })
            .collect();
        Input {
            manifest: Value::Null,
            manifest_bytes: Vec::new(),
            documents,
        }
    }

    #[test]
    fn jewel_tables_preserve_physical_documents_and_resolve_affinities() {
        let mut affinities = affinity_supplement();
        let mut timeless = timeless_supplement();
        let mut expected = affinities.documents.clone();
        expected.extend(timeless.documents.clone());

        let mut tables = BTreeMap::new();
        collect(&mut affinities, AFFINITY_TABLES, &mut tables);
        collect(&mut timeless, TIMELESS_TABLES, &mut tables);
        let mut facts = minimal_facts();
        let sd = json!({
            "scopes": {
                "stat_descriptions": {
                    "descriptors": {
                        "fire_damage_+%": {
                            "member_stats": ["fire_damage_+%"],
                            "branches": [{
                                "template": "{0}% increased Fire Damage",
                                "conditions": [{"min": 1, "max": null, "not": null}],
                                "formats": [{"multiplier": 1, "divisor": 1, "offset": 0, "precision": null, "fixed": false}]
                            }]
                        }
                    }
                }
            }
        });
        let sd_bytes = serde_json::to_vec(&sd).unwrap();
        let bytes = encode(&tables, &mut facts, Some(&sd_bytes))
            .unwrap()
            .unwrap();
        let doc = serde_json::from_slice::<Value>(&bytes).unwrap();
        assert_eq!(doc["schema"], "jewel_tables/v1");
        assert_eq!(doc["seed_tables"], "unavailable");
        assert_eq!(doc["tables"].as_object().unwrap().len(), expected.len());
        let parsed: pobr_data::catalog::JewelTablesDef = serde_json::from_slice(&bytes).unwrap();
        let aff = parsed.affinities.expect("resolved affinities");
        assert_eq!(aff.tiers.len(), 1);
        assert_eq!(aff.types.len(), 1);
        assert_eq!(aff.entries.len(), 1);
        let entry = &aff.entries[0];
        assert_eq!(entry.id, "Lesser Molten Affinity");
        assert_eq!(entry.tag, "fire");
        assert_eq!(entry.bonuses.len(), 3);
        assert_eq!(entry.bonuses[0].stat_id, "fire_damage_+%");
        assert_eq!(entry.bonuses[0].value, 10);
        assert_eq!(
            entry.bonuses[0].text.as_deref(),
            Some("10% increased Fire Damage")
        );
        assert_eq!(entry.bonuses[1].text, None);
    }

    #[test]
    fn jewel_tables_omit_absent_and_reject_incomplete_or_reordered_inputs() {
        let mut tables = BTreeMap::new();
        let mut facts = minimal_facts();
        let mut dummy = Input {
            manifest: Value::Null,
            manifest_bytes: Vec::new(),
            documents: BTreeMap::from([(
                "tables/PassiveSkills.json".into(),
                table_doc("PassiveSkills", &["Id"], vec![json!({"Id": 1})]),
            )]),
        };
        collect(&mut dummy, TIMELESS_TABLES, &mut tables);
        assert!(encode(&tables, &mut facts, None).unwrap().is_none());

        let mut aff_supp = affinity_supplement();
        collect(&mut aff_supp, AFFINITY_TABLES, &mut tables);
        assert!(
            encode(&tables, &mut facts, None)
                .unwrap_err()
                .contains("missing physical table")
        );

        let mut timeless = timeless_supplement();
        timeless
            .documents
            .get_mut("tables/PassiveJewelSlots.json")
            .unwrap()["rows"][0]["_row"] = json!(1);
        collect(&mut timeless, TIMELESS_TABLES, &mut tables);
        assert!(
            encode(&tables, &mut facts, None)
                .unwrap_err()
                .contains("PassiveJewelSlots: physical row order mismatch")
        );
    }

    #[test]
    fn render_single_stat_text_falls_back_to_next_scope_on_unmatched_or_unrenderable_branch() {
        let sd: StatDescriptionsDef = serde_json::from_value(json!({
            "scopes": {
                "stat_descriptions": {
                    "descriptors": {
                        "fire_damage_+%": {
                            "member_stats": ["fire_damage_+%"],
                            "branches": [{
                                "template": "{0}% increased Fire Damage",
                                "conditions": [{"min": 100, "max": null, "not": null}],
                                "formats": [{"multiplier": 1, "divisor": 1, "offset": 0, "precision": null, "fixed": false}]
                            }]
                        },
                        "cold_damage_+%": {
                            "member_stats": ["cold_damage_+%"],
                            "branches": [{
                                "template": "{0}% increased Cold Damage",
                                "conditions": [{"min": 1, "max": null, "not": null}],
                                "formats": []
                            }]
                        }
                    }
                },
                "passive_skill_stat_descriptions": {
                    "descriptors": {
                        "fire_damage_+%": {
                            "member_stats": ["fire_damage_+%"],
                            "branches": [{
                                "template": "{0}% increased Fire Damage (Passive)",
                                "conditions": [{"min": 1, "max": null, "not": null}],
                                "formats": [{"multiplier": 1, "divisor": 1, "offset": 0, "precision": null, "fixed": false}]
                            }]
                        },
                        "cold_damage_+%": {
                            "member_stats": ["cold_damage_+%"],
                            "branches": [{
                                "template": "{0}% increased Cold Damage (Passive)",
                                "conditions": [{"min": 1, "max": null, "not": null}],
                                "formats": [{"multiplier": 1, "divisor": 1, "offset": 0, "precision": null, "fixed": false}]
                            }]
                        }
                    }
                }
            }
        }))
        .unwrap();

        assert_eq!(
            render_single_stat_text("fire_damage_+%", 10, &sd).as_deref(),
            Some("10% increased Fire Damage (Passive)")
        );
        assert_eq!(
            render_single_stat_text("cold_damage_+%", 15, &sd).as_deref(),
            Some("15% increased Cold Damage (Passive)")
        );
    }
}
