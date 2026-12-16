//! Project `overlay/stat_set_labels.json` directly from target facts plus thin
//! PoB2 `vendor_set_index` overrides, without reading `compat_seed`.

pub(super) mod policy;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use pobr_data::catalog::{StatSetLabelDef, StatSetLabelsDef};
use serde::Serialize;
use serde_json::{Value, json};

use crate::facts::reader::{self, Tables, VerifiedFacts};
use crate::ordinary_facts::convert::text;
use crate::raw_source::sha256_hex;
use crate::schema_id;

pub(super) const TABLES: [&str; 7] = [
    "GrantedEffects",
    "GrantedEffectStatSets",
    "GrantedEffectLabels",
    "ActiveSkills",
    "GemEffects",
    "SkillGems",
    "BaseItemTypes",
];

const GENERATOR: &str = "pobr-pack stat-set-labels";
const HIDDEN_LABEL_ID: &str = "Hidden";

#[expect(
    dead_code,
    reason = "sidecar provenance retained from adapter converter"
)]
pub(super) struct Converted {
    pub overlay: BTreeMap<String, Vec<u8>>,
    pub policy_bytes: Vec<u8>,
    pub protected_parents: Vec<PathBuf>,
    pub receipt: Value,
}

pub(super) struct Pinned {
    pub bytes: Vec<u8>,
    pub document: Value,
    pub parent: PathBuf,
}

pub(super) fn read_json(path: &Path, name: &str) -> Result<Pinned, String> {
    let path = path.canonicalize().map_err(|e| format!("{name}: {e}"))?;
    let bytes = fs::read(&path).map_err(|e| format!("{name}: {e}"))?;
    let document = reader::strict_json(&bytes).map_err(|e| format!("{name}: {e}"))?;
    Ok(Pinned {
        bytes,
        document,
        parent: path.parent().ok_or("input has no parent")?.into(),
    })
}

pub(super) fn read_pinned(path: &Path, expected: &str, name: &str) -> Result<Pinned, String> {
    policy::hex(expected, 64, name)?;
    let pinned = read_json(path, name)?;
    if sha256_hex(&pinned.bytes) != expected {
        return Err(format!("{name} SHA256 mismatch (checked before parsing)"));
    }
    Ok(pinned)
}

#[derive(Serialize)]
struct SetRef {
    source_row: usize,
    set_id: String,
}

#[derive(Serialize)]
pub(super) struct Owner {
    effect_source_row: usize,
    primary: SetRef,
    additional: Vec<SetRef>,
}

impl Owner {
    pub(super) fn contains(&self, set_id: &str) -> bool {
        self.primary.set_id == set_id || self.additional.iter().any(|s| s.set_id == set_id)
    }
}

pub(super) fn convert(input: &VerifiedFacts, policy_path: &Path) -> Result<Converted, String> {
    let policy_input = read_json(policy_path, "stat-set codec policy")?;
    let policy_sha256 = sha256_hex(&policy_input.bytes);
    let policy: policy::Policy = serde_json::from_value(policy_input.document)
        .map_err(|e| format!("stat-set codec policy: {e}"))?;
    policy.validate()?;

    check_columns(input)?;
    check_label_columns(input)?;
    let tables = Tables::selected(input, &TABLES)?;
    let labels = project_labels(&tables, &policy)?;

    let document = json!({
        "_meta": {
            "schema": schema_id::STAT_SET_LABELS,
            "generator": GENERATOR,
            "facts_manifest_sha256": sha256_hex(&input.manifest_bytes),
            "source_identity": input.manifest["source_identity"],
            "policy_sha256": policy_sha256,
        },
        "labels": labels,
    });
    let _: StatSetLabelsDef = serde_json::from_value(document.clone())
        .map_err(|e| format!("stat_set_labels: output DTO validation failed: {e}"))?;
    let bytes = super::pretty_bytes(&document)?;
    let receipt = json!({
        "label_records": labels.len(),
        "index_override_skills": policy.index_overrides.keys().collect::<Vec<_>>(),
        "empty_labels": labels.iter().filter(|r| r.label.is_empty()).count(),
        "policy_sha256": policy_sha256,
        "facts_manifest_sha256": sha256_hex(&input.manifest_bytes),
        "source_identity": input.manifest["source_identity"],
        "statement": policy.statement,
    });
    Ok(Converted {
        overlay: BTreeMap::from([("stat_set_labels.json".into(), bytes)]),
        policy_bytes: policy_input.bytes,
        protected_parents: vec![policy_input.parent],
        receipt,
    })
}

