//! BuildRaw round-trip golden regression (the edit view has no parity target to check against).
//!
//! Hard contract (gate): for every `<Item>` text block in current real builds,
//! `parse(build_raw(parse(x))) == parse(x)` (a semantic fixed point).
//!
//! Corpus = every `<Item>` block embedded in
//! the decoded imports in `examples/reference-builds/current/builds`, covering
//! rare/unique/jewel, the Implicits header, `{enchant}{rune}`/`{fractured}`/`{desecrated}`
//! annotations, Sockets/Rune, defence items, catalysts and other real-world shapes.
//!
//! Byte contract (a report, not a gate): prints a byte-diff count between
//! `build_raw(parse(x))` and normalized x; trending to zero is the aspiration,
//! but PoB2's own BuildRaw doesn't guarantee byte-stability either, so this
//! isn't hard-asserted.

use pobr_build::decode_pob_code;
use pobr_item::ItemDraft;

use crate::current_builds::code_paths;

/// Extracts every `<Item ...>...</Item>` item text block from decoded build XML.
///
/// A PoB XML `<Item>`'s body is HTML-escaped item text (`&apos;`, etc.) plus
/// a trailing `<ModRange/>` child element. Extraction takes the plain-text
/// span from `<Item ...>` up to the first `<` (a child element or closing
/// tag) and unescapes it.
fn extract_item_blocks(xml: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut rest = xml;
    while let Some(open) = rest.find("<Item ") {
        let after_open = &rest[open..];
        // Skip past the opening tag itself to `>`.
        let Some(gt) = after_open.find('>') else {
            break;
        };
        let body_start = open + gt + 1;
        let body_region = &rest[body_start..];
        // Item text runs up to the first embedded child element (`<ModRange`/`</Item`).
        let text_end = body_region.find('<').unwrap_or(body_region.len());
        let raw_text = &body_region[..text_end];
        let unescaped = unescape_xml(raw_text);
        if unescaped.contains("Rarity:") {
            blocks.push(unescaped);
        }
        // Advance past the end of this Item.
        let Some(close) = body_region.find("</Item>") else {
            break;
        };
        rest = &body_region[close + "</Item>".len()..];
    }
    blocks
}

fn unescape_xml(s: &str) -> String {
    s.replace("&apos;", "'")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// Collects the corpus: every Item block from every build.
fn corpus() -> Vec<(String, String)> {
    let mut out = Vec::new();
    let paths = code_paths();
    assert_eq!(paths.len(), 28, "expected the full current build corpus");
    for (name, path) in paths {
        let code = std::fs::read_to_string(path).expect("read build code");
        let xml = decode_pob_code(&code).expect("decode build code");
        let blocks = extract_item_blocks(&xml);
        assert!(!blocks.is_empty(), "{name}: no item blocks");
        for (i, block) in blocks.into_iter().enumerate() {
            out.push((format!("{name}#{i}"), block));
        }
    }
    out
}

#[test]
fn semantic_fixpoint_roundtrip_all_real_items() {
    let mut failures = Vec::new();
    let corpus = corpus();
    assert!(
        corpus.len() >= 100,
        "expected ≥100 real item blocks, got {}",
        corpus.len()
    );
    let mut exact = 0usize;
    let mut diff = 0usize;

    for (id, raw) in &corpus {
        let Ok(d1) = ItemDraft::parse(raw) else {
            failures.push(format!("{id}: initial parse failed"));
            continue;
        };
        let rebuilt = d1.build_raw();
        if normalize(raw) == normalize(&rebuilt) {
            exact += 1;
        } else {
            diff += 1;
        }
        let Ok(d2) = ItemDraft::parse(&rebuilt) else {
            failures.push(format!("{id}: re-parse of build_raw failed"));
            continue;
        };
        if d1 != d2 {
            failures.push(format!(
                "{id}: NOT a fixpoint\n--- d1.build_raw ---\n{rebuilt}\n--- d2.build_raw ---\n{}",
                d2.build_raw()
            ));
        }
    }

    eprintln!(
        "[build_raw byte-diff report] exact={exact} diff={diff} total={}",
        corpus.len()
    );

    if !failures.is_empty() {
        let shown: Vec<_> = failures.iter().take(5).collect();
        panic!(
            "{} / {} item blocks failed semantic-fixpoint roundtrip; first {}:\n{}",
            failures.len(),
            corpus.len(),
            shown.len(),
            shown
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join("\n\n")
        );
    }
}

fn normalize(s: &str) -> Vec<String> {
    s.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}
