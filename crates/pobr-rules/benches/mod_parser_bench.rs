//! Median-latency benchmark for the parser engine.
//!
//! Two groups:
//! 1. `parse_corpus_engine`: line-by-line parse throughput over a fixed corpus (single parser;
//!    the legacy one has been removed);
//! 2. `compile_rules`: the one-time cost of ParserRules → CompiledParserRules (including
//!    building the aho-corasick automaton) — a load-time, not hot-path, cost.
//!
//! Run: `cargo bench -p pobr-rules --features benchmarks --bench mod_parser_bench`

use criterion::{Criterion, criterion_group, criterion_main};
use pobr_data::catalog::parser_rules::ModParserRulesDoc;
use pobr_rules::parse::mod_parser::{CompiledParserRules, parse_mod_engine};

#[path = "../src/parse/mod_parser/test_data.rs"]
mod test_data;

fn load_doc() -> ModParserRulesDoc {
    let path = test_data::test_data_dir().join("overlay/mod_parser_rules.json");
    let json = std::fs::read_to_string(&path).expect("read mod_parser_rules.json");
    serde_json::from_str(&json).expect("deserialize the rule table")
}

/// Sample both recognized and unsupported lines from the parser's oracle corpus.
fn corpus() -> Vec<String> {
    let golden: serde_json::Value =
        serde_json::from_str(include_str!("../tests/fixtures/modcache_golden.json"))
            .expect("parse the modifier cache fixture");
    let entries = golden["entries"]
        .as_array()
        .expect("modifier cache entries");
    assert!(
        entries.len() >= 1000,
        "expected at least 1000 modifier lines"
    );
    (0..1000)
        .map(|index| {
            entries[index * entries.len() / 1000]["text"]
                .as_str()
                .expect("modifier cache line")
                .to_owned()
        })
        .collect()
}

fn bench_parse(c: &mut Criterion) {
    let doc = load_doc();
    let table = test_data::test_skill_type_table();
    let weapons = Default::default();
    let compile = |doc| CompiledParserRules::compile_for_tables(doc, &[], &weapons, table.clone());
    let rules = compile(&doc).expect("compile the rule table");
    let lines = corpus();

    let mut group = c.benchmark_group("mod_parser");
    group.bench_function("parse_corpus_engine", |b| {
        b.iter(|| {
            for line in &lines {
                let _ = std::hint::black_box(parse_mod_engine(std::hint::black_box(line), &rules));
            }
        })
    });
    group.finish();

    c.bench_function("compile_rules", |b| {
        b.iter(|| std::hint::black_box(compile(std::hint::black_box(&doc))))
    });
}

criterion_group!(benches, bench_parse);
criterion_main!(benches);