struct NativeLabel {
    id: String,
    text: String,
}

struct OrderedSet {
    set_id: String,
    native_label: Option<NativeLabel>,
}

fn project_labels(
    tables: &Tables<'_>,
    policy: &policy::Policy,
) -> Result<Vec<StatSetLabelDef>, String> {
    // Map GrantedEffect physical row -> (is_linked_to_gem_effects, gem/support fallback name).
    let mut gem_fallback_names: BTreeMap<usize, String> = BTreeMap::new();
    let mut linked_gem_effects: BTreeSet<usize> = BTreeSet::new();
    for row_idx in 0..tables.len("GemEffects") {
        let row = tables.row("GemEffects", row_idx)?;
        if let Some(ge_idx) = opt_index(&row["GrantedEffect"], "GemEffects.GrantedEffect")? {
            tables.row("GrantedEffects", ge_idx)?;
            linked_gem_effects.insert(ge_idx);
            let support_name = text(&row["SupportName"])?;
            if !support_name.is_empty() {
                gem_fallback_names
                    .entry(ge_idx)
                    .or_insert_with(|| support_name.to_owned());
            }
        }
        for extra in row["AdditionalGrantedEffects"]
            .as_array()
            .ok_or("GemEffects.AdditionalGrantedEffects must be array")?
        {
            let ge_idx = req_index(extra, "GemEffects.AdditionalGrantedEffects[]")?;
            tables.row("GrantedEffects", ge_idx)?;
            linked_gem_effects.insert(ge_idx);
        }
    }
    for row_idx in 0..tables.len("SkillGems") {
        let row = tables.row("SkillGems", row_idx)?;
        let base_idx = req_index(&row["BaseItemType"], "SkillGems.BaseItemType")?;
        let base_name = text(&tables.row("BaseItemTypes", base_idx)?["Name"])?;
        if base_name.is_empty() {
            continue;
        }
        let effects = row["GemEffects"]
            .as_array()
            .ok_or("SkillGems.GemEffects must be array")?;
        for ef_ref in effects {
            let ef_idx = req_index(ef_ref, "SkillGems.GemEffects[]")?;
            let ef_row = tables.row("GemEffects", ef_idx)?;
            if let Some(ge_idx) = opt_index(&ef_row["GrantedEffect"], "GemEffects.GrantedEffect")? {
                gem_fallback_names
                    .entry(ge_idx)
                    .or_insert_with(|| base_name.to_owned());
            }
        }
    }

    let mut unused_overrides: BTreeSet<&str> =
        policy.index_overrides.keys().map(String::as_str).collect();
    let mut labels = Vec::new();

    for effect_row in 0..tables.len("GrantedEffects") {
        let row = tables.row("GrantedEffects", effect_row)?;
        let skill = text(&row["Id"])?;
        let is_support = row["IsSupport"]
            .as_bool()
            .ok_or_else(|| format!("GrantedEffects/{effect_row}: invalid IsSupport bool"))?;
        let active_name = match opt_index(&row["ActiveSkill"], "GrantedEffects.ActiveSkill")? {
            Some(ak_idx) => text(&tables.row("ActiveSkills", ak_idx)?["DisplayedName"])?,
            None => "",
        };
        let owner = read_owner(tables, effect_row)?;

        // Collect unique stat sets in raw [StatSet] ++ AdditionalStatSets order.
        let mut ordered_sets: Vec<OrderedSet> = Vec::new();
        let mut seen_ids = BTreeSet::new();
        for set_ref in std::iter::once(&owner.primary).chain(&owner.additional) {
            if !seen_ids.insert(set_ref.set_id.clone()) {
                continue;
            }
            let set_row = tables.row("GrantedEffectStatSets", set_ref.source_row)?;
            let native_label = match opt_index(&set_row["Label"], "GrantedEffectStatSets.Label")? {
                Some(lbl_idx) => {
                    let lbl_row = tables.row("GrantedEffectLabels", lbl_idx)?;
                    Some(NativeLabel {
                        id: text(&lbl_row["Id"])?.to_owned(),
                        text: text(&lbl_row["Text"])?.to_owned(),
                    })
                }
                None => None,
            };
            ordered_sets.push(OrderedSet {
                set_id: set_ref.set_id.clone(),
                native_label,
            });
        }

        let has_override = policy.index_overrides.contains_key(skill);
        let in_gem_effects = linked_gem_effects.contains(&effect_row);
        if ordered_sets.len() <= 1
            && !is_support
            && !in_gem_effects
            && active_name.is_empty()
            && !has_override
        {
            continue;
        }

        let primary_fallback = if !active_name.is_empty() {
            active_name
        } else {
            gem_fallback_names
                .get(&effect_row)
                .map(String::as_str)
                .unwrap_or("")
        };

        let selected: Vec<(String, String)> = if let Some(override_ids) =
            policy.index_overrides.get(skill)
        {
            unused_overrides.remove(skill);
            let by_id: BTreeMap<&str, (usize, Option<&NativeLabel>)> = ordered_sets
                .iter()
                .enumerate()
                .map(|(pos, set)| (set.set_id.as_str(), (pos, set.native_label.as_ref())))
                .collect();
            let mut chosen = Vec::with_capacity(override_ids.len());
            for wanted in override_ids {
                let Some(&(pos, native_lbl)) = by_id.get(wanted.as_str()) else {
                    return Err(format!(
                        "stat_set_labels: index_overrides[{skill:?}] references unowned set_id {wanted:?}"
                    ));
                };
                let label = resolve_label_text(pos, native_lbl, primary_fallback);
                chosen.push((wanted.clone(), label));
            }
            chosen
        } else {
            ordered_sets
                .iter()
                .enumerate()
                .filter(|(pos, set)| {
                    *pos == 0
                        || set
                            .native_label
                            .as_ref()
                            .is_some_and(|lbl| lbl.id != HIDDEN_LABEL_ID)
                })
                .map(|(pos, set)| {
                    let label =
                        resolve_label_text(pos, set.native_label.as_ref(), primary_fallback);
                    (set.set_id.clone(), label)
                })
                .collect()
        };

        for (idx, (set_id, label)) in selected.into_iter().enumerate() {
            labels.push(StatSetLabelDef {
                skill: skill.to_owned(),
                set_id,
                set_index: u32::try_from(idx + 1).map_err(|_| "stat_set_index overflow")?,
                label,
            });
        }
    }

    if !unused_overrides.is_empty() {
        return Err(format!(
            "stat_set_labels: stale index_overrides for absent GrantedEffects: {:?}",
            unused_overrides
        ));
    }

    labels.sort_by(|a, b| a.skill.cmp(&b.skill).then(a.set_index.cmp(&b.set_index)));
    Ok(labels)
}

