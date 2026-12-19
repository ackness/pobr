//! Verification of v3 prepared-data receipts against tracked compiler inputs and lock bytes.
//!
//! Shared by `pobr-build`'s L2 `output_snapshot` test suite and the offline `pobr-parity` tool
//! so Python (`pipeline/runtime/v3_lock.py`), Node (`web/scripts/package-wasm.mjs`), and Rust
//! enforce one identical canonical input digest and receipt contract.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::sha256_hex;

pub const PREPARED_RECEIPT_SCHEMA: &str = "pobr-prepared-data/v1";
pub const PREPARED_RECEIPT_REL: &str = "generated/prepared-receipt.json";
pub const COMPILER_INPUTS_TAG: &str = "pobr-v3-inputs-v1";
const V3_LOCK_SCHEMA: &str = "pobr-data-lock/v3";
const FORBIDDEN_V3_OUTPUT_PINS: [&str; 3] = ["snapshot_manifest", "runtime_identity", "release_id"];

fn is_hex64(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn check_no_symlink_components(base: &Path, target: &Path) -> Result<(), String> {
    let rel = target.strip_prefix(base).map_err(|e| {
        format!(
            "path {} is outside {}: {e}",
            target.display(),
            base.display()
        )
    })?;
    let mut current = base.to_path_buf();
    for component in rel.components() {
        current.push(component);
        let meta = std::fs::symlink_metadata(&current)
            .map_err(|e| format!("stat {}: {e}", current.display()))?;
        if meta.file_type().is_symlink() {
            return Err(format!("symlink not allowed: {}", current.display()));
        }
    }
    Ok(())
}

fn read_regular_file(path: &Path) -> Result<Vec<u8>, String> {
    let meta =
        std::fs::symlink_metadata(path).map_err(|e| format!("stat {}: {e}", path.display()))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(format!("expected regular file: {}", path.display()));
    }
    std::fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))
}

fn walk_matching_files(
    root: &Path,
    dir: &Path,
    suffix: &str,
    hashes: &mut BTreeMap<String, String>,
) -> Result<usize, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("read {}: {e}", dir.display()))?;
    let mut children: Vec<PathBuf> = entries
        .map(|entry| entry.map(|item| item.path()))
        .collect::<Result<_, _>>()
        .map_err(|e| format!("read {}: {e}", dir.display()))?;
    children.sort_unstable();
    let mut count = 0usize;
    for path in children {
        let meta = std::fs::symlink_metadata(&path)
            .map_err(|e| format!("stat {}: {e}", path.display()))?;
        if meta.file_type().is_symlink() {
            return Err(format!("symlink in v3 compiler inputs: {}", path.display()));
        }
        if meta.is_dir() {
            count += walk_matching_files(root, &path, suffix, hashes)?;
        } else if meta.is_file()
            && path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(suffix))
        {
            let rel = path
                .strip_prefix(root)
                .map_err(|e| format!("strip prefix {}: {e}", path.display()))?
                .to_str()
                .ok_or_else(|| format!("non-UTF-8 path: {}", path.display()))?
                .replace(std::path::MAIN_SEPARATOR, "/");
            let bytes =
                std::fs::read(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
            hashes.insert(rel, sha256_hex(&bytes));
            count += 1;
        }
    }
    Ok(count)
}

/// Deterministic SHA-256 of tracked PoBR sources and rules that compile a v3 snapshot.
///
/// Matches `pipeline/runtime/v3_lock.py::compiler_inputs_sha256` and
/// `web/scripts/package-wasm.mjs`:
/// `sha256(compact_json(["pobr-v3-inputs-v1", sorted_rel_path_to_sha256]))`.
pub fn compiler_inputs_sha256(repo_root: &Path) -> Result<String, String> {
    let mut hashes = BTreeMap::new();
    for rel in [
        "Cargo.toml",
        "Cargo.lock",
        "rust-toolchain.toml",
        "tools/pobr-pack/Cargo.toml",
        "crates/pobr-data/Cargo.toml",
        "data/overlay-common/local_mods.json",
        "data/overlay-common/special_mods.json",
    ] {
        let path = repo_root.join(rel);
        check_no_symlink_components(repo_root, &path)?;
        let bytes = read_regular_file(&path)?;
        hashes.insert(rel.to_owned(), sha256_hex(&bytes));
    }
    for (rel_dir, suffix) in [
        ("rules", ".json"),
        ("tools/pobr-pack/src", ".rs"),
        ("crates/pobr-data/src", ".rs"),
    ] {
        let dir = repo_root.join(rel_dir);
        check_no_symlink_components(repo_root, &dir)?;
        let meta = std::fs::symlink_metadata(&dir)
            .map_err(|e| format!("missing v3 compiler input directory {rel_dir}: {e}"))?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(format!("invalid v3 compiler input directory: {rel_dir}"));
        }
        let count = walk_matching_files(repo_root, &dir, suffix, &mut hashes)?;
        if count == 0 {
            return Err(format!("empty v3 compiler input directory: {rel_dir}"));
        }
    }
    let encoded = serde_json::to_vec(&(COMPILER_INPUTS_TAG, hashes))
        .map_err(|e| format!("encode v3 compiler inputs: {e}"))?;
    Ok(sha256_hex(&encoded))
}

