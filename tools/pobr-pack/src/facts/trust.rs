//! Structural integrity and strict JSON decoding for neutral RePoE facts packages.
//!
//! Verifies format envelope, self-consistent manifest byte/SHA-256 digests, and
//! duplicate-key-free JSON decoding without hardcoded upstream commit pins or
//! producer-machine fixtures.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::de::{DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Number, Value};

use crate::raw_source::sha256_hex;

const MAX_FILE_BYTES: u64 = 512 * 1024 * 1024;

/// Authenticated facts package loaded into memory and shared across domains.
pub(crate) struct VerifiedInput {
    pub root: PathBuf,
    pub manifest: Value,
    pub manifest_bytes: Vec<u8>,
    pub documents: BTreeMap<String, Value>,
    pub bytes: BTreeMap<String, Vec<u8>>,
}

impl VerifiedInput {
    /// Open and validate a `repoe-native-facts/v4` directory without eagerly
    /// parsing unused payload files.
    pub(crate) fn open(facts_dir: &Path) -> Result<Self, String> {
        let manifest_bytes = read_regular_under(facts_dir, "manifest.json")?;
        let manifest = strict_json(&manifest_bytes)?;
        require(
            manifest["format"] == "repoe-native-facts/v4",
            "unsupported facts manifest format (expected repoe-native-facts/v4)",
        )?;
        let identity = &manifest["source_identity"];
        let game_patch = identity["game_patch"]
            .as_str()
            .ok_or("facts manifest missing source_identity.game_patch")?;
        validate_game_patch(game_patch)?;
        require(
            identity["game"] == "poe2"
                && identity["realm"]
                    .as_str()
                    .is_some_and(|s| matches!(s, "international" | "china")),
            "facts manifest missing valid source_identity (game/game_patch/realm)",
        )?;
        require(
            manifest["files"].is_object(),
            "facts manifest missing files inventory",
        )?;
        Ok(Self {
            root: facts_dir.to_path_buf(),
            manifest,
            manifest_bytes,
            documents: BTreeMap::new(),
            bytes: BTreeMap::new(),
        })
    }

    /// Game patch declared in the facts manifest (`source_identity.game_patch`).
    pub(crate) fn game_patch(&self) -> Result<&str, String> {
        let patch = self.manifest["source_identity"]["game_patch"]
            .as_str()
            .ok_or_else(|| "facts manifest missing source_identity.game_patch".to_owned())?;
        validate_game_patch(patch)?;
        Ok(patch)
    }

    /// Realm declared in the facts manifest (`source_identity.realm`).
    pub(crate) fn realm(&self) -> Result<&str, String> {
        self.manifest["source_identity"]["realm"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| "facts manifest missing source_identity.realm".into())
    }

    /// Ensure a manifest-listed relative payload (`tables/<Name>.json`, `graph.json`,
    /// `passives.json`, `gems.json`, etc.) is loaded, verified against its manifest
    /// byte length and SHA-256, and parsed with strict duplicate-key checking.
    pub(crate) fn ensure_file(&mut self, rel: &str) -> Result<(), String> {
        if self.documents.contains_key(rel) {
            return Ok(());
        }
        validate_relative_path(rel)?;
        let fp = &self.manifest["files"][rel];
        require(
            fp.is_object(),
            &format!("facts payload missing from manifest: {rel}"),
        )?;
        let expected_bytes = fp["bytes"]
            .as_u64()
            .ok_or_else(|| format!("facts manifest missing bytes for {rel}"))?;
        let expected_sha = fp["sha256"]
            .as_str()
            .ok_or_else(|| format!("facts manifest missing sha256 for {rel}"))?;
        let raw = read_regular_under(&self.root, rel)?;
        require(
            raw.len() as u64 == expected_bytes && sha256_hex(&raw) == expected_sha,
            &format!("facts payload fingerprint mismatch: {rel}"),
        )?;
        let doc = strict_json(&raw).map_err(|e| format!("{rel}: {e}"))?;
        self.documents.insert(rel.to_owned(), doc);
        self.bytes.insert(rel.to_owned(), raw);
        Ok(())
    }

