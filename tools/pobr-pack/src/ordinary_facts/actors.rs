//! Shared minion/spectre catalogs projected from verified target facts plus
//! evergreen curated membership policies (no `compat_seed` dependency).

mod policy;
mod prepared;
mod projection;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use pobr_data::catalog::actors::MinionsDef;
use serde_json::{Value, json};

use super::stat_set_codec::read_json;
use crate::facts::reader::{self, Tables, VerifiedFacts};
use crate::raw_source::sha256_hex;
use crate::schema_id;

pub(super) const TABLES: [&str; 5] = [
    "MonsterVarieties",
    "MonsterTypes",
    "MonsterResistances",
    "Tags",
    "GrantedEffects",
];

pub(super) const PREPARED_TABLES: [&str; 6] = [
    "MonsterVarieties",
    "MonsterTypes",
    "MonsterResistances",
    "Tags",
    "GrantedEffects",
    "ItemClasses",
];

const GENERATOR: &str = "pobr-pack actors";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Catalog {
    Minions,
    Spectres,
}

impl Catalog {
    fn name(self) -> &'static str {
        match self {
            Self::Minions => "minions",
            Self::Spectres => "spectres",
        }
    }
    fn file(self) -> &'static str {
        match self {
            Self::Minions => "minions.json",
            Self::Spectres => "spectres.json",
        }
    }
    fn schema(self) -> &'static str {
        match self {
            Self::Minions => schema_id::MINIONS,
            Self::Spectres => schema_id::SPECTRES,
        }
    }
    fn identity_field(self) -> &'static str {
        match self {
            Self::Minions => "monster_variety_id",
            Self::Spectres => "id",
        }
    }
}

#[expect(
    dead_code,
    reason = "domain receipt and sidecar provenance retained from adapter converter"
)]
pub(super) struct Converted {
    pub overlay: BTreeMap<String, Vec<u8>>,
    pub policy_bytes: Vec<u8>,
    pub protected_parents: [PathBuf; 1],
    pub receipt: Value,
}

pub(super) fn validate_policy_doc(doc: Value, catalog: Catalog) -> Result<(), String> {
    let policy: policy::Policy =
        serde_json::from_value(doc).map_err(|e| format!("actor policy: {e}"))?;
    policy.validate(catalog)
}

#[cfg(test)]
pub(crate) fn project_prepared_actor_for_test(
    input: &VerifiedFacts,
    extra: &reader::selected::Input,
    variety_row: usize,
) -> Result<serde_json::Map<String, Value>, String> {
    let tables = Tables::selected(input, &PREPARED_TABLES)?;
    let source = prepared::Source::open(input, &tables, extra)?;
    let policy_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rules/policies/actors-minions.json");
    let pinned = read_json(&policy_path, "actor policy")?;
    let policy: policy::Policy =
        serde_json::from_value(pinned.document).map_err(|e| format!("actor policy: {e}"))?;
    let projected = source.project(&tables, variety_row, &policy.prepared_fields)?;
    Ok(projected.values)
}

