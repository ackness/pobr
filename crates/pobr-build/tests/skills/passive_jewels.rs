use pobr_build::jewel_tree::passive_jewel_state;
use pobr_build::usage::{LineStatus, line_usage};
use pobr_build::{
    Build, CharacterIdentity, DataOrchestratorOptions, calculate_with_data_session, diagnose,
    import_build, radius_jewel_from_text,
};
use pobr_data::catalog::PassiveNodeDef;
use pobr_data::item::EquipmentSlot;
use pobr_data::passive_tree::{AttributeChoice, NodeId, PassiveTreeSpec};
use pobr_rules::parse_pob_xml_item;
use serde_json::json;

use crate::test_data as data;
fn node(skill: u32, id: &str, name: &str, kind: &str, x: f64, stats: &[&str]) -> PassiveNodeDef {
    serde_json::from_value(
        json!({"skill":skill,"id":id,"name":name,"kind":kind,"x":x,"y":0.0,"stats":stats}),
    )
    .unwrap()
}
fn build(text: &str, allocated: &[u32]) -> Build {
    Build::new()
        .with_character(CharacterIdentity {
            level: 85,
            class_name: "Witch".into(),
            ascendancy_name: String::new(),
        })
        .with_tree(PassiveTreeSpec {
            allocated_nodes: allocated.iter().copied().map(NodeId).collect(),
            ..Default::default()
        })
        .with_jewels(vec![parse_pob_xml_item(text).unwrap()])
        .with_radius_jewels(vec![radius_jewel_from_text(900001, text).unwrap()])
}
fn jewel(mods: &str) -> String {
    format!("Rarity: UNIQUE\nSynthetic Jewel\nDiamond\nRadius: Very Large\nImplicits: 0\n{mods}")
}

#[test]
fn time_lost_jewel_displays_its_upgraded_circle_without_granting_allocation() {
    let data = data();
    let socket = data
        .passive_nodes
        .values()
        .find(|node| node.id.starts_with("jewel_slot") && node.x.is_some() && node.y.is_some())
        .unwrap()
        .skill;
    let text = "Rarity: RARE\nTime Shard\nTime-Lost Ruby\nRadius: Small\nImplicits: 0\nSmall Passive Skills in Radius also grant +2 to Strength";
    let state = |raw: &str| {
        let jewel = radius_jewel_from_text(socket, raw).unwrap();
        passive_jewel_state(&Build::new().with_radius_jewels(vec![jewel]), data)
    };
    let small = state(text);
    let medium = state(&format!("{text}\nUpgrades Radius to Medium"));
    for result in [&small, &medium] {
        assert_eq!(result.rings.len(), 1);
        assert_eq!(result.rings[0].source, socket);
        assert_eq!(result.rings[0].center, socket);
        assert_eq!(result.rings[0].inner, 0.0);
        assert!(result.allocation_grants.is_empty());
    }
    assert!(small.rings[0].outer > 0.0);
    assert!(medium.rings[0].outer > small.rings[0].outer);
    let variable_text = text.replace("Radius: Small", "Radius: Variable");
    let variable = state(&variable_text);
    let large = state(&text.replace("Radius: Small", "Radius: Large"));
    assert_eq!(variable.rings.len(), 1);
    assert_eq!(variable.rings[0].outer, large.rings[0].outer);
    let free_text = "Passives in Radius can be Allocated without being connected to your tree";
    let variable_free = state(&format!("{variable_text}\n{free_text}"));
    let large_free = state(&format!(
        "{}\n{free_text}",
        text.replace("Radius: Small", "Radius: Large")
    ));
    assert_eq!(variable_free.rings[0].outer, large_free.rings[0].outer);
    assert_eq!(
        variable_free.allocation_grants[0].nodes,
        large_free.allocation_grants[0].nodes
    );
}

#[test]
fn time_lost_radius_and_large_upgrade_use_imported_small_passive_effect() {
    let mut data = data().clone();
    let multiplier = data.jewel_radii.distance_multiplier;
    data.passive_nodes = [
        node(900001, "socket", "Socket", "jewel_socket", 0.0, &[]),
        node(
            900002,
            "inside",
            "Life",
            "normal",
            900.0 * multiplier,
            &["+20 to maximum Life"],
        ),
        node(
            900003,
            "between",
            "Life",
            "normal",
            1200.0 * multiplier,
            &["+20 to maximum Life"],
        ),
        node(
            900004,
            "outside",
            "Life",
            "normal",
            1400.0 * multiplier,
            &["+20 to maximum Life"],
        ),
        node(
            900005,
            "notable",
            "Life",
            "notable",
            900.0 * multiplier,
            &["+20 to maximum Life"],
        ),
    ]
    .into_iter()
    .map(|n| (n.skill, n))
    .collect();
    let reduced = "25% reduced Effect of Small Passive Skills in Radius";
    let run = |modifiers: &str, expected_radius: &str, life: f64, strength: f64| {
        let xml = format!(
            r#"<PathOfBuilding2>
<Build level="85" className="Witch"/>
<Tree activeSpec="1"><Spec nodes="900001,900002,900003,900004,900005">
<Sockets><Socket nodeId="900001" itemId="1"/></Sockets></Spec></Tree>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Time Shard
Time-Lost Ruby
Implicits: 0
{modifiers}</Item><ItemSet id="1"/></Items>
</PathOfBuilding2>"#
        );
        let build = import_build(&xml).unwrap().build;
        assert_eq!(
            build.radius_jewels[0].radius_label.as_deref(),
            Some(expected_radius)
        );
        let calc = calculate_with_data_session(&build, &data, &DataOrchestratorOptions::default())
            .unwrap();
        let from_passives = |name| -> f64 {
            calc.mods_named(name)
                .iter()
                .filter(|modifier| {
                    modifier
                        .origin
                        .as_ref()
                        .is_some_and(|origin| origin.source_id.id.starts_with("node."))
                })
                .filter_map(|modifier| modifier.value.as_number())
                .sum()
        };
        assert_eq!(from_passives("MaximumLife"), life);
        assert_eq!(from_passives("Strength"), strength);
        assert!(
            !calc
                .unsupported_modifier_texts()
                .iter()
                .any(|line| line == reduced)
        );
    };
    let grant = "Small Passive Skills in Radius also grant +4 to Strength";
    run(grant, "Small", 80.0, 4.0);
    // JewelRadiusLargeSize in 1.0 adds three hundred radius units and applies -25%.
    run(
        &format!("{grant}\nUpgrades Radius to Large\n{reduced}"),
        "Large",
        70.0,
        6.0,
    );
    run(
        &format!(
            "{grant}\nUpgrades Radius to Large\n{reduced}\n20% increased Effect of Small Passive Skills in Radius"
        ),
        "Large",
        78.0,
        6.0,
    );
    assert!(
        radius_jewel_from_text(900001, "Rarity: MAGIC\nRuby\nImplicits: 0\n+4 to Strength")
            .is_none()
    );
}

