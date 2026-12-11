//! One real native passive fact in a controlled, independently sealed test pack.

use std::collections::BTreeMap;
use std::path::PathBuf;

use pobr_build::usage::{LineStatus, line_usage};
use pobr_build::{Build, BuildData, DataOrchestratorOptions, Diagnosis, diagnose, parse_build};
use pobr_data::catalog::{PassiveNodeDef, PassiveNodeKind, PassiveNodeVariant};
use pobr_data::native_stat::NativePassiveContext;
use pobr_data::passive_tree::{AttributeChoice, NodeId};
use pobr_gamedata::GameData;
use pobr_rules::rules::passive_stats::NativePassiveRejection as Reason;

const NODE: u32 = 62518;
const TEXT: &str = "+5% to [Resistances|Fire Resistance]";

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../pobr-data/tests/fixtures/native_passive")
}

fn pack() -> BTreeMap<String, Vec<u8>> {
    let root = fixture();
    let manifest = std::fs::read(root.join("manifest.json")).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&manifest).unwrap();
    let mut files: BTreeMap<_, _> = value["files"]
        .as_object()
        .unwrap()
        .keys()
        .map(|path| (path.clone(), std::fs::read(root.join(path)).unwrap()))
        .collect();
    files.insert("manifest.json".into(), manifest);
    files
}

fn data(parser: bool) -> BuildData {
    let mut data = BuildData::load(&GameData::from_memory(pack())).unwrap();
    assert!(
        data.parser_rules.is_none(),
        "the sealed pack has no parser catalog"
    );
    if parser {
        data.parser_rules = Some(std::sync::Arc::new(
            pobr_rules::parse::mod_parser::test_compiled_rules(),
        ));
    }
    data
}

fn build(nodes: &str) -> Build {
    let mut build = parse_build(&format!(
        r#"<PathOfBuilding2>
<Build level="1" className="Fixture"/>
<Tree activeSpec="1"><Spec nodes="{nodes}"/></Tree>
</PathOfBuilding2>"#
    ))
    .unwrap();
    // The imported default quest rewards are deliberately absent in this baseline.
    build.config.global_modifier_texts.clear();
    build
}

fn run(build: &Build, data: &BuildData) -> Diagnosis {
    diagnose(
        build,
        data,
        &DataOrchestratorOptions {
            inject_character_base: false,
            ..Default::default()
        },
    )
    .unwrap()
}

fn synthetic_node(skill: u32, stats: &[&str]) -> PassiveNodeDef {
    serde_json::from_value(serde_json::json!({
        "skill":skill,"id":format!("synthetic_{skill}"),"kind":"normal","stats":stats
    }))
    .unwrap()
}

#[test]
fn native_passive_pack_allocation_full_calculation_and_ledger_without_parser() {
    let data = data(false);
    let allocated = build("62518");
    let baseline = run(&build(""), &data);
    assert_eq!(baseline.session.output().fire_resistance, 0.0);
    let diagnosis = run(&allocated, &data);
    assert_eq!(diagnosis.session.output().fire_resistance, 5.0);
    assert!(diagnosis.unparsed_lines.is_empty());
    assert!(diagnosis.session.native_passive_diagnostics().is_empty());
    let modifiers = diagnosis.session.mods_named("FireResistance");
    assert_eq!(modifiers.len(), 1);
    let origin = modifiers[0].origin.as_ref().unwrap();
    assert_eq!(origin.source_id.id, "node.62518");
    assert_eq!(origin.raw_text.as_deref(), Some(TEXT));
    assert_eq!(origin.stat_id, Some("FireResistance".into()));
    let raw = origin.native_stat.as_ref().unwrap();
    assert_eq!(raw.id, "base_fire_damage_resistance_%");
    assert_eq!(raw.value, 5);
    assert_eq!(raw.provenance.stat_row, 139);
    assert_eq!(raw.provenance.passive_row, 1390);
    assert_eq!(raw.provenance.game_patch, "0.5.5.5");
    assert_eq!(data.passive_nodes[&NODE].stats, [TEXT]);
    let ledger = line_usage(&diagnosis, &allocated, &data);
    let lines: Vec<_> = ledger
        .lines
        .iter()
        .filter(|l| l.source_id.as_deref() == Some("node.62518"))
        .collect();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].status, LineStatus::Applied);
    assert_eq!(lines[0].modifiers.len(), 1);
}

