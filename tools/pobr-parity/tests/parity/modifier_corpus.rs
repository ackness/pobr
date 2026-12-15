//! Parser coverage for item, jewel and allocated passive text in the current builds.

use std::path::Path;

use pobr_build::BuildData;
use pobr_parity::corpus::{CorpusLine, LineSource, build_report_engine};

fn collect_corpus_lines(dir: &Path, data: &BuildData) -> Vec<CorpusLine> {
    let build = super::import(dir).build;
    let build_id = dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("?")
        .to_string();
    let mut lines = Vec::new();
    let push_item = |item: &pobr_data::item::Item, src: LineSource, lines: &mut Vec<CorpusLine>| {
        for text in item
            .implicit_texts
            .iter()
            .chain(item.modifier_texts.iter())
            .chain(item.enchant_texts.iter())
        {
            let t = text.trim();
            if !t.is_empty() {
                lines.push(CorpusLine {
                    text: t.to_string(),
                    source: src,
                    build_id: build_id.clone(),
                });
            }
        }
    };
    let mut item_slots: Vec<_> = build.items.iter().collect();
    item_slots.sort_by_key(|(slot, _)| slot.id());
    for (_, item) in item_slots {
        push_item(item, LineSource::Item, &mut lines);
    }
    // Preserve imported text coverage when activation is deferred until the
    // selected tree data is available. This is a parser corpus, not an assertion
    // that every stored socket is active in the calculation.
    for jewel in build
        .jewel_items()
        .chain(build.granted_socket_jewels.iter().map(|(_, item, _)| item))
    {
        push_item(jewel, LineSource::Jewel, &mut lines);
    }
    // Allocated tree-node stats (with `\n`-wrapped lines flattened out -- same convention as pobr_tree::split_lines).
    // Note: this corpus classifies **individual lines**, but tree-side production has a
    // wrapped-line-merging fallback (combine_wrapped), so the Partial/Unsupported figures
    // here are an **upper bound** on the production gap.
    for node_id in &build.tree.allocated_nodes {
        let Some(def) = data.passive_nodes.get(&node_id.0) else {
            continue;
        };
        for stat in &def.stats {
            for line in stat.split('\n') {
                let t = line.trim();
                if !t.is_empty() {
                    lines.push(CorpusLine {
                        text: t.to_string(),
                        source: LineSource::Passive,
                        build_id: build_id.clone(),
                    });
                }
            }
        }
    }
    lines
}

#[test]
fn corpus_unsupported_report() {
    let data = super::parity_data().full_data();
    let lines: Vec<_> = super::current_builds()
        .iter()
        .flat_map(|dir| collect_corpus_lines(dir, data))
        .collect();
    for source in [LineSource::Item, LineSource::Passive, LineSource::Jewel] {
        assert!(
            lines.iter().any(|line| line.source == source),
            "missing {source:?} lines"
        );
    }

    let rules = data.parser_rules.as_deref().expect("current parser rules");
    let report = build_report_engine(&lines, rules);
    assert_eq!(report.total_lines, lines.len());
    assert_eq!(
        report.parsed + report.partial + report.unsupported,
        lines.len()
    );
    assert!(report.parsed > 0);

    eprintln!(
        "Current corpus: {} lines, {} parsed, {} partial, {} unsupported, {} dropped tags",
        report.total_lines,
        report.parsed,
        report.partial,
        report.unsupported,
        report.total_dropped_tags
    );
    for gap in report.gap_templates.iter().take(20) {
        eprintln!(
            "{:?} ({} builds, {} lines): {}",
            gap.class, gap.builds_hit, gap.total_count, gap.template
        );
    }
}
