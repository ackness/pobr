//! Target gem links paired with evergreen display-order and shared-primary owner precedence
//! (`overlay/gem_effects.json`, schema `gem_effects/v1`, no `compat_seed` dependency).

mod policy;

use crate::schema_id;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use pobr_data::catalog::GemEffectDef;
use serde::Serialize;
use serde_json::{Value, json};

use super::coverage::{Action, Coverage, Issue};
use crate::facts::reader::{Tables, VerifiedFacts};
use crate::raw_source::sha256_hex;

pub(super) const TABLES: [&str; 5] = [
    "BaseItemTypes",
    "SkillGems",
    "GemEffects",
    "GrantedEffects",
    "GrantedEffectStatSets",
];
const OWN_GEM_FIELDS: [&str; 7] = [
    "GemType",
    "GemColour",
    "MinLevelReq",
    "StrengthRequirementPercent",
    "DexterityRequirementPercent",
    "IntelligenceRequirementPercent",
    "ItemExperienceType",
];

#[expect(dead_code, reason = "domain receipt retained from adapter converter")]
pub(super) struct Converted {
    pub overlay: BTreeMap<String, Vec<u8>>,
    pub policy_bytes: Vec<u8>,
    pub receipt: Value,
}

#[derive(Serialize)]
struct Reference {
    source_row: usize,
    id: String,
}

struct Variant {
    primary: Option<Reference>,
    additional: Vec<Reference>,
}

struct Target {
    gems: BTreeMap<String, GemEffectDef>,
    sources: BTreeMap<String, Value>,
    exclusions: Vec<Value>,
}

pub(super) fn validate_policy_doc(doc: Value) -> Result<(), String> {
    let policy: policy::Policy =
        serde_json::from_value(doc).map_err(|e| format!("gem-effects policy: {e}"))?;
    policy.validate()
}

pub(super) fn convert(
    input: &VerifiedFacts,
    policy_path: &Path,
    coverage: &mut Coverage,
) -> Result<Converted, String> {
    let policy_input = super::stat_set_codec::read_json(policy_path, "gem-effects policy")?;
    let policy: policy::Policy = serde_json::from_value(policy_input.document)
        .map_err(|e| format!("gem-effects policy: {e}"))?;
    policy.validate()?;
    let tables = gem_tables(input, &TABLES)?;
    check_columns(input)?;
    let target = target(input, &tables, coverage)?;
    let (gems, collisions) = finalize_gems(target.gems, &policy)?;
    let records: Vec<_> = gems
        .iter()
        .enumerate()
        .map(|(output_row, gem)| {
            json!({
                "output_row":output_row,"gem_id":gem.gem_id,"source":target.sources[&gem.gem_id],
            })
        })
        .collect();
    let policy_sha256 = sha256_hex(&policy_input.bytes);
    let overlay = json!({
        "_meta":{
            "schema":schema_id::GEM_EFFECTS,
            "generator":"pobr-pack ordinary-facts gem-effects",
            "game_patch":input.manifest["source_identity"]["game_patch"],
            "source_identity":input.manifest["source_identity"],
            "facts_manifest_sha256":sha256_hex(&input.manifest_bytes),
            "relationships":"target physical facts; ordered references preserved",
            "policy_sha256":policy_sha256,
            "owner_precedence":policy.owner_precedence
        },"gems":gems
    });
    let receipt = json!({
        "gems":gems.len(),
        "policy":{"bytes":policy_input.bytes.len(),"sha256":policy_sha256},
        "source_records":records,"filtered_placeholders":target.exclusions,
        "owner_precedence":policy.owner_precedence,"shared_primary_owners":collisions,
        "mapping":{
            "gem_id":"SkillGems.BaseItemType -> BaseItemTypes.Id; same is_placeholder(Name) and nullable no-base exclusion",
            "variant_id":"single SkillGems.GemEffects -> GemEffects.Id",
            "granted_effect_id":"GemEffects.GrantedEffect -> GrantedEffects.Id",
            "additional_granted_effect_ids":"GemEffects.AdditionalGrantedEffects -> ordered GrantedEffects.Id occurrences",
            "additional_stat_set_ids":"primary GrantedEffects.AdditionalStatSets -> ordered GrantedEffectStatSets.Id occurrences",
            "granted_effect_display_order":"evergreen policy overrides plus *AmmoPlayer [1, 0] rule; empty keeps consumer fallback"
        },
        "reference_occurrences":"positions below are zero-based positions within their named physical reference array; source_row is the validated _row, never an Id or _index value",
        "unconsumed_source":unmapped(input, &tables)?,
        "statement":policy.statement,
    });
    Ok(Converted {
        overlay: BTreeMap::from([("gem_effects.json".into(), super::pretty_bytes(&overlay)?)]),
        policy_bytes: policy_input.bytes,
        receipt,
    })
}

