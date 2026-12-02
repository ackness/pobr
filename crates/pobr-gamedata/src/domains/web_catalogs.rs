//! Named read-only catalog queries served to the Web/WASM boundary directly
//! from the staged [`GameData`] snapshot without keeping a second raw copy in JS.

use pobr_data::catalog::enemy_presets::EnemyPresetsTable;
use serde::Deserialize;

use crate::{GameData, LoadError};

#[derive(Deserialize)]
struct RawConfigCatalog {
    options: Vec<serde_json::Value>,
}

fn is_not_found(error: &LoadError) -> bool {
    matches!(error, LoadError::Io { source, .. } if source.kind() == std::io::ErrorKind::NotFound)
}

impl GameData {
    /// Returns the staged `overlay/trade_catalog.json` text (with any user
    /// patch merged), validating JSON syntax without building an intermediate
    /// DOM when no patch file is present.
    pub fn trade_catalog_json(&self) -> Result<String, LoadError> {
        let path = self.overlay_path("trade_catalog.json");
        if !self.snapshot_allows(&path)? {
            return Err(LoadError::Io {
                path,
                source: std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "file not in snapshot inventory",
                ),
            });
        }
        if let Ok(rel) = path.strip_prefix(self.root()) {
            let patch_path = self.root().join("patch").join(rel);
            if self.file_exists(&patch_path) {
                let value: serde_json::Value = self.load_json_at(path.clone())?;
                return serde_json::to_string(&value)
                    .map_err(|source| LoadError::Parse { path, source });
            }
        }
        let bytes = self.read_bytes(&path).map_err(|source| LoadError::Io {
            path: path.clone(),
            source,
        })?;
        // Validate syntax with zero DOM allocation so corrupted packs still fail loudly.
        let _: serde::de::IgnoredAny =
            serde_json::from_slice(&bytes).map_err(|source| LoadError::Parse {
                path: path.clone(),
                source,
            })?;
        String::from_utf8(bytes.as_ref().to_vec()).map_err(|err| LoadError::Io {
            path,
            source: std::io::Error::new(std::io::ErrorKind::InvalidData, err),
        })
    }

    /// Loads the pack's own `overlay/config_options.json` `options` array in its
    /// original order (preserving duplicates and omitting PoBR-owned bundled
    /// calculation options, matching the Web Config panel catalog).
    pub fn raw_config_options(&self) -> Result<Vec<serde_json::Value>, LoadError> {
        let raw: RawConfigCatalog = self.load_json_at(self.overlay_path("config_options.json"))?;
        Ok(raw.options)
    }

    /// Loads `base/enemy_presets.json` when present in the snapshot; returns
    /// `Ok(None)` when absent while propagating I/O and parse errors.
    pub fn enemy_presets_optional(&self) -> Result<Option<EnemyPresetsTable>, LoadError> {
        match self.enemy_presets() {
            Ok(table) => Ok(Some(table)),
            Err(err) if is_not_found(&err) => Ok(None),
            Err(err) => Err(err),
        }
    }

    /// Loads the optional `overlay/item_class_names.json` member as raw JSON
    /// for strict identity/shape validation by the display boundary.
    pub fn item_class_names_raw(&self) -> Result<Option<serde_json::Value>, LoadError> {
        let path = self.overlay_path("item_class_names.json");
        match self.load_json_at::<serde_json::Value>(path) {
            Ok(value) => Ok(Some(value)),
            Err(err) if is_not_found(&err) => Ok(None),
            Err(err) => Err(err),
        }
    }

    /// Loads the optional `overlay/gem_descriptions.json` member as raw JSON
    /// for strict shape validation and projection.
    pub fn gem_descriptions_raw(&self) -> Result<Option<serde_json::Value>, LoadError> {
        let path = self.overlay_path("gem_descriptions.json");
        match self.load_json_at::<serde_json::Value>(path) {
            Ok(value) => Ok(Some(value)),
            Err(err) if is_not_found(&err) => Ok(None),
            Err(err) => Err(err),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use crate::GameData;

    fn memory_game(files: &[(&str, &str)]) -> GameData {
        let map: BTreeMap<String, Vec<u8>> = files
            .iter()
            .map(|(path, content)| ((*path).to_string(), content.as_bytes().to_vec()))
            .collect();
        GameData::from_memory(map)
    }

    #[test]
    fn optional_catalogs_return_none_when_absent_and_propagate_parse_errors() {
        let empty = memory_game(&[]);
        assert!(empty.enemy_presets_optional().unwrap().is_none());
        assert!(empty.item_class_names_raw().unwrap().is_none());
        assert!(empty.gem_descriptions_raw().unwrap().is_none());

        let broken = memory_game(&[
            ("base/enemy_presets.json", "{"),
            ("overlay/item_class_names.json", "{"),
            ("overlay/gem_descriptions.json", "{"),
        ]);
        assert!(broken.enemy_presets_optional().is_err());
        assert!(broken.item_class_names_raw().is_err());
        assert!(broken.gem_descriptions_raw().is_err());
    }

    #[test]
    fn raw_config_options_preserves_order_and_duplicates() {
        let game = memory_game(&[(
            "overlay/config_options.json",
            r#"{"options":[{"var":"zVar","input_type":"check"},{"var":"aVar","input_type":"check"},{"var":"zVar","input_type":"check"}]}"#,
        )]);
        let options = game.raw_config_options().unwrap();
        let vars: Vec<&str> = options
            .iter()
            .map(|entry| entry["var"].as_str().unwrap())
            .collect();
        assert_eq!(vars, ["zVar", "aVar", "zVar"]);
    }

    #[test]
    fn trade_catalog_json_validates_syntax_and_returns_raw_text() {
        let raw = r#"{"bases":[],"mods":[],"gems":[]}"#;
        let game = memory_game(&[("overlay/trade_catalog.json", raw)]);
        assert_eq!(game.trade_catalog_json().unwrap(), raw);

        let broken = memory_game(&[("overlay/trade_catalog.json", "{bad")]);
        assert!(broken.trade_catalog_json().is_err());
    }
}
