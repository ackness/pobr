//! A jewel's modifiers are attributed to it (`jewel.<n>`, by its place among
//! the build's jewels), and what a radius jewel grants a passive node to that
//! node, so every line of a breakdown names where it comes from.

use pobr_build::breakdown::{BREAKDOWN_STATS, stat_breakdown};
use pobr_build::{DataOrchestratorOptions, calculate_with_data_session, parse_build_from_code};

#[test]
fn every_line_of_a_jewelled_build_names_its_source() {
    let data = crate::test_data();
    // The current Ice Shot build has rare and unique passive jewels.
    let build = parse_build_from_code(include_str!(
        "../../../../examples/reference-builds/current/builds/user-2026-12-14-monk-acolyte-of-chayula-ice-shot-72cced22ce69/code.txt"
    )).expect("parse jewel source build");
    let session = calculate_with_data_session(&build, data, &DataOrchestratorOptions::default())
        .expect("calculate");
    let mut jewel_lines = 0;
    for stat in BREAKDOWN_STATS {
        let Some(breakdown) = stat_breakdown(&session, stat) else {
            continue;
        };
        for line in &breakdown.mods {
            assert!(
                line.origin_kind.is_some(),
                "{stat}: {:?} has no source",
                line.source_text
            );
            if line.origin_kind.as_deref() == Some("Jewel") {
                assert!(
                    line.origin_id
                        .as_deref()
                        .is_some_and(|id| id.starts_with("jewel."))
                );
                jewel_lines += 1;
            }
        }
    }
    assert!(jewel_lines > 0, "the jewels' own lines name them");
}

#[test]
fn from_nothings_wrapped_allocation_line_is_consumed() {
    let build = parse_build_from_code(include_str!(
        "../../../../examples/reference-builds/current/builds/user-2026-12-14-monk-acolyte-of-chayula-thunderstorm-c7dbd9cb71cb/code.txt"
    )).expect("import Thunderstorm build");
    let data = crate::test_data();
    let state = pobr_build::jewel_tree::passive_jewel_state(&build, data);
    assert!(
        state.handled_modifiers.iter().any(|line| {
            line.starts_with("Passives in Radius of Avatar of Fire can be Allocated")
                && line.ends_with("without being connected to your tree")
        }),
        "the tree should consume the joined From Nothing directive"
    );
    let session = calculate_with_data_session(&build, data, &DataOrchestratorOptions::default())
        .expect("calculate Thunderstorm");
    let unparsed = session.unsupported_modifier_texts();
    assert!(
        !unparsed
            .iter()
            .any(|line| line.contains("can be Allocated")
                || line.contains("without being connected")),
        "{unparsed:?}"
    );
}
