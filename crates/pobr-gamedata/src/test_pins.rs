//! Domain measurement helpers and local test-pin utilities.
//!
//! Structural invariants run directly in domain and integration tests so routine
//! game patches never require re-binding manifest hashes or exact row counts.
//! [`assert_pin`] retains the local generated-file API for explicit temporary
//! snapshots; only that API supports opt-in `POBR_BLESS_PINS=1` writes.

use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::Path;
use std::sync::Mutex;

use serde_json::Value;

use pobr_data::catalog::{SkillLevelDef, parser_rules::ModParserRulesDoc};

pub fn parser_section_counts(doc: &ModParserRulesDoc) -> Value {
    let forms: std::collections::BTreeSet<&str> =
        doc.forms.iter().map(|entry| entry.form.as_str()).collect();
    serde_json::json!({
        "forms": doc.forms.len(),
        "name_map": doc.name_map.len(),
        "flag_phrases": doc.flag_phrases.len(),
        "pre_flags": doc.pre_flags.len(),
        "tag_phrases": doc.tag_phrases.len(),
        "suffix_types": doc.suffix_types.len(),
        "damage_types": doc.damage_types.len(),
        "pen_types": doc.pen_types.len(),
        "regen_types": doc.regen_types.len(),
        "degen_types": doc.degen_types.len(),
        "cost_types_map": doc.cost_types_map.len(),
        "base_cost_types": doc.base_cost_types.len(),
        "flag_types": doc.flag_types.len(),
        "distinct_forms": forms.len(),
        "unsupported": doc.unsupported,
        "unsupported_pobr_extra": doc.unsupported_pobr_extra,
    })
}

pub fn parser_handler_fallbacks(doc: &ModParserRulesDoc) -> usize {
    doc.pre_flags
        .iter()
        .filter(|entry| entry.handler_id.is_some())
        .count()
        + doc
            .tag_phrases
            .iter()
            .filter(|entry| entry.handler_id.is_some())
            .count()
}

pub fn stored_uses_count(levels: &BTreeMap<String, Vec<SkillLevelDef>>) -> usize {
    levels
        .values()
        .flatten()
        .filter(|row| row.stored_uses.is_some())
        .count()
}

pub fn write_new_json(output: &Path, value: &impl serde::Serialize) -> io::Result<()> {
    let mut bytes = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    bytes.push(b'\n');
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?;
    file.write_all(&bytes)
}

/// The bless-toggle environment variable: when `POBR_BLESS_PINS=1`,
/// [`assert_pin`] writes the actual value back to the snapshot.
pub const BLESS_ENV: &str = "POBR_BLESS_PINS";

/// The bless write-back lock (serializes read-modify-write on the same
/// snapshot file across test threads within a process).
static WRITE_LOCK: Mutex<()> = Mutex::new(());

/// Checks (or, in bless mode, writes back) one pin in
/// `<version_dir>/generated/test_pins.json`.
///
/// `version_dir` = the version directory the test actually loaded its data
/// from, normally `current_data_dir()` — a pin lives alongside its data, so
/// regenning one version only refreshes that version's snapshot.
///
/// Normal mode: a missing pin or a value mismatch → panics, with the error
/// message giving the bless-refresh command.
/// Bless mode (`POBR_BLESS_PINS=1`): writes back the actual value and passes.
pub fn assert_pin(version_dir: &Path, name: &str, actual: impl Into<Value>) {
    let actual = actual.into();
    let path = version_dir.join("generated/test_pins.json");

    if std::env::var(BLESS_ENV).is_ok_and(|v| v == "1") {
        let _guard = WRITE_LOCK.lock().unwrap();
        let mut pins = read_pins(&path);
        pins.insert(name.to_string(), actual);
        let mut json = serde_json::to_string_pretty(&pins).expect("serialize test pins");
        json.push('\n');
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap_or_else(|e| {
                panic!("create {} failed: {e}", parent.display());
            });
        }
        std::fs::write(&path, json)
            .unwrap_or_else(|e| panic!("write {} failed: {e}", path.display()));
        return;
    }

    let pins = read_pins(&path);
    match pins.get(name) {
        Some(expected) if *expected == actual => {}
        found => {
            let expected = found.map_or("<missing>".to_string(), Value::to_string);
            panic!(
                "test pin `{name}` out of date in {}:\n  blessed: {expected}\n  actual:  {actual}\n\
                 The data content changed (expected after a regen). To refresh: rerun this test \
                 with POBR_BLESS_PINS=1 after reviewing the change; regeneration never blesses \
                 golden snapshots automatically.",
                path.display()
            );
        }
    }
}

/// Reads the snapshot (a missing file → an empty map; a corrupt file →
/// panics, not silenced).
fn read_pins(path: &Path) -> BTreeMap<String, Value> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .unwrap_or_else(|e| panic!("parse {} failed: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
        Err(e) => panic!("read {} failed: {e}", path.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_version_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("pobr-test-pins-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parser_measurements_count_distinct_forms_and_both_handler_sections() {
        use pobr_data::catalog::parser_rules::{FormDef, PreFlagDef, TagPhraseDef};

        let doc = ModParserRulesDoc {
            forms: ["INC", "INC", "BASE"]
                .into_iter()
                .map(|form| FormDef {
                    form: form.into(),
                    ..Default::default()
                })
                .collect(),
            pre_flags: vec![
                PreFlagDef::default(),
                PreFlagDef {
                    handler_id: Some("pre".into()),
                    ..Default::default()
                },
            ],
            tag_phrases: vec![TagPhraseDef {
                handler_id: Some("tag".into()),
                ..Default::default()
            }],
            unsupported: vec!["external".into()],
            unsupported_pobr_extra: vec!["local".into()],
            ..Default::default()
        };
        let counts = parser_section_counts(&doc);
        assert_eq!(counts["forms"], 3);
        assert_eq!(counts["distinct_forms"], 2);
        assert_eq!(counts["pre_flags"], 2);
        assert_eq!(counts["tag_phrases"], 1);
        assert_eq!(counts["name_map"], 0);
        assert_eq!(counts["unsupported"], serde_json::json!(["external"]));
        assert_eq!(
            counts["unsupported_pobr_extra"],
            serde_json::json!(["local"])
        );
        assert_eq!(parser_handler_fallbacks(&doc), 2);
    }

    #[test]
    fn bless_then_match_roundtrip() {
        let dir = temp_version_dir("roundtrip");
        // ponytail: env var is process-global — this test only exercises the
        // non-bless read path directly via a hand-written snapshot file.
        std::fs::create_dir_all(dir.join("generated")).unwrap();
        std::fs::write(
            dir.join("generated/test_pins.json"),
            r#"{"a.count": 3, "b.obj": {"x": 2.5}}"#,
        )
        .unwrap();
        assert_pin(&dir, "a.count", 3);
        assert_pin(&dir, "b.obj", serde_json::json!({"x": 2.5}));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    #[should_panic(expected = "out of date")]
    fn mismatch_panics_with_bless_hint() {
        let dir = temp_version_dir("mismatch");
        std::fs::create_dir_all(dir.join("generated")).unwrap();
        std::fs::write(dir.join("generated/test_pins.json"), r#"{"a.count": 3}"#).unwrap();
        assert_pin(&dir, "a.count", 4);
    }

    #[test]
    #[should_panic(expected = "out of date")]
    fn missing_pin_panics() {
        let dir = temp_version_dir("missing");
        assert_pin(&dir, "no.such.pin", 1);
    }
}
