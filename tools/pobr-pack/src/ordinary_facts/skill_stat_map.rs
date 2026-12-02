//! Fixed community skill interpretation bytes, with separate target identity evidence.

pub(super) mod policy;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use pobr_data::catalog::StatSetLabelsDef;
use pobr_data::catalog::stat_map::{SkillStatMapDef, StatMapEntry};
use serde::Deserialize;
use serde_json::{Value, json};

use super::coverage::{Action, Coverage, Issue};
use super::stat_set_codec::{self, read_json};
use crate::facts::reader::{Tables, VerifiedFacts};
use crate::raw_source::sha256_hex;

pub(super) const TABLES: [&str; 6] = [
    "Stats",
    "GrantedEffects",
    "GrantedEffectStatSets",
    "GemEffects",
    "SkillGems",
    "BaseItemTypes",
];

#[expect(
    dead_code,
    reason = "sidecar provenance retained from adapter converter"
)]
pub(super) struct Converted {
    pub overlay: BTreeMap<String, Vec<u8>>,
    pub policy_bytes: Vec<u8>,
    pub branch_bytes: Vec<u8>,
    pub protected_parents: [PathBuf; 3],
    pub receipt: Value,
}

pub(super) fn convert(
    input: &VerifiedFacts,
    args: &super::CodecArgs,
    branch: &super::BranchCodecArgs,
    coverage: &mut Coverage,
) -> Result<Converted, String> {
    let pinned_policy = read_json(&args.policy, "skill-stat-map policy")?;
    let policy: policy::Policy = serde_json::from_value(pinned_policy.document)
        .map_err(|e| format!("skill-stat-map policy: {e}"))?;
    policy.validate()?;
    let source = read_json(&args.source, "skill-stat-map source")?;
    let codec = read_json(&branch.path, "branch codec")?;
    for (document, expected, name) in [
        (&source.document, &policy.source, "map"),
        (&codec.document, &policy.branch_codec, "branch codec"),
    ] {
        if document["_meta"] != expected.metadata {
            return Err(format!(
                "{name} metadata differs from policy legacy identity"
            ));
        }
    }
    // Deserialize for original consumer shape compatibility only. Output always uses
    // the untouched bytes, including fields serde does not understand.
    let map: SkillStatMapDef = serde_json::from_value(source.document.clone())
        .map_err(|e| format!("skill-stat-map source: {e}"))?;
    let labels: StatSetLabelsDef =
        serde_json::from_value(codec.document.clone()).map_err(|e| format!("branch codec: {e}"))?;
    let mut index_keys = BTreeMap::new();
    let mut set_keys = BTreeSet::new();
    for (source_row, row) in labels.labels.iter().enumerate() {
        policy::identity(&row.skill, "codec skill Id")?;
        policy::identity(&row.set_id, "codec set Id")?;
        if row.set_index == 0
            || index_keys
                .insert((row.skill.as_str(), row.set_index), (source_row, row))
                .is_some()
            || !set_keys.insert((&row.skill, &row.set_id))
        {
            return Err(format!(
                "branch codec row {source_row}: invalid/duplicate (skill,index) or (skill,set_id)"
            ));
        }
    }
    let tables = Tables::selected(input, &TABLES)?;
    stat_set_codec::check_columns(input)?;
    super::convert::column(
        input,
        "Stats",
        &["Id"],
        &json!({"name":"Id","type":"string","array":false,"interval":false,"references":null}),
    )?;
    let stats = identities(&tables, "Stats")?;
    let effects = identities(&tables, "GrantedEffects")?;
    let _sets = identities(&tables, "GrantedEffectStatSets")?;
    let mut absent = BTreeSet::new();
    let global = stat_records(
        &map.global,
        &source.document["global"],
        "/global",
        &stats,
        &mut absent,
    )?;
    let mut scopes = Vec::new();
    let mut unbound: BTreeMap<_, _> = policy
        .unbound_scopes
        .iter()
        .map(|e| ((e.skill.as_str(), e.set_index), e))
        .collect();
    let mut scoped_entries = 0;
    let mut bound_count = 0;
    for (skill, sets) in &map.per_stat_set {
        policy::identity(skill, "map scope skill Id")?;
        for (index, entries) in sets {
            let set_index = policy::index(index)?;
            let key = (skill.as_str(), set_index);
            let records = stat_records(
                entries,
                &source.document["per_stat_set"][skill][index],
                &format!("/per_stat_set/{}/{}", pointer_token(skill), index),
                &stats,
                &mut absent,
            )?;
            scoped_entries += records.len();
            let binding = match (index_keys.get(&key), effects.get(skill)) {
                (Some((codec_row, label)), Some(&effect_row)) => {
                    if unbound.remove(&key).is_some() {
                        coverage.decide(
                            Issue::new(
                                "scope-unbound-stale",
                                format!("{skill}/{index}"),
                                Action::RetainedLegacy,
                                format!(
                                    "stale unbound scope exception: {skill}/{index} now matches"
                                ),
                            )
                            .observed("skill", skill.as_str())
                            .observed("set_index", set_index),
                        )?;
                    }
                    let owner = stat_set_codec::read_owner(&tables, effect_row)?;
                    let raw_owned = owner.contains(&label.set_id);
                    if !raw_owned {
                        coverage.decide(
                            Issue::new(
                                "scope-binding-incomplete",
                                format!("{skill}/{index}"),
                                Action::RetainedLegacy,
                                format!(
                                    "scope {skill}/{index}: codec set {} is not target raw-owned",
                                    label.set_id
                                ),
                            )
                            .observed("codec_record", codec.document["labels"][*codec_row].clone())
                            .observed("target_owner", json!(owner)),
                        )?;
                    }
                    bound_count += usize::from(raw_owned);
                    json!({"status":if raw_owned {"raw-owned"} else {"unresolved"},"codec_source_row":codec_row,"codec_record":codec.document["labels"][*codec_row],
                        "target_owner":owner,"target_effect_id":skill})
                }
                (None, None) => {
                    let exception = unbound.remove(&key);
                    if exception.is_none() {
                        coverage.decide(
                            Issue::new(
                                "scope-unbound-unlisted",
                                format!("{skill}/{index}"),
                                Action::RetainedLegacy,
                                format!("unlisted unbound scope: {skill}/{index}"),
                            )
                            .observed("skill", skill.as_str())
                            .observed("set_index", set_index),
                        )?;
                    }
                    json!({"status":if exception.is_some() {"policy-unbound"} else {"unresolved"},"codec_present":false,"target_effect_present":false,
                        "target_owner":null,"codec_record":null,"policy_exception":exception})
                }
                (codec_row, effect_row) => {
                    coverage.decide(
                        Issue::new(
                            if effect_row.is_none() {
                                "scope-skill-removed"
                            } else {
                                "scope-binding-incomplete"
                            },
                            if effect_row.is_none() {
                                skill.clone()
                            } else {
                                format!("{skill}/{index}")
                            },
                            Action::RetainedLegacy,
                            format!(
                                "scope {skill}/{index}: incomplete codec/target binding (codec_present={}, target_effect_present={})",
                                codec_row.is_some(),
                                effect_row.is_some()
                            ),
                        )
                        .observed("skill", skill.as_str())
                        .observed("set_index", set_index)
                        .observed("codec_present", codec_row.is_some())
                        .observed("target_effect_present", effect_row.is_some()),
                    )?;
                    // A retained scope does not establish target branch ownership.
                    let owner = effect_row
                        .map(|&row| stat_set_codec::read_owner(&tables, row))
                        .transpose()?;
                    json!({"status":"unresolved","codec_present":codec_row.is_some(),"target_effect_present":effect_row.is_some(),
                        "target_owner":owner,"codec_record":codec_row.map(|(row,_)|&codec.document["labels"][*row])})
                }
            };
            scopes.push(json!({"skill":skill,"set_index":set_index,"source_index_key":index,"binding":binding,"stats":records}));
        }
    }
    for ((skill, index), exception) in unbound {
        let retained = map
            .per_stat_set
            .get(skill)
            .is_some_and(|sets| sets.contains_key(&index.to_string()));
        coverage.decide(
            Issue::new(
                "scope-unbound-stale",
                format!("{skill}/{index}"),
                if retained {
                    Action::RetainedLegacy
                } else {
                    Action::Listed
                },
                "unused/stale unbound scope exception",
            )
            .observed("policy_exception", json!(exception)),
        )?;
    }
    let expected_absent: BTreeSet<_> = policy.absent_target_stat_ids.iter().cloned().collect();
    if absent != expected_absent {
        let message = format!(
            "absent stat exceptions mismatch: unlisted {:?}; stale {:?}",
            absent.difference(&expected_absent).collect::<Vec<_>>(),
            expected_absent.difference(&absent).collect::<Vec<_>>()
        );
        // One identity per skill/stat, even when several export indices use it.
        let occurrences: BTreeSet<_> = map
            .global
            .keys()
            .map(|stat| ("", stat))
            .chain(map.per_stat_set.iter().flat_map(|(skill, sets)| {
                sets.values()
                    .flat_map(move |entries| entries.keys().map(move |stat| (skill.as_str(), stat)))
            }))
            .collect();
        for (skill, stat) in &occurrences {
            if absent.contains(*stat) && !expected_absent.contains(*stat) {
                coverage.decide(
                    Issue::new(
                        if skill.is_empty() {
                            "stat-absent-unlisted"
                        } else {
                            "scope-stat-removed"
                        },
                        if skill.is_empty() {
                            (*stat).clone()
                        } else {
                            format!("{skill}/{stat}")
                        },
                        Action::RetainedLegacy,
                        &message,
                    )
                    .observed("stat_id", stat.as_str()),
                )?;
            }
        }
        for stat in expected_absent.difference(&absent) {
            coverage.decide(
                Issue::new(
                    "stat-absent-stale",
                    stat,
                    if occurrences.iter().any(|(_, id)| *id == stat) {
                        Action::RetainedLegacy
                    } else {
                        Action::Listed
                    },
                    &message,
                )
                .observed("stat_id", stat.as_str())
                .observed("target_stat_present", stats.contains_key(stat)),
            )?;
        }
    }
    let unextractable: Vec<_> = global
        .iter()
        .chain(
            scopes
                .iter()
                .flat_map(|s| s["stats"].as_array().into_iter().flatten()),
        )
        .filter(|r| r["unextractable"] == true)
        .cloned()
        .collect();
    let target_gem_effects = target_gem_effects(input, &tables)?;
    let codec_effects: BTreeSet<_> = labels.labels.iter().map(|row| &row.skill).collect();
    let without_codec: Vec<_> = target_gem_effects
        .iter()
        .filter(|id| !codec_effects.contains(id))
        .collect();
    let without_map_scope: Vec<_> = target_gem_effects
        .iter()
        .filter(|id| map.per_stat_set.get(*id).is_none_or(BTreeMap::is_empty))
        .collect();
    let receipt = json!({
        "global_entries":global.len(),"scoped_entries":scoped_entries,"scope_count":scopes.len(),
        "raw_owned_scopes":bound_count,"unbound_scopes":scopes.len()-bound_count,
        "target_gem_effects":target_gem_effects.len(),
        "target_gem_effects_without_codec":without_codec,"target_gem_effects_without_codec_count":without_codec.len(),
        "target_gem_effects_without_map_scope":without_map_scope,"target_gem_effects_without_map_scope_count":without_map_scope.len(),
        "global_records":global,"scope_records":scopes,"absent_target_stat_ids":absent,
        "unextractable_records":unextractable,
        "legacy_source":{"file":"overlay/skill_stat_map.json","bytes":source.bytes.len(),"sha256":sha256_hex(&source.bytes),
            "snapshot_version":policy.source.snapshot_version,"reference_path":policy.source.path,"metadata":policy.source.metadata,
            "status":"fixed community interpretation; not target game-number acquisition or gameplay-law certification"},
        "branch_codec":{"file":"branch-codec.json","bytes":codec.bytes.len(),"sha256":sha256_hex(&codec.bytes),
            "snapshot_version":policy.branch_codec.snapshot_version,"reference_path":policy.branch_codec.path,"metadata":policy.branch_codec.metadata,
            "records":labels.labels.len(),"scope":"all codec keys validated; only map-used scope ownership certified; remaining archival records preserved without new membership claims"},
        "codec_policy":{"file":"codec-policy.json","bytes":pinned_policy.bytes.len(),"sha256":sha256_hex(&pinned_policy.bytes)},
        "target_identity":{"source_identity":input.manifest["source_identity"],"facts_manifest_sha256":sha256_hex(&input.manifest_bytes),
            "scope":"stat presence/absence and stable branch raw ownership only; no mechanic correctness or full runtime applicability"},
        "reference_occurrences":"target_owner.primary and additional are physical refs resolved to stable set IDs; additional array positions are zero-based ordered occurrences, including duplicates; export index comes only from codec_record",
        "compatibility_statement":policy.statement,
        "unconsumed_source":unmapped(input,&tables)?,
        "preservation":"All map and branch codec bytes/meta/order/unknown/unsupported contents copied verbatim; no constructor evaluation, index inference, fallback, normalization, filtering, retargeting or diagnostic clearing",
        "pending":"source remains draft; target rule correctness, minion/tree/config/other prepared assets, complete package and ordinary BD/Web/accuracy/adoption remain separate"
    });
    Ok(Converted {
        overlay: BTreeMap::from([("skill_stat_map.json".into(), source.bytes)]),
        policy_bytes: pinned_policy.bytes,
        branch_bytes: codec.bytes,
        protected_parents: [source.parent, codec.parent, pinned_policy.parent],
        receipt,
    })
}

