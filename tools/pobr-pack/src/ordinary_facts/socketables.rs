//! Target socketable membership, restrictions and complete stat packets.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use pobr_data::catalog::item_overlay::{RuneDef, RuneSlotDef};
use serde::Deserialize;
use serde_json::{Value, json};

use super::convert::{resolve, text};
use super::coverage::{Action, Coverage, Issue};
use super::passive_tree::render::Renderer;
use super::stat_set_codec::read_json;
use crate::facts::reader::{self, Tables, VerifiedFacts};
use crate::raw_source::sha256_hex;

pub(super) const TABLES: [&str; 8] = [
    "BaseItemTypes",
    "SoulCores",
    "SoulCoreTypes",
    "SoulCoreStats",
    "SoulCoreStatCategories",
    "SoulCoreLimits",
    "Stats",
    "ItemClasses",
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    schema: String,
    categories: BTreeMap<String, Vec<String>>,
    category_item_classes: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    category_item_classes_aliases: BTreeMap<String, Vec<Vec<String>>>,
    limit_groups: BTreeMap<String, Option<String>>,
    import_aliases: BTreeMap<String, Vec<String>>,
    excluded: BTreeMap<String, String>,
    #[serde(default)]
    normal_compound_zeroes: BTreeMap<String, CompoundZero>,
    #[serde(default)]
    unrendered_stats: BTreeMap<String, Vec<UnrenderedStat>>,
    statement: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UnrenderedStat {
    category: String,
    packet: String,
    stat: String,
    value: i64,
}

fn default_normal_packet() -> String {
    "normal".into()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CompoundZero {
    category: String,
    #[serde(default = "default_normal_packet")]
    packet: String,
    member: String,
    descriptor_sha256: String,
}
#[expect(
    dead_code,
    reason = "domain receipt and sidecar provenance retained from adapter converter"
)]
pub(super) struct Converted {
    pub overlay: BTreeMap<String, Vec<u8>>,
    pub policy_bytes: Vec<u8>,
    pub protected_parents: Vec<PathBuf>,
    pub receipt: Value,
}

pub(super) fn convert(
    input: &VerifiedFacts,
    policy_path: &Path,
    descriptions: &Path,
    coverage: &mut Coverage,
) -> Result<Converted, String> {
    let loaded = super::stat_descriptions::load_descriptions(input, descriptions)?;
    convert_with_descriptions(input, policy_path, &loaded, coverage)
}

pub(super) fn convert_with_descriptions(
    input: &VerifiedFacts,
    policy_path: &Path,
    loaded: &super::VerifiedDescriptions,
    coverage: &mut Coverage,
) -> Result<Converted, String> {
    let policy_input = read_json(policy_path, "socketable policy")?;
    let policy_sha256 = sha256_hex(&policy_input.bytes);
    let policy: Policy =
        serde_json::from_value(policy_input.document).map_err(|e| e.to_string())?;
    if policy.schema != "pobr-ordinary-socketables-policy/v2" || policy.statement.trim().is_empty()
    {
        return Err("socketable policy identity mismatch".into());
    }
    let csd = &loaded.csd;
    let manifest = &loaded.manifest;
    let descriptions_sha256 = &loaded.descriptions_sha256;
    let descriptions_manifest_sha256 = &loaded.descriptions_manifest_sha256;
    if csd.document["format"] != "repoe-native-description-branches/v1" {
        return Err("socketable description format mismatch".into());
    }
    let tables = Tables::selected(input, &TABLES)?;
    check_columns(input)?;
    let renderer = Renderer::global(&csd.document)?;
    let Projected {
        runes,
        records,
        excluded,
        aliases,
    } = project(&tables, &policy, &renderer, coverage)?;
    let receipt = json!({"records":records,"excluded":excluded,"import_aliases":aliases,
        "target_fields":"membership, name, type, level, flags, limit, full ordered stat packets; global CSD rendered as a whole socketable without compat_seed",
        "policy_sha256":policy_sha256,
        "statement":policy.statement,
        "descriptions":{"sha256":descriptions_sha256,"manifest_sha256":descriptions_manifest_sha256,
            "source_identity":manifest.document["source_identity"]},
        "unconsumed":"SoulCores TierHigher/Description/ExtraDescription/Flag0/CanSocketInMartialArtistSlots; category Unknown0 and limit Text/Flag0 are retained in source, not new runtime laws. Display rank/stat_order are absent for target-rendered text; source packet order is retained."});
    let document = json!({"_meta":{"generator":"pobr-pack ordinary socketables",
        "facts_manifest_sha256":sha256_hex(&input.manifest_bytes),"source_identity":input.manifest["source_identity"],
        "policy_sha256":policy_sha256},"runes":runes});
    Ok(Converted {
        overlay: BTreeMap::from([("runes.json".into(), super::pretty_bytes(&document)?)]),
        policy_bytes: policy_input.bytes,
        protected_parents: vec![
            policy_input.parent,
            csd.parent.clone(),
            manifest.parent.clone(),
        ],
        receipt,
    })
}