    /// Ensure all requested physical tables are loaded and verified.
    pub(crate) fn ensure_tables(&mut self, tables: &[&str]) -> Result<(), String> {
        for table in tables {
            self.ensure_file(&format!("tables/{table}.json"))?;
        }
        Ok(())
    }
}

pub(crate) fn require(condition: bool, message: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.into())
    }
}

pub(crate) fn exact_keys(value: &Value, expected: &[String]) -> Result<(), String> {
    let map = value.as_object().ok_or("expected JSON object")?;
    let expected_set: BTreeSet<&str> = expected.iter().map(String::as_str).collect();
    require(
        map.len() == expected_set.len() && map.keys().all(|k| expected_set.contains(k.as_str())),
        "JSON object keys differ from expected schema",
    )
}

/// Return true if `patch` is a single safe filesystem path segment: non-empty,
/// no leading `.`, no `..`, and only ASCII alphanumeric, `.`, `-`, or `_`.
pub(crate) fn is_safe_game_patch(patch: &str) -> bool {
    !patch.is_empty()
        && !patch.starts_with('.')
        && !patch.contains("..")
        && patch
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

pub(crate) fn validate_game_patch(patch: &str) -> Result<(), String> {
    require(
        is_safe_game_patch(patch),
        &format!(
            "invalid source_identity.game_patch (single safe path segment required): {patch:?}"
        ),
    )
}

pub(crate) fn validate_relative_path(rel: &str) -> Result<(), String> {
    let has_drive_prefix =
        rel.len() >= 2 && rel.as_bytes()[0].is_ascii_alphabetic() && rel.as_bytes()[1] == b':';
    require(
        !rel.is_empty()
            && !rel.starts_with('/')
            && !has_drive_prefix
            && !rel.contains('\\')
            && !rel.contains('\0')
            && rel
                .split('/')
                .all(|seg| !seg.is_empty() && seg != "." && seg != ".."),
        &format!("invalid relative path: {rel}"),
    )
}

/// Read a bounded regular file under `root` at relative path `rel`, verifying
/// that `root`, every intermediate directory component of `rel`, and the final
/// file are non-symlink filesystem entries.
pub(crate) fn read_regular_under(root: &Path, rel: &str) -> Result<Vec<u8>, String> {
    validate_relative_path(rel)?;
    let root_meta = fs::symlink_metadata(root).map_err(|e| format!("{}: {e}", root.display()))?;
    require(
        !root_meta.file_type().is_symlink() && root_meta.is_dir(),
        &format!("{}: regular non-symlink directory required", root.display()),
    )?;
    let mut current = root.to_path_buf();
    let segments: Vec<&str> = rel.split('/').collect();
    for segment in &segments[..segments.len() - 1] {
        current.push(segment);
        let meta =
            fs::symlink_metadata(&current).map_err(|e| format!("{}: {e}", current.display()))?;
        require(
            !meta.file_type().is_symlink() && meta.is_dir(),
            &format!(
                "{}: regular non-symlink directory required",
                current.display()
            ),
        )?;
    }
    current.push(segments[segments.len() - 1]);
    read_regular(&current)
}

/// Read a bounded regular file, refusing symlinks at the target path.
pub(crate) fn read_regular(path: &Path) -> Result<Vec<u8>, String> {
    let lmeta = fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    require(
        !lmeta.file_type().is_symlink() && lmeta.is_file(),
        &format!("{}: regular non-symlink file required", path.display()),
    )?;
    require(
        lmeta.len() <= MAX_FILE_BYTES,
        &format!("{}: file exceeds size cap", path.display()),
    )?;
    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut bytes = Vec::with_capacity(lmeta.len() as usize);
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    require(
        bytes.len() as u64 <= MAX_FILE_BYTES,
        &format!("{}: file exceeded size cap while reading", path.display()),
    )?;
    Ok(bytes)
}

/// Strict UTF-8 JSON decoder that rejects duplicate keys anywhere in the document.
pub(crate) fn strict_json(bytes: &[u8]) -> Result<Value, String> {
    let text = std::str::from_utf8(bytes).map_err(|e| format!("invalid UTF-8: {e}"))?;
    let mut de = serde_json::Deserializer::from_str(text);
    let value = StrictValueSeed
        .deserialize(&mut de)
        .map_err(|e| e.to_string())?;
    de.end().map_err(|e| e.to_string())?;
    Ok(value)
}

struct StrictValueSeed;

impl<'de> DeserializeSeed<'de> for StrictValueSeed {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_any(StrictValueVisitor)
    }
}