#[test]
fn native_passive_is_exclusive_legacy_unchanged_and_effect_copies_share_channel() {
    for parser in [false, true] {
        let mut data = data(parser);
        let allocated = build("62518");
        assert_eq!(run(&allocated, &data).session.output().fire_resistance, 5.0);
        data.passive_nodes.insert(
            99,
            synthetic_node(99, &["100% increased effect of Small Passive Skills"]),
        );
        let diagnosis = run(&build("62518,99"), &data);
        assert_eq!(diagnosis.session.output().fire_resistance, 10.0);
        let mods = diagnosis.session.mods_named("FireResistance");
        assert_eq!(mods.len(), 2, "base plus existing scaled delta");
        assert!(
            mods.iter()
                .all(|m| m.origin.as_ref().unwrap().native_stat.is_some())
        );
        data.passive_nodes.get_mut(&NODE).unwrap().native_stats = None;
        let legacy = run(&allocated, &data);
        assert_eq!(
            legacy.session.output().fire_resistance,
            if parser { 5.0 } else { 0.0 }
        );
        assert!(legacy.session.native_passive_diagnostics().is_empty());
        assert_eq!(
            run(&build("62518,99"), &data)
                .session
                .output()
                .fire_resistance,
            if parser { 10.0 } else { 0.0 }
        );
    }
}

#[test]
fn native_passive_rejected_packets_keep_whole_fallback_and_reason() {
    for parser in [false, true] {
        for reason in [
            Reason::UnsupportedContext,
            Reason::BindingMismatch,
            Reason::VersionMismatch,
            Reason::InexactValue,
            Reason::IncompletePacket,
        ] {
            let mut data = data(parser);
            let packet = data
                .passive_nodes
                .get_mut(&NODE)
                .unwrap()
                .native_stats
                .as_mut()
                .unwrap();
            match reason {
                Reason::UnsupportedContext => packet.context = NativePassiveContext::Unsupported,
                Reason::BindingMismatch => packet.node_slug = "stale_definition".into(),
                Reason::VersionMismatch => packet.data_version = "old-pack".into(),
                Reason::InexactValue => packet.stats[0].value = i64::MAX,
                Reason::IncompletePacket => packet.stats.push(packet.stats[0].clone()),
                _ => unreachable!(),
            }
            let allocated = build("62518");
            let diagnosis = run(&allocated, &data);
            assert_eq!(
                diagnosis.session.output().fire_resistance,
                if parser { 5.0 } else { 0.0 },
                "{reason:?}"
            );
            let issues = diagnosis.session.native_passive_diagnostics();
            assert_eq!(issues.len(), 1);
            assert_eq!(issues[0].reason, reason);
            assert_eq!(issues[0].fallback_texts, [TEXT]);
            assert_eq!(
                issues[0].packet,
                data.passive_nodes[&NODE].native_stats.clone().unwrap()
            );
            assert!(
                diagnosis
                    .session
                    .mods_named("FireResistance")
                    .iter()
                    .all(|m| m.origin.as_ref().unwrap().native_stat.is_none())
            );
            let ledger = line_usage(&diagnosis, &allocated, &data);
            let line = ledger
                .lines
                .iter()
                .find(|l| l.source_id.as_deref() == Some("node.62518"))
                .unwrap();
            assert_eq!(
                line.status,
                if parser {
                    LineStatus::Applied
                } else {
                    LineStatus::Unparsed
                }
            );
        }
    }
}