#[test]
fn allocation_uses_selected_tree_ring_boundaries_and_stable_class_ids() {
    let mut data = data().clone();
    let entries = [
        node(900001, "socket", "Jewel Socket", "jewel_socket", 0.0, &[]),
        node(
            900002,
            "inside",
            "Inside",
            "normal",
            199.0,
            &["+1 to maximum Life"],
        ),
        node(
            900003,
            "inner",
            "Inner",
            "normal",
            200.0,
            &["+1 to maximum Life"],
        ),
        node(
            900004,
            "outer",
            "Outer",
            "notable",
            400.0,
            &["+1 to maximum Life"],
        ),
        node(
            900005,
            "outside",
            "Outside",
            "normal",
            401.0,
            &["+1 to maximum Life"],
        ),
        node(
            900006,
            "keystone",
            "Future Keystone",
            "keystone",
            300.0,
            &["+1 to maximum Life"],
        ),
        node(
            900007,
            "another_socket",
            "Jewel Socket",
            "jewel_socket",
            300.0,
            &[],
        ),
        node(900008, "ranger596", "RANGER", "normal", 300.0, &[]),
    ];
    data.passive_nodes = entries.into_iter().map(|n| (n.skill, n)).collect();
    data.reset_derived_indexes();
    let mut bands = data
        .jewel_radii
        .tree_versions
        .values()
        .next()
        .unwrap()
        .clone();
    let index = data.passive_jewels.ring_sizes["only affects passives in medium ring"] - 1;
    bands[index].inner = 100;
    bands[index].outer = 200;
    data.jewel_radii
        .tree_versions
        .insert("1_0".into(), bands.clone());
    bands[index].outer = 900;
    data.jewel_radii.tree_versions.insert("9_11".into(), bands);
    data.jewel_radii.distance_multiplier = 2.0;
    let raw = "Rarity: UNIQUE\nControlled Metamorphosis\nDiamond\nImplicits: 0\nOnly affects Passives in Medium Ring\nPassives in Radius can be Allocated without being connected to your tree";
    let control = build(raw, &[900001]).with_tree_version(Some("1_0".into()));
    assert_eq!(
        control.radius_jewels[0].radius_label.as_deref(),
        Some("Variable")
    );
    let state = passive_jewel_state(&control, &data);
    assert_eq!(
        state.allocation_grants[0].nodes,
        vec![900003, 900004, 900006]
    );
    let raw = format!("{raw}\nCan Allocate Passive Skills from the Ranger's starting point");
    let build = build(&raw, &[900001]).with_tree_version(Some("1_0".into()));
    let state = passive_jewel_state(&build, &data);
    assert_eq!(
        state.allocation_grants[0].nodes,
        vec![900003, 900004, 900006]
    );
    assert_eq!(state.allocation_grants[0].roots, vec![900008]);
    assert_eq!(state.rings[0].inner, 200.0);
    assert_eq!(state.rings[0].outer, 400.0);
    assert_eq!(state.handled_modifiers.len(), 3);
    data.passive_nodes.get_mut(&900001).unwrap().x = None;
    let missing = passive_jewel_state(&build, &data);
    assert!(missing.allocation_grants[0].nodes.is_empty());
    assert_eq!(missing.allocation_grants[0].roots, vec![900008]);
    data.jewel_radii.tree_versions.clear();
    let no_radii = passive_jewel_state(&build, &data);
    assert_eq!(no_radii.allocation_grants[0].roots, vec![900008]);
    assert!(no_radii.allocation_grants[0].nodes.is_empty());
}

#[test]
fn from_nothing_uses_named_keystone_center_and_rejects_unknown_centers() {
    let mut data = data().clone();
    data.passive_nodes = [
        node(900001, "socket", "Socket", "jewel_socket", 10000.0, &[]),
        node(2, "key", "Future Keystone", "keystone", 0.0, &[]),
        node(3, "near_key", "Near Key", "normal", 100.0, &[]),
        node(4, "near_socket", "Near Socket", "normal", 10100.0, &[]),
    ]
    .into_iter()
    .map(|n| (n.skill, n))
    .collect();
    let text = jewel(
        "Passives in Radius of Future Keystone can be Allocated without being connected to your tree",
    );
    let state = passive_jewel_state(&build(&text, &[900001]), &data);
    assert_eq!(state.allocation_grants[0].nodes, vec![3]);
    assert_eq!(state.rings[0].center, 2);
    let mut missing_catalog = data.clone();
    missing_catalog.passive_jewels = Default::default();
    assert!(
        passive_jewel_state(&build(&text, &[900001]), &missing_catalog)
            .allocation_grants
            .is_empty()
    );
    assert!(
        passive_jewel_state(
            &build(
                &text.replace("Future Keystone", "Missing Keystone"),
                &[900001]
            ),
            &data
        )
        .allocation_grants
        .is_empty()
    );
}

#[test]
fn from_nothing_reads_its_line_as_the_item_text_wraps_it() {
    let mut data = data().clone();
    data.passive_nodes = [
        node(900001, "socket", "Socket", "jewel_socket", 10000.0, &[]),
        node(2, "key", "Future Keystone", "keystone", 0.0, &[]),
        node(3, "near_key", "Near Key", "normal", 100.0, &[]),
    ]
    .into_iter()
    .map(|n| (n.skill, n))
    .collect();
    // The game's text of the stat breaks before "without".
    let text = jewel(
        "Passives in Radius of Future Keystone can be Allocated\nwithout being connected to your tree",
    );
    let radius = radius_jewel_from_text(900001, &text).unwrap();
    assert!(radius.tree_texts.contains(
        &"Passives in Radius of Future Keystone can be Allocated without being connected to your tree"
            .to_string()
    ));
    let state = passive_jewel_state(&build(&text, &[900001]), &data);
    assert_eq!(state.allocation_grants[0].nodes, vec![3]);
}

#[test]
fn variants_and_rolls_are_normalized_before_jewel_tree_directives() {
    let text = "Rarity: UNIQUE\nControlled Metamorphosis\nDiamond\nVariant: Small\nVariant: Large\nSelected Variant: 2\nRadius: Variable\nImplicits: 0\n{variant:1}Only affects Passives in Small Ring\n{variant:2}Only affects Passives in Large Ring\nPassives in Radius can be Allocated without being connected to your tree\n{range:0.5}-(20-10)% to all Elemental Resistances";
    let radius = radius_jewel_from_text(1, text).unwrap();
    assert!(!radius.tree_texts.iter().any(|s| s.contains("Small Ring")));
    assert!(radius.tree_texts.iter().any(|s| s.contains("Large Ring")));
    assert!(radius.tree_texts.iter().any(|s| s.starts_with("-15%")));
}

