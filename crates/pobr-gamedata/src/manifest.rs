//! Manifest loading and immutable runtime snapshot validation.
//!
//! Schemas 1/2 preserve legacy domain layouts; schema 3 adds required file hashes.
//! The manifest lives at the version root and is never overlaid by user patches.

use pobr_data::CONTRACT_VERSION;
use pobr_data::catalog::{CATALOG_SCHEMA_VERSION, DataManifest};
use sha2::{Digest, Sha256};

use crate::{GameData, LoadError};

/// Lowercase hex SHA-256 of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Only the contract declaration; every other field is ignored, so this reads
/// manifests of any envelope shape.
#[derive(serde::Deserialize)]
struct ContractDeclaration {
    #[serde(default)]
    contract_version: Option<u32>,
}

/// Refuses a manifest declaring a data contract other than this build's.
/// A schema-3 manifest that declares none is refused by `validate_snapshot`;
/// bytes that don't even have the declaration's shape are left to the full parse.
fn check_contract(path: &std::path::Path, bytes: &[u8]) -> Result<(), LoadError> {
    let Ok(ContractDeclaration {
        contract_version: Some(declared),
    }) = serde_json::from_slice(bytes)
    else {
        return Ok(());
    };
    if declared == CONTRACT_VERSION {
        return Ok(());
    }
    Err(LoadError::Integrity {
        path: path.to_owned(),
        message: format!(
            "data contract mismatch: the package declares contract_version {declared}, \
             this PoBR build implements data contract {CONTRACT_VERSION}; pin a data \
             package built for contract {CONTRACT_VERSION} in pipeline/data.lock.json \
             (its producer depends on pobr-data at a contract/{CONTRACT_VERSION}.<m> tag)"
        ),
    })
}

/// The text cached for a failed snapshot, which is re-raised as
/// [`LoadError::Integrity`]: an integrity error keeps only its message, so the
/// re-raised error carries the "invalid data snapshot" prefix once.
fn cached_message(error: LoadError) -> String {
    match error {
        LoadError::Integrity { message, .. } => message,
        other => other.to_string(),
    }
}

impl GameData {
    /// Loads the data-pack envelope (a v1 flat `domains` is automatically
    /// filed under the `base` section).
    ///
    /// The data-contract declaration is read on its own first, so a package
    /// built for another contract — whose envelope may no longer parse as this
    /// build's [`DataManifest`] — is reported as a contract mismatch.
    pub fn manifest(&self) -> Result<DataManifest, LoadError> {
        let path = self.root().join("manifest.json");
        let bytes = self.read_bytes(&path).map_err(|source| LoadError::Io {
            path: path.clone(),
            source,
        })?;
        check_contract(&path, &bytes)?;
        serde_json::from_slice(&bytes).map_err(|source| LoadError::Parse { path, source })
    }