/// The package carries a packet for every eligible node (roadmap 2.4); one
/// whose stat this engine does not map is not for it. The node is parsed from
/// its text exactly as without a packet, with no diagnostic, even when the
/// packet would also be rejected for another reason (an old tree version).
#[test]
fn native_passive_packet_with_an_unknown_stat_is_the_text_path_without_diagnostic() {
    for parser in [false, true] {
        for stale_version in [false, true] {
            let mut data = data(parser);
            let packet = data
                .passive_nodes
                .get_mut(&NODE)
                .unwrap()
                .native_stats
                .as_mut()
                .unwrap();
            packet.stats[0].id = "chaos_resistance_+_while_using_flask".into();
            if stale_version {
                packet.data_version = "old-pack".into();
            }
            let allocated = build("62518");
            let diagnosis = run(&allocated, &data);
            let mut without = data.clone();
            without.passive_nodes.get_mut(&NODE).unwrap().native_stats = None;
            let legacy = run(&allocated, &without);
            assert_eq!(
                diagnosis.session.output().fire_resistance,
                if parser { 5.0 } else { 0.0 }
            );
            assert_eq!(
                diagnosis.session.output().fire_resistance,
                legacy.session.output().fire_resistance
            );
            assert!(diagnosis.session.native_passive_diagnostics().is_empty());
            assert_eq!(diagnosis.unparsed_lines, legacy.unparsed_lines);
            assert!(
                diagnosis
                    .session
                    .mods_named("FireResistance")
                    .iter()
                    .all(|m| m.origin.as_ref().unwrap().native_stat.is_none())
            );
            let status = |d: &Diagnosis| {
                line_usage(d, &allocated, &data)
                    .lines
                    .iter()
                    .find(|l| l.source_id.as_deref() == Some("node.62518"))
                    .map(|l| l.status)
            };
            assert_eq!(status(&diagnosis), status(&legacy));
        }
    }
}

#[test]
fn native_passive_transformed_conditional_and_appended_text_never_revives_subset() {
    for parser in [false, true] {
        let mut data = data(parser);
        let def = data.passive_nodes.get_mut(&NODE).unwrap();
        def.stats = vec!["+5% to Fire Resistance while on Full Life".into()];
        let mut allocated = build("62518");
        let diagnosis = run(&allocated, &data);
        assert_eq!(diagnosis.session.output().fire_resistance, 0.0);
        assert_eq!(
            diagnosis.session.native_passive_diagnostics()[0].reason,
            Reason::BindingMismatch
        );
        if parser {
            assert!(
                !diagnosis.session.mods_named("FireResistance")[0]
                    .tags
                    .is_empty()
            );
        }
        allocated.config.conditions.insert("FullLife".into(), true);
        assert_eq!(
            run(&allocated, &data).session.output().fire_resistance,
            if parser { 5.0 } else { 0.0 }
        );
        allocated.config.conditions.clear();
        let def = data.passive_nodes.get_mut(&NODE).unwrap();
        def.stats = vec![TEXT.into(), "Unmodelled extra effect".into()];
        let diagnosis = run(&allocated, &data);
        assert_eq!(
            diagnosis.session.output().fire_resistance,
            if parser { 5.0 } else { 0.0 }
        );
        assert_eq!(
            diagnosis.session.native_passive_diagnostics()[0].fallback_texts,
            data.passive_nodes[&NODE].stats
        );
        assert!(
            diagnosis
                .unparsed_lines
                .iter()
                .any(|t| t.contains("Unmodelled extra effect"))
        );
        let def = data.passive_nodes.get_mut(&NODE).unwrap();
        def.stats = vec![TEXT.into()];
        def.variants.push(PassiveNodeVariant {
            class: "Fixture".into(),
            variant_skill: Some(123),
            name: None,
            stats: vec!["+9% to Fire Resistance".into()],
        });
        let diagnosis = run(&allocated, &data);
        assert_eq!(
            diagnosis.session.output().fire_resistance,
            if parser { 9.0 } else { 0.0 }
        );
        assert_eq!(
            diagnosis.session.native_passive_diagnostics()[0].reason,
            Reason::TransformedNode
        );
        data.passive_nodes.get_mut(&NODE).unwrap().variants.clear();
        data.passive_nodes.get_mut(&NODE).unwrap().stats.clear();
        let empty = run(&allocated, &data);
        assert_eq!(empty.session.output().fire_resistance, 0.0);
        assert_eq!(
            empty.session.native_passive_diagnostics()[0].reason,
            Reason::BindingMismatch
        );
        data.passive_nodes.get_mut(&NODE).unwrap().stats = vec![TEXT.into()];
        allocated
            .tree
            .attribute_overrides
            .insert(NodeId(NODE), AttributeChoice::Strength);
        assert_eq!(
            run(&allocated, &data).session.native_passive_diagnostics()[0].reason,
            Reason::TransformedNode
        );
    }
}

