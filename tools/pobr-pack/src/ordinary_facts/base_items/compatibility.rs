//! Facts-projected `overlay/base_item_overrides.json` without `compat_seed`.
//!
//! Numeric base stats (`req_*`, `block_chance`, `spirit`, `reload_time_ms`) and
//! inherited tags already live directly in `base/base_items.json`. This module
//! projects the three remaining overlay fields solely from target facts, CSD
//! descriptions, and the evergreen item-class policy:
//! - `charm_buff`: `Flasks.UtilityBuff -> UtilityFlaskBuffs -> BuffDefinitions`
//!   (`Stats` + `StatValues`, plus `GrantedFlags` with value `1`) rendered via
//!   global `stat_descriptions.csd`.
//! - `socket_limit`: per-`ItemClasses.Id` socket capacity from policy (omitted
//!   if same-name bases disagree across classes).
//! - `sub_type`: derived from `ArmourTypes` defence combination or
//!   `class_sub_types` from policy (omitted if same-name bases disagree).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use pobr_data::catalog::{
    ArmourBaseStats, BaseItemDef, BaseItemOverrideEntry, BaseItemOverridesDef,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::facts::reader::{self, Tables, VerifiedFacts};
use crate::ordinary_facts::convert::{column, resolve, text};
use crate::ordinary_facts::passive_tree::render::Renderer;
use crate::ordinary_facts::stat_descriptions::VerifiedDescriptions;
use crate::ordinary_facts::stat_set_codec::read_json;
use crate::raw_source::sha256_hex;
use crate::schema_id;

pub(in crate::ordinary_facts) const OVERRIDE_TABLES: [&str; 5] = [
    "BaseItemTypes",
    "Flasks",
    "UtilityFlaskBuffs",
    "BuffDefinitions",
    "Stats",
];

const GENERATOR: &str = "pobr-pack base-item-overrides";

type CharmBuffsById = BTreeMap<String, Vec<String>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    schema: String,
    tag_ownership: TagOwnership,
    socket_limits: BTreeMap<String, u32>,
    class_sub_types: BTreeMap<String, String>,
    statement: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TagOwnership {
    interpretation_policy_id: String,
}

#[expect(
    dead_code,
    reason = "domain receipt and sidecar provenance retained from adapter converter"
)]
pub(in crate::ordinary_facts) struct Converted {
    pub overlay: BTreeMap<String, Vec<u8>>,
    pub policy_bytes: Vec<u8>,
    pub protected_parents: Vec<PathBuf>,
    pub receipt: Value,
}

fn parse_and_validate_policy(doc: Value) -> Result<Policy, String> {
    let policy: Policy =
        serde_json::from_value(doc).map_err(|e| format!("base-item overrides policy: {e}"))?;
    if policy.schema != "pobr-base-item-overrides-policy/v3"
        || policy.tag_ownership.interpretation_policy_id != super::inheritance::POLICY
        || policy.statement.trim().is_empty()
    {
        return Err("base-item overrides policy identity/fields mismatch".into());
    }
    Ok(policy)
}

pub(in crate::ordinary_facts) fn validate_policy_doc(doc: Value) -> Result<(), String> {
    parse_and_validate_policy(doc)?;
    Ok(())
}