fn target_gem_effects(
    input: &VerifiedFacts,
    tables: &Tables<'_>,
) -> Result<BTreeSet<String>, String> {
    for (table, field, kind, array, target) in [
        ("GrantedEffects", "IsSupport", "bool", false, None),
        ("BaseItemTypes", "Id", "string", false, None),
        ("BaseItemTypes", "Name", "string", false, None),
        (
            "SkillGems",
            "BaseItemType",
            "foreignrow",
            false,
            Some("BaseItemTypes"),
        ),
        (
            "SkillGems",
            "GemEffects",
            "foreignrow",
            true,
            Some("GemEffects"),
        ),
        (
            "GemEffects",
            "GrantedEffect",
            "foreignrow",
            false,
            Some("GrantedEffects"),
        ),
        (
            "GemEffects",
            "AdditionalGrantedEffects",
            "foreignrow",
            true,
            Some("GrantedEffects"),
        ),
    ] {
        super::convert::column(
            input,
            table,
            &[field],
            &json!({
                "name":field,"type":kind,"array":array,"interval":false,
                "references":target.map(|table| json!({"table":table}))
            }),
        )?;
    }
    let mut non_support = BTreeSet::new();
    for row in 0..tables.len("GrantedEffects") {
        let values = tables.row("GrantedEffects", row)?;
        if !values["IsSupport"]
            .as_bool()
            .ok_or_else(|| format!("GrantedEffects/{row}.IsSupport: boolean required"))?
        {
            non_support.insert(values["Id"].as_str().ok_or("invalid source Id")?);
        }
    }
    let mut variants = Vec::new();
    for row in 0..tables.len("GemEffects") {
        let values = tables.row("GemEffects", row)?;
        let mut references = super::convert::resolve_list(
            tables,
            "GrantedEffects",
            &values["AdditionalGrantedEffects"],
        )
        .map_err(|e| format!("GemEffects/{row}.AdditionalGrantedEffects: {e}"))?;
        if !values["GrantedEffect"].is_null() {
            references.push(
                super::convert::resolve(tables, "GrantedEffects", &values["GrantedEffect"], "Id")
                    .map_err(|e| format!("GemEffects/{row}.GrantedEffect: {e}"))?,
            );
        }
        variants.push(references);
    }
    let mut normal_bases = Vec::new();
    for row in 0..tables.len("BaseItemTypes") {
        let values = tables.row("BaseItemTypes", row)?;
        let id = super::convert::text(&values["Id"])
            .map_err(|e| format!("BaseItemTypes/{row}.Id: {e}"))?;
        let name = super::convert::text(&values["Name"])
            .map_err(|e| format!("BaseItemTypes/{row}.Name: {e}"))?;
        normal_bases.push(!id.is_empty() && !crate::is_placeholder(name));
    }
    #[derive(Deserialize)]
    struct Gem {
        #[serde(rename = "BaseItemType")]
        base: Option<usize>,
        #[serde(rename = "GemEffects")]
        variants: Vec<usize>,
    }
    let mut effects = BTreeSet::new();
    for row in 0..tables.len("SkillGems") {
        let gem: Gem = serde_json::from_value(tables.row("SkillGems", row)?.clone())
            .map_err(|e| format!("SkillGems/{row}: {e}"))?;
        let normal = gem
            .base
            .map(|key| {
                normal_bases
                    .get(key)
                    .copied()
                    .ok_or_else(|| format!("SkillGems/{row}: dangling BaseItemType {key}"))
            })
            .transpose()?
            .unwrap_or(false);
        for key in gem.variants {
            // Excluded gems still require valid physical references.
            let references = variants
                .get(key)
                .ok_or_else(|| format!("SkillGems/{row}: dangling GemEffects {key}"))?;
            if normal {
                effects.extend(
                    references
                        .iter()
                        .filter(|id| non_support.contains(id.as_str()))
                        .cloned(),
                );
            }
        }
    }
    Ok(effects)
}