pub(super) fn convert_with_prepared(
    input: &VerifiedFacts,
    policy_path: &Path,
    catalog: Catalog,
    extra: &reader::selected::Input,
) -> Result<Converted, String> {
    let pinned_policy = read_json(policy_path, "actor policy")?;
    let policy_sha256 = sha256_hex(&pinned_policy.bytes);
    let policy: policy::Policy =
        serde_json::from_value(pinned_policy.document).map_err(|e| format!("actor policy: {e}"))?;
    policy.validate(catalog)?;
    let owned_fields = policy.owned_fields();

    let tables = Tables::selected(input, &PREPARED_TABLES)?;
    projection::check_columns(input)?;
    let prepared_source = prepared::Source::open(input, &tables, extra)?;
    let identities: BTreeMap<_, _> = TABLES
        .iter()
        .map(|&table| Ok((table, projection::identities(&tables, table)?)))
        .collect::<Result<_, String>>()?;

    let mut kept_entries = Vec::with_capacity(policy.entries.len());
    let mut ids = BTreeSet::new();
    let mut aliases: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut records = Vec::with_capacity(policy.entries.len());
    let mut projected_fields = 0;
    let mut target_skill_occurrences = 0;

    for (policy_row, entry) in policy.entries.iter().enumerate() {
        if !ids.insert(entry.id.clone()) {
            return Err(format!("duplicate catalog Id {}", entry.id));
        }
        let variety_id = entry.variety_id(catalog)?;
        let &variety_row = identities["MonsterVarieties"]
            .get(variety_id)
            .ok_or_else(|| format!("catalog {}: missing target variety {variety_id}", entry.id))?;

        let mut projected = projection::project(&tables, variety_row)
            .map_err(|e| format!("catalog {} / MonsterVarieties/{variety_row}: {e}", entry.id))?;
        let prepared = prepared_source.project(&tables, variety_row, &policy.prepared_fields)?;
        projected.values.extend(prepared.values);
        projected.receipt["prepared_fields"] = prepared.receipt;

        let (skill_ids, occurrences) = projection::skills(&tables, variety_row)?;
        projected
            .values
            .insert("skill_list".into(), json!(skill_ids));
        projected.receipt["target_skill_references"] =
            tables.row("MonsterVarieties", variety_row)?["GrantedEffects"].clone();
        target_skill_occurrences += occurrences.len();

        let mut object = serde_json::Map::new();
        object.insert("id".into(), json!(entry.id));
        if catalog == Catalog::Minions {
            object.insert("monster_variety_id".into(), json!(variety_id));
        }
        object.insert("accuracy".into(), json!(entry.accuracy));
        if let Some(limit) = &entry.limit {
            object.insert("limit".into(), json!(limit));
        }
        if !entry.extra_flags.is_empty() {
            object.insert("extra_flags".into(), json!(entry.extra_flags));
        }
        if !entry.spawn_location.is_empty() {
            object.insert("spawn_location".into(), json!(entry.spawn_location));
        }
        if !entry.mod_list.is_empty() {
            let defs: Vec<_> = entry
                .mod_list
                .iter()
                .map(policy::CuratedMinionMod::to_def)
                .collect();
            object.insert(
                "mod_list".into(),
                serde_json::to_value(&defs)
                    .map_err(|e| format!("catalog {} mod_list: {e}", entry.id))?,
            );
        }

        let field_records: Vec<_> = owned_fields
            .iter()
            .map(|&field| {
                let value = projected.values.get(field);
                json!({
                    "field": field,
                    "present": value.is_some(),
                    "output": value,
                    "omission": if value.is_none() {
                        Some("source absent, zero optional scaling or declared non-weapon class")
                    } else {
                        None
                    },
                })
            })
            .collect();
        projected_fields += projected.values.len();
        object.extend(projected.values);

        let output = Value::Object(object);
        aliases
            .entry(variety_id.into())
            .or_default()
            .push(json!({"policy_row": policy_row, "id": entry.id}));
        records.push(json!({
            "policy_row": policy_row,
            "id": entry.id,
            "variety_id": variety_id,
            "alias": entry.id != variety_id,
            "projection": projected.receipt,
            "owned_fields": field_records,
            "skill_occurrences": occurrences,
            "output_entry_sha256": sha256_hex(&reader::json_bytes(&output)?),
        }));
        kept_entries.push(output);
    }

    kept_entries.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));

    let document = json!({
        "_meta": {
            "schema": catalog.schema(),
            "generator": GENERATOR,
            "facts_manifest_sha256": sha256_hex(&input.manifest_bytes),
            "source_identity": input.manifest["source_identity"],
            "policy_sha256": policy_sha256,
            "projection_schema": policy.projection_schema,
        },
        "minions": kept_entries,
    });
    let _: MinionsDef = serde_json::from_value(document.clone())
        .map_err(|e| format!("converted actor catalog: {e}"))?;

    let mut mapping = projection::mapping();
    mapping["skill_list"] =
        json!("MonsterVarieties.GrantedEffects -> ordered GrantedEffects.Id including duplicates");
    mapping["monster_category"] = json!(
        "MonsterVarieties.MonsterCategory -> MonsterCategories.Tag -> Tags.Id via policy vocabulary"
    );
    mapping["weapon_type1/weapon_type2"] =
        json!("MainHand_ItemClass/OffHand_ItemClass -> ItemClasses.Id via policy vocabulary");
    mapping["base_damage_ignores_attack_speed"] =
        json!("MonsterTypes.BaseDamageIgnoresAttackSpeed/Flag0 at physical column 8");

    let receipt = json!({
        "catalog": catalog.name(),
        "entries": records.len(),
        "projected_field_occurrences": projected_fields,
        "target_skill_occurrences": target_skill_occurrences,
        "source_records": records,
        "variety_aliases": aliases,
        "policy_sha256": policy_sha256,
        "facts_manifest_sha256": sha256_hex(&input.manifest_bytes),
        "source_identity": input.manifest["source_identity"],
        "projection_schema": policy.projection_schema,
        "mapping": mapping,
        "statement": policy.statement,
        "unconsumed_source": projection::unmapped(input, &tables, true, true)?,
    });

    Ok(Converted {
        overlay: BTreeMap::from([(catalog.file().into(), super::pretty_bytes(&document)?)]),
        policy_bytes: pinned_policy.bytes,
        protected_parents: [pinned_policy.parent],
        receipt,
    })
}