#[test]
fn kalguur_keystones_replace_old_stats_and_remove_inherent_attribute_bonuses() {
    let mut data = data().clone();
    data.passive_nodes = [
        node(900001, "socket", "Socket", "jewel_socket", 0.0, &[]),
        node(
            2,
            "key",
            "Original",
            "keystone",
            100.0,
            &["+100 to maximum Life"],
        ),
    ]
    .into_iter()
    .map(|n| (n.skill, n))
    .collect();
    let plain = jewel("+0 to maximum Life");
    let base=build(&plain,&[900001,2]).set_item(EquipmentSlot::Helmet,
        parse_pob_xml_item("Rarity: RARE\nReference\nCirclet\nArmour: 100\nEvasion: 100\nEnergy Shield: 100\nImplicits: 0\n+100 to Strength\n+100 to Dexterity\n+100 to Intelligence").unwrap());
    let options = DataOrchestratorOptions {
        inject_character_base: true,
        mode_effective: false,
        ..Default::default()
    };
    let baseline = calculate_with_data_session(&base, &data, &options).unwrap();
    let attrs = data.class_attributes("Witch").unwrap();
    for (conqueror, flag, name) in [
        ("Vorana", "NoStrBonusToLife", "Black Scythe Training"),
        ("Medved", "NoDexBonusToAccuracy", "Circular Teachings"),
        ("Olroth", "NoIntBonusToMana", "Knightly Tenets"),
    ] {
        let text = jewel(&format!(
            "Remembrancing 1234 songworthy deeds by the line of {conqueror}\nPassives in radius are Conquered by the Kalguur\nHistoric"
        ));
        let mut changed = base.clone();
        changed = changed.with_jewels(vec![parse_pob_xml_item(&text).unwrap()]);
        changed.radius_jewels = vec![radius_jewel_from_text(900001, &text).unwrap()];
        assert_eq!(passive_jewel_state(&changed, &data).nodes[&2].name, name);
        let calc = calculate_with_data_session(&changed, &data, &options).unwrap();
        assert!(
            calc.has_flag(flag),
            "{conqueror}: {:?}",
            calc.unsupported_modifier_texts()
        );
        assert!(
            !calc
                .unsupported_modifier_texts()
                .iter()
                .any(|line| line.contains("Remembrancing"))
        );
        let removed_life = 100.0
            + if conqueror == "Vorana" {
                (f64::from(attrs.strength) + 100.0)
                    * data.constants.character_constants.life_per_strength
            } else {
                0.0
            };
        assert!((baseline.output().life - calc.output().life - removed_life).abs() < 1e-8);
        if conqueror == "Vorana" {
            assert!(calc.output().energy_shield > baseline.output().energy_shield);
        }
        if conqueror == "Medved" {
            assert!(calc.output().armour > baseline.output().armour);
            assert!(calc.base_sum("Accuracy") < baseline.base_sum("Accuracy"));
        }
        if conqueror == "Olroth" {
            assert!(calc.output().evasion > baseline.output().evasion);
            assert!(calc.output().mana < baseline.output().mana);
        }
    }
}

#[test]
fn abyss_small_passives_replace_stats_preserve_attribute_choice_and_expose_missing_seeds() {
    let mut data = data().clone();
    data.passive_nodes = [
        node(900001, "socket", "Socket", "jewel_socket", 0.0, &[]),
        node(
            2,
            "small",
            "Life",
            "normal",
            100.0,
            &["+100 to maximum Life"],
        ),
        node(
            3,
            "attr",
            "Attribute",
            "normal",
            100.0,
            &["+5 to any [Attributes|Attribute]"],
        ),
        node(
            4,
            "notable",
            "Notable",
            "notable",
            100.0,
            &["+30 to maximum Life"],
        ),
    ]
    .into_iter()
    .map(|n| (n.skill, n))
    .collect();
    let text = "Rarity: UNIQUE\nUndying Hate\nTimeless Jewel\nImplicits: 0\nGlorifying the defilement of 8000 souls in tribute to Amanamu\nPassives in radius are Conquered by the Abyssals\nHistoric";
    let mut build = build(text, &[900001, 2, 3, 4]);
    assert_eq!(
        build.radius_jewels[0].radius_label.as_deref(),
        Some("Very Large")
    );
    build
        .tree
        .attribute_overrides
        .insert(NodeId(3), AttributeChoice::Strength);
    let state = passive_jewel_state(&build, &data);
    assert_eq!(state.nodes[&2].stats, vec!["+5 to Tribute"]);
    assert_eq!(state.nodes[&3].stats, vec!["+3 to Tribute"]);
    assert_eq!(state.unresolved.into_iter().collect::<Vec<_>>(), vec![4]);
    let options = DataOrchestratorOptions {
        inject_character_base: true,
        ..Default::default()
    };
    let calc = calculate_with_data_session(&build, &data, &options).unwrap();
    assert_eq!(calc.base_sum("Tribute"), 8.0);
    assert!(
        calc.unsupported_modifier_texts()
            .iter()
            .any(|s| s.contains("Tree:4: missing timeless"))
    );
    assert!(
        calc.mods_named("MaximumLife")
            .iter()
            .all(|m| m.source.as_deref() != Some("+100 to maximum Life"))
    );
    assert!(
        calc.mods_named("MaximumLife")
            .iter()
            .all(|m| m.source.as_deref() != Some("+30 to maximum Life")),
        "the old notable is replaced even when its new identity is unknown"
    );
    assert!(calc.base_sum("Strength") >= 5.0);
    data.passive_nodes.get_mut(&2).unwrap().stats.clear();
    let empty_original = calculate_with_data_session(&build, &data, &options).unwrap();
    assert_eq!(empty_original.base_sum("Tribute"), 8.0);
}