fn resolve_label_text(
    pos: usize,
    native_label: Option<&NativeLabel>,
    primary_fallback: &str,
) -> String {
    if let Some(lbl) = native_label {
        return lbl.text.clone();
    }
    if pos == 0 {
        return primary_fallback.to_owned();
    }
    String::new()
}

/// Parse the ordered physical references of one owner; callers choose their used subset.
pub(super) fn read_owner(tables: &Tables<'_>, effect_source_row: usize) -> Result<Owner, String> {
    let row = tables.row("GrantedEffects", effect_source_row)?;
    let primary = resolve(tables, &row["StatSet"])
        .map_err(|e| format!("GrantedEffects/{effect_source_row}.StatSet: {e}"))?;
    let additional = row["AdditionalStatSets"]
        .as_array()
        .ok_or_else(|| {
            format!("GrantedEffects/{effect_source_row}.AdditionalStatSets: array required")
        })?
        .iter()
        .map(|v| resolve(tables, v))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("GrantedEffects/{effect_source_row}.AdditionalStatSets: {e}"))?;
    Ok(Owner {
        effect_source_row,
        primary,
        additional,
    })
}

fn resolve(tables: &Tables<'_>, value: &Value) -> Result<SetRef, String> {
    let source_row = req_index(value, "stat-set physical reference")?;
    let row = tables.row("GrantedEffectStatSets", source_row)?;
    Ok(SetRef {
        source_row,
        set_id: row["Id"].as_str().ok_or("invalid set Id")?.into(),
    })
}