pub(in crate::ordinary_facts) fn convert(
    input: &VerifiedFacts,
    bases: &[BaseItemDef],
    has_inheritance: bool,
    descriptions: &VerifiedDescriptions,
    policy_path: &Path,
) -> Result<Converted, String> {
    let pinned = read_json(policy_path, "base-item overrides policy")?;
    let policy_sha256 = sha256_hex(&pinned.bytes);
    let policy = parse_and_validate_policy(pinned.document)?;
    if !has_inheritance {
        return Err("base-item overrides policy requires target item tag inheritance".into());
    }
    check_columns(input)?;
    let tables = Tables::selected(input, &OVERRIDE_TABLES)?;
    let (overrides, charm_records) =
        project_overrides(&tables, bases, descriptions.csd_document(), &policy)?;

    let document = json!({
        "_meta": {
            "schema": schema_id::BASE_ITEM_OVERRIDES,
            "generator": GENERATOR,
            "facts_manifest_sha256": sha256_hex(&input.manifest_bytes),
            "source_identity": input.manifest["source_identity"],
            "descriptions_sha256": descriptions.descriptions_sha256(),
            "policy_sha256": policy_sha256,
        },
        "overrides": overrides,
    });
    let _: BaseItemOverridesDef = serde_json::from_value(document.clone())
        .map_err(|e| format!("base_item_overrides: output DTO validation failed: {e}"))?;
    let bytes = reader::json_bytes(&document)?;
    Ok(Converted {
        overlay: BTreeMap::from([("base_item_overrides.json".into(), bytes)]),
        policy_bytes: pinned.bytes,
        protected_parents: vec![pinned.parent],
        receipt: json!({
            "policy_sha256": policy_sha256,
            "descriptions_sha256": descriptions.descriptions_sha256(),
            "override_count": overrides.len(),
            "charm_buffs": charm_records,
            "statement": policy.statement,
        }),
    })
}

fn project_overrides(
    tables: &Tables<'_>,
    bases: &[BaseItemDef],
    csd_document: &Value,
    policy: &Policy,
) -> Result<(Vec<BaseItemOverrideEntry>, Vec<Value>), String> {
    let (charm_buffs, charm_records) = project_charm_buffs(tables, csd_document)?;

    let mut by_name: BTreeMap<&str, Vec<&BaseItemDef>> = BTreeMap::new();
    for base in bases {
        if base.name.is_empty() {
            return Err(format!("base_item_overrides: empty name for {}", base.id));
        }
        by_name.entry(base.name.as_str()).or_default().push(base);
    }

    let mut overrides = Vec::new();
    for (name, group) in by_name {
        let socket_limit = uniform_option(
            group
                .iter()
                .map(|base| policy.socket_limits.get(&base.item_class).copied()),
        );
        let sub_type = uniform_option(group.iter().map(|base| {
            armour_sub_type(base.armour.as_ref())
                .or_else(|| policy.class_sub_types.get(&base.item_class).cloned())
        }));
        let charm_buff = resolve_group_charm_buff(name, &group, &charm_buffs)?;
        if socket_limit.is_none() && sub_type.is_none() && charm_buff.is_none() {
            continue;
        }
        overrides.push(BaseItemOverrideEntry {
            name: name.to_owned(),
            socket_limit,
            sub_type,
            block_chance: None,
            spirit: None,
            reload_time_ms: None,
            charm_buff,
            tags: None,
            req_str: None,
            req_dex: None,
            req_int: None,
        });
    }
    Ok((overrides, charm_records))
}