#[test]
fn native_passive_historical_requirement_and_gated_nodes_do_not_leak() {
    let mut data = data(false);
    data.versioned_passive_nodes
        .insert("old".into(), data.passive_nodes.clone());
    let allocated = build("62518").with_tree_version(Some("old".into()));
    let diagnosis = run(&allocated, &data);
    assert_eq!(diagnosis.session.output().fire_resistance, 0.0);
    assert_eq!(
        diagnosis.session.native_passive_diagnostics()[0].reason,
        Reason::VersionMismatch
    );
    for kind in [PassiveNodeKind::JewelSocket, PassiveNodeKind::Mastery] {
        data.passive_nodes.get_mut(&NODE).unwrap().kind = kind;
        let diagnosis = run(&build("62518"), &data);
        assert_eq!(diagnosis.session.output().fire_resistance, 0.0);
        assert!(diagnosis.session.mods_named("FireResistance").is_empty());
    }
    let def = data.passive_nodes.get_mut(&NODE).unwrap();
    def.kind = PassiveNodeKind::Normal;
    def.unlock_constraint = Some(pobr_data::catalog::PassiveUnlockConstraint {
        nodes: vec![],
        ascendancy: None,
    });
    let diagnosis = run(&build("62518"), &data);
    assert_eq!(diagnosis.session.output().fire_resistance, 0.0);
    assert_eq!(
        diagnosis.session.native_passive_diagnostics()[0].reason,
        Reason::UnsupportedContext
    );
}

#[test]
fn native_passive_zero_negative_and_distinct_equal_effects_remain_attributed() {
    for value in [0, -5] {
        let mut data = data(false);
        data.passive_nodes
            .get_mut(&NODE)
            .unwrap()
            .native_stats
            .as_mut()
            .unwrap()
            .stats[0]
            .value = value;
        let allocated = build("62518");
        let diagnosis = run(&allocated, &data);
        assert_eq!(diagnosis.session.output().fire_resistance, value as f64);
        assert_eq!(diagnosis.session.mods_named("FireResistance").len(), 1);
        let usage = line_usage(&diagnosis, &allocated, &data);
        let line = usage
            .lines
            .iter()
            .find(|l| l.source_id.as_deref() == Some("node.62518"))
            .unwrap();
        assert_eq!(
            line.status,
            if value == 0 {
                LineStatus::Inactive
            } else {
                LineStatus::Applied
            }
        );
        assert_eq!(line.modifiers.len(), 1);
    }
    let mut data = data(false);
    let mut other = data.passive_nodes[&NODE].clone();
    other.skill = 99;
    other.id = "synthetic_equal".into();
    let packet = other.native_stats.as_mut().unwrap();
    packet.node_id = other.skill;
    packet.node_slug = other.id.clone();
    packet.stats[0].provenance.passive_id = other.id.clone();
    data.passive_nodes.insert(99, other);
    let allocated = build("62518,99");
    let diagnosis = run(&allocated, &data);
    assert_eq!(diagnosis.session.output().fire_resistance, 10.0);
    let usage = line_usage(&diagnosis, &allocated, &data);
    assert_eq!(
        usage
            .lines
            .iter()
            .filter(|l| l.text.as_deref() == Some(TEXT))
            .count(),
        2
    );
}

#[test]
fn native_passive_loader_integrity_defaults_and_disk_memory_identity() {
    let disk = GameData::new(fixture());
    let memory = GameData::from_memory(pack());
    assert_eq!(disk.identity().unwrap(), memory.identity().unwrap());
    assert_eq!(disk.tree_version().unwrap(), "0_5");
    assert_eq!(
        disk.identity().unwrap().data_version.as_deref(),
        Some("0.5.5.5")
    );
    let production = GameData::new(pobr_gamedata::current_data_dir());
    assert_ne!(
        disk.identity().unwrap().sha256,
        production.identity().unwrap().sha256
    );
    assert_eq!(disk.passive_tree_meta().unwrap().tree, "Controlled fixture");
    assert_eq!(
        BuildData::load(&disk).unwrap().passive_nodes,
        BuildData::load(&memory).unwrap().passive_nodes
    );
    let node = &data(false).passive_nodes[&NODE];
    let mut json = serde_json::to_value(node).unwrap();
    json.as_object_mut().unwrap().remove("native_stats");
    let legacy: PassiveNodeDef = serde_json::from_value(json.clone()).unwrap();
    assert!(legacy.native_stats.is_none());
    assert!(
        serde_json::to_value(legacy)
            .unwrap()
            .get("native_stats")
            .is_none()
    );
    json["native_stats"] = serde_json::json!({"stats": "malformed"});
    assert!(serde_json::from_value::<PassiveNodeDef>(json).is_err());
    let mut corrupt = pack();
    corrupt
        .get_mut("base/passive_tree.json")
        .unwrap()
        .push(b' ');
    assert!(BuildData::load(&GameData::from_memory(corrupt)).is_err());
    let mut unlisted = pack();
    unlisted.insert(
        "overlay/mod_parser_rules.json".into(),
        b"invalid unlisted file".to_vec(),
    );
    let unlisted = GameData::from_memory(unlisted);
    assert_eq!(unlisted.identity().unwrap(), memory.identity().unwrap());
    assert!(BuildData::load(&unlisted).unwrap().parser_rules.is_none());
}