fn req_index(value: &Value, context: &str) -> Result<usize, String> {
    value
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .ok_or_else(|| format!("{context}: required physical reference must be usize"))
}

fn opt_index(value: &Value, context: &str) -> Result<Option<usize>, String> {
    if value.is_null() {
        Ok(None)
    } else {
        req_index(value, context).map(Some)
    }
}

pub(super) fn check_columns(input: &VerifiedFacts) -> Result<(), String> {
    for (table, field, kind, array, target) in [
        ("GrantedEffects", "Id", "string", false, None),
        ("GrantedEffectStatSets", "Id", "string", false, None),
        (
            "GrantedEffects",
            "StatSet",
            "foreignrow",
            false,
            Some("GrantedEffectStatSets"),
        ),
        (
            "GrantedEffects",
            "AdditionalStatSets",
            "foreignrow",
            true,
            Some("GrantedEffectStatSets"),
        ),
    ] {
        super::convert::column(
            input,
            table,
            &[field],
            &json!({
                "name": field, "type": kind, "array": array, "interval": false,
                "references": target.map(|table| json!({"table": table}))
            }),
        )?;
    }
    Ok(())
}

fn check_label_columns(input: &VerifiedFacts) -> Result<(), String> {
    for (table, field, kind, array, target) in [
        ("GrantedEffects", "IsSupport", "bool", false, None),
        (
            "GrantedEffects",
            "ActiveSkill",
            "foreignrow",
            false,
            Some("ActiveSkills"),
        ),
        (
            "GrantedEffectStatSets",
            "Label",
            "foreignrow",
            false,
            Some("GrantedEffectLabels"),
        ),
        ("GrantedEffectLabels", "Id", "string", false, None),
        ("GrantedEffectLabels", "Text", "string", false, None),
        ("ActiveSkills", "DisplayedName", "string", false, None),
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
        ("GemEffects", "SupportName", "string", false, None),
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
        ("BaseItemTypes", "Name", "string", false, None),
    ] {
        super::convert::column(
            input,
            table,
            &[field],
            &json!({
                "name": field, "type": kind, "array": array, "interval": false,
                "references": target.map(|table| json!({"table": table}))
            }),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
                "tables/GrantedEffectLabels.json".into(),
                table_doc(
                    "GrantedEffectLabels",
                    vec![
                        json!({"Id": "Hidden", "Text": "Hidden"}),
                        json!({"Id": "ColdInfused", "Text": "Cold-Infused"}),
                        json!({"Id": "NormalStrikes", "Text": "Normal Strikes"}),
                        json!({"Id": "FinalStrike", "Text": "Final Strike"}),
                        json!({"Id": "Spirits", "Text": "Spirits"}),
                    ],
                ),
            ),
            (
                "tables/ActiveSkills.json".into(),
                table_doc(
                    "ActiveSkills",
                    vec![
                        json!({"DisplayedName": "Ice Nova"}),
                        json!({"DisplayedName": "Primal Strikes"}),
                    ],
                ),
            ),
            (
                "tables/BaseItemTypes.json".into(),
                table_doc("BaseItemTypes", vec![json!({"Name": "Brutality I"})]),
            ),
            (
                "tables/GrantedEffectStatSets.json".into(),
                table_doc(
                    "GrantedEffectStatSets",
                    vec![
                        json!({"Id": "IceNovaPlayer", "Label": null}),
                        json!({"Id": "IceNovaPlayerOnFrostbolt", "Label": 0}),
                        json!({"Id": "IceNovaColdInfusedPlayer", "Label": 1}),
                        json!({"Id": "PrimalStrikesPlayer", "Label": 2}),
                        json!({"Id": "PrimalStrikesSecondPlayer", "Label": 0}),
                        json!({"Id": "PrimalStrikesFinalPlayer", "Label": 3}),
                        json!({"Id": "PrimalStrikesStagWavePlayer", "Label": 4}),
                        json!({"Id": "SupportBrutalityPlayer", "Label": null}),
                        json!({"Id": "MonsterSingleUnnamed", "Label": null}),
                    ],
                ),
            ),
            (
                "tables/GrantedEffects.json".into(),
                table_doc(
                    "GrantedEffects",
                    vec![
                        json!({"Id": "IceNovaPlayer", "IsSupport": false, "ActiveSkill": 0, "StatSet": 0, "AdditionalStatSets": [1, 2]}),
                        json!({"Id": "PrimalStrikesPlayer", "IsSupport": false, "ActiveSkill": 1, "StatSet": 3, "AdditionalStatSets": [4, 5, 6]}),
                        json!({"Id": "SupportBrutalityPlayer", "IsSupport": true, "ActiveSkill": null, "StatSet": 7, "AdditionalStatSets": []}),
                        json!({"Id": "MonsterSingleUnnamed", "IsSupport": false, "ActiveSkill": null, "StatSet": 8, "AdditionalStatSets": []}),
                    ],
                ),
            ),
            (
                "tables/GemEffects.json".into(),
                table_doc(
                    "GemEffects",
                    vec![
                        json!({"GrantedEffect": 2, "AdditionalGrantedEffects": [], "SupportName": "Brutality I"}),
                    ],
                ),
            ),
            (
                "tables/SkillGems.json".into(),
                table_doc(
                    "SkillGems",
                    vec![json!({"BaseItemType": 0, "GemEffects": [0]})],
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

    #[test]
    fn projects_native_labels_skips_hidden_and_applies_thin_index_overrides() {
        let facts = sample_facts();
        let tables = Tables::selected(&facts, &TABLES).unwrap();
        let policy = policy::Policy {
            schema: "pobr-ordinary-stat-set-codec-policy/v2".into(),
            index_overrides: BTreeMap::from([(
                "PrimalStrikesPlayer".into(),
                vec![
                    "PrimalStrikesPlayer".into(),
                    "PrimalStrikesStagWavePlayer".into(),
                    "PrimalStrikesFinalPlayer".into(),
                ],
            )]),
            statement: "test".into(),
        };
        policy.validate().unwrap();
        let labels = project_labels(&tables, &policy).unwrap();

        let by_skill = |skill: &str| -> Vec<(u32, &str, &str)> {
            labels
                .iter()
                .filter(|l| l.skill == skill)
                .map(|l| (l.set_index, l.set_id.as_str(), l.label.as_str()))
                .collect()
        };
        assert_eq!(
            by_skill("IceNovaPlayer"),
            vec![
                (1, "IceNovaPlayer", "Ice Nova"),
                (2, "IceNovaColdInfusedPlayer", "Cold-Infused"),
            ]
        );
        assert_eq!(
            by_skill("PrimalStrikesPlayer"),
            vec![
                (1, "PrimalStrikesPlayer", "Normal Strikes"),
                (2, "PrimalStrikesStagWavePlayer", "Spirits"),
                (3, "PrimalStrikesFinalPlayer", "Final Strike"),
            ]
        );
        assert_eq!(
            by_skill("SupportBrutalityPlayer"),
            vec![(1, "SupportBrutalityPlayer", "Brutality I")]
        );
        assert!(by_skill("MonsterSingleUnnamed").is_empty());
    }

    #[test]
    fn rejects_unknown_or_unowned_index_override() {
        let facts = sample_facts();
        let tables = Tables::selected(&facts, &TABLES).unwrap();
        let policy = policy::Policy {
            schema: "pobr-ordinary-stat-set-codec-policy/v2".into(),
            index_overrides: BTreeMap::from([(
                "IceNovaPlayer".into(),
                vec!["IceNovaPlayer".into(), "NonExistentSet".into()],
            )]),
            statement: "test".into(),
        };
        let err = project_labels(&tables, &policy).unwrap_err();
        assert!(err.contains("unowned set_id"), "unexpected error: {err}");
    }

    #[test]
    fn repo_policy_validates_without_compat_seed() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rules/policies/stat-set-codec.json");
        let pinned = read_json(&path, "repo stat-set codec policy").unwrap();
        let policy: policy::Policy = serde_json::from_value(pinned.document).unwrap();
        policy.validate().unwrap();
        assert_eq!(policy.index_overrides.len(), 3);
        assert!(policy.index_overrides.contains_key("PrimalStrikesPlayer"));
    }
}