fn index(value: &Value) -> Result<usize, String> {
    value
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .ok_or_else(|| format!("invalid physical reference: {value}"))
}
fn uint(value: &Value) -> Result<u32, String> {
    value
        .as_i64()
        .and_then(|v| i32::try_from(v).ok())
        .and_then(|v| u32::try_from(v).ok())
        .ok_or_else(|| format!("invalid unsigned field: {value}"))
}
fn flag(row: &Value, key: &str) -> Result<bool, String> {
    row[key]
        .as_bool()
        .ok_or_else(|| format!("missing boolean {key}"))
}
fn hash(value: &Value) -> Result<String, String> {
    Ok(sha256_hex(&reader::json_bytes(value)?))
}

fn packet(tables: &Tables<'_>, row: &Value, key: &str) -> Result<Vec<(String, i64)>, String> {
    let ids = row[key]
        .as_array()
        .ok_or_else(|| format!("missing {key}"))?;
    let field = format!("{key}Values");
    let values = row[&field]
        .as_array()
        .ok_or_else(|| format!("missing {field}"))?;
    if ids.len() != values.len() {
        return Err(format!("{key}/{field} cardinality mismatch"));
    }
    ids.iter()
        .zip(values)
        .map(|(id, value)| {
            Ok((
                resolve(tables, "Stats", id, "Id")?,
                value
                    .as_i64()
                    .and_then(|v| i32::try_from(v).ok())
                    .map(i64::from)
                    .ok_or_else(|| format!("invalid signed {field} value"))?,
            ))
        })
        .collect()
}

fn check_columns(input: &VerifiedFacts) -> Result<(), String> {
    let fields = [
        ("BaseItemTypes", "Id", "string", false, None),
        ("BaseItemTypes", "Name", "string", false, None),
        ("Stats", "Id", "string", false, None),
        ("ItemClasses", "Id", "string", false, None),
        ("SoulCoreTypes", "Id", "string", false, None),
        ("SoulCoreLimits", "Id", "string", false, None),
        ("SoulCoreLimits", "Limit", "i32", false, None),
        ("SoulCoreStatCategories", "Id", "string", false, None),
        (
            "SoulCoreStatCategories",
            "TargetItemClasses",
            "foreignrow",
            true,
            Some("ItemClasses"),
        ),
        (
            "SoulCores",
            "BaseItemType",
            "foreignrow",
            false,
            Some("BaseItemTypes"),
        ),
        (
            "SoulCores",
            "Type",
            "foreignrow",
            false,
            Some("SoulCoreTypes"),
        ),
        (
            "SoulCores",
            "Limit",
            "foreignrow",
            false,
            Some("SoulCoreLimits"),
        ),
        ("SoulCores", "RequiredLevel", "i32", false, None),
        ("SoulCores", "IsSocketBound", "bool", false, None),
        ("SoulCores", "CanSocketInUniqueItems", "bool", false, None),
        ("SoulCores", "CanSocketInJewellery", "bool", false, None),
        (
            "SoulCores",
            "CanSocketInCorruptedSanctified",
            "bool",
            false,
            None,
        ),
        (
            "SoulCoreStats",
            "SoulCore",
            "foreignrow",
            false,
            Some("SoulCores"),
        ),
        (
            "SoulCoreStats",
            "StatCategory",
            "foreignrow",
            false,
            Some("SoulCoreStatCategories"),
        ),
        ("SoulCoreStats", "Stats", "foreignrow", true, Some("Stats")),
        ("SoulCoreStats", "StatsValues", "i32", true, None),
        (
            "SoulCoreStats",
            "BondedStats",
            "foreignrow",
            true,
            Some("Stats"),
        ),
        ("SoulCoreStats", "BondedStatsValues", "i32", true, None),
    ];
    for (table, name, kind, array, reference) in fields {
        super::convert::column(
            input,
            table,
            &[name],
            &json!({"name":name,"type":kind,
            "array":array,"interval":false,"references":reference.map(|t|json!({"table":t}))}),
        )?;
    }
    Ok(())
}

struct Projected {
    runes: Vec<RuneDef>,
    records: Vec<Value>,
    excluded: Vec<Value>,
    aliases: Vec<Value>,
}