// UniqueJewelAlternateTreeInRadiusAbyssal (base/mods.json) supplies both a seed
// and a keystone choice. The latter is sufficient for the keystone alone.
#[test]
fn abyss_conquest_reads_the_jewel_but_keeps_missing_notables_diagnostic() {
    let data = data();
    for (socket, keystone, notable, seed, leader, expected) in [
        (54258, 32349, 62439, 8682, "Amanamu", "Sacrifice of Flesh"),
        (40415, 44017, 48014, 23504, "Tecrod", "Sacrifice of Blood"),
    ] {
        let line = format!("Glorifying the defilement of {seed} souls in tribute to {leader}");
        let text = format!(
            "Rarity: UNIQUE\nUndying Hate\nTimeless Jewel\nImplicits: 0\n{line}\nPassives in radius are Conquered by the Abyssals\nHistoric"
        );
        let mut build = build(&text, &[socket, keystone, notable]);
        build.radius_jewels = vec![radius_jewel_from_text(socket, &text).unwrap()];
        let state = passive_jewel_state(&build, data);
        assert_eq!(state.nodes[&keystone].name, expected);
        assert!(state.unresolved.contains(&notable));
        let diagnosis = diagnose(&build, data, &DataOrchestratorOptions::default()).unwrap();
        let unsupported = diagnosis.session.unsupported_modifier_texts();
        assert!(unsupported.contains(&format!("Tree:{notable}: missing timeless jewel seed data")));
        assert!(!unsupported.contains(&line));
        let usage = line_usage(&diagnosis, &build, data);
        assert!(usage.lines.iter().any(|row| {
            row.text.as_ref() == Some(&line)
                && row.status == LineStatus::Outside
                && row
                    .reason
                    .as_deref()
                    .is_some_and(|s| s.contains("jewel_tree"))
        }));
        for stat in &data.passive_nodes[&notable].stats {
            assert!(usage.lines.iter().any(|row| row.text.as_ref() == Some(stat)
                && row.status == LineStatus::Inactive
                && row.modifiers.is_empty()));
        }
        build.radius_jewels.clear();
        let detached = calculate_with_data_session(&build, data, &Default::default()).unwrap();
        assert!(detached.unsupported_modifier_texts().contains(&line));
    }
}

#[test]
fn tecrods_regeneration_uses_only_the_configured_life_spent() {
    // keystone_tecrods_brutality grants 1 Life/s per 16 Life spent in the
    // past four seconds. The selected skill's cost is not a spending history.
    use pobr_build::build_session::ConfigOverrides;
    use pobr_rules::rules::config_interpreter::ConfigInputValue;
    let mut build = import_build(
        r#"<PathOfBuilding2>
<Build level="85" className="Witch"/>
<Tree activeSpec="1"><Spec nodes="40415,44017" treeVersion="1_0">
<Sockets><Socket nodeId="40415" itemId="1"/></Sockets></Spec></Tree>
<Items><Item id="1">Rarity: UNIQUE
Undying Hate
Timeless Jewel
Implicits: 0
Glorifying the defilement of 23504 souls in tribute to Tecrod
Passives in radius are Conquered by the Abyssals
Historic
</Item></Items>
<Config><Input name="multiplierLifeSpentRecently" number="32"/></Config>
</PathOfBuilding2>"#,
    )
    .unwrap()
    .build;
    let imported = calculate_with_data_session(&build, data(), &Default::default()).unwrap();
    assert_eq!(imported.output().life_regen_recovery, 2.0);
    for (spent, expected) in [(0, 0.0), (15, 0.0), (16, 1.0), (32, 2.0)] {
        let mut edits = ConfigOverrides::default();
        edits.inputs.insert(
            "multiplierLifeSpentRecently".into(),
            ConfigInputValue::Number(f64::from(spent)),
        );
        edits.apply(&mut build.config, str::to_owned);
        let session = calculate_with_data_session(&build, data(), &Default::default()).unwrap();
        assert_eq!(session.output().life_regen_recovery, expected, "{spent}");
    }
}

#[test]
fn abyss_replacement_removes_the_original_notables_gem_level_bonus() {
    // Endless Blizzard (19955) grants +1 to all Cold Skills. Gem levels are
    // read before passive modifiers enter the database.
    let data = data();
    let hit = |allocated: bool, conquered: bool| {
        let text = if conquered {
            jewel(
                "Glorifying the defilement of 8682 souls in tribute to Amanamu\nPassives in radius are Conquered by the Abyssals",
            )
        } else {
            jewel("+0 to maximum Life")
        };
        let mut build = build(&text, &[32763]);
        if allocated {
            build.tree.allocated_nodes.push(NodeId(19955));
        }
        build.radius_jewels = vec![radius_jewel_from_text(32763, &text).unwrap()];
        build
            .socket_groups
            .push(pobr_build::SocketGroup::new().with_gem_skill("FrostboltPlayer", 20));
        calculate_with_data_session(&build, data, &Default::default())
            .unwrap()
            .output()
            .total_hit_avg
    };
    let base = hit(false, false);
    assert!(base > 0.0 && hit(true, false) > base);
    assert_eq!(hit(true, true), base);
}

#[test]
fn abyss_replacement_removes_the_original_quiver_bonus() {
    // Master Fletching (30341) scales the Equipped Quiver by 20%. Like gem
    // levels, equipment scaling reads the node text before passive injection.
    let data = data();
    let life = |mods: &str| {
        let text = jewel(mods);
        let build = build(&text, &[31683, 30341])
            .with_radius_jewels(vec![radius_jewel_from_text(31683, &text).unwrap()])
            .set_item(
                EquipmentSlot::Weapon2,
                parse_pob_xml_item(
                    "Rarity: RARE\nTest\nPrimed Quiver\nImplicits: 0\n+100 to maximum Life",
                )
                .unwrap(),
            );
        calculate_with_data_session(&build, data, &Default::default())
            .unwrap()
            .output()
            .life
    };
    let conquered = life(
        "Glorifying the defilement of 23504 souls in tribute to Tecrod\nPassives in radius are Conquered by the Abyssals",
    );
    assert_eq!(life("+0 to maximum Life") - conquered, 20.0);
}