    /// Enemy debuff and combat rules described for 1.0+ patch families (`major >= 1`).
    /// A missing manifest, a historical tree label or an unknown patch cannot opt into them.
    pub fn uses_1_0_enemy_rules(&self) -> Result<bool, LoadError> {
        let valid_digits =
            |part: &str| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit());
        let no_leading_zero = |part: &str| part.len() == 1 || !part.starts_with('0');
        Ok(self.snapshot_manifest()?.is_some_and(|manifest| {
            let mut parts = manifest.poe_version.split('.').peekable();
            let (Some(major_str), Some(minor_str)) = (parts.next(), parts.next()) else {
                return false;
            };
            if !valid_digits(major_str)
                || !no_leading_zero(major_str)
                || !valid_digits(minor_str)
                || !no_leading_zero(minor_str)
            {
                return false;
            }
            let Ok(major) = major_str.parse::<u32>() else {
                return false;
            };
            if major < 1 {
                return false;
            }
            while let Some(part) = parts.next() {
                let digits = if parts.peek().is_none() {
                    part.strip_suffix(|c: char| c.is_ascii_lowercase())
                        .unwrap_or(part)
                } else {
                    part
                };
                if !valid_digits(digits) {
                    return false;
                }
            }
            true
        }))
    }

    /// Checks the immutable snapshot before any optional-domain fallbacks.
    /// Schemas 1/2 retain legacy missing-domain compatibility. Schema 3 requires
    /// every declared file and verifies original bytes before user patches merge.
    pub fn validate_manifest(&self) -> Result<DataManifest, LoadError> {
        self.snapshot_manifest()?
            .cloned()
            .ok_or_else(|| LoadError::Io {
                path: self.root().join("manifest.json"),
                source: std::io::Error::new(std::io::ErrorKind::NotFound, "missing manifest"),
            })
    }

    /// The manifest is optional for legacy standalone domain loaders. Present
    /// manifests are validated once, including all hashes, before any domain can
    /// degrade to an optional fallback. Clones share the same immutable inventory.
    pub(crate) fn snapshot_manifest(&self) -> Result<Option<&DataManifest>, LoadError> {
        match self.snapshot.get_or_init(|| match self.manifest() {
            Err(LoadError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
                Ok(None)
            }
            Err(error) => Err(cached_message(error)),
            Ok(manifest) => self
                .validate_snapshot(manifest)
                .map(Some)
                .map_err(cached_message),
        }) {
            Ok(manifest) => Ok(manifest.as_ref()),
            Err(message) => Err(LoadError::Integrity {
                path: self.root().join("manifest.json"),
                message: message.clone(),
            }),
        }
    }

    pub(crate) fn snapshot_allows(&self, path: &std::path::Path) -> Result<bool, LoadError> {
        let Some(manifest) = self.snapshot_manifest()? else {
            return Ok(true);
        };
        if manifest.schema_version < 3 {
            return Ok(true);
        }
        // Shared curation is outside the sealed version directory on disk,
        // and uses the same relative key in the in-memory backend.
        if self
            .overlay_common_path("")
            .is_some_and(|common| path.starts_with(common))
        {
            return Ok(true);
        }
        let relative = self.memory_key(path);
        Ok(relative == "manifest.json"
            || relative.starts_with("patch/")
            || manifest.files.contains_key(&relative))
    }

    fn validate_snapshot(&self, manifest: DataManifest) -> Result<DataManifest, LoadError> {
        let invalid = |message| LoadError::Integrity {
            path: self.root().join("manifest.json"),
            message,
        };
        if !(1..=CATALOG_SCHEMA_VERSION).contains(&manifest.schema_version) {
            return Err(invalid(format!(
                "unsupported schema {}",
                manifest.schema_version
            )));
        }
        if manifest.poe_version.trim().is_empty() {
            return Err(invalid("empty data version".into()));
        }
        if manifest.schema_version < 3 {
            return Ok(manifest);
        }
        if manifest.contract_version.is_none() {
            return Err(invalid(format!(
                "the manifest declares no contract_version; this PoBR build implements \
                 data contract {CONTRACT_VERSION}: pin a data package built for it in \
                 pipeline/data.lock.json"
            )));
        }
        if manifest.files.is_empty() {
            return Err(invalid(
                "schema 3 requires a nonempty file inventory".into(),
            ));
        }
        for (file, digest) in &manifest.files {
            let parts: Vec<_> = file.split('/').collect();
            if parts.len() < 2
                || !matches!(parts[0], "base" | "overlay" | "generated" | "i18n")
                || parts
                    .iter()
                    .any(|part| part.is_empty() || *part == "." || *part == "..")
                || file.contains(['\\', ':'])
                || !file.ends_with(".json")
            {
                return Err(invalid(format!("unsafe snapshot path: {file}")));
            }
            if digest.len() != 64
                || !digest
                    .bytes()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            {
                return Err(invalid(format!("invalid SHA-256 for {file}")));
            }
            let path = self.root().join(file);
            let bytes = self
                .read_bytes(&path)
                .map_err(|source| LoadError::Io { path, source })?;
            if !self.prechecked && sha256_hex(&bytes) != *digest {
                return Err(invalid(format!("SHA-256 mismatch: {file}")));
            }
        }
        for (section, domains) in [
            ("base", &manifest.domains.base),
            ("overlay", &manifest.domains.overlay),
            ("generated", &manifest.domains.generated),
        ] {
            for domain in domains {
                if !manifest
                    .files
                    .contains_key(&format!("{section}/{domain}.json"))
                {
                    return Err(invalid(format!(
                        "declared domain lacks an inventory entry: {section}/{domain}"
                    )));
                }
            }
        }
        for language in &manifest.languages {
            let prefix = format!("i18n/{language}/");
            if !manifest.files.keys().any(|file| file.starts_with(&prefix)) {
                return Err(invalid(format!(
                    "declared language lacks files: {language}"
                )));
            }
        }
        Ok(manifest)
    }
}

