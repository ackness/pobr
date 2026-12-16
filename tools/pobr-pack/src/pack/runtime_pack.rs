//! Compact 3-block Web runtime pack builder (`manifest.json` + `blocks/{core,rules,locale}.json`).
//!
//! Direct 1:1 port of `pobr/pipeline/runtime/runtime_pack.py`: preserves exact JSON number
//! lexemes, strips `_meta` on non-`i18n/` objects and the three audit fields on `SPECIAL`
//! mod files, and emits byte-identical `runtime_identity` and `release_id`.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::facts::trust::require;
use crate::pack::lossless::LosslessValue;
use crate::raw_source::sha256_hex;

const SCHEMA: &str = "pobr-runtime-release/v1";
const BLOCK_SCHEMA: &str = "pobr-runtime-block/v1";
const SPECIAL: [&str; 4] = [
    "overlay/special_mods.json",
    "generated/special_derived.json",
    "generated/special_vendor.json",
    "overlay-common/special_mods.json",
];

/// Project one snapshot JSON file into its compact runtime form.
pub(crate) fn project_file(name: &str, raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut value = LosslessValue::parse(raw).map_err(|e| format!("{name}: {e}"))?;
    if !name.starts_with("i18n/") {
        value.remove_key("_meta");
    }
    if SPECIAL.contains(&name) {
        let entries = value
            .get_mut("entries")
            .and_then(LosslessValue::as_array_mut)
            .ok_or_else(|| format!("{name}: missing entries array"))?;
        for entry in entries {
            for key in ["vendor_pattern", "source_note", "examples"] {
                entry.remove_key(key);
            }
        }
    }
    Ok(value.to_compact_bytes())
}

fn block_kind(name: &str) -> &'static str {
    if name == "manifest.json" || name.starts_with("i18n/") {
        "locale"
    } else if name.starts_with("base/") {
        "core"
    } else {
        "rules"
    }
}