fn project_charm_buffs(
    tables: &Tables<'_>,
    csd_document: &Value,
) -> Result<(CharmBuffsById, Vec<Value>), String> {
    let renderer = Renderer::global(csd_document)?;
    let mut buffs = BTreeMap::new();
    let mut records = Vec::new();

    for row_idx in 0..tables.len("Flasks") {
        let flask = tables.row("Flasks", row_idx)?;
        let base_idx = req_index(
            &flask["BaseItemType"],
            &format!("Flasks/{row_idx}.BaseItemType"),
        )?;
        let base_row = tables.row("BaseItemTypes", base_idx)?;
        let base_id = text(&base_row["Id"])?;
        let base_name = text(&base_row["Name"])?;
        if crate::is_placeholder(base_name) {
            continue;
        }
        let utility_buffs = flask["UtilityBuff"]
            .as_array()
            .ok_or_else(|| format!("Flasks/{row_idx}: missing UtilityBuff array"))?;
        if utility_buffs.is_empty() {
            continue;
        }

        let mut lines = Vec::new();
        let mut buff_ids = Vec::new();
        for (pos, ub_ref) in utility_buffs.iter().enumerate() {
            let ub_idx = req_index(ub_ref, &format!("Flasks/{row_idx}.UtilityBuff[{pos}]"))?;
            let ub = tables.row("UtilityFlaskBuffs", ub_idx)?;
            let bd_idx = req_index(
                &ub["BuffDefinition"],
                &format!("UtilityFlaskBuffs/{ub_idx}.BuffDefinition"),
            )?;
            let bd = tables.row("BuffDefinitions", bd_idx)?;
            let buff_id = text(&bd["Id"])?;
            let stat_refs = bd["Stats"]
                .as_array()
                .ok_or_else(|| format!("BuffDefinitions/{bd_idx}: missing Stats array"))?;
            let stat_values = ub["StatValues"]
                .as_array()
                .ok_or_else(|| format!("UtilityFlaskBuffs/{ub_idx}: missing StatValues array"))?;
            if stat_refs.len() != stat_values.len() {
                return Err(format!(
                    "base_item_overrides: {base_name} ({buff_id}) Stats/StatValues length mismatch ({} vs {})",
                    stat_refs.len(),
                    stat_values.len()
                ));
            }
            let flag_refs = bd["GrantedFlags"]
                .as_array()
                .ok_or_else(|| format!("BuffDefinitions/{bd_idx}: missing GrantedFlags array"))?;

            let mut packet = Vec::with_capacity(stat_refs.len() + flag_refs.len());
            for (stat_ref, val) in stat_refs.iter().zip(stat_values) {
                let stat_id = resolve(tables, "Stats", stat_ref, "Id")?;
                let signed = val
                    .as_i64()
                    .and_then(|v| i32::try_from(v).ok())
                    .map(i64::from)
                    .ok_or_else(|| {
                        format!("UtilityFlaskBuffs/{ub_idx}: invalid i32 StatValues entry")
                    })?;
                packet.push((stat_id, signed));
            }
            for flag_ref in flag_refs {
                let stat_id = resolve(tables, "Stats", flag_ref, "Id")?;
                packet.push((stat_id, 1));
            }
            if packet.is_empty() {
                return Err(format!(
                    "base_item_overrides: {base_name} ({buff_id}) yielded zero buff stats"
                ));
            }
            let (rendered, _) = renderer.render(&packet).map_err(|e| {
                format!("base_item_overrides: failed to render charm buff for {base_name} ({buff_id}): {e}")
            })?;
            let cleaned: Vec<String> = rendered
                .into_iter()
                .map(|line| pobr_data::text::strip_display_markup(&line))
                .filter(|line| !line.trim().is_empty())
                .collect();
            if cleaned.is_empty() {
                return Err(format!(
                    "base_item_overrides: {base_name} ({buff_id}) rendered empty charm buff"
                ));
            }
            lines.extend(cleaned);
            buff_ids.push(buff_id.to_owned());
        }

        if buffs.insert(base_id.to_owned(), lines.clone()).is_some() {
            return Err(format!(
                "base_item_overrides: duplicate Flasks charm entry for {base_id}"
            ));
        }
        records.push(json!({
            "id": base_id,
            "name": base_name,
            "flask_row": row_idx,
            "buff_ids": buff_ids,
            "charm_buff": lines,
        }));
    }

    Ok((buffs, records))
}

fn resolve_group_charm_buff(
    name: &str,
    group: &[&BaseItemDef],
    charm_buffs: &CharmBuffsById,
) -> Result<Option<Vec<String>>, String> {
    let mut distinct: BTreeSet<Option<&Vec<String>>> = BTreeSet::new();
    for base in group {
        distinct.insert(charm_buffs.get(&base.id));
    }
    if distinct.len() > 1 {
        return Err(format!(
            "base_item_overrides: same-name bases for {name:?} disagree on charm_buff"
        ));
    }
    Ok(distinct.into_iter().next().flatten().cloned())
}

fn uniform_option<T: Eq>(mut iter: impl Iterator<Item = Option<T>>) -> Option<T> {
    let first = iter.next()??;
    if iter.all(|item| item.as_ref() == Some(&first)) {
        Some(first)
    } else {
        None
    }
}

