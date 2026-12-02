//! English gem descriptions (`overlay/gem_descriptions.json`, schema `repoe-gem-descriptions/v1`).
//!
//! Direct port of `RePoE/release/gem_descriptions.py`: extracts `GemEffects.SupportText`
//! and `ActiveSkills.Description` for every gem reachable via `overlay/gem_effects.json`
//! and `base/granted_effects.json`, validating `[A]` / `[A|B]` display markup.

use std::collections::BTreeMap;

use regex::Regex;
use serde_json::{Map, Value, json};

use crate::facts::reader::VerifiedFacts;
use crate::facts::trust::{require, strict_json};
use crate::ordinary_facts::pretty_bytes;
use crate::raw_source::sha256_hex;

const SCHEMA: &str = "repoe-gem-descriptions/v1";
const GENERATOR: &str = "RePoE.release.gem_descriptions";
const SUPPORT: &str = "GemEffects.SupportText";
const ACTIVE: &str = "ActiveSkills.Description";

pub(crate) fn project(
    facts: &mut VerifiedFacts,
    gem_effects_bytes: &[u8],
    granted_effects_bytes: &[u8],
) -> Result<Vec<u8>, String> {
    facts.ensure_file("gems.json")?;
    facts.ensure_tables(&["ActiveSkills"])?;

    let gems = &facts.documents["gems.json"];
    let active_skills = &facts.documents["tables/ActiveSkills.json"];
    let gem_effects = strict_json(gem_effects_bytes)?;
    let granted_effects = strict_json(granted_effects_bytes)?;

    let markup = Regex::new(r"^(?:[^\[\]|<>{}]|\[[^\[\]|<>{}]+(?:\|[^\[\]|<>{}]+)?\])*$")
        .map_err(|e| e.to_string())?;

    let mut effects: BTreeMap<&str, &Value> = BTreeMap::new();
    for effect in gems["effects"]
        .as_array()
        .ok_or("gems.json: effects must be an array")?
    {
        let key = effect["gem_effect"]["id"]
            .as_str()
            .ok_or("gems.json: missing gem_effect.id")?;
        require(
            effects.insert(key, effect).is_none(),
            &format!("GemEffects: duplicate Id {key}"),
        )?;
    }

    require(
        active_skills["table"] == "ActiveSkills",
        "Not the ActiveSkills table",
    )?;
    let mut skills: BTreeMap<&str, &Value> = BTreeMap::new();
    for row in active_skills["rows"]
        .as_array()
        .ok_or("ActiveSkills: rows must be an array")?
    {
        let values = &row["values"];
        let id = values["Id"]
            .as_str()
            .ok_or("ActiveSkills: missing Id string")?;
        require(
            skills.insert(id, values).is_none(),
            &format!("ActiveSkills: duplicate Id {id}"),
        )?;
    }

    let mut granted: BTreeMap<&str, &Value> = BTreeMap::new();
    for entry in granted_effects
        .as_array()
        .ok_or("granted_effects.json must be an array")?
    {
        let id = entry["id"].as_str().ok_or("granted_effects: missing id")?;
        require(
            granted.insert(id, entry).is_none(),
            &format!("granted_effects: duplicate id {id}"),
        )?;
    }

    let mut support: BTreeMap<String, String> = BTreeMap::new();
    let mut active: BTreeMap<String, String> = BTreeMap::new();
    for gem in gem_effects["gems"]
        .as_array()
        .ok_or("gem_effects.json: gems must be an array")?
    {
        let variant = gem["variant_id"]
            .as_str()
            .ok_or("gem_effects: missing variant_id")?;
        let effect = effects
            .get(variant)
            .ok_or_else(|| format!("gem_effects: variant {variant} is not a GemEffects row"))?;
        let text = checked_text(
            &effect["support_text"],
            &markup,
            &format!("{SUPPORT} {variant}"),
        )?;
        if !text.trim().is_empty() {
            support.insert(variant.to_owned(), text.to_owned());
        }

        let effect_id = gem["granted_effect_id"]
            .as_str()
            .ok_or("gem_effects: missing granted_effect_id")?;
        let granted_row = granted.get(effect_id).ok_or_else(|| {
            format!("gem_effects: granted effect {effect_id} is not in granted_effects")
        })?;
        let Some(skill) = granted_row.get("active_skill").and_then(Value::as_str) else {
            continue;
        };
        let skill_row = skills.get(skill).ok_or_else(|| {
            format!("granted_effects: active skill {skill} is not an ActiveSkills row")
        })?;
        let desc = checked_text(
            &skill_row["Description"],
            &markup,
            &format!("{ACTIVE} {skill}"),
        )?;
        if !desc.trim().is_empty() {
            active.insert(skill.to_owned(), desc.to_owned());
        }
    }

    let mut scopes = Map::new();
    scopes.insert(
        ACTIVE.into(),
        Value::Object(
            active
                .into_iter()
                .map(|(k, v)| (k, Value::String(v)))
                .collect(),
        ),
    );
    scopes.insert(
        SUPPORT.into(),
        Value::Object(
            support
                .into_iter()
                .map(|(k, v)| (k, Value::String(v)))
                .collect(),
        ),
    );

    let doc = json!({
        "_meta": {
            "schema": SCHEMA,
            "generator": GENERATOR,
            "facts_manifest_sha256": sha256_hex(&facts.manifest_bytes),
            "game_patch": facts.game_patch()?,
        },
        "scopes": Value::Object(scopes),
    });
    pretty_bytes(&doc)
}

fn checked_text<'a>(
    value: &'a Value,
    markup: &Regex,
    where_label: &str,
) -> Result<&'a str, String> {
    let text = value
        .as_str()
        .ok_or_else(|| format!("{where_label}: text is not a string"))?;
    require(
        markup.is_match(text),
        &format!("{where_label}: unsupported markup in {text:?}"),
    )?;
    Ok(text)
}