fn sort_value(value: &Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.iter().map(sort_value).collect()),
        Value::Object(map) => {
            let sorted: BTreeMap<&str, Value> = map
                .iter()
                .map(|(k, v)| (k.as_str(), sort_value(v)))
                .collect();
            let mut out = Map::with_capacity(sorted.len());
            for (k, v) in sorted {
                out.insert(k.to_owned(), v);
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

/// Compact sorted-key JSON without a trailing newline (`data_bundle.encoded` in Python).
fn encoded_value(value: &Value) -> Result<Vec<u8>, String> {
    serde_json::to_vec(&sort_value(value)).map_err(|e| e.to_string())
}

/// Compact sorted-key JSON with a trailing newline (`runtime_pack.raw_json` in Python).
fn compact_value(value: &Value) -> Result<Vec<u8>, String> {
    let mut bytes = encoded_value(value)?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn runtime_identity(version: &str, digests: &BTreeMap<String, String>) -> Result<String, String> {
    let hashes: Map<String, Value> = digests
        .iter()
        .filter(|(name, _)| name.as_str() != "manifest.json")
        .map(|(k, v)| (k.clone(), Value::String(v.clone())))
        .collect();
    let payload = Value::Array(vec![
        Value::String("pobr-data-pack-v1".into()),
        json!(3),
        Value::String(version.into()),
        Value::Object(hashes),
    ]);
    Ok(sha256_hex(&encoded_value(&payload)?))
}

fn release_document(
    target: &Value,
    locale: &str,
    digests: &BTreeMap<String, String>,
    blocks: &[Value],
) -> Result<Value, String> {
    let version = target["game_patch"]
        .as_str()
        .ok_or("target missing game_patch")?;
    let files: Vec<String> = digests.keys().cloned().collect();
    let mut payload = Map::new();
    payload.insert("blocks".into(), Value::Array(blocks.to_vec()));
    payload.insert(
        "digests".into(),
        Value::Object(
            digests
                .iter()
                .map(|(k, v)| (k.clone(), Value::String(v.clone())))
                .collect(),
        ),
    );
    payload.insert(
        "files".into(),
        Value::Array(files.into_iter().map(Value::String).collect()),
    );
    payload.insert("locale".into(), Value::String(locale.into()));
    payload.insert(
        "runtime_identity".into(),
        Value::String(runtime_identity(version, digests)?),
    );
    payload.insert("schema".into(), Value::String(SCHEMA.into()));
    payload.insert("target".into(), target.clone());
    payload.insert("version".into(), Value::String(version.into()));
    let release_id = sha256_hex(&encoded_value(&Value::Object(payload.clone()))?);
    payload.insert("release_id".into(), Value::String(release_id));
    Ok(sort_value(&Value::Object(payload)))
}

/// Assemble a complete 3-block Web runtime release for one locale from in-memory snapshot files.
///
/// `all_files` maps paths relative to `data/` (e.g. `0.5.5.8/base/stats.json`,
/// `0.5.5.8/manifest.json`, `0.5.5.8/i18n/zh-CN/display_texts.json`,
/// `overlay-common/special_mods.json`).
pub(crate) fn assemble(
    all_files: &BTreeMap<String, Vec<u8>>,
    version: &str,
    realm: &str,
    locale: &str,
) -> Result<(Value, BTreeMap<String, Vec<u8>>), String> {
    require(
        matches!(realm, "international" | "china"),
        "Pack realm must be international or china",
    )?;
    let target = json!({
        "game": "poe2",
        "game_patch": version,
        "realm": realm,
    });
    let manifest_key = format!("{version}/manifest.json");
    let snapshot_bytes = all_files
        .get(&manifest_key)
        .ok_or_else(|| format!("missing snapshot manifest: {manifest_key}"))?;
    let snapshot: Value = serde_json::from_slice(snapshot_bytes).map_err(|e| e.to_string())?;
    let domains = snapshot
        .get("domains")
        .filter(|v| v.is_object())
        .ok_or("snapshot manifest missing domains object")?;
    let poe_version = snapshot
        .get("poe_version")
        .and_then(Value::as_str)
        .ok_or("snapshot manifest missing poe_version")?;
    require(
        poe_version == version,
        &format!(
            "snapshot manifest poe_version {poe_version:?} differs from target version {version:?}"
        ),
    )?;
    let schema_version = snapshot
        .get("schema_version")
        .filter(|v| v.as_u64().is_some())
        .ok_or("snapshot manifest missing numeric schema_version")?;
    let languages = snapshot["languages"]
        .as_array()
        .ok_or("snapshot manifest missing languages")?;
    require(
        languages.iter().any(|l| l.as_str() == Some(locale)),
        &format!("Selected locale {locale} missing from snapshot"),
    )?;

    let version_prefix = format!("{version}/");
    let locale_prefix = format!("i18n/{locale}/");
    let display_key = format!("i18n/{locale}/display_texts.json");
    // Older releases stay byte-identical. Only include the international
    // display catalog when explicitly requested by the Simplified pack.
    let tw_display = "i18n/zh-TW/display_texts.json";
    let include_tw = locale == "zh-CN"
        && all_files
            .get(&format!("{version}/{locale_prefix}_meta.json"))
            .map(|raw| serde_json::from_slice::<Value>(raw))
            .transpose()
            .map_err(|e| e.to_string())?
            .is_some_and(|meta| meta["fallback"] == json!(["zh-TW"]));

    let mut selected: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for (full_name, raw) in all_files {
        let rel = if let Some(rest) = full_name.strip_prefix(&version_prefix) {
            rest
        } else if full_name.starts_with("overlay-common/") {
            full_name.as_str()
        } else {
            continue;
        };
        if rel == "manifest.json" {
            continue;
        }
        if rel.starts_with("i18n/") {
            let fallback = include_tw && rel == tw_display;
            if !fallback && (!rel.starts_with(&locale_prefix) || rel.ends_with("/_meta.json")) {
                continue;
            }
            if rel == display_key || fallback {
                let expected_locale = if fallback { "zh-TW" } else { locale };
                let parsed = LosslessValue::parse(raw).map_err(|e| format!("{rel}: {e}"))?;
                require(
                    parsed.get("schema").and_then(LosslessValue::as_str)
                        == Some("pobr-native-display-texts/v1")
                        && parsed.get("game_patch").and_then(LosslessValue::as_str)
                            == Some(version)
                        && parsed.get("realm").and_then(LosslessValue::as_str) == Some(realm)
                        && parsed.get("locale").and_then(LosslessValue::as_str)
                            == Some(expected_locale),
                    "Display target/locale mismatch",
                )?;
                selected.insert(rel.to_owned(), parsed.to_compact_bytes());
                continue;
            }
        }
        selected.insert(rel.to_owned(), project_file(rel, raw)?);
    }
    require(
        selected.contains_key(&display_key),
        &format!("missing {display_key}"),
    )?;

    let mut inventory = Map::new();
    for (name, raw) in &selected {
        if !name.starts_with("overlay-common/") {
            inventory.insert(name.clone(), Value::String(sha256_hex(raw)));
        }
    }
    let mut new_manifest = Map::new();
    if let Some(cv) = snapshot.get("contract_version") {
        new_manifest.insert("contract_version".into(), cv.clone());
    }
    new_manifest.insert("domains".into(), domains.clone());
    new_manifest.insert("files".into(), Value::Object(inventory));
    let mut packed_languages = vec![locale];
    if include_tw {
        require(
            languages.iter().any(|l| l.as_str() == Some("zh-TW"))
                && selected.contains_key(tw_display),
            "Missing international display fallback",
        )?;
        packed_languages.push("zh-TW");
    }
    new_manifest.insert("languages".into(), json!(packed_languages));
    new_manifest.insert("poe_version".into(), Value::String(poe_version.to_owned()));
    new_manifest.insert("schema_version".into(), schema_version.clone());
    selected.insert(
        "manifest.json".into(),
        compact_value(&Value::Object(new_manifest))?,
    );

    let digests: BTreeMap<String, String> = selected
        .iter()
        .map(|(k, v)| (k.clone(), sha256_hex(v)))
        .collect();

    let mut blocks = Vec::with_capacity(3);
    let mut payloads = BTreeMap::new();
    for kind in ["core", "rules", "locale"] {
        let mut members = Map::new();
        let mut member_names = Vec::new();
        for (name, raw) in &selected {
            if block_kind(name) == kind {
                let text =
                    std::str::from_utf8(raw).map_err(|e| format!("{name}: invalid UTF-8: {e}"))?;
                members.insert(name.clone(), Value::String(text.to_owned()));
                member_names.push(Value::String(name.clone()));
            }
        }
        let block_doc = json!({
            "files": Value::Object(members),
            "kind": kind,
            "schema": BLOCK_SCHEMA,
            "target": target,
        });
        let raw = compact_value(&block_doc)?;
        let path = format!("blocks/{kind}.json");
        blocks.push(json!({
            "bytes": raw.len(),
            "files": Value::Array(member_names),
            "path": path,
            "sha256": sha256_hex(&raw),
        }));
        payloads.insert(path, raw);
    }

    let release = release_document(&target, locale, &digests, &blocks)?;
    payloads.insert("manifest.json".into(), compact_value(&release)?);
    Ok((release, payloads))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_identity_hashes_compact_json_without_trailing_newline() {
        let digests = BTreeMap::from([
            ("base/stats.json".to_owned(), "a".repeat(64)),
            ("manifest.json".to_owned(), "b".repeat(64)),
        ]);
        let expected_id = sha256_hex(
            format!(
                r#"["pobr-data-pack-v1",3,"0.5.5.8",{{"base/stats.json":"{}"}}]"#,
                "a".repeat(64)
            )
            .as_bytes(),
        );
        assert_eq!(runtime_identity("0.5.5.8", &digests).unwrap(), expected_id);

        let target = json!({"game": "poe2", "game_patch": "0.5.5.8", "realm": "international"});
        let release = release_document(&target, "zh-CN", &digests, &[]).unwrap();
        let mut without_id = release.clone();
        without_id.as_object_mut().unwrap().remove("release_id");
        assert_eq!(
            release["release_id"].as_str().unwrap(),
            sha256_hex(&encoded_value(&without_id).unwrap())
        );
        let file_bytes = compact_value(&release).unwrap();
        assert_eq!(file_bytes.last(), Some(&b'\n'));
    }

    fn minimal_pack_files(manifest: Value) -> BTreeMap<String, Vec<u8>> {
        let version = "1.0.0.4.3";
        let display = json!({
            "schema": "pobr-native-display-texts/v1",
            "game_patch": version,
            "realm": "international",
            "locale": "zh-CN",
            "entries": {}
        });
        BTreeMap::from([
            (
                format!("{version}/manifest.json"),
                serde_json::to_vec(&manifest).unwrap(),
            ),
            (
                format!("{version}/base/stats.json"),
                br#"{"stats":[]}"#.to_vec(),
            ),
            (
                format!("{version}/i18n/zh-CN/display_texts.json"),
                serde_json::to_vec(&display).unwrap(),
            ),
        ])
    }

    #[test]
    fn assemble_requires_valid_domains_poe_version_and_schema_version() {
        let valid_manifest = json!({
            "domains": {"base": ["stats"], "generated": [], "overlay": []},
            "files": {},
            "languages": ["zh-CN"],
            "poe_version": "1.0.0.4.3",
            "schema_version": 3
        });
        let (_release, payloads) = assemble(
            &minimal_pack_files(valid_manifest.clone()),
            "1.0.0.4.3",
            "international",
            "zh-CN",
        )
        .expect("valid snapshot manifest must assemble");
        assert!(payloads.contains_key("manifest.json"));
        assert!(payloads.contains_key("blocks/core.json"));
        assert!(payloads.contains_key("blocks/rules.json"));
        assert!(payloads.contains_key("blocks/locale.json"));

        let mut no_domains = valid_manifest.clone();
        no_domains.as_object_mut().unwrap().remove("domains");
        let err = assemble(
            &minimal_pack_files(no_domains),
            "1.0.0.4.3",
            "international",
            "zh-CN",
        )
        .unwrap_err();
        assert!(err.contains("missing domains"), "unexpected: {err}");

        let mut no_ver = valid_manifest.clone();
        no_ver.as_object_mut().unwrap().remove("poe_version");
        let err = assemble(
            &minimal_pack_files(no_ver),
            "1.0.0.4.3",
            "international",
            "zh-CN",
        )
        .unwrap_err();
        assert!(err.contains("missing poe_version"), "unexpected: {err}");

        let mut wrong_ver = valid_manifest.clone();
        wrong_ver["poe_version"] = json!("0.5.5.8");
        let err = assemble(
            &minimal_pack_files(wrong_ver),
            "1.0.0.4.3",
            "international",
            "zh-CN",
        )
        .unwrap_err();
        assert!(err.contains("differs from target"), "unexpected: {err}");

        let mut no_schema = valid_manifest;
        no_schema.as_object_mut().unwrap().remove("schema_version");
        let err = assemble(
            &minimal_pack_files(no_schema),
            "1.0.0.4.3",
            "international",
            "zh-CN",
        )
        .unwrap_err();
        assert!(err.contains("schema_version"), "unexpected: {err}");
    }
}