#[test]
fn native_passive_jewel_replacement_even_identical_text_invalidates_source() {
    for parser in [false, true] {
        for replacement in [Some("+9% to Fire Resistance"), Some(TEXT), None] {
            let mut data = data(parser);
            data.passive_jewels = serde_json::from_value(serde_json::json!({
                "tree_version":"controlled", "class_starts":{"fixture":"synthetic_98"},
                "ring_sizes":{},
                "conquerors":{"amanamu":{"family":"fixture","keystone":"unused"}},
                "nodes":{"replacement":{"name":"Synthetic replacement","stats":[replacement.unwrap_or(TEXT)]}},
                "families":{"fixture":{"small_replacement":replacement.map(|_| "replacement"),"attribute_additions":[]}}
            })).unwrap();
            let mut start = synthetic_node(98, &[]);
            start.x = Some(10000.0);
            start.y = Some(10000.0);
            data.passive_nodes.insert(98, start);
            let mut socket = synthetic_node(99, &[]);
            socket.kind = PassiveNodeKind::JewelSocket;
            socket.x = Some(0.0);
            socket.y = Some(0.0);
            data.passive_nodes.insert(99, socket);
            let def = data.passive_nodes.get_mut(&NODE).unwrap();
            def.x = Some(100.0);
            def.y = Some(0.0);
            let raw = "Rarity: UNIQUE\nSynthetic Jewel\nDiamond\nRadius: Very Large\nImplicits: 0\nGlorifying the defilement of 8000 souls in tribute to Amanamu\nPassives in radius are Conquered by the Abyssals\nHistoric";
            let allocated = build("62518,99")
                .with_jewels(vec![pobr_rules::parse_pob_xml_item(raw).unwrap()])
                .with_radius_jewels(vec![pobr_build::radius_jewel_from_text(99, raw).unwrap()]);
            let state = pobr_build::jewel_tree::passive_jewel_state(&allocated, &data);
            assert!(state.conquered.contains(&NODE));
            assert_eq!(state.nodes.contains_key(&NODE), replacement.is_some());
            let diagnosis = run(&allocated, &data);
            let expected = if parser {
                if replacement == Some("+9% to Fire Resistance") {
                    9.0
                } else {
                    5.0
                }
            } else {
                0.0
            };
            assert_eq!(diagnosis.session.output().fire_resistance, expected);
            assert_eq!(
                diagnosis.session.native_passive_diagnostics()[0].reason,
                Reason::TransformedNode
            );
            assert!(
                diagnosis
                    .session
                    .mods_named("FireResistance")
                    .iter()
                    .all(|m| m.origin.as_ref().unwrap().native_stat.is_none())
            );
            assert_eq!(data.passive_nodes[&NODE].stats, [TEXT]);
        }
    }
}

