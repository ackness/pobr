use super::BuildData;

impl pobr_rules::skill_env::ParserRulesLookup for BuildData {
    fn parser_rules(&self) -> Option<&pobr_rules::parse::mod_parser::CompiledParserRules> {
        self.parser_rules.as_deref()
    }
}

impl pobr_rules::skill_env::StatMapLookup for BuildData {
    fn stat_map_catalog(&self) -> Option<&pobr_rules::rules::stat_map_engine::StatMapCatalog> {
        self.stat_map_catalog.as_deref()
    }
}