fn finalize_gems(
    mut target_gems: BTreeMap<String, GemEffectDef>,
    policy: &policy::Policy,
) -> Result<(Vec<GemEffectDef>, Vec<Value>), String> {
    for (gem_id, order) in &policy.display_orders {
        let gem = target_gems.get_mut(gem_id).ok_or_else(|| {
            format!("gem-effects policy display_orders references absent gem {gem_id:?}")
        })?;
        for &position in order {
            if position > gem.additional_granted_effect_ids.len() {
                return Err(format!(
                    "gem-effects policy display_orders {gem_id:?}: out-of-range position {position} (effect count {})",
                    1 + gem.additional_granted_effect_ids.len()
                ));
            }
        }
        gem.granted_effect_display_order.clone_from(order);
    }
    // Crossbow ammunition gems list their ammo-loading skill first and firing skill second;
    // place the firing shot first so new or renamed 1.0 crossbow gems select the firing skill.
    for gem in target_gems.values_mut() {
        if gem.granted_effect_display_order.is_empty()
            && gem.granted_effect_id.ends_with("AmmoPlayer")
            && gem.additional_granted_effect_ids.len() == 1
        {
            gem.granted_effect_display_order = vec![1, 0];
        }
    }

    // This ordering preserves BuildData's existing base-first + overlay-last-wins
    // selection while retaining every gem for GameData's by-gem lookup.
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (gem_id, gem) in &target_gems {
        groups
            .entry(gem.granted_effect_id.clone())
            .or_default()
            .push(gem_id.clone());
    }
    for (primary, owner) in &policy.preferred_primary_owners {
        let members = groups.get(primary).ok_or_else(|| {
            format!(
                "gem-effects policy preferred_primary_owners references absent primary {primary:?}"
            )
        })?;
        if members.len() < 2 {
            return Err(format!(
                "gem-effects policy preferred_primary_owners {primary:?} has no collision ({members:?})"
            ));
        }
        if !members.contains(owner) {
            return Err(format!(
                "gem-effects policy preferred_primary_owners {primary:?} owner {owner:?} not in {members:?}"
            ));
        }
    }

    let mut preferred = BTreeMap::new();
    let mut collisions = Vec::new();
    for (primary, members) in &groups {
        let declared = policy.preferred_primary_owners.get(primary);
        let owner = declared.unwrap_or(&members[0]);
        preferred.insert(primary.clone(), owner.clone());
        if members.len() > 1 {
            collisions.push(json!({
                "primary":primary,"members":members,"preferred":owner,
                "reason":if declared.is_some() {"policy preferred owner"} else {"first gem_id in existing base sort"}
            }));
        }
    }
    let mut gems: Vec<_> = target_gems.into_values().collect();
    gems.sort_by(|a, b| {
        let a_preferred = preferred[&a.granted_effect_id] == a.gem_id;
        let b_preferred = preferred[&b.granted_effect_id] == b.gem_id;
        (a_preferred, &a.gem_id).cmp(&(b_preferred, &b.gem_id))
    });
    Ok((gems, collisions))
}

pub(super) fn gem_issue(
    kind: &'static str,
    id: &str,
    placeholder: bool,
    message: impl Into<String>,
    fields: &Value,
) -> Issue {
    Issue::new(
        kind,
        id,
        if placeholder {
            Action::Listed
        } else {
            Action::Quarantined
        },
        message,
    )
    .observed("fields", fields.clone())
}