#[test]
fn native_passive_resealed_value_changes_identity_and_malformed_packet_fails_loading() {
    let original = GameData::from_memory(pack());
    // SHA-256 of this fixture's exact tree bytes after the one replacement below.
    // Both are synthetic contract probes, not new source values for node 62518.
    for (value, digest) in [
        (
            "7",
            "eb867459cfb9fdcc980831ec20c34e4f8ee4e15e8c9cf1c93dd20cba78b972fc",
        ),
        (
            "\"malformed\"",
            "aad99bee9daaefef0eb3434fa2b4703d61954be2562a9f4e5e6525c5d6a7bf2b",
        ),
    ] {
        let mut files = pack();
        let tree = String::from_utf8(files["base/passive_tree.json"].clone()).unwrap();
        files.insert(
            "base/passive_tree.json".into(),
            tree.replacen("\"value\": 5", &format!("\"value\": {value}"), 1)
                .into_bytes(),
        );
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&files["manifest.json"]).unwrap();
        manifest["files"]["base/passive_tree.json"] = digest.into();
        files.insert(
            "manifest.json".into(),
            serde_json::to_vec(&manifest).unwrap(),
        );
        let changed = GameData::from_memory(files);
        assert_ne!(changed.identity().unwrap(), original.identity().unwrap());
        if value == "7" {
            let data = BuildData::load(&changed).unwrap();
            assert!(data.parser_rules.is_none());
            assert_eq!(
                run(&build("62518"), &data).session.output().fire_resistance,
                7.0
            );
        } else {
            let error = BuildData::load(&changed).unwrap_err();
            std::assert_matches!(
                &error,
                pobr_gamedata::LoadError::Parse { path, .. }
                    if path.ends_with("base/passive_tree.json")
            );
            assert!(error.to_string().contains("expected i64"), "{error}");
        }
    }
}

#[test]
fn native_passive_optional_schema_and_decoded_fallback_are_distinct() {
    let original = serde_json::to_value(&data(false).passive_nodes[&NODE]).unwrap();
    for absent in [true, false] {
        let mut node = original.clone();
        if absent {
            node.as_object_mut().unwrap().remove("native_stats");
        } else {
            node["native_stats"] = serde_json::Value::Null;
        }
        let parsed: PassiveNodeDef = serde_json::from_value(node).unwrap();
        assert!(parsed.native_stats.is_none());
        assert_eq!(parsed.stats, [TEXT]);
    }
    for value in [
        serde_json::json!("5"),
        serde_json::json!(5.0),
        serde_json::json!(1.25),
        serde_json::json!(u64::MAX),
    ] {
        let mut node = original.clone();
        node["native_stats"]["stats"][0]["value"] = value.clone();
        assert!(
            serde_json::from_value::<PassiveNodeDef>(node).is_err(),
            "invalid source value {value} must not become missing or zero"
        );
    }
    for field in ["data_version", "context", "stats"] {
        let mut node = original.clone();
        node["native_stats"].as_object_mut().unwrap().remove(field);
        assert!(
            serde_json::from_value::<PassiveNodeDef>(node).is_err(),
            "{field}"
        );
    }
    let mut node = original.clone();
    node["native_stats"]["stats"][0]
        .as_object_mut()
        .unwrap()
        .remove("provenance");
    assert!(serde_json::from_value::<PassiveNodeDef>(node).is_err());

    let mut node = original;
    node["native_stats"]
        .as_object_mut()
        .unwrap()
        .remove("tree_version");
    node["native_stats"]["context"] = "future_context".into();
    node["native_stats"]["future_descriptive_metadata"] = serde_json::json!({"ignored": true});
    let parsed: PassiveNodeDef = serde_json::from_value(node).unwrap();
    assert_eq!(
        parsed.native_stats.as_ref().unwrap().context,
        NativePassiveContext::Unsupported
    );
    let mut data = data(true);
    data.passive_nodes.insert(NODE, parsed);
    let diagnosis = run(&build("62518"), &data);
    assert_eq!(diagnosis.session.output().fire_resistance, 5.0);
    assert_eq!(
        diagnosis.session.native_passive_diagnostics()[0].reason,
        Reason::UnsupportedContext
    );
    assert!(
        diagnosis
            .session
            .mods_named("FireResistance")
            .iter()
            .all(|modifier| { modifier.origin.as_ref().unwrap().native_stat.is_none() })
    );
}

/// The per-level monster table has no Rust copy, so `BuildData::load` refuses a
/// snapshot without `base/monster_scaling.json` instead of calculating every
/// enemy and minion stat as 0: absent from the inventory, or listed but missing.
#[test]
fn build_data_requires_the_monster_scaling_table() {
    let path = "base/monster_scaling.json";
    let mut unlisted = pack();
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&unlisted["manifest.json"]).unwrap();
    manifest["files"].as_object_mut().unwrap().remove(path);
    unlisted.insert(
        "manifest.json".into(),
        serde_json::to_vec(&manifest).unwrap(),
    );
    let mut missing = pack();
    missing.remove(path);
    for files in [unlisted, missing] {
        let error = BuildData::load(&GameData::from_memory(files)).unwrap_err();
        assert!(error.to_string().contains("monster_scaling"), "{error}");
    }
    assert!(
        data(false).constants.monster_scaling.is_loaded(),
        "the sealed pack ships its controlled table"
    );
}

