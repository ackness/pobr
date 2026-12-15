//! Current tree label and unknown-node diagnostics.

use pobr_build::{Build, diagnose_tree_version, parse_build_from_code};
use pobr_data::passive_tree::{NodeId, PassiveTreeSpec};

use crate::current_builds::ICE_NOVA_CODE;

#[test]
fn current_build_captures_tree_version_and_resolves_allocations() {
    let data = super::test_data();
    let build = parse_build_from_code(ICE_NOVA_CODE).expect("import current build");
    let game = pobr_gamedata::GameData::new(pobr_gamedata::current_data_dir());
    let version = game.tree_version().expect("current tree version");
    assert_eq!(build.tree_version.as_deref(), Some(version));
    assert!(!build.tree.allocated_nodes.is_empty());
    let report = diagnose_tree_version(&build, data);
    assert_eq!(report.build_tree_version.as_deref(), Some(version));
    assert!(
        report.is_clean(),
        "unknown nodes: {:?}",
        report.unknown_nodes
    );
}

#[test]
fn detects_unknown_allocated_node_on_current_tree() {
    let data = super::test_data();
    let bogus = 4_000_000_001;
    let game = pobr_gamedata::GameData::new(pobr_gamedata::current_data_dir());
    let version = game.tree_version().expect("current tree version");
    let build = Build::new()
        .with_tree(PassiveTreeSpec {
            allocated_nodes: vec![NodeId(bogus)],
            ..Default::default()
        })
        .with_tree_version(Some(version.to_string()));
    let report = diagnose_tree_version(&build, data);
    assert!(!report.is_clean());
    assert_eq!(report.unknown_nodes, vec![bogus]);
    assert_eq!(report.build_tree_version.as_deref(), Some(version));
}