#[test]
fn conquered_additions_keep_small_and_attribute_categories_and_effect_scaling() {
    let mut data = data().clone();
    data.passive_nodes = [
        node(900001, "socket", "Socket", "jewel_socket", 0.0, &[]),
        node(
            2,
            "small",
            "Small",
            "normal",
            100.0,
            &["+100 to maximum Life"],
        ),
        node(
            3,
            "attr",
            "Attribute",
            "normal",
            100.0,
            &["+5 to any [Attributes|Attribute]"],
        ),
        node(
            4,
            "notable",
            "Notable",
            "notable",
            100.0,
            &["+30 to maximum Life"],
        ),
        node(5, "unallocated", "Unallocated", "normal", 100.0, &[]),
        node(6, "outside", "Outside", "normal", 100000.0, &[]),
        node(
            7,
            "unallocated_attr",
            "Attribute",
            "normal",
            100.0,
            &["+5 to any [Attributes|Attribute]"],
        ),
        node(
            8,
            "outside_attr",
            "Attribute",
            "normal",
            100000.0,
            &["+5 to any [Attributes|Attribute]"],
        ),
        node(
            30115,
            "hulking",
            "Hulking Form",
            "notable",
            100000.0,
            &["50% increased effect of Small Passive Skills"],
        ),
    ]
    .into_iter()
    .map(|n| (n.skill, n))
    .collect();
    let line = "Conquered Small Passive Skills also grant 6% increased Elemental Damage";
    let minion_line = "Conquered Small Passive Skills also grant Minions deal 4% increased damage";
    let unknown = "Conquered Small Passive Skills also grant something unsupported";
    let intelligence = "Conquered Attribute Passive Skills also grant +6 to Intelligence";
    let strength = "Conquered Attribute Passive Skills also grant +5 to Strength";
    let unknown_attribute = "Conquered Attribute Passive Skills also grant something unsupported";
    let text = jewel(&format!(
        "Glorifying the defilement of 14785 souls in tribute to Amanamu\nPassives in radius are Conquered by the Abyssals\nHistoric\n{line}\n{intelligence}\n{minion_line}\n{strength}\n{unknown}\n{unknown_attribute}"
    ));
    let mut build = build(&text, &[900001, 2, 3, 4, 6, 8, 30115]);
    for id in [3, 7, 8] {
        build
            .tree
            .attribute_overrides
            .insert(NodeId(id), AttributeChoice::Dexterity);
    }
    build
        .socket_groups
        .push(pobr_build::SocketGroup::new().with_gem_skill("WolfPackPlayer", 20));
    let state = passive_jewel_state(&build, &data);
    assert_eq!(
        state.nodes[&2].stats,
        [
            "+5 to Tribute",
            "6% increased Elemental Damage",
            "Minions deal 4% increased damage"
        ]
    );
    assert_eq!(
        state.nodes[&3].stats,
        ["+3 to Tribute", "+6 to Intelligence", "+5 to Strength"]
    );
    assert!(!state.nodes[&3].replace, "keep the chosen attribute");
    assert!(
        state.unresolved.contains(&4),
        "do not invent seed-specific notables"
    );
    assert!(!state.nodes.contains_key(&6));
    assert!(!state.nodes.contains_key(&8));
    for supported in [line, minion_line, intelligence, strength] {
        assert!(state.handled_modifiers.iter().any(|l| l == supported));
    }
    for unsupported in [unknown, unknown_attribute] {
        assert!(!state.handled_modifiers.iter().any(|l| l == unsupported));
    }
    let options = DataOrchestratorOptions::default();
    let calc = calculate_with_data_session(&build, &data, &options).unwrap();
    let elemental: f64 = calc
        .mods_named("ElementalDamage")
        .iter()
        .filter_map(|m| m.value.as_number())
        .sum();
    assert_eq!(
        elemental, 9.0,
        "one allocated small passive, scaled by Hulking Form"
    );
    assert!(calc.mods_named("ElementalDamage").iter().all(|m| {
        m.origin
            .as_ref()
            .is_some_and(|o| o.source_id.id == "node.2")
    }));
    for (name, expected) in [("Intelligence", 6.0), ("Strength", 5.0)] {
        assert_eq!(
            calc.base_sum(name),
            expected,
            "only the allocated attribute node grants {name}; Hulking Form does not scale it"
        );
        let mods = calc.mods_named(name);
        assert_eq!(mods.len(), 1);
        assert_eq!(mods[0].origin.as_ref().unwrap().source_id.id, "node.3");
        assert_eq!(
            mods[0].source.as_deref(),
            Some(format!("+{} to {name}", expected as u32).as_str())
        );
    }
    for (name, expected) in [("Dexterity", 5.0), ("Tribute", 3.0)] {
        let from_attribute: f64 = calc
            .mods_named(name)
            .iter()
            .filter(|m| {
                m.origin
                    .as_ref()
                    .is_some_and(|o| o.source_id.id == "node.3")
            })
            .filter_map(|m| m.value.as_number())
            .sum();
        assert_eq!(
            from_attribute, expected,
            "preserve the attribute choice and Tribute"
        );
    }
    for unsupported in [unknown, unknown_attribute] {
        assert!(
            calc.unsupported_modifier_texts()
                .iter()
                .any(|l| l == unsupported)
        );
    }
    for supported in [line, minion_line, intelligence, strength] {
        assert!(
            !calc
                .unsupported_modifier_texts()
                .iter()
                .any(|l| l == supported)
        );
    }
    assert!(
        calc.unsupported_modifier_texts()
            .iter()
            .any(|l| l.contains("Tree:4: missing timeless"))
    );
    build.tree.allocated_nodes.extend([NodeId(5), NodeId(7)]);
    let calc = calculate_with_data_session(&build, &data, &options).unwrap();
    let elemental: f64 = calc
        .mods_named("ElementalDamage")
        .iter()
        .filter_map(|m| m.value.as_number())
        .sum();
    assert_eq!(elemental, 18.0);
    assert_eq!(calc.base_sum("Intelligence"), 12.0);
    assert_eq!(calc.base_sum("Strength"), 10.0);
    let minion_mods = calc.minion_stat_mods(0, "Damage");
    let from_small: Vec<_> = minion_mods
        .iter()
        .filter(|m| {
            m.active
                && m.modifier
                    .origin
                    .as_ref()
                    .is_some_and(|o| o.source_id.id == "node.2")
        })
        .collect();
    assert_eq!(
        from_small.iter().filter_map(|m| m.value).sum::<f64>(),
        6.0,
        "nested minion payload keeps the original4 plus its scaled delta2"
    );
    let scaled_dps = calc.minion_output(0).unwrap().dps;
    build.tree.allocated_nodes.retain(|n| n.0 != 30115);
    let unscaled = calculate_with_data_session(&build, &data, &options).unwrap();
    assert_eq!(unscaled.base_sum("Intelligence"), 12.0);
    assert_eq!(unscaled.base_sum("Strength"), 10.0);
    let unscaled_dps = unscaled.minion_output(0).unwrap().dps;
    assert!(
        (scaled_dps / unscaled_dps - 1.12 / 1.08).abs() < 1e-8,
        "two small passives grant12% with effect versus8% without it"
    );
    // No conquest means no directive is consumed or applied.
    let plain = jewel(&format!("{line}\n{intelligence}\n{strength}"));
    let no_conquest = self::build(&plain, &[900001, 2, 3]);
    let state = passive_jewel_state(&no_conquest, &data);
    assert!(state.nodes.is_empty());
    assert!(!state.handled_modifiers.iter().any(|l| l == line));
    assert!(!state.handled_modifiers.iter().any(|l| l == intelligence));
    assert!(!state.handled_modifiers.iter().any(|l| l == strength));
}