/// Resolves the expected runtime identity from `lock_path`.
///
/// - For active `pobr-data-lock/v3` locks (input-only; derived output pins are rejected),
///   verifies `<data_dir>/generated/prepared-receipt.json` against `lock_path`, current
///   compiler inputs, and `<data_dir>/manifest.json`.
/// - For historical `pobr-data-lock/v2` locks or explicit `POBR_SNAPSHOT_LOCK` temporary
///   overrides (`{"runtime_identity": "..."}`), returns the declared `runtime_identity`.
pub fn resolve_lock_identity(
    lock_path: &Path,
    data_dir: &Path,
    repo_root: &Path,
) -> Result<String, String> {
    let lock_bytes = read_regular_file(lock_path)?;
    let lock: Value = serde_json::from_slice(&lock_bytes)
        .map_err(|e| format!("parse {}: {e}", lock_path.display()))?;
    let Some(lock_obj) = lock.as_object() else {
        return Err(format!(
            "lock must be a JSON object: {}",
            lock_path.display()
        ));
    };

    if lock_obj.get("schema").and_then(Value::as_str) == Some(V3_LOCK_SCHEMA) {
        let forbidden: Vec<&str> = FORBIDDEN_V3_OUTPUT_PINS
            .into_iter()
            .filter(|key| lock_obj.contains_key(*key))
            .collect();
        if !forbidden.is_empty() {
            return Err(format!(
                "active v3 lock must not pin derived outputs ({}): {}",
                forbidden.join(", "),
                lock_path.display()
            ));
        }
        let version = lock["target"]["game_patch"]
            .as_str()
            .ok_or_else(|| format!("missing target.game_patch in {}", lock_path.display()))?;
        let receipt_path = data_dir.join(PREPARED_RECEIPT_REL);
        check_no_symlink_components(data_dir, &receipt_path).map_err(|e| {
            format!(
                "missing or unsafe v3 prepared data receipt ({}): {e}; run `mise run data:prepare`",
                receipt_path.display()
            )
        })?;
        let receipt_bytes = read_regular_file(&receipt_path).map_err(|e| {
            format!(
                "missing v3 prepared data receipt ({}): {e}; run `mise run data:prepare`",
                receipt_path.display()
            )
        })?;
        let receipt: Value = serde_json::from_slice(&receipt_bytes)
            .map_err(|e| format!("parse {}: {e}", receipt_path.display()))?;
        if receipt["schema"].as_str() != Some(PREPARED_RECEIPT_SCHEMA) {
            return Err(
                "invalid v3 prepared data receipt schema; run `mise run data:prepare`".into(),
            );
        }
        if receipt["data_version"].as_str() != Some(version) {
            return Err(
                "prepared data receipt version differs from active lock; run `mise run data:prepare`"
                    .into(),
            );
        }
        let expected_lock_sha = sha256_hex(&lock_bytes);
        if receipt["lock_sha256"].as_str() != Some(expected_lock_sha.as_str()) {
            return Err(
                "prepared data is stale relative to pipeline/data.lock.json; run `mise run data:prepare`"
                    .into(),
            );
        }
        let expected_inputs = compiler_inputs_sha256(repo_root)?;
        if receipt["compiler_inputs_sha256"].as_str() != Some(expected_inputs.as_str()) {
            return Err(
                "prepared data is stale relative to rules/ or pobr-pack; run `mise run data:prepare`"
                    .into(),
            );
        }
        let manifest_path = data_dir.join("manifest.json");
        check_no_symlink_components(data_dir, &manifest_path)?;
        let manifest_bytes = read_regular_file(&manifest_path)?;
        let expected_manifest_bytes =
            receipt["snapshot_manifest"]["bytes"]
                .as_u64()
                .ok_or_else(|| {
                    format!(
                        "missing snapshot_manifest.bytes in {}; run `mise run data:prepare`",
                        receipt_path.display()
                    )
                })?;
        let expected_manifest_sha = receipt["snapshot_manifest"]["sha256"]
            .as_str()
            .filter(|sha| is_hex64(sha))
            .ok_or_else(|| {
                format!(
                    "invalid snapshot_manifest.sha256 in {}; run `mise run data:prepare`",
                    receipt_path.display()
                )
            })?;
        if manifest_bytes.len() as u64 != expected_manifest_bytes
            || sha256_hex(&manifest_bytes) != expected_manifest_sha
        {
            return Err(
                "prepared data manifest differs from its prepared receipt; run `mise run data:prepare`"
                    .into(),
            );
        }
        let release_id = receipt["release_id"]
            .as_str()
            .filter(|id| is_hex64(id))
            .ok_or_else(|| {
                format!(
                    "invalid release_id in {}; run `mise run data:prepare`",
                    receipt_path.display()
                )
            })?;
        let _ = release_id;
        return receipt["runtime_identity"]
            .as_str()
            .filter(|id| is_hex64(id))
            .map(ToOwned::to_owned)
            .ok_or_else(|| {
                format!(
                    "invalid runtime_identity in {}; run `mise run data:prepare`",
                    receipt_path.display()
                )
            });
    }

    if let Some(identity) = lock_obj.get("runtime_identity").and_then(Value::as_str) {
        if !is_hex64(identity) {
            return Err(format!(
                "invalid runtime_identity in {}",
                lock_path.display()
            ));
        }
        return Ok(identity.to_owned());
    }

    Err(format!(
        "missing runtime_identity in {}",
        lock_path.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_repo(tag: &str) -> PathBuf {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "pobr-lock-receipt-{tag}-{}-{id}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn write_file(root: &Path, rel: &str, content: &[u8]) {
        let path = root.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&path, content).unwrap();
    }

    fn seed_v3_repo(tag: &str) -> (PathBuf, PathBuf, PathBuf, String) {
        let root = temp_repo(tag);
        for (rel, content) in [
            ("Cargo.toml", "[workspace]\n"),
            ("Cargo.lock", "version = 4\n"),
            ("rust-toolchain.toml", "[toolchain]\nchannel = \"1.93.0\"\n"),
            ("tools/pobr-pack/Cargo.toml", "[package]\n"),
            ("tools/pobr-pack/src/lib.rs", "pub fn pack() {}\n"),
            ("crates/pobr-data/Cargo.toml", "[package]\n"),
            (
                "crates/pobr-data/src/lib.rs",
                "pub const CONTRACT_VERSION: u32 = 1;\n",
            ),
            ("data/overlay-common/local_mods.json", "{}\n"),
            ("data/overlay-common/special_mods.json", "{}\n"),
            ("rules/common/local_mods.json", "{}\n"),
            ("rules/common/special_mods.json", "{}\n"),
            ("rules/README.md", "docs ignored\n"),
        ] {
            write_file(&root, rel, content.as_bytes());
        }
        let lock_bytes =
            br#"{"schema":"pobr-data-lock/v3","target":{"game":"poe2","game_patch":"1.0.0.4.3","realm":"international"}}"#;
        write_file(&root, "pipeline/data.lock.json", lock_bytes);
        let manifest_bytes = br#"{"schema_version":3,"poe_version":"1.0.0.4.3","files":{}}"#;
        write_file(&root, "data/1.0.0.4.3/manifest.json", manifest_bytes);

        let inputs_sha = compiler_inputs_sha256(&root).unwrap();
        let identity = "a".repeat(64);
        let receipt = serde_json::json!({
            "schema": PREPARED_RECEIPT_SCHEMA,
            "data_version": "1.0.0.4.3",
            "lock_sha256": sha256_hex(lock_bytes),
            "compiler_inputs_sha256": inputs_sha,
            "snapshot_manifest": {
                "bytes": manifest_bytes.len(),
                "sha256": sha256_hex(manifest_bytes),
            },
            "runtime_identity": identity,
            "release_id": "b".repeat(64),
        });
        write_file(
            &root,
            &format!("data/1.0.0.4.3/{PREPARED_RECEIPT_REL}"),
            serde_json::to_vec(&receipt).unwrap().as_slice(),
        );
        let lock_path = root.join("pipeline/data.lock.json");
        let data_dir = root.join("data/1.0.0.4.3");
        (root, lock_path, data_dir, identity)
    }

    #[test]
    fn verifies_input_only_v3_receipt_and_rejects_staleness_manifest_drift_and_legacy_pins() {
        let (root, lock_path, data_dir, identity) = seed_v3_repo("main");
        assert_eq!(
            resolve_lock_identity(&lock_path, &data_dir, &root).unwrap(),
            identity
        );

        // Docs under rules/ do not affect compiler_inputs_sha256.
        write_file(&root, "rules/README.md", b"updated docs\n");
        assert_eq!(
            resolve_lock_identity(&lock_path, &data_dir, &root).unwrap(),
            identity
        );

        // Mutating rules/ fails closed.
        write_file(&root, "rules/common/special_mods.json", b"{\"x\":1}\n");
        assert!(
            resolve_lock_identity(&lock_path, &data_dir, &root)
                .unwrap_err()
                .contains("stale relative to rules/ or pobr-pack")
        );
        write_file(&root, "rules/common/special_mods.json", b"{}\n");

        // Mutating rust-toolchain.toml fails closed.
        write_file(
            &root,
            "rust-toolchain.toml",
            b"[toolchain]\nchannel = \"1.94.0\"\n",
        );
        assert!(
            resolve_lock_identity(&lock_path, &data_dir, &root)
                .unwrap_err()
                .contains("stale relative to rules/ or pobr-pack")
        );
        write_file(
            &root,
            "rust-toolchain.toml",
            b"[toolchain]\nchannel = \"1.93.0\"\n",
        );

        // Mutating data/<ver>/manifest.json fails closed.
        let orig_manifest = std::fs::read(data_dir.join("manifest.json")).unwrap();
        write_file(&root, "data/1.0.0.4.3/manifest.json", b"{\"tampered\":1}");
        assert!(
            resolve_lock_identity(&lock_path, &data_dir, &root)
                .unwrap_err()
                .contains("manifest differs from its prepared receipt")
        );
        write_file(&root, "data/1.0.0.4.3/manifest.json", &orig_manifest);

        // Active v3 lock carrying legacy output pins is rejected.
        let pinned_v3 = root.join("pipeline/pinned-v3.lock.json");
        std::fs::write(
            &pinned_v3,
            format!(
                r#"{{"schema":"pobr-data-lock/v3","target":{{"game_patch":"1.0.0.4.3"}},"runtime_identity":"{}"}}"#,
                "a".repeat(64)
            ),
        )
        .unwrap();
        assert!(
            resolve_lock_identity(&pinned_v3, &data_dir, &root)
                .unwrap_err()
                .contains("must not pin derived outputs")
        );

        // Explicit temporary POBR_SNAPSHOT_LOCK override (no schema) still works.
        let override_lock = root.join("snapshot-override.json");
        let override_id = "c".repeat(64);
        std::fs::write(
            &override_lock,
            format!(r#"{{"runtime_identity":"{override_id}"}}"#),
        )
        .unwrap();
        assert_eq!(
            resolve_lock_identity(&override_lock, &data_dir, &root).unwrap(),
            override_id
        );

        std::fs::remove_dir_all(&root).ok();
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinks_in_compiler_inputs_and_receipt() {
        use std::os::unix::fs::symlink;

        let (root, lock_path, data_dir, _) = seed_v3_repo("symlink");
        symlink(
            root.join("rules/README.md"),
            root.join("rules/common/link.json"),
        )
        .unwrap();
        assert!(
            resolve_lock_identity(&lock_path, &data_dir, &root)
                .unwrap_err()
                .contains("symlink")
        );
        std::fs::remove_file(root.join("rules/common/link.json")).unwrap();

        let receipt_path = data_dir.join(PREPARED_RECEIPT_REL);
        let outside = root.join("outside-receipt.json");
        std::fs::rename(&receipt_path, &outside).unwrap();
        symlink(&outside, &receipt_path).unwrap();
        assert!(
            resolve_lock_identity(&lock_path, &data_dir, &root)
                .unwrap_err()
                .contains("symlink")
        );

        std::fs::remove_dir_all(&root).ok();
    }
}