fn identities(tables: &Tables<'_>, table: &str) -> Result<BTreeMap<String, usize>, String> {
    (0..tables.len(table))
        .map(|row| {
            let id = tables.row(table, row)?["Id"]
                .as_str()
                .ok_or("invalid source Id")?;
            policy::identity(id, &format!("{table}/{row}.Id"))?;
            Ok((id.into(), row))
        })
        .collect()
}

fn stat_records(
    entries: &BTreeMap<String, StatMapEntry>,
    raw: &Value,
    path: &str,
    stats: &BTreeMap<String, usize>,
    absent: &mut BTreeSet<String>,
) -> Result<Vec<Value>, String> {
    entries.iter().map(|(id,entry)|{
        policy::identity(id,"map stat Id")?;
        let row=stats.get(id);
        if row.is_none(){absent.insert(id.clone());}
        Ok(json!({"stat_id":id,"source_pointer":format!("{path}/{}",pointer_token(id)),
            "target_stat":row.map(|row|json!({"table":"Stats","source_row":row,"id":id})),
            "status":if row.is_some(){"present"}else{"policy-absent; retained unchanged, not effectless"},
            "entry_sha256":sha256_hex(&super::reader::json_bytes(&raw[id])?),
            "unextractable":entry.unextractable,
            "unextractable_entry":if entry.unextractable {Some(&raw[id])}else{None}}))
    }).collect()
}

