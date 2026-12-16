//! Test-only rule-loading helper (-T8 A2, `feature = "test-rules"`).
//!
//! pobr-core itself is zero-I/O and doesn't depend on serde_json (per
//! CLAUDE.md: I/O is contained to pobr-gamedata alone). This module
//! **compiles only under the `test-rules` feature**, where it makes an
//! exception to pull in serde_json + fs and read the parser rule files from
//! the repo's `data/<version>/`, compiling them into [`CompiledParserRules`]
//! — so downstream integration tests (in separate crates) can grab the
//! rules when threading the A2 engine path, without each test duplicating
//! its own loading logic. Production builds never enable this feature, so
//! the zero-I/O invariant is unaffected.
//!
//! The loading logic matches `tests/parser_dual_run.rs::load_rules` (same
//! rules, same special-channel concatenation) — this is that logic
//! extracted for reuse.

use pobr_data::catalog::parser_rules::{ModParserRulesDoc, SpecialModsDef, SpecialTemplateDef};

use super::{compiled::CompiledParserRules, test_data_dir};

/// Loads one special_mods data file (a missing file yields empty, handled by
/// the concatenation on the caller side).
fn load_special(rel: &str) -> Vec<SpecialTemplateDef> {
    let path = test_data_dir().join(rel);
    let Ok(json) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let def: SpecialModsDef = serde_json::from_str(&json).expect("deserialize special_mods");
    def.entries
}

/// Loads and compiles a complete [`CompiledParserRules`] from the
/// repository's data directory (the six parser rule tables plus the special
/// channel concatenation), for downstream integration tests to thread the
/// A2 engine path.
///
/// Reads `overlay/mod_parser_rules.json` + `../overlay-common/special_mods.json`
/// (with optional `overlay/special_mods.json` overrides by id) +
/// `generated/special_derived.json` + `generated/special_vendor.json` (the
/// same sources, in the same order, as pobr-gamedata's `load_ruleset`; a
/// missing special file concatenates as empty, and id conflicts fail fast in
/// [`CompiledParserRules::compile_with_special`]). Missing or unparsable
/// files panic directly (this is a test environment; the repo's data
/// package is always present).
pub fn test_compiled_rules() -> CompiledParserRules {
    // The rules name skill types; load_ruleset installs the package's table first.
    let path = test_data_dir().join("overlay/mod_parser_rules.json");
    let json = std::fs::read_to_string(&path).expect("read mod_parser_rules.json");
    let doc: ModParserRulesDoc = serde_json::from_str(&json).expect("deserialize the rule table");
    let mut special = load_special("../overlay-common/special_mods.json");
    for entry in load_special("overlay/special_mods.json") {
        match special.iter_mut().find(|e| e.id == entry.id) {
            Some(slot) => *slot = entry,
            None => special.push(entry),
        }
    }
    special.extend(load_special("generated/special_derived.json"));
    let vendor = load_special("generated/special_vendor.json");
    CompiledParserRules::compile_for_tables_with_vendor(
        &doc,
        &special,
        &vendor,
        &Default::default(),
        super::test_data::test_skill_type_table(),
    )
    .expect("compile the rule table")
}

/// Compile the small authored rule tables, independently of any release snapshot.
#[allow(dead_code)]
pub fn synthetic_compiled_rules() -> CompiledParserRules {
    let dir = super::test_data::synthetic_pack_dir();
    let doc: ModParserRulesDoc = serde_json::from_str(
        &std::fs::read_to_string(dir.join("overlay/mod_parser_rules.json")).unwrap(),
    )
    .unwrap();
    let special: SpecialModsDef = serde_json::from_str(
        &std::fs::read_to_string(dir.join("overlay/special_mods.json")).unwrap(),
    )
    .unwrap();
    CompiledParserRules::compile_for_tables(
        &doc,
        &special.entries,
        &Default::default(),
        super::test_data::synthetic_skill_type_table(),
    )
    .unwrap()
}
