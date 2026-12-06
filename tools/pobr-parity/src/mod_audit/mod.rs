//! Offline modifier-rule validation and source-wide parser audit
//! (`pobr-parity mod-audit`).
//!
//! Absorbed from the retired `tools/precompile-mods` tool after `parsed_mods.json`
//! and the parse-coverage ratchet were removed.

pub mod audit;
pub mod check;

use std::path::Path;

use pobr_gamedata::GameData;
use pobr_rules::parse::mod_parser::CompiledParserRules;
use serde::Serialize;

/// Compile engine rules from `data_dir`'s game data (the parse-rule tables plus
/// the special channel), matching `BuildData::load`.
pub fn compile_parser_rules(data_dir: &Path) -> Result<CompiledParserRules, String> {
    let data = GameData::new(data_dir);

    let doc = data
        .mod_parser_rules()
        .map_err(|e| format!("failed to load mod_parser_rules.json: {e}"))?
        .ok_or_else(|| {
            format!(
                "{} is missing overlay/mod_parser_rules.json -- cannot audit without parse rules",
                data_dir.display()
            )
        })?;
    let ruleset = data
        .load_ruleset()
        .map_err(|e| format!("failed to load ruleset (special entries): {e}"))?;
    let (special_primary, special_vendor) = ruleset.special_mod_slices();
    let weapon_types = pobr_data::catalog::WeaponTypeTable(
        data.weapon_types()
            .map_err(|e| format!("failed to load weapon_types.json: {e}"))?,
    );
    CompiledParserRules::compile_for_tables_with_vendor(
        &doc,
        special_primary,
        special_vendor,
        &weapon_types,
        data.skill_type_table().map_err(|e| e.to_string())?.clone(),
    )
    .map_err(|e| format!("parser rule compilation failed: {e:?}"))
}

/// Stable pretty JSON with two-space indent and a trailing newline.
pub fn serialize_pretty_stable<T: Serialize>(value: &T) -> Result<String, String> {
    let mut json =
        serde_json::to_string_pretty(value).map_err(|e| format!("serialization failed: {e}"))?;
    json.push('\n');
    Ok(json)
}