pub(super) fn gem_tables<'a>(
    input: &'a VerifiedFacts,
    selected: &[&'static str],
) -> Result<Tables<'a>, String> {
    if selected.contains(&"SkillGems") {
        let fields = &input.documents["tables/SkillGems.json"]["physical_fields"];
        // Older projections contain only base/link fields. Check own fields when carried.
        for field in OWN_GEM_FIELDS {
            if !fields
                .as_array()
                .is_some_and(|fields| fields.contains(&json!(field)))
            {
                continue;
            }
            if field == "GemType" {
                super::convert::check_gem_type_column(input)?;
                continue;
            }
            let reference = field == "ItemExperienceType";
            super::convert::column(
                input,
                "SkillGems",
                &[field],
                &json!({
                    "name":field,"type":if reference {"foreignrow"} else {"i32"},
                    "array":false,"interval":false,
                    "references":if reference {json!({"table":"ItemExperienceTypes"})} else {Value::Null}
                }),
            )?;
        }
    }
    Tables::selected(input, selected)
}

pub(super) fn isolate_own_fields(
    input: &VerifiedFacts,
    row: usize,
    id: &str,
    placeholder: bool,
    fields: &Value,
    coverage: &mut Coverage,
) -> Result<bool, String> {
    let mut isolated = false;
    for field in OWN_GEM_FIELDS {
        let Some(value) = fields.get(field) else {
            continue;
        };
        let error = if field == "ItemExperienceType" {
            if let Some(key) = gem_key(value) {
                // A parseable key to a missing row is integrity, never isolation.
                u32::try_from(key)
                    .map_err(|_| format!("SkillGems/{row}.{field}: reference exceeds u32"))?;
                // The pinned envelope carries the reference table's row count;
                // these domains do not open or publish its unconsumed payload.
                let total = input.manifest["summary"]["item_experience_types"]
                    .as_u64()
                    .ok_or("missing item_experience_types summary")?;
                if key as u64 >= total {
                    return Err(format!(
                        "SkillGems/{row}.{field}: unresolved physical row ItemExperienceTypes/{key}"
                    ));
                }
                continue;
            }
            format!("invalid physical reference: {value}")
        } else {
            match value.as_i64().and_then(|number| i32::try_from(number).ok()) {
                Some(number) if number >= 0 => continue,
                Some(_) => "negative value for unsigned ordinary field".into(),
                None => "expected signed i32".into(),
            }
        };
        coverage.decide(
            gem_issue(
                "gem-invalid-field",
                id,
                placeholder,
                format!("SkillGems/{row}.{field}: {error}"),
                fields,
            )
            .observed("field", field)
            .observed("value", value.clone()),
        )?;
        isolated = true;
    }
    Ok(isolated)
}

