//! `overlay/special_mods.json` loader — special mod-line templates (a
//! batched data-driving of vendor ModParser's `specialModList`, a
//! hand-curated domain; schema in [`pobr_data::catalog::parser_rules`],
//! /B-4).
//!
//! Consumer: the `RuleSet.special_mods` domain → `CalcOrchestrator` compiles
//! `SpecialModRules::compile` once at build time → every ingest path goes
//! through `parse_mod_with_rules`. At that point,
//! `generated/special_derived.json` (keystone-derived) is concatenated
//! with this table's entries, and an id collision is an error.

use pobr_data::catalog::parser_rules::SpecialModsDef;

use crate::{GameData, LoadError};

impl GameData {
    /// Loads the special mod-line template table, **merging two layers**:
    /// first reads the version-independent curation layer
    /// `data/overlay-common/special_mods.json` (skipped if absent), then
    /// layers the version layer `<root>/overlay/special_mods.json` on top.
    /// The merge semantics are simple: **a version-layer entry overrides
    /// the common layer's same-id entry, everything else is appended in
    /// appearance order** (common's order is preserved, version-only
    /// entries appended after). Hand-curated vendor-semantics fixes go in
    /// the common layer, so new data-version directories inherit them
    /// automatically, without a per-version manual migration
    /// (`docs/version-bump-architecture.md` P1-3).
    ///
    /// Both layers missing → `Ok(None)` (convention: a missing table →
    /// the RuleSet domain is None, parsing falls back to the hardcoded
    /// path). Either layer having broken JSON still propagates as usual; a
    /// missing common-layer file is the normal case (a soft degradation,
    /// not an error).
    pub fn special_mods(&self) -> Result<Option<SpecialModsDef>, LoadError> {
        let common = match self.overlay_common_path("special_mods.json") {
            Some(path) => self.load_special_mods_at(path)?,
            None => None,
        };
        let version = self.load_special_mods_at(self.overlay_path("special_mods.json"))?;
        Ok(match (common, version) {
            (None, None) => None,
            (Some(def), None) | (None, Some(def)) => Some(def),
            (Some(common), Some(version)) => Some(merge_special_layers(common, version)),
        })
    }

    /// Reads a `special_mods`-schema file as an `Option`: NotFound → `None`
    /// (a soft degradation), other errors propagate. `load_json_at` still
    /// layers the user patch on top.
    fn load_special_mods_at(
        &self,
        path: std::path::PathBuf,
    ) -> Result<Option<SpecialModsDef>, LoadError> {
        match self.load_json_at::<SpecialModsDef>(path) {
            Ok(def) => Ok(Some(def)),
            Err(LoadError::Io { ref source, .. })
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }

    /// Loads the keystone-derived special table
    /// (`generated/special_derived.json`, adapter output; same schema as
    /// `special_mods/v1`). A missing table returns `Ok(None)` (a
    /// transition state before C-1 lands); broken JSON still propagates.
    pub fn special_derived(&self) -> Result<Option<SpecialModsDef>, LoadError> {
        match self.load_json_at::<SpecialModsDef>(self.generated_path("special_derived.json")) {
            Ok(def) => Ok(Some(def)),
            Err(LoadError::Io { ref source, .. })
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }

    /// Loads the batch-vendor-extracted special table
    /// (`generated/special_vendor.json`, batch V0; PoB2-derived compatibility
    /// data imported from the RePoE owner package; same schema as
    /// `special_mods/v1`). A missing table returns `Ok(None)`;
    /// broken JSON still propagates.
    pub fn special_vendor(&self) -> Result<Option<SpecialModsDef>, LoadError> {
        match self.load_json_at::<SpecialModsDef>(self.generated_path("special_vendor.json")) {
            Ok(def) => Ok(Some(def)),
            Err(LoadError::Io { ref source, .. })
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }

    /// Entry IDs present in `patch/generated/special_vendor.json` so user-patched
    /// vendor entries stay in the primary tier above PoBR's native Rust rules.
    pub fn patched_special_vendor_ids(
        &self,
    ) -> Result<std::collections::BTreeSet<String>, LoadError> {
        let patch_path = self
            .root()
            .join("patch")
            .join("generated/special_vendor.json");
        if !self.snapshot_allows(&patch_path)? || !self.file_exists(&patch_path) {
            return Ok(std::collections::BTreeSet::new());
        }
        let bytes = self
            .read_bytes(&patch_path)
            .map_err(|source| LoadError::Io {
                path: patch_path.clone(),
                source,
            })?;
        let value: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|source| LoadError::Parse {
                path: patch_path,
                source,
            })?;
        Ok(value["entries"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| e["id"].as_str().map(str::to_owned))
            .collect())
    }
}

/// Merges the two curation layers: `common` (a version-independent
/// baseline) with `version` (version-specific overrides) layered on top,
/// overridden/appended entry by entry by `id` (a special_mods
/// specialization of [`crate::paths::merge_by_key`]).
fn merge_special_layers(common: SpecialModsDef, version: SpecialModsDef) -> SpecialModsDef {
    SpecialModsDef {
        entries: crate::paths::merge_by_key(common.entries, version.entries, |e| &e.id),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use pobr_data::CONTRACT_VERSION;

    use crate::{GameData, LoadError, sha256_hex};

    #[test]
    fn patched_special_vendor_ids_fails_closed_on_tampered_schema_3_manifest() {
        let vendor_json = br#"{"entries":[]}"#.to_vec();
        let patch_json = br#"{"entries":[{"id":"patched_id"}]}"#.to_vec();
        let manifest = serde_json::json!({
            "schema_version": 3,
            "poe_version": "test",
            "languages": [],
            "contract_version": CONTRACT_VERSION,
            "domains": { "base": [], "overlay": [], "generated": ["special_vendor"] },
            "files": { "generated/special_vendor.json": sha256_hex(&vendor_json) }
        });

        // Valid manifest + present patch returns the patched ID.
        let valid = GameData::from_memory(BTreeMap::from([
            (
                "manifest.json".into(),
                serde_json::to_vec(&manifest).unwrap(),
            ),
            ("generated/special_vendor.json".into(), vendor_json),
            (
                "patch/generated/special_vendor.json".into(),
                patch_json.clone(),
            ),
        ]));
        assert_eq!(
            valid.patched_special_vendor_ids().unwrap(),
            std::collections::BTreeSet::from(["patched_id".to_string()])
        );

        // Tampered file against schema-3 manifest must return LoadError::Integrity even when
        // patch/generated/special_vendor.json exists (or is absent).
        let tampered_with_patch = GameData::from_memory(BTreeMap::from([
            (
                "manifest.json".into(),
                serde_json::to_vec(&manifest).unwrap(),
            ),
            (
                "generated/special_vendor.json".into(),
                br#"{"entries":[{"id":"tampered"}]}"#.to_vec(),
            ),
            ("patch/generated/special_vendor.json".into(), patch_json),
        ]));
        assert!(matches!(
            tampered_with_patch.patched_special_vendor_ids(),
            Err(LoadError::Integrity { .. })
        ));

        let tampered_without_patch = GameData::from_memory(BTreeMap::from([
            (
                "manifest.json".into(),
                serde_json::to_vec(&manifest).unwrap(),
            ),
            (
                "generated/special_vendor.json".into(),
                br#"{"entries":[{"id":"tampered"}]}"#.to_vec(),
            ),
        ]));
        assert!(matches!(
            tampered_without_patch.patched_special_vendor_ids(),
            Err(LoadError::Integrity { .. })
        ));
    }
}