#[test]
fn conquered_attribute_grants_follow_imported_allocation_and_socket_gates() {
    let mut data = data().clone();
    data.passive_nodes = [
        node(900001, "socket", "Socket", "jewel_socket", 0.0, &[]),
        node(2, "small", "Small", "normal", 100.0, &[]),
    ]
    .into_iter()
    .chain((3..=7).map(|id| {
        node(
            id,
            "attr",
            "Attribute",
            "normal",
            if id == 7 { 100000.0 } else { 100.0 },
            &["+5 to any [Attributes|Attribute]"],
        )
    }))
    .map(|n| (n.skill, n))
    .collect();
    let text = jewel(
        "Glorifying the defilement of 10913 souls in tribute to Tecrod\nPassives in radius are Conquered by the Abyssals\nHistoric\nConquered Attribute Passive Skills also grant +6 to Intelligence",
    );
    for second in [false, true] {
        for socket_allocated in [false, true] {
            let nodes = if socket_allocated {
                "900001,2,3,4,5,7"
            } else {
                "2,3,4,5,7"
            };
            let xml = format!(
                r#"<PathOfBuilding2>
<Build level="85" className="Witch"/>
<Tree activeSpec="1"><Spec nodes="{nodes}">
<WeaponSet1 nodes="4"/><WeaponSet2 nodes="5"/>
<Sockets><Socket nodeId="900001" itemId="1"/></Sockets>
<Overrides><AttributeOverride strNodes="3,4,5,6,7"/></Overrides>
</Spec></Tree>
<Items activeItemSet="1"><Item id="1">{text}</Item>
<ItemSet id="1" useSecondWeaponSet="{second}"/></Items>
</PathOfBuilding2>"#
            );
            let build = import_build(&xml).unwrap().build;
            assert_eq!(build.radius_jewels.len(), usize::from(socket_allocated));
            let calc =
                calculate_with_data_session(&build, &data, &DataOrchestratorOptions::default())
                    .unwrap();
            assert_eq!(
                calc.base_sum("Intelligence"),
                if socket_allocated { 12.0 } else { 0.0 }
            );
            let mut sources: Vec<_> = calc
                .mods_named("Intelligence")
                .iter()
                .map(|m| m.origin.as_ref().unwrap().source_id.id.clone())
                .collect();
            sources.sort();
            let expected = if socket_allocated {
                vec!["node.3", if second { "node.5" } else { "node.4" }]
            } else {
                vec![]
            };
            assert_eq!(
                sources, expected,
                "unallocated, outside-radius and inactive-set nodes cannot grant attributes"
            );
        }
    }
}

#[test]
fn conquered_attribute_grants_use_current_socket_geometry() {
    // All three attribute nodes are within 1,050 units of socket 344 on 1_0.
    // Keep the modifier and attribute choices independent of character equipment.
    let data = data();
    for (
        class,
        attribute,
        class_base,
        socket,
        affected,
        choices,
        seed,
        conqueror,
        roll,
        other_base,
        inc,
        before,
        after,
    ) in [
        (
            "Huntress",
            "Intelligence",
            7.0,
            344,
            vec![46628, 44872],
            vec![AttributeChoice::Strength, AttributeChoice::Dexterity],
            10913,
            "Tecrod",
            6,
            136,
            3,
            147.0,
            160.0,
        ),
        (
            "Warrior",
            "Strength",
            15.0,
            344,
            vec![46628, 44872, 15782],
            vec![AttributeChoice::Strength; 3],
            2788,
            "Amanamu",
            5,
            223,
            7,
            271.0,
            287.0,
        ),
    ] {
        let conquest = format!(
            "Glorifying the defilement of {seed} souls in tribute to {conqueror}\nPassives in radius are Conquered by the Abyssals\nHistoric"
        );
        let line = format!("Conquered Attribute Passive Skills also grant +{roll} to {attribute}");
        let options = DataOrchestratorOptions {
            extra_modifier_texts: vec![
                format!("+{other_base} to {attribute}"),
                format!("{inc}% increased {attribute}"),
            ],
            ..Default::default()
        };
        for (directive, expected) in [("", before), (line.as_str(), after)] {
            let text = jewel(&format!("{conquest}\n{directive}"));
            let build = Build::new()
                .with_character(CharacterIdentity {
                    level: 100,
                    class_name: class.into(),
                    ascendancy_name: String::new(),
                })
                .with_tree(PassiveTreeSpec {
                    allocated_nodes: std::iter::once(socket)
                        .chain(affected.iter().copied())
                        .map(NodeId)
                        .collect(),
                    attribute_overrides: affected
                        .iter()
                        .copied()
                        .map(NodeId)
                        .zip(choices.iter().copied())
                        .collect(),
                    ..Default::default()
                })
                .with_tree_version(Some("1_0".into()))
                .with_jewels(vec![parse_pob_xml_item(&text).unwrap()])
                .with_radius_jewels(vec![radius_jewel_from_text(socket, &text).unwrap()]);
            let calc = calculate_with_data_session(&build, data, &options).unwrap();
            assert_eq!(
                calc.attribute_total(attribute, class_base),
                expected,
                "{class}: {directive}"
            );
            assert_eq!(calc.base_sum("Tribute"), affected.len() as f64 * 3.0);
            if !directive.is_empty() {
                assert!(!calc.unsupported_modifier_texts().contains(&line));
                for id in &affected {
                    let added: Vec<_> = calc
                        .mods_named(attribute)
                        .into_iter()
                        .filter(|m| {
                            m.source.as_deref() == Some(format!("+{roll} to {attribute}").as_str())
                                && m.origin
                                    .as_ref()
                                    .is_some_and(|o| o.source_id.id == format!("node.{id}"))
                        })
                        .collect();
                    // Smith's original +5 Strength has the same text as its grant.
                    assert_eq!(
                        added
                            .iter()
                            .filter_map(|m| m.value.as_number())
                            .sum::<f64>(),
                        if attribute == "Strength" { 10.0 } else { 6.0 }
                    );
                }
            }
        }
    }
}

/// Hulking Form scales allocated small passives: a Normal "+10 to Strength"
/// becomes +15 with "50% increased effect of Small Passive Skills", while a
/// Notable "+10 to Strength" stays +10 (game: Hulking Form, Titan Warrior1).
#[test]
fn hulking_form_scales_small_passives_but_not_notables() {
    let mut data = data().clone();
    data.passive_nodes = [
        node(11, "small", "Small", "normal", 0.0, &["+10 to Strength"]),
        node(
            12,
            "notable",
            "Notable",
            "notable",
            0.0,
            &["+10 to Strength"],
        ),
        node(
            30115,
            "hulking",
            "Hulking Form",
            "notable",
            0.0,
            &["50% increased effect of Small Passive Skills"],
        ),
    ]
    .into_iter()
    .map(|n| (n.skill, n))
    .collect();
    let options = DataOrchestratorOptions {
        inject_character_base: true,
        ..Default::default()
    };
    let plain = Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Warrior".into(),
            ascendancy_name: "Titan".into(),
        })
        .with_tree(PassiveTreeSpec {
            allocated_nodes: vec![NodeId(11), NodeId(12)].into_iter().collect(),
            ..Default::default()
        });
    let base = calculate_with_data_session(&plain, &data, &options).unwrap();
    assert_eq!(base.base_sum("Strength"), 20.0);
    let build = Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Warrior".into(),
            ascendancy_name: "Titan".into(),
        })
        .with_tree(PassiveTreeSpec {
            allocated_nodes: vec![NodeId(11), NodeId(12), NodeId(30115)]
                .into_iter()
                .collect(),
            ..Default::default()
        });
    let calc = calculate_with_data_session(&build, &data, &options).unwrap();
    // 10 * 1.5 (small, scaled) + 10 (notable, unscaled).
    assert_eq!(calc.base_sum("Strength"), 25.0);
}

