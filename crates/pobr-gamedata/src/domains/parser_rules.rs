//! `overlay/mod_parser_rules.json` loader — the ModParser rule six-table
//! set (special excluded) + the §1.7 small lookup tables, schema in
//! [`pobr_data::catalog::parser_rules`]
//!
//! Data source: vendor PoB2 `Modules/ModParser.lua` (schema id
//! `mod_parser_rules/v1`), PoB2-derived compatibility data imported from
//! the RePoE owner package. Consumer = the data-driven
//! scan engine (`CompiledParserRules::compile` lives in pobr-core; this
//! loader has zero semantics, zero compilation, keeping the I/O boundary —
//! gamedata only loads). Actually populating `RuleSet.parser_rules` is a
//! wiring-up concern; this loader lands with the data first.

use pobr_data::catalog::parser_rules::ModParserRulesDoc;

use crate::{GameData, LoadError};

impl GameData {
    /// Loads the ModParser rule tables (always resolved under `overlay/`).
    /// Returns `Ok(None)` when the file is missing (an old data pack
    /// without this overlay domain) — the consumer behaves as "the data
    /// engine is unavailable" (the dual-run framework can only use
    /// Legacy, backward compatible); other I/O / parse errors still
    /// propagate, not silenced.
    pub fn mod_parser_rules(&self) -> Result<Option<ModParserRulesDoc>, LoadError> {
        match self.load_json_at::<ModParserRulesDoc>(self.overlay_path("mod_parser_rules.json")) {
            Ok(doc) => Ok(Some(doc)),
            Err(LoadError::Io { ref source, .. })
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::GameData;

    /// A missing file (an old data pack) → `Ok(None)`, backward compatible.
    #[test]
    fn missing_file_returns_none() {
        let dir = std::env::temp_dir().join(format!(
            "pobr-gamedata-parser-rules-missing-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let loaded = GameData::new(&dir).mod_parser_rules().unwrap();
        assert!(loaded.is_none());
    }
}
