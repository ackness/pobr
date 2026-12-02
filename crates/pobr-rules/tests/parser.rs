#![allow(clippy::all)]

#[path = "support/parse.rs"]
mod support;

#[path = "parser/mod_parser.rs"]
mod mod_parser;
#[path = "parser/parser_modcache_golden.rs"]
mod parser_modcache_golden;
#[path = "parser/special_mods_gate.rs"]
mod special_mods_gate;
#[path = "parser/special_mods_patterns.rs"]
mod special_mods_patterns;