/// A packet with a stat this engine does not map is never used, so the load
/// drops it instead of keeping it resident; mapped packets stay.
#[test]
fn the_load_keeps_only_native_packets_the_engine_maps() {
    let raw = GameData::new(pobr_gamedata::current_data_dir())
        .passive_nodes()
        .unwrap();
    let with_packet = raw
        .iter()
        .filter(|node| node.native_stats.is_some())
        .count();
    let mapped: std::collections::BTreeSet<u32> = raw
        .iter()
        .filter(|node| {
            node.native_stats
                .as_ref()
                .is_some_and(pobr_rules::ingest::passive::native_packet_known)
        })
        .map(|node| node.skill)
        .collect();
    assert!(
        mapped.len() < with_packet,
        "the current pack carries packets with unmapped stats ({} of {with_packet} mapped)",
        mapped.len()
    );
    let loaded: std::collections::BTreeSet<u32> = super::test_data()
        .passive_nodes
        .values()
        .filter(|node| node.native_stats.is_some())
        .map(|node| node.skill)
        .collect();
    assert_eq!(loaded, mapped);
}

/// Every mapped native passive node in the current pack must match the legacy
/// text parser on name, mod type, value, flags, keyword flags, and tags
/// (modulo the parser's C5 DamageType metadata tag on typed damage names).
#[test]
fn every_mapped_native_passive_in_current_pack_matches_text_parser() {
    use pobr_rules::ModTag;
    use pobr_rules::ingest::passive::{AllocatedNode, NativePassiveInput, select_native_passive};
    use pobr_rules::parse::mod_parser::{ParseCtx, ParseStatus};

    let data = super::test_data();
    let rules = data
        .parser_rules
        .as_deref()
        .expect("current pack parser rules");
    let ctx = ParseCtx::with_engine(rules);
    let mut checked_nodes = 0usize;
    let mut checked_ids = std::collections::BTreeSet::new();
    let mut mismatches = Vec::new();

    for node in data.passive_nodes.values() {
        let Some(packet) = node.native_stats.as_ref() else {
            continue;
        };
        if node.ascendancy_id.is_some() {
            continue;
        }
        let allocated = AllocatedNode {
            node_id: NodeId(node.skill),
            ascendancy: false,
            modifier_texts: node.stats.clone(),
            native: Some(NativePassiveInput {
                packet: packet.clone(),
                ineligible: None,
            }),
        };
        let native_mod = match select_native_passive(&allocated) {
            Some(Ok(m)) => m,
            Some(Err(diag)) => {
                mismatches.push(format!(
                    "node {}: native rejected: {:?}",
                    node.skill, diag.reason
                ));
                continue;
            }
            None => continue,
        };
        let stat_id = &packet.stats[0].id;
        checked_nodes += 1;
        checked_ids.insert(stat_id.clone());

        let origin = native_mod.origin.as_ref().expect("native origin");
        assert_eq!(origin.source_id.id, format!("node.{}", node.skill));
        assert_eq!(origin.native_stat.as_ref(), Some(&packet.stats[0]));

        if node.stats.len() != 1 {
            mismatches.push(format!(
                "node {} ({stat_id}): expected 1 line, got {:?}",
                node.skill, node.stats
            ));
            continue;
        }
        let parsed = ctx.parse(&node.stats[0]).unwrap();
        if parsed.status != ParseStatus::Parsed
            || parsed.unparsed.is_some()
            || parsed.mods.len() != 1
        {
            mismatches.push(format!(
                "node {} ({stat_id}) {:?}: parser status={:?} unparsed={:?} mods={}",
                node.skill,
                node.stats[0],
                parsed.status,
                parsed.unparsed,
                parsed.mods.len()
            ));
            continue;
        }
        let text_mod = &parsed.mods[0];
        let text_tags_non_dt: Vec<_> = text_mod
            .tags
            .iter()
            .filter(|t| !matches!(t, ModTag::DamageType(_)))
            .cloned()
            .collect();
        let same = native_mod.name == text_mod.name
            && native_mod.mod_type == text_mod.mod_type
            && native_mod.value == text_mod.value
            && native_mod.flags == text_mod.flags
            && native_mod.keyword_flags == text_mod.keyword_flags
            && native_mod.tags == text_tags_non_dt;
        if !same {
            mismatches.push(format!(
                "node {} ({stat_id}) {:?}: native=({}, {:?}, {:?}, flags={:?}, kw={:?}, tags={:?}) != text=({}, {:?}, {:?}, flags={:?}, kw={:?}, tags={:?})",
                node.skill,
                node.stats[0],
                native_mod.name,
                native_mod.mod_type,
                native_mod.value,
                native_mod.flags,
                native_mod.keyword_flags,
                native_mod.tags,
                text_mod.name,
                text_mod.mod_type,
                text_mod.value,
                text_mod.flags,
                text_mod.keyword_flags,
                text_tags_non_dt,
            ));
        }
    }

    assert!(
        mismatches.is_empty(),
        "native passive parity mismatches ({}):\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
    assert!(
        checked_nodes > 500 && checked_ids.len() >= 30,
        "expected broad verified passive coverage, got {checked_nodes} nodes / {} ids",
        checked_ids.len()
    );
}

/// Newly mapped native passive families (attributes, resistances, defences,
/// regen) produce real calculated output even when the text parser is absent.
#[test]
fn native_passive_newly_mapped_families_calculate_without_parser() {
    let mut no_parser = super::test_data().clone();
    no_parser.parser_rules = None;
    let sample_ids = [
        "base_strength",
        "base_dexterity",
        "base_intelligence",
        "base_cold_damage_resistance_%",
        "base_lightning_damage_resistance_%",
        "base_chaos_damage_resistance_%",
        "life_regeneration_rate_+%",
        "mana_regeneration_rate_+%",
        "physical_damage_reduction_rating_+%",
        "evasion_rating_+%",
        "maximum_energy_shield_+%",
        "block_chance_+%",
    ];
    let chosen: Vec<u32> = sample_ids
        .iter()
        .map(|stat_id| {
            no_parser
                .passive_nodes
                .values()
                .find(|n| {
                    n.kind == PassiveNodeKind::Normal
                        && n.ascendancy_id.is_none()
                        && n.unlock_constraint.is_none()
                        && n.variants.is_empty()
                        && n.native_stats
                            .as_ref()
                            .is_some_and(|p| p.stats.len() == 1 && p.stats[0].id == *stat_id)
                })
                .unwrap_or_else(|| panic!("expected a node for {stat_id} in current pack"))
                .skill
        })
        .collect();
    let nodes_csv = chosen
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let active_tree = pobr_gamedata::GameData::new(pobr_gamedata::current_data_dir())
        .tree_version()
        .unwrap();
    let build_current = |nodes: &str| {
        let mut b = build(nodes);
        b.tree_version = Some(active_tree.to_string());
        b
    };
    let baseline = run(&build_current(""), &no_parser);
    let diagnosis = run(&build_current(&nodes_csv), &no_parser);
    assert!(
        diagnosis.unparsed_lines.is_empty(),
        "unparsed={:?}, diagnostics={:?}",
        diagnosis.unparsed_lines,
        diagnosis.session.native_passive_diagnostics()
    );
    assert!(diagnosis.session.native_passive_diagnostics().is_empty());
    let base_out = baseline.session.output();
    let out = diagnosis.session.output();
    assert!(out.strength > base_out.strength);
    assert!(out.dexterity > base_out.dexterity);
    assert!(out.intelligence > base_out.intelligence);
    assert!(out.cold_resistance > base_out.cold_resistance);
    assert!(out.lightning_resistance > base_out.lightning_resistance);
    assert!(out.chaos_resistance > base_out.chaos_resistance);
    for mod_name in [
        "LifeRegen",
        "ManaRegen",
        "Armour",
        "Evasion",
        "EnergyShield",
        "BlockChance",
    ] {
        let mods = diagnosis.session.mods_named(mod_name);
        assert!(
            !mods.is_empty()
                && mods
                    .iter()
                    .all(|m| m.origin.as_ref().unwrap().native_stat.is_some()),
            "expected native modifier for {mod_name}"
        );
    }
}