// UniqueJewelAlternateTreeInRadiusAbyssal and AlternatePassiveSkills:
// Disciple of Darkness grants 20% increased Tribute. Cruel Strength grants
// +2 Strength per 25 Tribute. These are observed choices, never seed predictions.
#[test]
fn timeless_notables_use_socket_family_and_final_tribute_before_attributes() {
    let mut data = data().clone();
    data.passive_nodes = [
        node(900001, "socket", "Socket", "jewel_socket", 0.0, &[]),
        node(
            2,
            "first",
            "First",
            "notable",
            100.0,
            &["+100 to maximum Life"],
        ),
        node(
            3,
            "second",
            "Second",
            "notable",
            120.0,
            &["+200 to maximum Life"],
        ),
        node(
            4,
            "outside",
            "Outside",
            "notable",
            10000.0,
            &["+30 to maximum Life"],
        ),
        node(
            5,
            "attr",
            "Attribute",
            "normal",
            100.0,
            &["+5 to any Attribute"],
        ),
    ]
    .into_iter()
    .chain((6..10).map(|id| {
        node(
            id,
            "small",
            "Small",
            "normal",
            100.0,
            &["+50 to maximum Life"],
        )
    }))
    .map(|n| (n.skill, n))
    .collect();
    let text = jewel(
        "Glorifying the defilement of 8682 souls in tribute to Amanamu\nPassives in radius are Conquered by the Abyssals",
    );
    let allocated = [900001, 2, 3, 4, 5, 6, 7, 8, 9];
    let mut changed = build(&text, &allocated);
    let options = DataOrchestratorOptions {
        inject_character_base: true,
        ..Default::default()
    };
    let calculate = |b: &Build| calculate_with_data_session(b, &data, &options).unwrap();
    let base = calculate(&changed);
    assert_eq!(base.base_sum("Tribute"), 23.0);
    let group = &passive_jewel_state(&changed, &data).timeless[0];
    assert_eq!(group.notables, [2, 3]);
    assert!(
        group
            .candidates
            .iter()
            .all(|c| c.id.starts_with("abyss_notable_"))
    );
    changed.radius_jewels[0]
        .timeless_choices
        .insert(3, "abyss_notable_16".into());
    let partial = calculate(&changed);
    assert_eq!(partial.output().life, base.output().life);
    assert_eq!(
        passive_jewel_state(&changed, &data)
            .unresolved
            .into_iter()
            .collect::<Vec<_>>(),
        [2]
    );
    changed.radius_jewels[0]
        .timeless_choices
        .insert(2, "abyss_notable_1".into());
    let state = passive_jewel_state(&changed, &data);
    assert!(state.warnings.is_empty());
    assert_eq!(state.nodes[&3].name, "Cruel Strength");
    assert_eq!(
        state.nodes[&3].stats,
        data.passive_jewels.nodes["abyss_notable_16"].stats
    );
    let selected = calculate(&changed);
    assert_eq!(selected.config().multiplier("Tribute"), 28.0);
    assert_eq!(
        selected.base_sum("Strength") - base.base_sum("Strength"),
        2.0
    );
    assert_eq!(
        selected.output().life - base.output().life,
        2.0 * data.constants.character_constants.life_per_strength
    );
    assert!(selected.mods_named("Strength").iter().any(|m| {
        m.origin
            .as_ref()
            .is_some_and(|o| o.source_id.id == "node.3")
    }));
    assert!(
        !selected
            .unsupported_modifier_texts()
            .iter()
            .any(|s| s.contains("timeless"))
    );
    changed.tree.allocated_nodes.retain(|n| n.0 != 3);
    assert_eq!(calculate(&changed).output().life, base.output().life);
    // A forged selection cannot turn a small, out-of-radius or other-family
    // node into an alternate passive, or pass arbitrary text to the parser.
    changed.radius_jewels[0].timeless_choices = [
        (2, "kalguur_notable1".into()),
        (4, "abyss_notable_1".into()),
        (5, "+1000 to Strength".into()),
    ]
    .into();
    let invalid = passive_jewel_state(&changed, &data);
    assert_eq!(
        invalid.invalid_timeless_choices,
        [(900001, 2), (900001, 4), (900001, 5)]
    );
    assert!(invalid.unresolved.contains(&2));
    assert_eq!(calculate(&changed).output().life, base.output().life);

    let kalguur = jewel(
        "Remembrancing 1234 songworthy deeds by the line of Vorana\nPassives in radius are Conquered by the Kalguur",
    );
    let mut heroic = build(&kalguur, &allocated);
    let unchosen = calculate(&heroic);
    heroic.radius_jewels[0]
        .timeless_choices
        .insert(2, "kalguur_notable14".into());
    let state = passive_jewel_state(&heroic, &data);
    assert_eq!(state.nodes[&2].name, "Wrest Control");
    assert!(!state.nodes.contains_key(&6));
    assert!(
        state.timeless[0]
            .candidates
            .iter()
            .all(|c| c.id.starts_with("kalguur_notable"))
    );
    assert_eq!(
        calculate(&heroic).base_sum("Strength") - unchosen.base_sum("Strength"),
        15.0
    );
}