fn target(
    input: &VerifiedFacts,
    tables: &Tables<'_>,
    coverage: &mut Coverage,
) -> Result<Target, String> {
    // Validate every consumed field/reference, including unused variants and excluded gems.
    for row in 0..tables.len("BaseItemTypes") {
        tables.row("BaseItemTypes", row)?["Name"]
            .as_str()
            .ok_or_else(|| format!("BaseItemTypes/{row}.Name: string required"))?;
    }
    let mut sets = Vec::new();
    for row in 0..tables.len("GrantedEffects") {
        sets.push(refs(
            tables,
            "GrantedEffects",
            row,
            "AdditionalStatSets",
            "GrantedEffectStatSets",
        )?);
    }
    let mut variants = Vec::new();
    for row in 0..tables.len("GemEffects") {
        let values = tables.row("GemEffects", row)?;
        let primary = if values["GrantedEffect"].is_null() {
            None
        } else {
            Some(
                resolve(tables, "GrantedEffects", &values["GrantedEffect"])
                    .map_err(|e| format!("GemEffects/{row}.GrantedEffect: {e}"))?,
            )
        };
        variants.push(Variant {
            primary,
            additional: refs(
                tables,
                "GemEffects",
                row,
                "AdditionalGrantedEffects",
                "GrantedEffects",
            )?,
        });
    }
    let mut result = Target {
        gems: BTreeMap::new(),
        sources: BTreeMap::new(),
        exclusions: Vec::new(),
    };
    let mut base_keys = BTreeSet::new();
    for row in 0..tables.len("SkillGems") {
        let values = tables.row("SkillGems", row)?;
        let references = refs(tables, "SkillGems", row, "GemEffects", "GemEffects");
        // Defer base errors until after the original relationship checks.
        let base = if values["BaseItemType"].is_null() {
            Ok(None)
        } else {
            resolve(tables, "BaseItemTypes", &values["BaseItemType"])
                .map(Some)
                .map_err(|e| format!("SkillGems/{row}.BaseItemType: {e}"))
        };
        let identity = base.as_ref().ok().and_then(Option::as_ref);
        let name = identity
            .and_then(|base| tables.row("BaseItemTypes", base.source_row).ok()?["Name"].as_str());
        let placeholder = name.is_none_or(crate::is_placeholder);
        let id = identity.map_or("null BaseItemType", |base| base.id.as_str());
        let invalid_fields = invalid_gem_links(&values["GemEffects"]);
        let gem_variants = match references {
            Err(message) if invalid_fields => {
                if base.is_err() {
                    return Err(message);
                }
                // An earlier dangling link stays fatal even if a later element is malformed.
                for key in values["GemEffects"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(gem_key)
                    .take_while(Option::is_some)
                    .flatten()
                {
                    tables.row("GemEffects", key).map_err(|_| message.clone())?;
                }
                coverage.decide(gem_issue(
                    "gem-invalid-field",
                    id,
                    placeholder,
                    message,
                    values,
                ))?;
                // A malformed value must not hide a separate dangling reference.
                for key in valid_gem_links(&values["GemEffects"]) {
                    tables.row("GemEffects", key)?;
                    if !placeholder {
                        required_primary(row, variants[key].primary.as_ref())?;
                    }
                }
                Vec::new()
            }
            references => references?,
        };
        if gem_variants.len() > 1 {
            coverage.decide(gem_issue(
                "gem-effects-count",
                id,
                placeholder,
                format!("SkillGems/{row}: multiple GemEffects; the gem definition holds one"),
                values,
            ))?;
        }
        let base = base?;
        if let Some(base) = &base
            && !base_keys.insert(base.source_row)
        {
            return Err(format!(
                "SkillGems/{row}: duplicate base gem identity {}",
                base.id
            ));
        }
        let isolated_fields = isolate_own_fields(
            input,
            row,
            base.as_ref()
                .map_or("null BaseItemType", |base| base.id.as_str()),
            placeholder,
            values,
            coverage,
        )?;
        if !placeholder && (gem_variants.len() > 1 || isolated_fields) {
            for variant in &gem_variants {
                required_primary(row, variants[variant.source_row].primary.as_ref())?;
            }
        }
        if invalid_fields || gem_variants.len() > 1 || isolated_fields {
            continue;
        }
        if placeholder && gem_variants.is_empty() {
            coverage.note(gem_issue(
                "gem-effects-count",
                base.as_ref()
                    .map_or("null BaseItemType", |base| base.id.as_str()),
                true,
                format!("SkillGems/{row}: placeholder has no GemEffects reference"),
                values,
            ));
        }
        let Some(base) = base else {
            result.exclusions.push(json!({"skill_gem_source_row":row,"reason":"null BaseItemType dev placeholder","gem_effects":occurrences(&gem_variants)}));
            continue;
        };
        if placeholder {
            result.exclusions.push(json!({"skill_gem_source_row":row,"base":base,"name":name,"reason":"existing is_placeholder(Name)","gem_effects":occurrences(&gem_variants)}));
            continue;
        }
        let Some(variant) = gem_variants.first() else {
            coverage.decide(gem_issue(
                "gem-effects-count",
                &base.id,
                false,
                format!("SkillGems/{row}: normal gem requires one GemEffects reference"),
                values,
            ))?;
            continue;
        };
        let link = &variants[variant.source_row];
        let primary = required_primary(row, link.primary.as_ref())?;
        let additional_sets = &sets[primary.source_row];
        result.sources.insert(
            base.id.clone(),
            json!({
                "skill_gem_source_row":row,"base":base,
                "gem_effects":[{"position":0,"target":variant}],"primary":primary,
                "additional_granted_effects":occurrences(&link.additional),
                "additional_stat_sets":occurrences(additional_sets)
            }),
        );
        result.gems.insert(
            base.id.clone(),
            GemEffectDef {
                gem_id: base.id,
                variant_id: variant.id.clone(),
                granted_effect_id: primary.id.clone(),
                additional_granted_effect_ids: link
                    .additional
                    .iter()
                    .map(|r| r.id.clone())
                    .collect(),
                additional_stat_set_ids: additional_sets.iter().map(|r| r.id.clone()).collect(),
                granted_effect_display_order: Vec::new(),
            },
        );
    }
    Ok(result)
}

fn gem_key(value: &Value) -> Option<usize> {
    value.as_u64().and_then(|key| usize::try_from(key).ok())
}

pub(super) fn valid_gem_links(value: &Value) -> impl Iterator<Item = usize> + '_ {
    value.as_array().into_iter().flatten().filter_map(gem_key)
}