fn pointer_token(value: &str) -> String {
    value.replace('~', "~0").replace('/', "~1")
}

fn unmapped(input: &VerifiedFacts, tables: &Tables<'_>) -> Result<Vec<Value>, String> {
    TABLES.iter().map(|table|{
        let used:&[&str]=match *table {
            "GrantedEffects" => &["Id","IsSupport","StatSet","AdditionalStatSets"],
            "GemEffects" => &["GrantedEffect","AdditionalGrantedEffects"],
            "SkillGems" => &["BaseItemType","GemEffects"],
            "BaseItemTypes" => &["Id","Name"],
            _ => &["Id"],
        };
        let path=format!("tables/{table}.json");
        let columns:Vec<_>=input.documents[&path]["columns"].as_array().ok_or("missing columns")?.iter()
            .filter(|c|c["physical_fields"].as_array().is_some_and(|fields|fields.iter().any(|f|!used.iter().any(|name|f.as_str()==Some(*name))))).collect();
        Ok(json!({"table":table,"payload":path,"columns":columns,"source_row_range":{"start":0,"end_exclusive":tables.len(table)},
            "identity":match *table {
                "GemEffects" => "physical rows; primary/additional granted-effect references of normal gems define the target gem effect universe",
                "SkillGems" => "physical rows; BaseItemType and GemEffects references select normal gems and their effects",
                "BaseItemTypes" => "Id and Name in pinned physical rows; nonempty Id and non-placeholder Name identify normal gems",
                _ => "Id in pinned physical rows; global_records/scope_records give map-used stat/owner references",
            },
            "status":"remaining columns and unused owner references not certified/applied; not effectless"}))
    }).collect()
}