#[cfg(test)]
mod tests {
    use super::sha256_hex;
    use crate::GameData;
    use pobr_data::CONTRACT_VERSION;
    use std::collections::BTreeMap;

    fn strict_files() -> BTreeMap<String, Vec<u8>> {
        let quality = br#"{"effects":[]}"#.to_vec();
        let manifest = serde_json::json!({
            "schema_version": 3, "poe_version": "test", "languages": [],
            "contract_version": CONTRACT_VERSION,
            "domains": { "base": [], "overlay": ["gem_quality_stats"], "generated": [] },
            "files": { "overlay/gem_quality_stats.json": sha256_hex(&quality) }
        });
        BTreeMap::from([
            (
                "manifest.json".into(),
                serde_json::to_vec(&manifest).unwrap(),
            ),
            ("overlay/gem_quality_stats.json".into(), quality),
        ])
    }

    #[test]
    fn languages_come_from_the_manifest_or_the_i18n_directories() {
        let words = br#"{"Doom":"Fato"}"#.to_vec();
        let mut files = strict_files();
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&files["manifest.json"]).unwrap();
        manifest["languages"] = serde_json::json!(["zh-TW", "aa"]);
        manifest["files"]["i18n/zh-TW/words.json"] = sha256_hex(&words).into();
        manifest["files"]["i18n/aa/words.json"] = sha256_hex(&words).into();
        files.insert(
            "manifest.json".into(),
            serde_json::to_vec(&manifest).unwrap(),
        );
        files.insert("i18n/zh-TW/words.json".into(), words.clone());
        files.insert("i18n/aa/words.json".into(), words.clone());
        assert_eq!(GameData::from_memory(files).languages(), ["zh-TW", "aa"]);
        let bare = BTreeMap::from([
            ("i18n/zh-TW/words.json".to_string(), words.clone()),
            ("i18n/aa/stat_lines.json".to_string(), b"[]".to_vec()),
            ("i18n/aa/words.json".to_string(), words),
            ("base/stats.json".to_string(), b"[]".to_vec()),
        ]);
        assert_eq!(GameData::from_memory(bare).languages(), ["aa", "zh-TW"]);
    }

    /// `strict_files` with `contract_version` set (or removed for `None`).
    fn with_contract(version: Option<serde_json::Value>) -> BTreeMap<String, Vec<u8>> {
        let mut files = strict_files();
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&files["manifest.json"]).unwrap();
        match version {
            Some(version) => manifest["contract_version"] = version,
            None => {
                manifest.as_object_mut().unwrap().remove("contract_version");
            }
        }
        files.insert(
            "manifest.json".into(),
            serde_json::to_vec(&manifest).unwrap(),
        );
        files
    }

    /// A package built for this contract loads and reports the version it declares.
    #[test]
    fn a_matching_contract_version_loads() {
        let data = GameData::from_memory(with_contract(Some(pobr_data::CONTRACT_VERSION.into())));
        let manifest = data.validate_manifest().unwrap();
        assert_eq!(manifest.contract_version, Some(pobr_data::CONTRACT_VERSION));
    }

    /// A package declaring another contract is refused, before any domain loads,
    /// with both numbers and the way out in the message.
    #[test]
    fn a_mismatched_contract_version_is_refused() {
        for declared in [pobr_data::CONTRACT_VERSION + 1, 0] {
            let data = GameData::from_memory(with_contract(Some(declared.into())));
            let message = data.validate_manifest().unwrap_err().to_string();
            assert!(
                message.contains(&format!("declares contract_version {declared}"))
                    && message.contains(&format!(
                        "implements data contract {}",
                        pobr_data::CONTRACT_VERSION
                    ))
                    && message.contains("pipeline/data.lock.json"),
                "{message}"
            );
            assert!(data.identity().is_err());
            assert_eq!(
                message.matches("invalid data snapshot").count(),
                1,
                "{message}"
            );
        }
    }

    /// A package from another contract whose envelope no longer parses as this
    /// build's manifest still gets the contract guidance, not a parse error.
    #[test]
    fn a_mismatched_contract_is_reported_before_the_envelope_parses() {
        let manifest = serde_json::json!({
            "contract_version": pobr_data::CONTRACT_VERSION + 1,
            "schema_version": "four", "domains": 7,
        });
        let files = BTreeMap::from([(
            "manifest.json".to_string(),
            serde_json::to_vec(&manifest).unwrap(),
        )]);
        let data = GameData::from_memory(files);
        let direct = data.manifest().unwrap_err();
        std::assert_matches!(direct, crate::LoadError::Integrity { .. }, "{direct}");
        let message = data.validate_manifest().unwrap_err().to_string();
        assert!(message.contains("data contract mismatch"), "{message}");
        assert_eq!(
            message.matches("invalid data snapshot").count(),
            1,
            "{message}"
        );
    }

    /// A schema-3 manifest must declare its contract: one without it (a package
    /// from before contracts were versioned) is refused before any domain loads.
    #[test]
    fn an_absent_contract_version_is_refused() {
        let data = GameData::from_memory(with_contract(None));
        let message = data.validate_manifest().unwrap_err().to_string();
        assert!(
            message.contains("declares no contract_version")
                && message.contains(&format!("implements data contract {CONTRACT_VERSION}")),
            "{message}"
        );
        assert!(data.identity().is_err());
    }

    #[test]
    fn strict_snapshot_rejects_missing_or_changed_quality() {
        let files = strict_files();
        GameData::from_memory(files.clone())
            .validate_manifest()
            .unwrap();
        let mut missing = files.clone();
        missing.remove("overlay/gem_quality_stats.json");
        assert!(GameData::from_memory(missing).validate_manifest().is_err());
        let mut changed = files;
        changed.insert("overlay/gem_quality_stats.json".into(), b"{}".to_vec());
        let err = GameData::from_memory(changed)
            .validate_manifest()
            .unwrap_err();
        assert!(err.to_string().contains("SHA-256 mismatch"));
    }

    /// A pack the caller says it has checked is still structurally validated, and
    /// keeps the identity the unchecked loader gives it; only the byte comparison
    /// is left out.
    #[test]
    fn a_prechecked_pack_skips_only_the_digest_comparison() {
        let files = strict_files();
        let checked = GameData::from_memory_prechecked(files.clone());
        checked.validate_manifest().unwrap();
        assert_eq!(
            checked.identity().unwrap(),
            GameData::from_memory(files.clone()).identity().unwrap()
        );
        // A changed file is the caller's to catch; the loader no longer hashes it.
        let mut changed = files.clone();
        changed.insert("overlay/gem_quality_stats.json".into(), b"{}".to_vec());
        GameData::from_memory_prechecked(changed)
            .validate_manifest()
            .unwrap();
        // A listed file that is missing, and a malformed inventory, still fail.
        let mut missing = files.clone();
        missing.remove("overlay/gem_quality_stats.json");
        assert!(
            GameData::from_memory_prechecked(missing)
                .validate_manifest()
                .is_err()
        );
        let mut malformed: serde_json::Value =
            serde_json::from_slice(&files["manifest.json"]).unwrap();
        malformed["files"]["overlay/gem_quality_stats.json"] = "NOT-A-DIGEST".into();
        let mut bad_inventory = files;
        bad_inventory.insert(
            "manifest.json".into(),
            serde_json::to_vec(&malformed).unwrap(),
        );
        assert!(
            GameData::from_memory_prechecked(bad_inventory)
                .validate_manifest()
                .is_err()
        );
    }

    /// Data contract 1.3: `overlay/gem_descriptions.json` (English gem
    /// descriptions; the web reads it, the engine does not) is an optional
    /// game member. A snapshot that lists it as an overlay domain loads as
    /// before, and one without it (`strict_files`) is unchanged.
    #[test]
    fn the_optional_gem_descriptions_member_is_accepted_or_absent() {
        let member = "overlay/gem_descriptions.json";
        let descriptions = br#"{"_meta":{"game_patch":"test"},"scopes":{
            "GemEffects.SupportText":{"FasterAttackSupport":"Supports [Attack|Attacks]. "},
            "ActiveSkills.Description":{"ground_slam":"Slams the ground."}}}"#
            .to_vec();
        let mut files = strict_files();
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&files["manifest.json"]).unwrap();
        manifest["domains"]["overlay"] =
            serde_json::json!(["gem_descriptions", "gem_quality_stats"]);
        manifest["files"][member] = sha256_hex(&descriptions).into();
        files.insert(
            "manifest.json".into(),
            serde_json::to_vec(&manifest).unwrap(),
        );
        files.insert(member.into(), descriptions);
        with_backends("gem-descriptions", files, |data| {
            assert!(data.validate_manifest().unwrap().files.contains_key(member));
            assert!(data.gem_quality_stats().unwrap().is_some());
            data.identity().unwrap();
        });
        let absent = GameData::from_memory(strict_files());
        assert!(
            !absent
                .validate_manifest()
                .unwrap()
                .files
                .contains_key(member)
        );
        assert!(absent.gem_quality_stats().unwrap().is_some());
    }

    #[test]
    fn strict_snapshot_validates_original_bytes_before_user_patch() {
        let mut files = strict_files();
        files.insert(
            "patch/overlay/gem_quality_stats.json".into(),
            b"{\"effects\":[]}".to_vec(),
        );
        GameData::from_memory(files).validate_manifest().unwrap();
    }

    fn with_backends(tag: &str, files: BTreeMap<String, Vec<u8>>, check: impl Fn(&GameData)) {
        check(&GameData::from_memory(files.clone()));
        let root = std::env::temp_dir().join(format!(
            "pobr-gamedata-inventory-{tag}-{}",
            std::process::id()
        ));
        let version = root.join("test");
        for (name, bytes) in files {
            let path = if name.starts_with("overlay-common/") {
                root.join(name)
            } else {
                version.join(name)
            };
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        check(&GameData::new(version));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn strict_inventory_controls_direct_loads_fallbacks_and_tree_enumeration() {
        let mut files = strict_files();
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&files["manifest.json"]).unwrap();
        manifest["files"]["base/passive_trees/listed.json"] = sha256_hex(b"[]").into();
        files.insert(
            "manifest.json".into(),
            serde_json::to_vec(&manifest).unwrap(),
        );
        files.insert("base/passive_trees/listed.json".into(), b"[]".to_vec());
        for name in [
            "base/passive_trees/unlisted.json",
            "base/stats.json",
            "stats.json",
        ] {
            files.insert(name.into(), b"[]".to_vec());
        }
        files.insert(
            "overlay/stat_descriptions.json".into(),
            b"invalid JSON".to_vec(),
        );
        files.insert(
            "i18n/zh-TW/words.json".into(),
            br#"{"hidden":"value"}"#.to_vec(),
        );
        files.insert(
            "overlay/example.json".into(),
            br#"{"value":"unlisted"}"#.to_vec(),
        );
        files.insert(
            "overlay-common/example.json".into(),
            br#"{"value":"common"}"#.to_vec(),
        );
        files.insert(
            "patch/overlay/gem_quality_stats.json".into(),
            br#"{"effects":[{"effect_id":"Patched","stats":[]}]}"#.to_vec(),
        );
        with_backends("closed", files, |data| {
            // Domain calls enforce the inventory without a prior explicit validate.
            assert_eq!(
                data.gem_quality_stats().unwrap().unwrap().effects[0].effect_id,
                "Patched"
            );
            assert!(data.stat_descriptions().unwrap().is_none());
            assert!(data.word_names("zh-TW").unwrap().is_empty());
            std::assert_matches!(
                data.stats(),
                Err(crate::LoadError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound
            );
            assert_eq!(data.available_tree_versions(), ["listed"]);
            assert!(data.passive_nodes_versioned("listed").unwrap().is_some());
            assert!(data.passive_nodes_versioned("unlisted").unwrap().is_none());
            let common: serde_json::Value = data.load_overlay_or_common("example.json").unwrap();
            assert_eq!(common["value"], "common");
            assert_eq!(data.validate_manifest().unwrap().schema_version, 3);
        });
    }

    #[test]
    fn direct_optional_loads_cannot_hide_broken_inventory() {
        for missing in [true, false] {
            let mut files = strict_files();
            if missing {
                files.remove("overlay/gem_quality_stats.json");
            } else {
                files.insert("overlay/gem_quality_stats.json".into(), b"{}".to_vec());
            }
            with_backends(if missing { "missing" } else { "changed" }, files, |data| {
                std::assert_matches!(
                    data.gem_quality_stats(),
                    Err(crate::LoadError::Integrity { .. })
                );
                // This loader probes existence before reading, and must still fail.
                std::assert_matches!(
                    data.stat_descriptions(),
                    Err(crate::LoadError::Integrity { .. })
                );
            });
        }
    }

    #[test]
    fn unlisted_quality_is_absent_only_in_strict_snapshots() {
        for schema in [1, 2, 3] {
            let mut files = strict_files();
            let manifest = serde_json::json!({
                "schema_version": schema, "poe_version": "test", "languages": [],
                "contract_version": CONTRACT_VERSION,
                "domains": { "base": ["stats"] },
                "files": { "base/stats.json": sha256_hex(b"[]") }
            });
            files.insert(
                "manifest.json".into(),
                serde_json::to_vec(&manifest).unwrap(),
            );
            files.insert("base/stats.json".into(), b"[]".to_vec());
            with_backends(&format!("schema-{schema}"), files, |data| {
                assert_eq!(data.gem_quality_stats().unwrap().is_some(), schema < 3);
                assert!(data.stats().unwrap().is_empty());
            });
        }
    }

    #[test]
    fn standalone_domains_without_manifest_keep_legacy_loading() {
        let mut files = strict_files();
        files.remove("manifest.json");
        with_backends("no-manifest", files, |data| {
            assert!(data.gem_quality_stats().unwrap().is_some());
            assert!(data.validate_manifest().is_err());
        });
    }

    #[test]
    fn manifest_rejects_unknown_schema_empty_inventory_and_path_traversal() {
        for (schema, file) in [(99, None), (3, None), (3, Some("base/../../secret.json"))] {
            let files = file
                .map(|file| BTreeMap::from([(file, "0".repeat(64))]))
                .unwrap_or_default();
            let manifest = serde_json::json!({
                "schema_version": schema, "poe_version": "test", "languages": [],
                "contract_version": CONTRACT_VERSION,
                "domains": { "base": [] }, "files": files
            });
            let data = GameData::from_memory(BTreeMap::from([(
                "manifest.json".into(),
                serde_json::to_vec(&manifest).unwrap(),
            )]));
            assert!(data.validate_manifest().is_err());
        }
    }

    /// The removed native schema 4 is an unknown schema, even with a valid inventory.
    #[test]
    fn schema_4_is_rejected_as_unsupported() {
        let mut files = strict_files();
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&files["manifest.json"]).unwrap();
        manifest["schema_version"] = 4.into();
        files.insert(
            "manifest.json".into(),
            serde_json::to_vec(&manifest).unwrap(),
        );
        let error = GameData::from_memory(files)
            .validate_manifest()
            .unwrap_err();
        assert!(
            error.to_string().contains("unsupported schema 4"),
            "{error}"
        );
    }

    #[test]
    fn only_a_numeric_1_0_snapshot_selects_the_release_debuffs() {
        assert!(
            !GameData::from_memory(BTreeMap::new())
                .uses_1_0_enemy_rules()
                .unwrap()
        );
        for (patch, selected) in [
            ("1.0", true),
            ("1.0.0", true),
            ("1.0.0b", true),
            ("1.0.1c", true),
            ("1.0.0.1b", true),
            ("1.1", true),
            ("1.1.0", true),
            ("1.1.0b", true),
            ("2.0.0", true),
            ("1.0b", false),
            ("1.0.b", false),
            ("1.0.0bb", false),
            ("1.0.0B", false),
            ("1.0.0b.1", false),
            ("1.01.0", false),
            ("01.0", false),
            ("1.0.", false),
            ("1.0.preview", false),
            ("0.5.5.10", false),
            ("0_5", false),
        ] {
            let manifest = serde_json::json!({"schema_version": 2, "poe_version": patch, "languages": [], "domains": {"base": [], "overlay": []}});
            let game = GameData::from_memory(BTreeMap::from([(
                "manifest.json".into(),
                serde_json::to_vec(&manifest).unwrap(),
            )]));
            assert_eq!(game.uses_1_0_enemy_rules().unwrap(), selected, "{patch}");
        }
    }

    #[test]
    fn legacy_snapshot_keeps_optional_domain_compatibility() {
        let manifest = br#"{"schema_version":2,"poe_version":"old","languages":[],"domains":{"base":[],"overlay":["gem_quality_stats"]}}"#;
        let data = GameData::from_memory(BTreeMap::from([(
            "manifest.json".into(),
            manifest.to_vec(),
        )]));
        data.validate_manifest().unwrap();
        assert!(data.gem_quality_stats().unwrap().is_none());
    }

    fn temp_manifest(tag: &str, json: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pobr-gamedata-manifest-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("manifest.json"), json).unwrap();
        dir
    }

    /// A v1 manifest (flat domains) loads, with every domain filed under the base section.
    #[test]
    fn loads_v1_manifest() {
        let dir = temp_manifest(
            "v1",
            r#"{"schema_version":1,"poe_version":"4.5.0.0.0","languages":[],"domains":["stats","mods"]}"#,
        );
        let manifest = GameData::new(&dir).manifest().unwrap();
        assert_eq!(manifest.schema_version, 1);
        assert_eq!(manifest.domains.base, vec!["stats", "mods"]);
        assert!(manifest.domains.overlay.is_empty());
        assert!(manifest.domains.generated.is_empty());
    }

    /// A v2 manifest (three-section domains) loads.
    #[test]
    fn loads_v2_manifest() {
        let dir = temp_manifest(
            "v2",
            r#"{"schema_version":2,"poe_version":"4.5.0.0.0","languages":["zh-TW"],
                "domains":{"base":["stats"],"overlay":["skill_stat_map"],"generated":[]}}"#,
        );
        let manifest = GameData::new(&dir).manifest().unwrap();
        assert_eq!(manifest.schema_version, 2);
        assert_eq!(manifest.domains.base, vec!["stats"]);
        assert_eq!(manifest.domains.overlay, vec!["skill_stat_map"]);
        assert!(manifest.domains.generated.is_empty());
    }
}