pub(super) fn required_primary<T>(row: usize, primary: Option<T>) -> Result<T, String> {
    primary.ok_or_else(|| format!("SkillGems/{row}: normal gem requires primary GrantedEffect"))
}

pub(super) fn invalid_gem_links(value: &Value) -> bool {
    value
        .as_array()
        .is_none_or(|values| valid_gem_links(value).count() != values.len())
}

fn resolve(tables: &Tables<'_>, table: &str, value: &Value) -> Result<Reference, String> {
    let source_row = value
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .ok_or("physical reference must be usize (not null, negative or fractional)")?;
    let id = tables.row(table, source_row)?["Id"]
        .as_str()
        .ok_or("invalid stable Id")?;
    Ok(Reference {
        source_row,
        id: id.into(),
    })
}

fn refs(
    tables: &Tables<'_>,
    owner: &str,
    row: usize,
    field: &str,
    target: &str,
) -> Result<Vec<Reference>, String> {
    tables.row(owner, row)?[field]
        .as_array()
        .ok_or_else(|| format!("{owner}/{row}.{field}: array required"))?
        .iter()
        .enumerate()
        .map(|(position, v)| {
            resolve(tables, target, v)
                .map_err(|e| format!("{owner}/{row}.{field}[{position}]: {e}"))
        })
        .collect()
}

fn occurrences(references: &[Reference]) -> Vec<Value> {
    references
        .iter()
        .enumerate()
        .map(|(position, target)| json!({"position":position,"target":target}))
        .collect()
}

fn used(table: &str) -> &'static [&'static str] {
    match table {
        "BaseItemTypes" => &["Id", "Name"],
        "SkillGems" => &["BaseItemType", "GemEffects"],
        "GemEffects" => &["Id", "GrantedEffect", "AdditionalGrantedEffects"],
        "GrantedEffects" => &["Id", "AdditionalStatSets"],
        _ => &["Id"],
    }
}

fn check_columns(input: &VerifiedFacts) -> Result<(), String> {
    for table in TABLES {
        for &field in used(table) {
            let (kind, array, target) = match field {
                "BaseItemType" => ("foreignrow", false, Some("BaseItemTypes")),
                "GemEffects" => ("foreignrow", true, Some("GemEffects")),
                "GrantedEffect" => ("foreignrow", false, Some("GrantedEffects")),
                "AdditionalGrantedEffects" => ("foreignrow", true, Some("GrantedEffects")),
                "AdditionalStatSets" => ("foreignrow", true, Some("GrantedEffectStatSets")),
                _ => ("string", false, None),
            };
            super::convert::column(
                input,
                table,
                &[field],
                &json!({
                    "name":field,"type":kind,"array":array,"interval":false,
                    "references":target.map(|table|json!({"table":table}))
                }),
            )?;
        }
    }
    Ok(())
}

