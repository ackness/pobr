//! English gem descriptions (`overlay/gem_descriptions.json`, schema `repoe-gem-descriptions/v1`).
//!
//! Direct port of `RePoE/release/gem_descriptions.py`: extracts `GemEffects.SupportText`
//! and `ActiveSkills.Description` for every gem reachable via `overlay/gem_effects.json`
//! and `base/granted_effects.json`, validating `[A]` / `[A|B]` display markup.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::facts::reader::{Tables, VerifiedFacts};
use crate::facts::trust::{require, strict_json};
use crate::ordinary_facts::compact_bytes;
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

    let gems = facts
        .documents
        .get("gems.json")
        .ok_or("missing verified gems.json")?;
    let tables = Tables::selected(facts, &["ActiveSkills"])?;
    let gem_effects = strict_json(gem_effects_bytes)?;
    let granted_effects = strict_json(granted_effects_bytes)?;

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

    let mut skills: BTreeMap<&str, &Value> = BTreeMap::new();
    for row_idx in 0..tables.len("ActiveSkills") {
        let values = tables.row("ActiveSkills", row_idx)?;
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
        let text = checked_text(&effect["support_text"], &format!("{SUPPORT} {variant}"))?;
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
        let desc = checked_text(&skill_row["Description"], &format!("{ACTIVE} {skill}"))?;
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
    compact_bytes(&doc)
}

fn checked_text<'a>(value: &'a Value, where_label: &str) -> Result<&'a str, String> {
    let text = value
        .as_str()
        .ok_or_else(|| format!("{where_label}: text is not a string"))?;
    require(
        has_valid_markup(text),
        &format!("{where_label}: unsupported markup in {text:?}"),
    )?;
    Ok(text)
}

/// Accepts standard `[A]` / `[A|B]` reference links and tolerates a single-word
/// `Key|Display]` client typo where GGG omitted the opening `[` (e.g. PoE2 1.0.1
/// `blazing_vortex`: `[Return|Returning] Projectile|Projectiles] cannot be copied.`).
/// Rejects angle/brace markup, nested/unpaired brackets, empty keys, or 3+ pipe parts.
fn has_valid_markup(text: &str) -> bool {
    if text.bytes().any(|b| matches!(b, b'<' | b'>' | b'{' | b'}')) {
        return false;
    }
    let bytes = text.as_bytes();
    let mut i = 0;
    let mut word_start: Option<usize> = None;
    while i < bytes.len() {
        match bytes[i] {
            b'[' => {
                word_start = None;
                let rest = &text[i + 1..];
                let Some(rel_close) = rest.find(']') else {
                    return false;
                };
                let inner = &rest[..rel_close];
                if inner.contains('[') {
                    return false;
                }
                let mut parts = inner.split('|');
                let first = parts.next().unwrap_or("");
                let second = parts.next();
                if first.is_empty() || second.is_some_and(str::is_empty) || parts.next().is_some() {
                    return false;
                }
                i += 1 + rel_close + 1;
            }
            b'|' => {
                let Some(start) = word_start else {
                    return false;
                };
                let key = &bytes[start..i];
                if key.is_empty()
                    || !key[0].is_ascii_alphabetic()
                    || !key.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_')
                {
                    return false;
                }
                let rest = &text[i + 1..];
                let Some(rel_close) = rest.find(']') else {
                    return false;
                };
                let display = &rest[..rel_close];
                if display.is_empty()
                    || display.contains('[')
                    || display.contains('|')
                    || display.contains('\r')
                    || display.contains('\n')
                {
                    return false;
                }
                i += 1 + rel_close + 1;
                word_start = None;
            }
            b']' => return false,
            b if b.is_ascii_alphanumeric() || b == b'_' => {
                if word_start.is_none() {
                    word_start = Some(i);
                }
                i += 1;
            }
            _ => {
                word_start = None;
                i += 1;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn sample_facts(actual_row_bytes: usize) -> VerifiedFacts {
        let active_skills = json!({
            "table": "ActiveSkills",
            "raw_resource": "Data/Balance/ActiveSkills.datc64",
            "row_key": "Physical row",
            "physical_fields": ["Id", "Description"],
            "columns": [
                {"source_column": 0, "physical_fields": ["Id"], "schema": {"type": "string"}},
                {"source_column": 1, "physical_fields": ["Description"], "schema": {"type": "string"}},
            ],
            "rows": [
                {"_row": 0, "values": {"Id": "fireball", "Description": "Fires a ball of [Fire]"}}
            ],
            "validation": {
                "rows": 1,
                "warnings": [],
                "schema_row_bytes": 16,
                "actual_row_bytes": actual_row_bytes,
            }
        });
        let gems = json!({
            "effects": [
                {"gem_effect": {"id": "Fireball"}, "support_text": ""}
            ]
        });
        VerifiedFacts {
            root: PathBuf::new(),
            manifest: json!({
                "source_identity": {
                    "game": "poe2",
                    "game_patch": "1.0.0.4.3",
                    "realm": "international"
                }
            }),
            manifest_bytes: Vec::new(),
            documents: BTreeMap::from([
                ("gems.json".into(), gems),
                ("tables/ActiveSkills.json".into(), active_skills),
            ]),
        }
    }

    #[test]
    fn enforces_validated_rows_on_active_skills() {
        let gem_effects = serde_json::to_vec(&json!({
            "gems": [{"variant_id": "Fireball", "granted_effect_id": "FireballPlayer"}]
        }))
        .unwrap();
        let granted = serde_json::to_vec(&json!([
            {"id": "FireballPlayer", "active_skill": "fireball"}
        ]))
        .unwrap();

        let mut valid = sample_facts(16);
        let bytes = project(&mut valid, &gem_effects, &granted).unwrap();
        let parsed: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            parsed["scopes"][ACTIVE]["fireball"],
            "Fires a ball of [Fire]"
        );

        let mut bad_bytes = sample_facts(12);
        assert!(project(&mut bad_bytes, &gem_effects, &granted).is_err());
    }

    #[test]
    fn validates_standard_markup_and_missing_open_bracket_typo() {
        assert!(has_valid_markup("Fires a ball of [Fire] and [Hit|Hits]."));
        assert!(has_valid_markup(
            "[Return|Returning] Projectile|Projectiles] cannot be copied."
        ));
        assert!(has_valid_markup(
            "Projectile|Projectiles] cannot be copied."
        ));
        assert!(!has_valid_markup("[A|B|C]"));
        assert!(!has_valid_markup("[Broken"));
        assert!(!has_valid_markup("Broken]"));
        assert!(!has_valid_markup("[outer [inner]]"));
        assert!(!has_valid_markup("[]"));
        assert!(!has_valid_markup("[|B]"));
        assert!(!has_valid_markup("[A|]"));
        assert!(!has_valid_markup("a | b]"));
        assert!(!has_valid_markup("Projectile|Projectiles"));
        assert!(!has_valid_markup("Projectile|Projectiles|Extra]"));
        assert!(!has_valid_markup("<underline>{Sorcery Ward}"));
    }
}