fn armour_sub_type(armour: Option<&ArmourBaseStats>) -> Option<String> {
    let armour = armour?;
    let mut parts = Vec::with_capacity(3);
    if armour.armour > 0 {
        parts.push("Armour");
    }
    if armour.evasion > 0 {
        parts.push("Evasion");
    }
    if armour.energy_shield > 0 {
        parts.push("Energy Shield");
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

fn req_index(value: &Value, context: &str) -> Result<usize, String> {
    value
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .ok_or_else(|| format!("{context}: invalid physical reference {value}"))
}

fn check_columns(input: &VerifiedFacts) -> Result<(), String> {
    let fields = [
        ("BaseItemTypes", "Id", "string", false, None),
        ("BaseItemTypes", "Name", "string", false, None),
        ("Stats", "Id", "string", false, None),
        (
            "Flasks",
            "BaseItemType",
            "foreignrow",
            false,
            Some("BaseItemTypes"),
        ),
        (
            "Flasks",
            "UtilityBuff",
            "foreignrow",
            true,
            Some("UtilityFlaskBuffs"),
        ),
        (
            "UtilityFlaskBuffs",
            "BuffDefinition",
            "foreignrow",
            false,
            Some("BuffDefinitions"),
        ),
        ("UtilityFlaskBuffs", "StatValues", "i32", true, None),
        ("BuffDefinitions", "Id", "string", false, None),
        (
            "BuffDefinitions",
            "Stats",
            "foreignrow",
            true,
            Some("Stats"),
        ),
        (
            "BuffDefinitions",
            "GrantedFlags",
            "foreignrow",
            true,
            Some("Stats"),
        ),
    ];
    for (table, name, kind, array, reference) in fields {
        column(
            input,
            table,
            &[name],
            &json!({
                "name": name,
                "type": kind,
                "array": array,
                "interval": false,
                "references": reference.map(|t| json!({"table": t})),
            }),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table_doc(table: &str, rows: Vec<Value>) -> Value {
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
            "table": table,
            "raw_resource": format!("Data/Balance/{table}.datc64"),
            "row_key": "Physical row",
            "physical_fields": fields,
            "columns": columns,
            "rows": wrapped,
            "validation": {"rows": count, "warnings": [], "schema_row_bytes": 1, "actual_row_bytes": 1},
        })
    }

    fn synthetic_facts(docs: BTreeMap<String, Value>) -> VerifiedFacts {
        VerifiedFacts {
            root: PathBuf::new(),
            manifest: json!({}),
            manifest_bytes: Vec::new(),
            bytes: BTreeMap::new(),
            documents: docs,
        }
    }

    fn sample_base(
        id: &str,
        name: &str,
        item_class: &str,
        armour: Option<ArmourBaseStats>,
    ) -> BaseItemDef {
        BaseItemDef {
            id: id.into(),
            name: name.into(),
            item_class: item_class.into(),
            drop_level: 1,
            width: 1,
            height: 1,
            tags: Vec::new(),
            implicits: Vec::new(),
            mod_domain: 1,
            weapon: None,
            armour,
            spirit: None,
            utility: None,
            charm_buff: Vec::new(),
            req_str: 0,
            req_dex: 0,
            req_int: 0,
        }
    }

    fn sample_csd() -> Value {
        json!({
            "files": {
                "Data/StatDescriptions/stat_descriptions.csd": {
                    "path": "Data/StatDescriptions/stat_descriptions.csd",
                    "records": [
                        {
                            "kind": "description",
                            "ids": ["base_fire_damage_resistance_%"],
                            "groups": [{
                                "language_origin": "implicit-default",
                                "declared_language": null,
                                "branches": [{
                                    "restrictions_raw": [],
                                    "template_syntax_diagnostics": [],
                                    "condition_tokens_raw": ["#"],
                                    "quantifiers_lexical": [],
                                    "quantifier_tokens_raw": [],
                                    "template_raw": "{0:+d}% to [Resistances|Fire Resistance]",
                                }]
                            }]
                        },
                        {
                            "kind": "description",
                            "ids": ["immune_to_curses"],
                            "groups": [{
                                "language_origin": "implicit-default",
                                "declared_language": null,
                                "branches": [{
                                    "restrictions_raw": [],
                                    "template_syntax_diagnostics": [],
                                    "condition_tokens_raw": ["#"],
                                    "quantifiers_lexical": [],
                                    "quantifier_tokens_raw": [],
                                    "template_raw": "Immune to [Curse|Curses]",
                                }]
                            }]
                        }
                    ]
                }
            }
        })
    }

    fn sample_policy() -> Policy {
        Policy {
            schema: "pobr-base-item-overrides-policy/v3".into(),
            tag_ownership: TagOwnership {
                interpretation_policy_id: super::super::inheritance::POLICY.into(),
            },
            socket_limits: BTreeMap::from([
                ("Body Armour".into(), 4),
                ("One Hand Sword".into(), 3),
                ("Two Hand Sword".into(), 4),
                ("Warstaff".into(), 4),
            ]),
            class_sub_types: BTreeMap::from([
                ("LifeFlask".into(), "Life".into()),
                ("Warstaff".into(), "Warstaff".into()),
            ]),
            statement: "test".into(),
        }
    }

    #[test]
    fn projects_charms_socket_limits_and_sub_types_without_compat_seed() {
        let docs = BTreeMap::from([
            (
                "tables/BaseItemTypes.json".into(),
                table_doc(
                    "BaseItemTypes",
                    vec![
                        json!({"Id": "Metadata/Items/Flasks/CharmRuby", "Name": "Ruby Charm"}),
                        json!({"Id": "Metadata/Items/Flasks/CharmCleansing", "Name": "Cleansing Charm"}),
                    ],
                ),
            ),
            (
                "tables/Stats.json".into(),
                table_doc(
                    "Stats",
                    vec![
                        json!({"Id": "base_fire_damage_resistance_%"}),
                        json!({"Id": "immune_to_curses"}),
                    ],
                ),
            ),
            (
                "tables/BuffDefinitions.json".into(),
                table_doc(
                    "BuffDefinitions",
                    vec![
                        json!({"Id": "utility_charm_fire_resistance", "Stats": [0], "GrantedFlags": []}),
                        json!({"Id": "utility_charm_curse_immunity", "Stats": [], "GrantedFlags": [1]}),
                    ],
                ),
            ),
            (
                "tables/UtilityFlaskBuffs.json".into(),
                table_doc(
                    "UtilityFlaskBuffs",
                    vec![
                        json!({"BuffDefinition": 0, "StatValues": [25]}),
                        json!({"BuffDefinition": 1, "StatValues": []}),
                    ],
                ),
            ),
            (
                "tables/Flasks.json".into(),
                table_doc(
                    "Flasks",
                    vec![
                        json!({"BaseItemType": 0, "UtilityBuff": [0]}),
                        json!({"BaseItemType": 1, "UtilityBuff": [1]}),
                    ],
                ),
            ),
        ]);
        let facts = synthetic_facts(docs);
        let tables = Tables::selected(&facts, &OVERRIDE_TABLES).unwrap();
        let bases = vec![
            sample_base(
                "Metadata/Items/Flasks/CharmRuby",
                "Ruby Charm",
                "UtilityFlask",
                None,
            ),
            sample_base(
                "Metadata/Items/Flasks/CharmCleansing",
                "Cleansing Charm",
                "UtilityFlask",
                None,
            ),
            sample_base(
                "Metadata/Items/Armours/BodyArmours/Plate",
                "Plate Vest",
                "Body Armour",
                Some(ArmourBaseStats {
                    armour: 50,
                    evasion: 0,
                    energy_shield: 20,
                    ward: 0,
                    block_chance: None,
                    movement_penalty: None,
                }),
            ),
            sample_base(
                "Metadata/Items/Weapons/Quarterstaff",
                "Wrapped Quarterstaff",
                "Warstaff",
                None,
            ),
            sample_base(
                "Metadata/Items/Weapons/EnergyBlade1H",
                "Energy Blade",
                "One Hand Sword",
                None,
            ),
            sample_base(
                "Metadata/Items/Weapons/EnergyBlade2H",
                "Energy Blade",
                "Two Hand Sword",
                None,
            ),
            sample_base("Metadata/Items/Rings/RubyRing", "Ruby Ring", "Ring", None),
        ];

        let (overrides, _) =
            project_overrides(&tables, &bases, &sample_csd(), &sample_policy()).unwrap();
        let by_name: BTreeMap<_, _> = overrides.iter().map(|e| (e.name.as_str(), e)).collect();

        assert_eq!(
            by_name["Cleansing Charm"].charm_buff,
            Some(vec!["Immune to Curses".into()])
        );
        assert_eq!(
            by_name["Ruby Charm"].charm_buff,
            Some(vec!["+25% to Fire Resistance".into()])
        );
        assert_eq!(by_name["Plate Vest"].socket_limit, Some(4));
        assert_eq!(
            by_name["Plate Vest"].sub_type.as_deref(),
            Some("Armour/Energy Shield")
        );
        assert_eq!(by_name["Wrapped Quarterstaff"].socket_limit, Some(4));
        assert_eq!(
            by_name["Wrapped Quarterstaff"].sub_type.as_deref(),
            Some("Warstaff")
        );
        assert!(!by_name.contains_key("Energy Blade"));
        assert!(!by_name.contains_key("Ruby Ring"));
    }

    #[test]
    fn rejects_charm_stat_value_cardinality_mismatch() {
        let docs = BTreeMap::from([
            (
                "tables/BaseItemTypes.json".into(),
                table_doc(
                    "BaseItemTypes",
                    vec![json!({"Id": "CharmRuby", "Name": "Ruby Charm"})],
                ),
            ),
            (
                "tables/Stats.json".into(),
                table_doc(
                    "Stats",
                    vec![json!({"Id": "base_fire_damage_resistance_%"})],
                ),
            ),
            (
                "tables/BuffDefinitions.json".into(),
                table_doc(
                    "BuffDefinitions",
                    vec![json!({"Id": "charm_fire", "Stats": [0], "GrantedFlags": []})],
                ),
            ),
            (
                "tables/UtilityFlaskBuffs.json".into(),
                table_doc(
                    "UtilityFlaskBuffs",
                    vec![json!({"BuffDefinition": 0, "StatValues": []})],
                ),
            ),
            (
                "tables/Flasks.json".into(),
                table_doc(
                    "Flasks",
                    vec![json!({"BaseItemType": 0, "UtilityBuff": [0]})],
                ),
            ),
        ]);
        let facts = synthetic_facts(docs);
        let tables = Tables::selected(&facts, &OVERRIDE_TABLES).unwrap();
        let bases = vec![sample_base("CharmRuby", "Ruby Charm", "UtilityFlask", None)];
        let err = project_overrides(&tables, &bases, &sample_csd(), &sample_policy()).unwrap_err();
        assert!(err.contains("length mismatch"), "unexpected error: {err}");
    }

    #[test]
    fn repo_policy_validates_without_compat_seed() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../rules/policies/base-items-inherited-tags.json");
        let pinned = read_json(&path, "repo base-item overrides policy").unwrap();
        let policy: Policy = serde_json::from_value(pinned.document).unwrap();
        assert_eq!(policy.schema, "pobr-base-item-overrides-policy/v3");
        assert_eq!(
            policy.tag_ownership.interpretation_policy_id,
            super::super::inheritance::POLICY
        );
        assert_eq!(policy.socket_limits.get("TrapTool"), Some(&4));
        assert_eq!(policy.socket_limits.get("Body Armour"), Some(&4));
        assert_eq!(policy.socket_limits.get("Boots"), Some(&3));
    }
}