fn unmapped(input: &VerifiedFacts, tables: &Tables<'_>) -> Result<Vec<Value>, String> {
    let mut result = Vec::new();
    for table in TABLES {
        let doc = &input.documents[&format!("tables/{table}.json")];
        let columns: Vec<_> = doc["columns"]
            .as_array()
            .ok_or("missing columns")?
            .iter()
            .filter(|c| {
                c["physical_fields"].as_array().is_some_and(|fields| {
                    fields
                        .iter()
                        .any(|f| !used(table).iter().any(|name| f.as_str() == Some(*name)))
                })
            })
            .collect();
        result.push(json!({
            "table":table,"payload":format!("tables/{table}.json"),"columns":columns,
            "source_row_range":{"start":0,"end_exclusive":tables.len(table)},
            "identity":"Id in each pinned physical row; SkillGems identifies its BaseItemType; source_records/exclusions locate consumed output links",
            "status":"remaining fields not consumed by this link domain; no inference that unapplied mechanics are effectless"
        }));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn gem(id: &str, primary: &str, extra: &[&str]) -> GemEffectDef {
        GemEffectDef {
            gem_id: id.into(),
            variant_id: format!("variant_{id}"),
            granted_effect_id: primary.into(),
            additional_granted_effect_ids: extra.iter().map(|s| (*s).into()).collect(),
            additional_stat_set_ids: Vec::new(),
            granted_effect_display_order: Vec::new(),
        }
    }

    #[test]
    fn repo_policy_validates_without_compat_seed() {
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../rules/policies/gem-effects.json");
        let input = super::super::stat_set_codec::read_json(&path, "gem-effects policy").unwrap();
        let policy: policy::Policy = serde_json::from_value(input.document).unwrap();
        policy.validate().unwrap();
        assert_eq!(policy.display_orders.len(), 7);
        assert_eq!(policy.preferred_primary_owners.len(), 1);
    }

    #[test]
    fn applies_display_orders_ammo_rule_and_preferred_primary_owners() {
        let base_gems = BTreeMap::from([
            (
                "GemAmmo".into(),
                gem("GemAmmo", "BoltAmmoPlayer", &["BoltPlayer"]),
            ),
            (
                "GemBanner".into(),
                gem("GemBanner", "BannerReservePlayer", &["BannerPlayer"]),
            ),
            (
                "GemUnleashA".into(),
                gem("GemUnleashA", "UnleashPlayer", &[]),
            ),
            (
                "gemUnleashB".into(),
                gem("gemUnleashB", "UnleashPlayer", &[]),
            ),
        ]);
        let policy = policy::Policy {
            schema: policy::POLICY_SCHEMA.into(),
            owner_precedence: policy::OWNER_PRECEDENCE.into(),
            statement: "test".into(),
            display_orders: BTreeMap::from([("GemBanner".into(), vec![1, 0])]),
            preferred_primary_owners: BTreeMap::from([(
                "UnleashPlayer".into(),
                "gemUnleashB".into(),
            )]),
        };
        policy.validate().unwrap();

        let (gems, collisions) = finalize_gems(base_gems.clone(), &policy).unwrap();
        assert_eq!(collisions.len(), 1);
        let by_id: BTreeMap<&str, &GemEffectDef> =
            gems.iter().map(|g| (g.gem_id.as_str(), g)).collect();
        assert_eq!(by_id["GemAmmo"].granted_effect_display_order, vec![1, 0]);
        assert_eq!(by_id["GemBanner"].granted_effect_display_order, vec![1, 0]);
        // Non-preferred Unleash gem must serialize before preferred owner so overlay last-wins picks gemUnleashB.
        let pos_a = gems.iter().position(|g| g.gem_id == "GemUnleashA").unwrap();
        let pos_b = gems.iter().position(|g| g.gem_id == "gemUnleashB").unwrap();
        assert!(pos_a < pos_b, "expected GemUnleashA before gemUnleashB");

        let mut bad_order = policy::Policy {
            schema: policy::POLICY_SCHEMA.into(),
            owner_precedence: policy::OWNER_PRECEDENCE.into(),
            statement: "test".into(),
            display_orders: BTreeMap::from([("GemBanner".into(), vec![2])]),
            preferred_primary_owners: BTreeMap::new(),
        };
        assert!(
            finalize_gems(base_gems.clone(), &bad_order)
                .unwrap_err()
                .contains("out-of-range position")
        );

        bad_order.display_orders.clear();
        bad_order
            .preferred_primary_owners
            .insert("BoltAmmoPlayer".into(), "GemAmmo".into());
        assert!(
            finalize_gems(base_gems, &bad_order)
                .unwrap_err()
                .contains("has no collision")
        );
    }
}
