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

#[test]
fn curated_1_0_and_abyssal_uniques_draft_and_calculate_from_catalog() {
    use std::collections::BTreeMap;

    use pobr_build::item_edit::{unique_catalog, unique_item_draft};
    use pobr_build::{Build, CharacterIdentity, SocketGroup};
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
            .find(|e| e.name == name)
            .unwrap_or_else(|| panic!("unique catalog missing {name:?}"))
    };

    // Every one of the 10 curated 1.0/Abyssal uniques drafts cleanly with its
    // resolved base item and parses back through PoB XML item parsing.
    for (name, expected_base) in [
        ("Aegis Aurora", "Deified Crest Shield"),
        ("The Hallowed Monarch", "Lavish Crown"),
        ("Duskblight", "Bold Sabatons"),
        ("Kaom's Roots", "Monument Greaves"),
        ("Molten Tenet", "Plate Belt"),
        ("Riptide", "Seaglass Spear"),
        ("The Flame of Hope", "Tribal Bow"),
        ("Winter's Bite", "Glass Shank"),
        ("Heart of the Well", "Diamond"),
        ("Grip of Kulemak", "Abyssal Signet"),
    ] {
        let entry = find_entry(name);
        let drafted =
            unique_item_draft(entry.id, &UniqueSelection::default(), data, &game).expect(name);
        assert_eq!(drafted.base, expected_base, "{name}");
        let raw = drafted.draft.build_raw();
        let parsed = parse_pob_xml_item(&raw).expect(name);
        assert_eq!(parsed.base.to_string(), expected_base, "{name}");
    }

    // Equip Aegis Aurora + Kaom's Roots + Molten Tenet and verify stats flow into calculation.
    let base_build = Build::new()
        .with_character(CharacterIdentity {
            level: 85,
            class_name: "Warrior".into(),
            ..Default::default()
        })
        .add_socket_group(SocketGroup::new().with_gem_skill("FireballPlayer", 20));
    let draft_item = |name: &str, sel: &UniqueSelection| {
        let entry = find_entry(name);
        let drafted = unique_item_draft(entry.id, sel, data, &game).expect(name);
        parse_pob_xml_item(&drafted.draft.build_raw()).expect(name)
    };
    let equipped = base_build
        .clone()
        .set_item(
            EquipmentSlot::Weapon2,
            draft_item("Aegis Aurora", &UniqueSelection::default()),
        )
        .set_item(
            EquipmentSlot::Boots,
            draft_item("Kaom's Roots", &UniqueSelection::default()),
        )
        .set_item(
            EquipmentSlot::Belt,
            draft_item("Molten Tenet", &UniqueSelection::default()),
        );
    let s_base =
        calculate_with_data_session(&base_build, data, &DataOrchestratorOptions::default())
            .expect("calc bare");
    let s_eq = calculate_with_data_session(&equipped, data, &DataOrchestratorOptions::default())
        .expect("calc equipped");
    assert!(
        s_eq.output().life > s_base.output().life + 200.0,
        "Kaom's Roots should raise maximum Life: {} vs {}",
        s_eq.output().life,
        s_base.output().life
    );
    assert!(
        s_eq.output().cold_resistance > s_base.output().cold_resistance + 15.0
            && s_eq.output().energy_shield > s_base.output().energy_shield,
        "Aegis Aurora should add Elemental Resistance and Energy Shield: cold_res {} vs {}, es {} vs {}",
        s_eq.output().cold_resistance,
        s_base.output().cold_resistance,
        s_eq.output().energy_shield,
        s_base.output().energy_shield
    );
    assert!(
        s_eq.output().fire_resistance > s_base.output().fire_resistance + 40.0,
        "Aegis Aurora + Molten Tenet should raise Fire Resistance: {} vs {}",
        s_eq.output().fire_resistance,
        s_base.output().fire_resistance
    );
    assert!(
        s_eq.output().armour > s_base.output().armour,
        "Equipped 1.0 uniques should contribute Armour: {} vs {}",
        s_eq.output().armour,
        s_base.output().armour
    );

    // Heart of the Well: pick 2 prefixes (groups 1,2) and 2 suffixes (groups 3,4).
    let heart_entry = find_entry("Heart of the Well");
    let heart_item = draft_item(
        "Heart of the Well",
        &UniqueSelection {
            groups: BTreeMap::from([(1, 1), (2, 2), (3, 35), (4, 36)]),
            ..Default::default()
        },
    );
    assert_eq!(
        heart_item.modifier_texts.len(),
        4,
        "Heart of the Well should freeze 2 prefixes + 2 suffixes: {:?}",
        heart_item.modifier_texts
    );
    let _ = heart_entry;

    // Grip of Kulemak: verify 1 implicit + 2 fixed mods + 4 chosen desecrated mods freeze cleanly.
    let grip_item = draft_item(
        "Grip of Kulemak",
        &UniqueSelection {
            groups: BTreeMap::from([(1, 1), (2, 2), (3, 3), (4, 4)]),
            ..Default::default()
        },
    );
    assert!(
        grip_item
            .implicit_texts
            .iter()
            .any(|l| l == "Inflict Abyssal Wasting on Hit"),
        "Grip of Kulemak implicit: {:?}",
        grip_item.implicit_texts
    );
    assert!(
        grip_item.modifier_texts.len() >= 6,
        "Grip of Kulemak should freeze 2 fixed + 4 desecrated mods: {:?}",
        grip_item.modifier_texts
    );
}
