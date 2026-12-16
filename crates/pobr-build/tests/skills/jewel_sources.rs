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

#[test]
fn facts_projected_lookup_diamonds_draft_and_calculate_end_to_end() {
    use std::collections::BTreeMap;

    use pobr_build::item_edit::{unique_catalog, unique_item_draft};
    use pobr_build::{Build, CharacterIdentity, SocketGroup, radius_jewel_from_text};
    use pobr_data::item::EquipmentSlot;
    use pobr_gamedata::GameData;
    use pobr_item::calculation::parse_pob_xml_item;
    use pobr_item::uniques::UniqueSelection;

    let data = crate::test_data();
    let game = GameData::new(pobr_gamedata::current_data_dir());
    let catalog = unique_catalog(data, &game).expect("load unique catalog");
    let find_entry = |name: &str| {
        catalog
            .iter()
            .find(|entry| entry.name == name)
            .unwrap_or_else(|| panic!("unique {name:?} missing from catalog"))
    };
    let variant_ordinal = |raw: &str, label: &str| -> u32 {
        raw.lines()
            .filter_map(|line| line.strip_prefix("Variant:").map(str::trim))
            .position(|v| v == label)
            .map(|i| i as u32 + 1)
            .unwrap_or_else(|| panic!("variant {label:?} missing"))
    };

    // 1. From Nothing: draft Avatar of Fire, socket it, and verify jewel_tree resolves Small ring.
    let from_nothing = find_entry("From Nothing");
    assert_eq!(from_nothing.bases.len(), 1);
    assert_eq!(from_nothing.bases[0].name, "Diamond");
    let aof = variant_ordinal(&from_nothing.raw, "Avatar of Fire");
    let fn_draft = unique_item_draft(
        from_nothing.id,
        &UniqueSelection {
            variant: Some(aof),
            ..Default::default()
        },
        data,
        &game,
    )
    .expect("draft From Nothing");
    let fn_text = fn_draft.draft.build_raw();
    assert!(fn_text.contains("Radius: Small"));
    assert!(fn_text.contains("Limited to: 1"));
    let fn_item = parse_pob_xml_item(&fn_text).expect("parse drafted From Nothing");
    let socket_node = data
        .passive_nodes
        .values()
        .find(|node| node.id.starts_with("jewel_slot") && node.x.is_some() && node.y.is_some())
        .expect("at least one passive jewel socket")
        .skill;
    let fn_radius =
        radius_jewel_from_text(socket_node, &fn_text).expect("radius jewel from From Nothing");
    let fn_build = Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Witch".into(),
            ..Default::default()
        })
        .add_socket_group(SocketGroup::new().with_gem_skill("FireballPlayer", 20))
        .with_jewels(vec![fn_item])
        .with_radius_jewels(vec![fn_radius]);
    let tree_state = pobr_build::jewel_tree::passive_jewel_state(&fn_build, data);
    assert!(
        tree_state.handled_modifiers.iter().any(|line| {
            line.contains("Avatar of Fire") && line.contains("without being connected to your tree")
        }),
        "drafted From Nothing should resolve its Avatar of Fire radius allocation: {:?}",
        tree_state.handled_modifiers
    );
    assert!(
        !tree_state.rings.is_empty(),
        "drafted From Nothing should produce a Small radius ring around Avatar of Fire"
    );

    // 2. Prism of Belief: draft +3 Earthshatter (roll = 1.0) and verify skill level rises by +3.
    let prism = find_entry("Prism of Belief");
    let earthshatter = variant_ordinal(&prism.raw, "Earthshatter");
    let roll_line_index = prism
        .raw
        .lines()
        .position(|line| line.contains("Earthshatter Skills"))
        .expect("Earthshatter roll line");
    let prism_draft = unique_item_draft(
        prism.id,
        &UniqueSelection {
            variant: Some(earthshatter),
            rolls: BTreeMap::from([(roll_line_index, 1.0)]),
            ..Default::default()
        },
        data,
        &game,
    )
    .expect("draft Prism of Belief");
    let prism_text = prism_draft.draft.build_raw();
    assert!(
        prism_text.contains("+3 to Level of all Earthshatter Skills"),
        "expected max roll +3, got:\n{prism_text}"
    );
    let prism_item = parse_pob_xml_item(&prism_text).expect("parse drafted Prism of Belief");
    let base_earth = Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Warrior".into(),
            ..Default::default()
        })
        .add_socket_group(SocketGroup::new().with_gem_skill("EarthshatterPlayer", 17))
        .set_item(
            EquipmentSlot::Weapon1,
            parse_pob_xml_item("Rarity: NORMAL\nFelled Greatclub\nImplicits: 0").unwrap(),
        );
    let with_prism = base_earth.clone().with_jewels(vec![prism_item]);
    let base_s =
        calculate_with_data_session(&base_earth, data, &DataOrchestratorOptions::default())
            .expect("calc base");
    let prism_s =
        calculate_with_data_session(&with_prism, data, &DataOrchestratorOptions::default())
            .expect("calc with Prism");
    assert!(
        prism_s.output().dps > base_s.output().dps,
        "drafted +3 Earthshatter Prism of Belief should raise Earthshatter DPS: {} vs {}",
        prism_s.output().dps,
        base_s.output().dps
    );

    // 3. Pale Sovereign's Demand: draft Version 1 (Lesser + Moderate) and Version 2 (+ Greater),
    // and verify Affinity evaluation activates unlocked bonuses cleanly.
    let pale = find_entry("Pale Sovereign's Demand");
    let lesser_molten = variant_ordinal(&pale.raw, "Lesser Molten Affinity");
    let mod_glacial = variant_ordinal(&pale.raw, "Moderate Glacial Affinity");
    let greater_glacial = variant_ordinal(&pale.raw, "Greater Glacial Affinity");
    let v1_draft = unique_item_draft(
        pale.id,
        &UniqueSelection {
            version: Some(1),
            groups: BTreeMap::from([(1, lesser_molten), (2, mod_glacial)]),
            ..Default::default()
        },
        data,
        &game,
    )
    .expect("draft Pale Sovereign v1");
    let v1_text = v1_draft.draft.build_raw();
    assert!(v1_text.contains("Grants Lesser Molten Affinity"));
    assert!(v1_text.contains("Grants Moderate Glacial Affinity"));
    assert!(!v1_text.contains("Grants Greater "));

    let v2_draft = unique_item_draft(
        pale.id,
        &UniqueSelection {
            version: Some(2),
            groups: BTreeMap::from([(1, lesser_molten), (2, mod_glacial), (3, greater_glacial)]),
            ..Default::default()
        },
        data,
        &game,
    )
    .expect("draft Pale Sovereign v2");
    let v2_text = v2_draft.draft.build_raw();
    assert!(v2_text.contains("Grants Lesser Molten Affinity"));
    assert!(v2_text.contains("Grants Moderate Glacial Affinity"));
    assert!(v2_text.contains("Grants Greater Glacial Affinity"));

    let fire_ring = parse_pob_xml_item(
        "Rarity: RARE\nTest Ring\nRuby Ring\nImplicits: 1\n+20% to Fire Resistance\n+15% to Fire Resistance",
    )
    .unwrap();
    let pale_item = parse_pob_xml_item(&v1_text).expect("parse drafted Pale Sovereign");
    let bare_fire = Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Warrior".into(),
            ..Default::default()
        })
        .add_socket_group(SocketGroup::new().with_gem_skill("FireballPlayer", 20))
        .set_item(EquipmentSlot::Ring1, fire_ring.clone())
        .set_item(EquipmentSlot::Ring2, fire_ring);
    let with_pale = bare_fire.clone().with_jewels(vec![pale_item]);
    let s_bare = calculate_with_data_session(&bare_fire, data, &DataOrchestratorOptions::default())
        .expect("calc bare");
    let s_pale = calculate_with_data_session(&with_pale, data, &DataOrchestratorOptions::default())
        .expect("calc with Pale Sovereign");
    assert!(
        s_pale.output().dps > s_bare.output().dps
            && s_pale.output().fire_resistance > s_bare.output().fire_resistance,
        "drafted Lesser Molten Affinity should unlock Fire Damage & Fire Resistance from equipped fire rings: dps {} vs {}, fire_res {} vs {}",
        s_pale.output().dps,
        s_bare.output().dps,
        s_pale.output().fire_resistance,
        s_bare.output().fire_resistance
    );
}
