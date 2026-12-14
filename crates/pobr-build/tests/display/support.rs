//! Shared rules + runtime constants test helper for display/detail tests.
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::{Arc, LazyLock};

use pobr_build::BuildData;
use pobr_data::catalog::RuntimeConstants;
use pobr_data::catalog::monster_scaling::MonsterScalingTable;
use pobr_gamedata::{GameData, data_version, repo_data_root};
use pobr_rules::parse::mod_parser::{
    CompiledParserRules, ParseCtx, ParseError, ParseOutcome, parse_mod_engine,
};
use pobr_rules::session::CalculationSession;

pub fn test_data_dir() -> PathBuf {
    repo_data_root().join(data_version())
}

static GAME_DATA: LazyLock<GameData> = LazyLock::new(|| GameData::new(test_data_dir()));

static BUILD_DATA: LazyLock<BuildData> =
    LazyLock::new(|| BuildData::load(&GAME_DATA).expect("load build data"));

pub fn build_data() -> &'static BuildData {
    &BUILD_DATA
}

static RULES: LazyLock<Arc<CompiledParserRules>> =
    LazyLock::new(|| BUILD_DATA.parser_rules.clone().expect("parser_rules"));

pub fn test_monster_scaling() -> MonsterScalingTable {
    GAME_DATA
        .monster_scaling()
        .expect("monster_scaling")
        .clone()
}

pub fn test_constants() -> RuntimeConstants {
    pobr_build::load_runtime_constants(&GAME_DATA).expect("runtime constants")
}

pub fn session(input: pobr_calc::calc::MinimalInput) -> CalculationSession {
    let mut s = CalculationSession::new(input);
    s.set_parser_rules(RULES.clone());
    s.set_constants(test_constants());
    s
}

pub fn ctx() -> ParseCtx<'static> {
    ParseCtx::with_engine(&RULES)
}

pub fn parse_mod(text: &str) -> Result<ParseOutcome, ParseError> {
    Ok(parse_mod_engine(text, &RULES))
}

pub fn add_game_tables(cfg: &mut pobr_calc::CalcConfig) {
    Arc::make_mut(&mut cfg.constants).monster_scaling = test_monster_scaling();
}

pub fn with_game_tables(mut cfg: pobr_calc::CalcConfig) -> pobr_calc::CalcConfig {
    add_game_tables(&mut cfg);
    cfg
}