struct StrictValueVisitor;

impl<'de> Visitor<'de> for StrictValueVisitor {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("any valid JSON value without duplicate object keys")
    }

    fn visit_bool<E>(self, v: bool) -> Result<Value, E> {
        Ok(Value::Bool(v))
    }

    fn visit_i64<E>(self, v: i64) -> Result<Value, E> {
        Ok(Value::Number(v.into()))
    }

    fn visit_u64<E>(self, v: u64) -> Result<Value, E> {
        Ok(Value::Number(v.into()))
    }

    fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<Value, E> {
        Number::from_f64(v)
            .map(Value::Number)
            .ok_or_else(|| E::custom("non-finite JSON number"))
    }

    fn visit_str<E>(self, v: &str) -> Result<Value, E> {
        Ok(Value::String(v.to_owned()))
    }

    fn visit_string<E>(self, v: String) -> Result<Value, E> {
        Ok(Value::String(v))
    }

    fn visit_none<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut items = Vec::new();
        while let Some(elem) = seq.next_element_seed(StrictValueSeed)? {
            items.push(elem);
        }
        Ok(Value::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut out = Map::new();
        while let Some(key) = map.next_key::<String>()? {
            if out.contains_key(&key) {
                return Err(serde::de::Error::custom(format!(
                    "duplicate JSON key: {key}"
                )));
            }
            let value = map.next_value_seed(StrictValueSeed)?;
            out.insert(key, value);
        }
        Ok(Value::Object(out))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use serde_json::json;

    use super::*;

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TestDir(PathBuf);

    impl TestDir {
        fn new(label: &str) -> Self {
            let pid = std::process::id();
            for _ in 0..1000 {
                let seq = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
                let path = std::env::temp_dir().join(format!("pobr-trust-{label}-{pid}-{seq}"));
                if fs::create_dir(&path).is_ok() {
                    return Self(path);
                }
            }
            panic!("failed to allocate test temp dir");
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn read_regular_under_reads_nested_regular_file_and_rejects_bad_paths() {
        let dir = TestDir::new("nested");
        fs::create_dir(dir.path().join("tables")).unwrap();
        fs::write(dir.path().join("tables/Stats.json"), b"{}").unwrap();

        assert_eq!(
            read_regular_under(dir.path(), "tables/Stats.json").unwrap(),
            b"{}"
        );
        assert!(read_regular_under(dir.path(), "../outside.json").is_err());
        assert!(read_regular_under(dir.path(), "/etc/passwd").is_err());
        assert!(read_regular_under(dir.path(), "tables\\Stats.json").is_err());
        assert!(validate_relative_path("C:Stats.json").is_err());
        assert!(validate_relative_path("tables/Stats\0.json").is_err());
    }

    #[test]
    fn verified_input_open_validates_game_patch_path_segment() {
        for valid in ["0.5.5.4.2", "1.0.0.4.3", "1.0.0.1b", "1.0_rc-1"] {
            assert!(is_safe_game_patch(valid), "expected valid: {valid}");
            let dir = TestDir::new("patch-ok");
            let manifest = json!({
                "format": "repoe-native-facts/v4",
                "source_identity": {
                    "game": "poe2",
                    "game_patch": valid,
                    "realm": "international"
                },
                "files": {}
            });
            fs::write(
                dir.path().join("manifest.json"),
                serde_json::to_vec(&manifest).unwrap(),
            )
            .unwrap();
            let opened = VerifiedInput::open(dir.path()).expect("valid patch must open");
            assert_eq!(opened.game_patch().unwrap(), valid);
        }

        for invalid in [
            "",
            " ",
            ".",
            "..",
            ".1.0",
            "1.0./../../../tmp/pwn",
            "1.0/nested",
            "1.0\\nested",
            "/tmp/pwn",
            "1.0..2",
            "1.0 2",
        ] {
            assert!(!is_safe_game_patch(invalid), "expected invalid: {invalid}");
            let dir = TestDir::new("patch-bad");
            let manifest = json!({
                "format": "repoe-native-facts/v4",
                "source_identity": {
                    "game": "poe2",
                    "game_patch": invalid,
                    "realm": "international"
                },
                "files": {}
            });
            fs::write(
                dir.path().join("manifest.json"),
                serde_json::to_vec(&manifest).unwrap(),
            )
            .unwrap();
            let err = VerifiedInput::open(dir.path())
                .err()
                .expect("unsafe game_patch must fail");
            assert!(
                err.contains("invalid source_identity.game_patch"),
                "unexpected error for {invalid:?}: {err}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn read_regular_under_rejects_root_intermediate_and_leaf_symlinks() {
        use std::os::unix::fs::symlink;

        let dir = TestDir::new("symlinks");
        let outside = TestDir::new("outside");
        fs::write(outside.path().join("Stats.json"), b"{}").unwrap();

        // Intermediate directory symlink inside root.
        symlink(outside.path(), dir.path().join("tables")).unwrap();
        let err = read_regular_under(dir.path(), "tables/Stats.json")
            .expect_err("must reject intermediate directory symlink");
        assert!(
            err.contains("non-symlink directory required"),
            "unexpected error: {err}"
        );

        // Leaf file symlink inside a regular subdirectory.
        fs::create_dir(dir.path().join("real")).unwrap();
        symlink(
            outside.path().join("Stats.json"),
            dir.path().join("real/Stats.json"),
        )
        .unwrap();
        let err = read_regular_under(dir.path(), "real/Stats.json")
            .expect_err("must reject leaf file symlink");
        assert!(
            err.contains("non-symlink file required"),
            "unexpected error: {err}"
        );

        // Symlink root directory itself.
        let link_root = TestDir::new("link-holder");
        let root_link = link_root.path().join("facts-link");
        symlink(outside.path(), &root_link).unwrap();
        let err = read_regular_under(&root_link, "Stats.json")
            .expect_err("must reject symlink root directory");
        assert!(
            err.contains("non-symlink directory required"),
            "unexpected error: {err}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn verified_input_ensure_file_rejects_intermediate_dir_symlink() {
        use std::os::unix::fs::symlink;

        let facts_dir = TestDir::new("facts");
        let outside = TestDir::new("facts-outside");
        let payload = br#"{"ok":true}"#;
        fs::write(outside.path().join("Stats.json"), payload).unwrap();
        symlink(outside.path(), facts_dir.path().join("tables")).unwrap();

        let manifest = json!({
            "format": "repoe-native-facts/v4",
            "source_identity": {
                "game": "poe2",
                "game_patch": "1.0.0.4.3",
                "realm": "international"
            },
            "files": {
                "tables/Stats.json": {
                    "bytes": payload.len(),
                    "sha256": sha256_hex(payload)
                }
            }
        });
        fs::write(
            facts_dir.path().join("manifest.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();

        let mut verified = VerifiedInput::open(facts_dir.path()).unwrap();
        let err = verified
            .ensure_file("tables/Stats.json")
            .expect_err("must reject intermediate directory symlink in facts dir");
        assert!(
            err.contains("non-symlink directory required"),
            "unexpected error: {err}"
        );
    }
}