// AlternatePassiveSkills abyss notables whose base clauses live in whole-line special rules
// (`per N Tribute` scaling): Hollow Bones (abyss_notable_24), Creature of Death (abyss_notable_2),
// Domineering Commands (abyss_notable_20), Worthy Tithes (abyss_notable_21),
// Resilient Wards (abyss_notable_28), Unreal Potential (abyss_notable_18),
// and Boneshedder (abyss_notable_6, known unmodelled fork).
#[test]
fn abyss_notables_with_special_rule_per_tribute_scaling_calculate_and_classify() {
    let mut data = data().clone();
    data.passive_nodes = [
        node(900001, "socket", "Socket", "jewel_socket", 0.0, &[]),
        node(
            2,
            "notable_a",
            "Notable A",
            "notable",
            100.0,
            &["+100 to maximum Life"],
        ),
        node(
            3,
            "notable_b",
            "Notable B",
            "notable",
            120.0,
            &["+100 to maximum Life"],
        ),
    ]
    .into_iter()
    .chain((10..20).map(|id| {
        // 10 normal small passives in radius -> 10 * 5 = 50 Tribute.
        node(
            id,
            "small",
            "Small",
            "normal",
            100.0,
            &["+10 to Evasion Rating"],
        )
    }))
    .map(|n| (n.skill, n))
    .collect();
    let text = jewel(
        "Glorifying the defilement of 8682 souls in tribute to Amanamu\nPassives in radius are Conquered by the Abyssals",
    );
    let allocated: Vec<u32> = [900001, 2, 3].into_iter().chain(10..20).collect();
    let base_build = || {
        let mut b = build(&text, &allocated);
        b.config
            .global_modifier_texts
            .push("+1000 to Evasion Rating".into());
        b.config
            .global_modifier_texts
            .push("+1000 to maximum Life".into());
        b
    };
    let options = DataOrchestratorOptions {
        inject_character_base: true,
        ..Default::default()
    };
    let run = |b: &Build| calculate_with_data_session(b, &data, &options).unwrap();

    // abyss_notable_24 (Hollow Bones): 2% increased Evasion per 10 Tribute (50 -> +10%),
    // and Gain Deflection Rating equal to 2% of Evasion Rating per 25 Tribute (50 -> 4%).
    let mut hollow = base_build();
    hollow.radius_jewels[0]
        .timeless_choices
        .insert(2, "abyss_notable_24".into());
    hollow.radius_jewels[0]
        .timeless_choices
        .insert(3, "abyss_notable_2".into());
    let calc = run(&hollow);
    assert_eq!(calc.config().multiplier("Tribute"), 50.0);
    assert!(
        calc.output().deflection_rating > 0.0,
        "Hollow Bones should grant Deflection Rating from Evasion per 25 Tribute"
    );
    // Creature of Death (abyss_notable_2): Recover 1% of maximum Life on Kill per 50 Tribute -> 1% of Life.
    let expected_on_kill = (calc.output().life * 0.01).ceil();
    assert_eq!(calc.output().life_on_kill, expected_on_kill);
    assert!(
        calc.unsupported_modifier_texts().is_empty(),
        "Hollow Bones & Creature of Death should parse cleanly: {:?}",
        calc.unsupported_modifier_texts()
    );

    // abyss_notable_20 (Domineering Commands) + abyss_notable_21 (Worthy Tithes)
    // + abyss_notable_28 (Resilient Wards) + abyss_notable_6 (Boneshedder).
    for (notable_id, expected_mod, expected_val) in [
        ("abyss_notable_21", "RemnantEffect", 10.0), // 2% * floor(50/10)
        ("abyss_notable_28", "CharmEffect", 5.0),    // 1% * floor(50/10)
    ] {
        let mut b = base_build();
        b.radius_jewels[0]
            .timeless_choices
            .insert(2, notable_id.into());
        b.radius_jewels[0]
            .timeless_choices
            .insert(3, "abyss_notable_20".into());
        let s = run(&b);
        assert_eq!(
            s.mod_db().sum_by_name(
                pobr_data::modifier::ModType::Inc,
                s.config(),
                &[expected_mod]
            ),
            expected_val,
            "{notable_id} should scale {expected_mod} by Tribute=50"
        );
        assert!(
            s.mods_named("Damage").iter().any(|m| m.source.as_deref()
                == Some("Empowered Attacks deal 2% increased damage per 10 Tribute")),
            "Domineering Commands should inject Empowered Attack Damage"
        );
        assert!(
            s.unsupported_modifier_texts().is_empty(),
            "{notable_id} + abyss_notable_20 unexpected unsupported: {:?}",
            s.unsupported_modifier_texts()
        );
    }

    // Unreal Potential (abyss_notable_18): "1% chance when you gain a Charge to gain an
    // additional Charge per 10 Tribute" reuses ExtraChargeChance from resource_generation.
    let mut unreal = base_build();
    unreal.radius_jewels[0]
        .timeless_choices
        .insert(2, "abyss_notable_18".into());
    unreal.radius_jewels[0]
        .timeless_choices
        .insert(3, "abyss_notable_1".into());
    for (var, rate) in [
        ("powerChargeGainsPerSecond", 4.0),
        ("frenzyChargeGainsPerSecond", 2.0),
        ("enduranceChargeGainsPerSecond", 1.0),
    ] {
        unreal.config.raw_inputs.values.insert(
            var.into(),
            pobr_rules::rules::config_interpreter::ConfigInputValue::Number(rate),
        );
    }
    let unreal_calc = run(&unreal);
    // 50 base Tribute * 1.2 (Disciple of Darkness) = 60 -> floor(60 / 10) * 1% = 6%.
    assert_eq!(unreal_calc.config().multiplier("Tribute"), 60.0);
    assert!(
        (unreal_calc.base_sum("ExtraChargeChance") - 6.0).abs() < 1e-9,
        "ExtraChargeChance={}",
        unreal_calc.base_sum("ExtraChargeChance")
    );
    let resources = &unreal_calc.output().resource_generation;
    assert!(
        (resources.charge_per_second[0] - 4.24).abs() < 1e-9,
        "{resources:?}"
    );
    assert!(
        (resources.charge_per_second[1] - 2.12).abs() < 1e-9,
        "{resources:?}"
    );
    assert!(
        (resources.charge_per_second[2] - 1.06).abs() < 1e-9,
        "{resources:?}"
    );
    assert!(
        unreal_calc.unsupported_modifier_texts().is_empty(),
        "Unreal Potential unexpected unsupported: {:?}",
        unreal_calc.unsupported_modifier_texts()
    );
    let unreal_diag = diagnose(&unreal, &data, &options).unwrap();
    let unreal_usage = line_usage(&unreal_diag, &unreal, &data);
    let unreal_line = &data.passive_jewels.nodes["abyss_notable_18"].stats[0];
    let unreal_row = unreal_usage
        .lines
        .iter()
        .find(|row| {
            row.source_id.as_deref() == Some("node.2")
                && row.text.as_deref() == Some(unreal_line.as_str())
        })
        .expect("abyss_notable_18 line in usage ledger");
    assert_eq!(unreal_row.status, LineStatus::Applied, "{unreal_row:?}");

    // Boneshedder (abyss_notable_6) must not leak a partial ProjectileCount modifier.
    let mut fork = base_build();
    fork.radius_jewels[0]
        .timeless_choices
        .insert(2, "abyss_notable_6".into());
    fork.radius_jewels[0]
        .timeless_choices
        .insert(3, "abyss_notable_1".into());
    let fork_calc = run(&fork);
    assert!(
        !fork_calc
            .mods_named("ProjectileCount")
            .iter()
            .any(|m| m.source.as_deref().is_some_and(|s| s.contains("Forking")))
    );
}
