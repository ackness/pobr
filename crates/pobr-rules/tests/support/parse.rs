//! Shared test support: loads the real parser rules from the repo's data directory
//! (compiled once, reused by every test), providing the engine-backed `parse_mod` / `ctx`.
//!
//! Since the legacy hand-written parser was removed, tests exercise the same
//! data-driven engine as production. This module shares its loading logic with
//! `pobr-core`'s `test-rules` feature helper, but exists standalone because a crate's
//! own integration tests can't enable that crate's own feature (dev-deps already
//! pull in serde_json).

use std::sync::LazyLock;

#[path = "../../src/parse/mod_parser/test_data.rs"]
mod test_data;
#[allow(unused_imports)]
pub use test_data::{test_constants, test_data_dir, test_monster_scaling, test_skill_type_table};

use pobr_data::catalog::parser_rules::{ModParserRulesDoc, SpecialModsDef, SpecialTemplateDef};
use pobr_rules::parse::mod_parser::{
    CompiledParserRules, ParseCtx, ParseError, ParseOutcome, parse_mod_engine,
};

/// Loads a special_mods data file (missing file → empty; the caller handles fallback).
fn load_special(rel: &str) -> Vec<SpecialTemplateDef> {
    let path = test_data_dir().join(rel);
    let Ok(json) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let def: SpecialModsDef = serde_json::from_str(&json).expect("deserialize special_mods");
    def.entries
}

static RULES: LazyLock<std::sync::Arc<CompiledParserRules>> = LazyLock::new(|| {
    let path = test_data_dir().join("overlay/mod_parser_rules.json");
    let json = std::fs::read_to_string(&path).expect("read mod_parser_rules.json");
    let doc: ModParserRulesDoc = serde_json::from_str(&json).expect("deserialize the rule table");
    // special_mods has two layers (same order as pobr-gamedata's `load_ruleset`): the
    // version-agnostic curated layer `data/overlay-common/` (relative to the version
    // directory as `../overlay-common/`) forms the base, the version layer overrides /
    // appends by id, then derived / vendor are appended.
    let mut special = load_special("../overlay-common/special_mods.json");
    for v in load_special("overlay/special_mods.json") {
        match special.iter_mut().find(|e| e.id == v.id) {
            Some(slot) => *slot = v,
            None => special.push(v),
        }
    }
    special.extend(load_special("generated/special_derived.json"));
    let vendor = load_special("generated/special_vendor.json");
    std::sync::Arc::new(
        CompiledParserRules::compile_for_tables_with_vendor(
            &doc,
            &special,
            &vendor,
            &Default::default(),
            test_skill_type_table(),
        )
        .expect("compile the rule table"),
    )
});

/// A [`pobr_rules::session::CalculationSession`] wired up with the real engine rules and
/// the imported monster table (a later `with_config` replaces the constants).
#[allow(dead_code)]
pub fn session(input: pobr_calc::calc::MinimalInput) -> pobr_rules::session::CalculationSession {
    let mut s = pobr_rules::session::CalculationSession::new(input);
    s.set_parser_rules(RULES.clone());
    s.set_constants(test_constants());
    s
}

/// A parse context wired up with the real rules.
#[allow(dead_code)]
pub fn ctx() -> ParseCtx<'static> {
    ParseCtx::with_engine(&RULES)
}

/// Engine-backed single-line parse (signature matches the historical
/// `pobr_rules::parse::mod_parser::parse_mod`; the engine never returns `Err` — unrecognized
/// text becomes a whole-line Unsupported).
#[allow(dead_code)]
pub fn parse_mod(text: &str) -> Result<ParseOutcome, ParseError> {
    Ok(parse_mod_engine(text, &RULES))
}

/// Gives `cfg` the imported per-level monster table
/// (`base/monster_scaling.json`): it has no Rust copy, so enemy and minion
/// stats are 0 under `RuntimeConstants::default()`.
#[allow(dead_code)]
pub fn add_game_tables(cfg: &mut pobr_calc::CalcConfig) {
    std::sync::Arc::make_mut(&mut cfg.constants).monster_scaling = test_monster_scaling();
}

/// [`add_game_tables`] for a config passed by value (`with_config`).
#[allow(dead_code)]
pub fn with_game_tables(mut cfg: pobr_calc::CalcConfig) -> pobr_calc::CalcConfig {
    add_game_tables(&mut cfg);
    cfg
}