fn project(
    tables: &Tables<'_>,
    policy: &Policy,
    renderer: &Renderer<'_>,
    coverage: &mut Coverage,
) -> Result<Projected, String> {
    let mut effects = BTreeMap::<usize, Vec<(usize, Value)>>::new();
    for row in 0..tables.len("SoulCoreStats") {
        let raw = tables.row("SoulCoreStats", row)?;
        let core = index(&raw["SoulCore"])?;
        tables.row("SoulCores", core)?;
        let category = tables.row("SoulCoreStatCategories", index(&raw["StatCategory"])?)?;
        let id = text(&category["Id"])?;
        // Validate all source FK occurrences even for explicitly excluded records.
        let mut target_classes = Vec::new();
        for item in category["TargetItemClasses"]
            .as_array()
            .ok_or("missing target item classes")?
        {
            target_classes.push(resolve(tables, "ItemClasses", item, "Id")?);
        }
        let matches_primary = policy.category_item_classes.get(id) == Some(&target_classes);
        let matches_alias = policy
            .category_item_classes_aliases
            .get(id)
            .is_some_and(|alts| alts.iter().any(|alt| alt == &target_classes));
        if !matches_primary && !matches_alias {
            coverage.decide(
                Issue::new(
                    "category-item-classes-changed",
                    id,
                    Action::EmittedWithGap,
                    format!("socketable category item-class binding changed: {id}"),
                )
                .observed("target_item_classes", json!(target_classes)),
            )?;
        }
        let normal = packet(tables, raw, "Stats")?;
        let bonded = packet(tables, raw, "BondedStats")?;
        effects
            .entry(core)
            .or_default()
            .push((row, json!({"category":id,"normal":normal,"bonded":bonded})));
    }
    let mut result = Vec::new();
    let mut records = Vec::new();
    let mut excluded = Vec::new();
    let mut aliases = Vec::new();
    let mut alias_runes = Vec::new();
    let mut alias_ids = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut exclusions_used = BTreeSet::new();
    let mut unused_compound_zeroes: BTreeSet<_> = policy.normal_compound_zeroes.keys().collect();
    let mut unused_unrendered: BTreeSet<(String, usize)> = policy
        .unrendered_stats
        .iter()
        .flat_map(|(id, rules)| (0..rules.len()).map(move |idx| (id.clone(), idx)))
        .collect();
    for source_row in 0..tables.len("SoulCores") {
        let raw = tables.row("SoulCores", source_row)?;
        let id = resolve(tables, "BaseItemTypes", &raw["BaseItemType"], "Id")?;
        let name = resolve(tables, "BaseItemTypes", &raw["BaseItemType"], "Name")?;
        if !seen.insert(id.clone()) || !names.insert(name.clone()) {
            return Err(format!("duplicate socketable identity/name {id}"));
        }
        let packets = effects.get(&source_row).cloned().unwrap_or_default();
        let fact_packets: Vec<_> = packets.iter().map(|(_, p)| p.clone()).collect();
        let effects_hash = hash(&json!(fact_packets))?;
        if let Some(expected) = policy.excluded.get(&id) {
            let actual = hash(&json!({"core":raw,"effects":fact_packets,"name":name}))?;
            if actual == *expected {
                exclusions_used.insert(id.clone());
                excluded.push(json!({"id":id,"source_row":source_row,"name":name,"reason":"explicit unused source entry","sha256":expected}));
                continue;
            }
            coverage.decide(
                Issue::new(
                    "excluded-socketable-changed",
                    &id,
                    Action::Quarantined,
                    format!("excluded socketable changed: {id}"),
                )
                .observed("sha256", actual),
            )?;
            excluded.push(json!({"id":id,"source_row":source_row,"name":name,"reason":"excluded socketable changed","sha256":expected}));
            continue;
        }
        if packets.is_empty() {
            coverage.decide(Issue::new(
                "empty-socketable-packets",
                &id,
                Action::Quarantined,
                format!("socketable has no effect packet: {id}"),
            ))?;
            continue;
        }
        let kind = resolve(tables, "SoulCoreTypes", &raw["Type"], "Id")?;
        let limit = if raw["Limit"].is_null() {
            None
        } else {
            let row = tables.row("SoulCoreLimits", index(&raw["Limit"])?)?;
            let limit_key = text(&row["Id"])?;
            let group = match policy.limit_groups.get(limit_key) {
                Some(group) => group.clone(),
                None => {
                    coverage.decide(
                        Issue::new(
                            "unmapped-limit-group",
                            &id,
                            Action::EmittedWithGap,
                            format!("unmapped socketable limit group {limit_key}"),
                        )
                        .observed("limit_id", json!(limit_key)),
                    )?;
                    Some(limit_key.to_owned())
                }
            };
            Some((uint(&row["Limit"])?, group))
        };
        let prototype = RuneSlotDef {
            kind,
            required_level: Some(uint(&raw["RequiredLevel"])?),
            limit: limit.as_ref().map(|x| x.0),
            limit_id: limit.and_then(|x| x.1),
            socket_bound: flag(raw, "IsSocketBound")?,
            can_socket_in_unique_items: flag(raw, "CanSocketInUniqueItems")?,
            can_socket_in_jewellery: flag(raw, "CanSocketInJewellery")?,
            can_socket_in_corrupted_sanctified: flag(raw, "CanSocketInCorruptedSanctified")?,
            lines: vec![],
            rank: vec![],
            stat_order: vec![],
        };
        let mut slots = BTreeMap::<String, RuneSlotDef>::new();
        let mut selected = Vec::new();
        let mut failed = Vec::new();
        let compound_zero = policy.normal_compound_zeroes.get(&id);
        let unrendered_rules = policy.unrendered_stats.get(&id).map(Vec::as_slice);
        for (row, p) in &packets {
            let category = text(&p["category"])?;
            let Some(targets) = policy.categories.get(category) else {
                coverage.decide(
                    Issue::new(
                        "unmapped-socketable-category",
                        &id,
                        Action::EmittedWithGap,
                        format!("unmapped socketable category {category}"),
                    )
                    .observed("category", json!(category)),
                )?;
                continue;
            };
            if targets.is_empty()
                || targets.iter().any(|x| x.trim().is_empty())
                || targets.iter().collect::<BTreeSet<_>>().len() != targets.len()
            {
                return Err(format!("invalid socketable category mapping {category}"));
            }
            let mut lines = Vec::new();
            for (key, prefix) in [("normal", ""), ("bonded", "Bonded: ")] {
                let raw_values: Vec<(String, i64)> =
                    serde_json::from_value(p[key].clone()).map_err(|e| e.to_string())?;
                let mut values = Vec::with_capacity(raw_values.len());
                let mut omitted = Vec::new();
                for (stat, val) in raw_values {
                    let matched_rule = unrendered_rules.and_then(|rules| {
                        rules.iter().enumerate().find(|(_, r)| {
                            r.category == category
                                && r.packet == key
                                && r.stat == stat
                                && r.value == val
                        })
                    });
                    if let Some((rule_idx, _)) = matched_rule {
                        if renderer.render(&[(stat.clone(), val)]).is_ok() {
                            return Err(format!(
                                "socketable unrendered_stats rule for {id} ({category}/{key}/{stat}={val}) now has a CSD description"
                            ));
                        }
                        unused_unrendered.remove(&(id.clone(), rule_idx));
                        omitted.push(json!({"stat": stat, "value": val}));
                    } else {
                        values.push((stat, val));
                    }
                }
                if values.is_empty() {
                    if !omitted.is_empty() {
                        selected.push(json!({
                            "source_row": row,
                            "packet": key,
                            "prefix": prefix,
                            "omitted_unrendered_stats": omitted,
                        }));
                    }
                    continue;
                }
                let completion =
                    compound_zero.filter(|rule| rule.packet == key && rule.category == category);
                let rendered = if let Some(rule) = completion {
                    if !unused_compound_zeroes.remove(&id) {
                        return Err(format!(
                            "multiple packets for socketable compound binding: {id}"
                        ));
                    }
                    renderer.render_with_compound_zero(
                        &values,
                        &rule.member,
                        &rule.descriptor_sha256,
                    )
                } else {
                    renderer.render(&values)
                };
                match rendered {
                    Ok((text, evidence)) => {
                        lines.extend(text.into_iter().map(|line| {
                            format!("{prefix}{}", pobr_data::text::strip_display_markup(&line))
                        }));
                        let mut selection = json!({"source_row":row,"packet":key,"prefix":prefix,"evidence":evidence});
                        if let Some(rule) = completion {
                            selection["completed_compound_stat"] =
                                json!({"id":rule.member,"value":0});
                        }
                        if !omitted.is_empty() {
                            selection["omitted_unrendered_stats"] = json!(omitted);
                        }
                        selected.push(selection);
                    }
                    Err(error) => failed.push(json!({"source_row":row,"packet":key,"error":error})),
                }
            }
            for slot in targets {
                slots
                    .entry(slot.clone())
                    .or_insert_with(|| prototype.clone())
                    .lines
                    .extend(lines.clone());
            }
        }
        if !failed.is_empty() {
            if compound_zero.is_some() {
                return Err(format!(
                    "unrenderable socketable with compound binding {id}: {failed:?}"
                ));
            }
            coverage.decide(
                Issue::new(
                    "unrenderable-socketable",
                    &id,
                    Action::Quarantined,
                    format!("unrenderable socketable {id}: {failed:?}"),
                )
                .observed("name", json!(name))
                .observed("effects_sha256", json!(effects_hash))
                .observed("failed", json!(failed)),
            )?;
            continue;
        }
        records.push(json!({"id":id,"source_row":source_row,"name":name,"mode":"target-csd",
            "effects_sha256":effects_hash,"packets":packets,"selected_descriptions":selected,"unrenderable":failed}));
        if let Some(alias_names) = policy.import_aliases.get(&id) {
            alias_ids.insert(id.clone());
            if alias_names.is_empty() || alias_names.iter().any(|a| a.trim().is_empty()) {
                return Err("empty socketable import aliases".into());
            }
            for alias in alias_names {
                aliases.push(json!({"id":id,"canonical_name":name,"historical_name":alias}));
                alias_runes.push(RuneDef {
                    name: alias.clone(),
                    slots: slots.clone(),
                });
            }
        }
        result.push(RuneDef { name, slots });
    }
    for unused in policy
        .excluded
        .keys()
        .filter(|k| seen.contains(*k) && !exclusions_used.contains(*k))
    {
        coverage.decide(Issue::new(
            "unused-socketable-exclusion",
            unused,
            Action::Listed,
            "unused socketable exclusion",
        ))?;
    }
    let unused_present_compounds: BTreeSet<_> = unused_compound_zeroes
        .into_iter()
        .filter(|k| seen.contains(*k))
        .collect();
    if !unused_present_compounds.is_empty() {
        coverage.decide(
            Issue::new(
                "unused-socketable-compound-bindings",
                "socketables",
                Action::Listed,
                format!("unused socketable compound bindings: {unused_present_compounds:?}"),
            )
            .observed("ids", json!(unused_present_compounds)),
        )?;
    }
    let unused_present_unrendered: Vec<_> = unused_unrendered
        .into_iter()
        .filter(|(id, _)| seen.contains(id))
        .map(|(id, idx)| {
            let rule = &policy.unrendered_stats[&id][idx];
            format!(
                "{id}:{}/{}/{}={}",
                rule.category, rule.packet, rule.stat, rule.value
            )
        })
        .collect();
    if !unused_present_unrendered.is_empty() {
        coverage.decide(
            Issue::new(
                "unused-socketable-unrendered-stats",
                "socketables",
                Action::Listed,
                format!("unused socketable unrendered_stats rules: {unused_present_unrendered:?}"),
            )
            .observed("rules", json!(unused_present_unrendered)),
        )?;
    }
    if alias_ids.len() != policy.import_aliases.len() {
        for unused in policy
            .import_aliases
            .keys()
            .filter(|k| !alias_ids.contains(*k))
        {
            coverage.decide(Issue::new(
                "unused-socketable-import-alias",
                unused,
                Action::Listed,
                "unused socketable import alias",
            ))?;
        }
    }
    for alias in alias_runes {
        if !names.insert(alias.name.clone()) {
            return Err("duplicate socketable import alias/name".into());
        }
        result.push(alias);
    }
    result.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(Projected {
        runes: result,
        records,
        excluded,
        aliases,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facts::reader::VerifiedFacts;
    use crate::ordinary_facts::coverage::AdapterMode;

    fn table_doc(name: &str, rows: Vec<Value>) -> Value {
        let fields: Vec<String> = rows
            .first()
            .and_then(Value::as_object)
            .map(|o| o.keys().cloned().collect())
            .unwrap_or_default();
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
        let wrapped: Vec<Value> = rows
            .into_iter()
            .enumerate()
            .map(|(idx, values)| json!({"_row": idx, "values": values}))
            .collect();
        let count = wrapped.len();
        json!({
            "table": name,
            "raw_resource": format!("Data/Balance/{name}.datc64"),
            "row_key": "Physical row",
            "physical_fields": fields,
            "columns": columns,
            "rows": wrapped,
            "validation": {"rows": count, "warnings": [], "schema_row_bytes": 1, "actual_row_bytes": 1},
        })
    }

    fn sample_facts() -> VerifiedFacts {
        let docs = BTreeMap::from([
            (
                "tables/BaseItemTypes.json".into(),
                table_doc(
                    "BaseItemTypes",
                    vec![
                        json!({"Id": "Metadata/Items/SoulCores/TalismanFox", "Name": "Fox Idol"}),
                        json!({"Id": "Metadata/Items/SoulCores/IdolSpecial7", "Name": "Idol of Silk"}),
                        json!({"Id": "Metadata/Items/SoulCores/RuneMjolner", "Name": "Legacy of Mjölner"}),
                    ],
                ),
            ),
            (
                "tables/ItemClasses.json".into(),
                table_doc(
                    "ItemClasses",
                    vec![json!({"Id": "Body Armour"}), json!({"Id": "Buckler"})],
                ),
            ),
            (
                "tables/SoulCoreTypes.json".into(),
                table_doc(
                    "SoulCoreTypes",
                    vec![json!({"Id": "Idol"}), json!({"Id": "Rune"})],
                ),
            ),
            (
                "tables/SoulCoreLimits.json".into(),
                table_doc(
                    "SoulCoreLimits",
                    vec![json!({"Id": "GenericLimit1", "Limit": 1})],
                ),
            ),
            (
                "tables/SoulCoreStatCategories.json".into(),
                table_doc(
                    "SoulCoreStatCategories",
                    vec![
                        json!({"Id": "Body Armour", "TargetItemClasses": [0]}),
                        json!({"Id": "Buckler", "TargetItemClasses": [1]}),
                    ],
                ),
            ),
            (
                "tables/Stats.json".into(),
                table_doc(
                    "Stats",
                    vec![
                        json!({"Id": "local_non_fox_idols_gain_additional_socketable_mods"}),
                        json!({"Id": "display_additional_socketable_mods_for_idols"}),
                        json!({"Id": "companions_gain_onslaught_when_you_parry"}),
                        json!({"Id": "active_block_maximum_distance_+%"}),
                    ],
                ),
            ),
            (
                "tables/SoulCores.json".into(),
                table_doc(
                    "SoulCores",
                    vec![
                        json!({
                            "BaseItemType": 0, "Type": 0, "Limit": 0, "RequiredLevel": 1,
                            "IsSocketBound": false, "CanSocketInUniqueItems": true,
                            "CanSocketInJewellery": false, "CanSocketInCorruptedSanctified": false
                        }),
                        json!({
                            "BaseItemType": 1, "Type": 0, "Limit": 0, "RequiredLevel": 1,
                            "IsSocketBound": false, "CanSocketInUniqueItems": true,
                            "CanSocketInJewellery": false, "CanSocketInCorruptedSanctified": false
                        }),
                        json!({
                            "BaseItemType": 2, "Type": 1, "Limit": null, "RequiredLevel": 1,
                            "IsSocketBound": false, "CanSocketInUniqueItems": true,
                            "CanSocketInJewellery": false, "CanSocketInCorruptedSanctified": false
                        }),
                    ],
                ),
            ),
            (
                "tables/SoulCoreStats.json".into(),
                table_doc(
                    "SoulCoreStats",
                    vec![
                        json!({
                            "SoulCore": 0, "StatCategory": 0,
                            "Stats": [0, 1], "StatsValues": [1, 1],
                            "BondedStats": [], "BondedStatsValues": []
                        }),
                        json!({
                            "SoulCore": 1, "StatCategory": 1,
                            "Stats": [2], "StatsValues": [1],
                            "BondedStats": [3], "BondedStatsValues": [30]
                        }),
                        json!({
                            "SoulCore": 2, "StatCategory": 1,
                            "Stats": [3], "StatsValues": [20],
                            "BondedStats": [], "BondedStatsValues": []
                        }),
                    ],
                ),
            ),
        ]);
        VerifiedFacts {
            root: PathBuf::new(),
            manifest: json!({}),
            manifest_bytes: Vec::new(),
            bytes: BTreeMap::new(),
            documents: docs,
        }
    }

    fn sample_csd(include_parry_onslaught: bool) -> Value {
        let mut records = vec![
            json!({
                "kind": "description",
                "ids": ["local_non_fox_idols_gain_additional_socketable_mods"],
                "groups": [{
                    "language_origin": "implicit-default",
                    "declared_language": null,
                    "branches": [{
                        "restrictions_raw": [],
                        "template_syntax_diagnostics": [],
                        "condition_tokens_raw": ["#"],
                        "quantifiers_lexical": [],
                        "quantifier_tokens_raw": [],
                        "template_raw": "Other [Idol|Idols] socketed in this item gain the benefits of their [ShamanOnlyMods|Bonded] modifiers"
                    }]
                }]
            }),
            json!({
                "kind": "description",
                "ids": ["active_block_maximum_distance_+%"],
                "groups": [{
                    "language_origin": "implicit-default",
                    "declared_language": null,
                    "branches": [{
                        "restrictions_raw": [],
                        "template_syntax_diagnostics": [],
                        "condition_tokens_raw": ["1|#"],
                        "quantifiers_lexical": [],
                        "quantifier_tokens_raw": [],
                        "template_raw": "{0}% increased [Parry] Range"
                    }]
                }]
            }),
        ];
        if include_parry_onslaught {
            records.push(json!({
                "kind": "description",
                "ids": ["companions_gain_onslaught_when_you_parry"],
                "groups": [{
                    "language_origin": "implicit-default",
                    "declared_language": null,
                    "branches": [{
                        "restrictions_raw": [],
                        "template_syntax_diagnostics": [],
                        "condition_tokens_raw": ["#"],
                        "quantifiers_lexical": [],
                        "quantifier_tokens_raw": [],
                        "template_raw": "Companions gain Onslaught when you Parry"
                    }]
                }]
            }));
        }
        json!({
            "files": {
                "Data/StatDescriptions/stat_descriptions.csd": {
                    "path": "Data/StatDescriptions/stat_descriptions.csd",
                    "records": records,
                }
            }
        })
    }

    fn sample_policy() -> Policy {
        Policy {
            schema: "pobr-ordinary-socketables-policy/v2".into(),
            categories: BTreeMap::from([
                ("Body Armour".into(), vec!["body armour".into()]),
                ("Buckler".into(), vec!["buckler".into()]),
            ]),
            category_item_classes: BTreeMap::from([
                ("Body Armour".into(), vec!["Body Armour".into()]),
                ("Buckler".into(), vec!["Buckler".into()]),
            ]),
            category_item_classes_aliases: BTreeMap::new(),
            limit_groups: BTreeMap::from([("GenericLimit1".into(), None)]),
            import_aliases: BTreeMap::from([(
                "Metadata/Items/SoulCores/RuneMjolner".into(),
                vec!["Legacy of Mjolner".into()],
            )]),
            excluded: BTreeMap::new(),
            normal_compound_zeroes: BTreeMap::new(),
            unrendered_stats: BTreeMap::from([
                (
                    "Metadata/Items/SoulCores/TalismanFox".into(),
                    vec![UnrenderedStat {
                        category: "Body Armour".into(),
                        packet: "normal".into(),
                        stat: "display_additional_socketable_mods_for_idols".into(),
                        value: 1,
                    }],
                ),
                (
                    "Metadata/Items/SoulCores/IdolSpecial7".into(),
                    vec![UnrenderedStat {
                        category: "Buckler".into(),
                        packet: "normal".into(),
                        stat: "companions_gain_onslaught_when_you_parry".into(),
                        value: 1,
                    }],
                ),
            ]),
            statement: "test".into(),
        }
    }

    #[test]
    fn filters_declared_unrendered_companion_stats_and_preserves_import_aliases() {
        let facts = sample_facts();
        let tables = Tables::selected(&facts, &TABLES).unwrap();
        let csd = sample_csd(false);
        let renderer = Renderer::global(&csd).unwrap();
        let mut coverage = Coverage::new(AdapterMode::Strict, "socketables");
        let projected = project(&tables, &sample_policy(), &renderer, &mut coverage).unwrap();
        let by_name: BTreeMap<_, _> = projected
            .runes
            .iter()
            .map(|r| (r.name.as_str(), r))
            .collect();

        assert_eq!(
            by_name["Fox Idol"].slots["body armour"].lines,
            ["Other Idols socketed in this item gain the benefits of their Bonded modifiers"]
        );
        assert_eq!(
            by_name["Idol of Silk"].slots["buckler"].lines,
            ["Bonded: 30% increased Parry Range"]
        );
        assert_eq!(
            by_name["Legacy of Mjolner"].slots["buckler"].lines,
            by_name["Legacy of Mjölner"].slots["buckler"].lines
        );
    }

    #[test]
    fn rejects_unrendered_stat_rule_when_csd_renders_stat() {
        let facts = sample_facts();
        let tables = Tables::selected(&facts, &TABLES).unwrap();
        let csd = sample_csd(true);
        let renderer = Renderer::global(&csd).unwrap();
        let mut coverage = Coverage::new(AdapterMode::Strict, "socketables");
        let err = project(&tables, &sample_policy(), &renderer, &mut coverage)
            .err()
            .expect("must reject when CSD now renders stat");
        assert!(
            err.contains("now has a CSD description"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn repo_policy_validates_without_compat_seed() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rules/policies/socketables.json");
        let pinned = read_json(&path, "repo socketables policy").unwrap();
        let policy: Policy = serde_json::from_value(pinned.document).unwrap();
        assert_eq!(policy.schema, "pobr-ordinary-socketables-policy/v2");
        assert_eq!(policy.unrendered_stats.len(), 3);
        for graduated in [
            "Metadata/Items/SoulCores/RuneOfTheAncients27",
            "Metadata/Items/SoulCores/RuneOfTheAncients28",
            "Metadata/Items/SoulCores/RuneOfTheAncients29",
        ] {
            assert!(
                !policy.excluded.contains_key(graduated),
                "graduated socketable must not stay in excluded: {graduated}"
            );
        }
        assert_eq!(policy.excluded.len(), 5);
        assert_eq!(
            policy.import_aliases["Metadata/Items/SoulCores/RuneOlrothsLegacyMjölner"],
            ["Legacy of Mjolner"]
        );
    }

    #[test]
    fn excluded_socketable_change_is_fail_closed_and_flags_unused_exclusion() {
        let facts = sample_facts();
        let tables = Tables::selected(&facts, &TABLES).unwrap();
        let csd = sample_csd(false);
        let renderer = Renderer::global(&csd).unwrap();

        // Mark a non-placeholder live socketable (Legacy of Mjölner) as excluded with a stale hash.
        let mut policy = sample_policy();
        policy.import_aliases.clear();
        policy.excluded.insert(
            "Metadata/Items/SoulCores/RuneMjolner".into(),
            "0".repeat(64),
        );

        // Strict mode must fail closed instead of silently graduating the changed entry.
        let mut strict = Coverage::new(AdapterMode::Strict, "socketables");
        let err = project(&tables, &policy, &renderer, &mut strict)
            .err()
            .expect("strict mode must reject changed excluded socketable");
        assert!(
            err.contains("excluded socketable changed"),
            "unexpected error: {err}"
        );

        // Forward mode quarantines the socketable and makes unused-socketable-exclusion reachable.
        let mut forward = Coverage::new(AdapterMode::Forward, "socketables");
        let projected = project(&tables, &policy, &renderer, &mut forward).unwrap();
        assert!(
            !projected
                .runes
                .iter()
                .any(|r| r.name == "Legacy of Mjölner"),
            "changed excluded socketable must not be emitted into runes.json"
        );
        let mut receipt = json!({});
        forward.finish(&mut receipt).unwrap();
        let kinds: Vec<&str> = receipt["coverage"]["issues"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|i| i["kind"].as_str())
            .collect();
        assert!(
            kinds.contains(&"excluded-socketable-changed"),
            "missing excluded-socketable-changed: {kinds:?}"
        );
        assert!(
            kinds.contains(&"unused-socketable-exclusion"),
            "missing unused-socketable-exclusion: {kinds:?}"
        );
    }

    #[test]
    fn matching_excluded_socketable_produces_zero_coverage_issues() {
        let facts = sample_facts();
        let tables = Tables::selected(&facts, &TABLES).unwrap();
        let csd = sample_csd(false);
        let renderer = Renderer::global(&csd).unwrap();

        let raw = tables.row("SoulCores", 2).unwrap();
        let expected = hash(&json!({
            "core": raw,
            "effects": [{
                "category": "Buckler",
                "normal": [["active_block_maximum_distance_+%", 20]],
                "bonded": []
            }],
            "name": "Legacy of Mjölner"
        }))
        .unwrap();
        let mut policy = sample_policy();
        policy.import_aliases.clear();
        policy
            .excluded
            .insert("Metadata/Items/SoulCores/RuneMjolner".into(), expected);

        let mut strict = Coverage::new(AdapterMode::Strict, "socketables");
        let projected = project(&tables, &policy, &renderer, &mut strict).unwrap();
        assert!(
            !projected
                .runes
                .iter()
                .any(|r| r.name == "Legacy of Mjölner")
        );
        assert_eq!(projected.excluded.len(), 1);
    }

    #[test]
    fn convert_with_descriptions_rejects_wrong_csd_format() {
        let facts = sample_facts();
        let policy_path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rules/policies/socketables.json");
        let wrong_format = super::super::VerifiedDescriptions::for_test(json!({
            "format": "wrong-format/v0",
            "files": {}
        }));
        let mut coverage = Coverage::new(AdapterMode::Strict, "socketables");
        let err = convert_with_descriptions(&facts, &policy_path, &wrong_format, &mut coverage)
            .err()
            .expect("must reject wrong CSD format");
        assert!(
            err.contains("description format mismatch"),
            "unexpected error: {err}"
        );
    }
}
