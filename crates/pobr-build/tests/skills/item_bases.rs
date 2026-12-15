//! Imported item names retain their affixes; calculations resolve the game base.

use pobr_build::{
    DataOrchestratorOptions, calculate_with_data, calculate_with_data_session, parse_build,
};
use pobr_data::item::EquipmentSlot;
use pobr_rules::skill_env::{off_hand_defence, per_shield_defence_scale, weapon_item_contribution};

use crate::test_data;

fn imported(slot: &str, item: &str, skill: &str) -> pobr_build::Build {
    parse_build(&format!(
        r#"<PathOfBuilding2><Build level="90" className="Witch"/>
<Skills><Skill><Gem skillId="{skill}" level="20"/></Skill></Skills>
<Items><Item id="1">{item}</Item><ItemSet id="1"><Slot name="{slot}" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#
    ))
    .unwrap()
}

#[test]
fn shield_local_defences_match_the_defence_panel_and_skill_scaling() {
    let data = test_data();
    let options = DataOrchestratorOptions {
        inject_character_base: false,
        ..Default::default()
    };
    for (increase, modifiers, expected) in [
        (
            "20% increased Armour, Evasion and Energy Shield",
            "+267 to Armour\n33% increased Armour\n107% increased Armour\n+80 to Evasion Rating\n+40 to maximum Energy Shield",
            [1657.0, 115.0, 58.0],
        ),
        (
            "40% increased Armour and Evasion",
            "+80 to Evasion Rating\n+40 to maximum Energy Shield",
            [444.0, 134.0, 48.0],
        ),
        (
            "40% increased Evasion Rating",
            "+80 to Evasion Rating\n+40 to maximum Energy Shield",
            [317.0, 134.0, 48.0],
        ),
        // UniqueLocalIncreasedEvasionRatingPercent5 (Bristleboar): the negative
        // local_evasion_rating_+% is displayed as reduced Evasion Rating.
        (
            "50% reduced Evasion Rating",
            "+80 to Evasion Rating\n+40 to maximum Energy Shield",
            [317.0, 48.0, 48.0],
        ),
        ("20% increased Armour", "+267 to Armour", [765.0, 0.0, 0.0]),
        (
            "40% increased Armour, Evasion and Energy Shield",
            "+80 to Evasion Rating\n+40 to maximum Energy Shield\nHas +1 to Armour per player level\nHas +1 to Evasion Rating per player level\nHas +1 to maximum Energy Shield per player level",
            [595.2, 285.2, 218.2],
        ),
    ] {
        for display in ["", "Armour: 1\nEvasion Rating: 2\nEnergy Shield: 3\n"] {
            let text = format!(
                "Rarity: RARE\nTest Shield\nTawhoan Tower Shield\nQuality: 20\n{display}Implicits: 1\n{increase}\n{modifiers}"
            );
            let build = imported("Weapon 2", &text, "FireballPlayer");
            let panel = calculate_with_data_session(&build, data, &options).unwrap();
            for (idx, (name, suffix)) in [
                ("Armour", "armour"),
                ("Evasion", "evasion_rating"),
                ("EnergyShield", "energy_shield"),
            ]
            .into_iter()
            .enumerate()
            {
                let rating = off_hand_defence(&build, data, idx);
                let (panel_base, panel_increase, _) = panel.stat_totals(name);
                assert!(
                    (panel_base - expected[idx]).abs() < 1e-9,
                    "{increase}, {display:?}, {name}: {panel_base}"
                );
                assert_eq!(
                    panel_increase, 0.0,
                    "{increase}: local modifier leaked globally"
                );
                assert_eq!(rating, panel_base, "shield scaling and panel: {name}");
                for divisor in [5, 15] {
                    let stat = format!(
                        "off_hand_maximum_added_physical_damage_per_{divisor}_shield_{suffix}"
                    );
                    assert_eq!(
                        per_shield_defence_scale(&stat, &build, data),
                        Some((true, (panel_base / f64::from(divisor)).floor())),
                        "{increase}: {stat}"
                    );
                }
            }
        }
    }
}

#[test]
fn hidden_weapon_splits_precede_the_local_physical_modifiers() {
    let data = test_data();
    let loaded = imported(
        "Weapon 1",
        "Rarity: MAGIC\nHeavy Infernal Crossbow\nQuality: 20\nImplicits: 1\n20% more Ignite duration\nAdds 31 to 52 Physical Damage\n100% increased Physical Damage",
        "RapidShotPlayer",
    );
    let weapon = &loaded.items[&EquipmentSlot::Weapon1];
    let local = weapon_item_contribution(weapon, data).unwrap();
    // 29–164 base, 35% fire. Floor both ranges before local physical scaling.
    assert!((local.phys_min - (18.0 + 31.0) * 2.0 * 1.2).abs() < 1e-8);
    assert!((local.phys_max - (106.0 + 52.0) * 2.0 * 1.2).abs() < 1e-8);
    let session = calculate_with_data_session(&loaded, data, &Default::default()).unwrap();
    for (name, value) in [("FireDamageMin", 10.0), ("FireDamageMax", 57.0)] {
        let rows = session.mods_named(name);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].value.as_number(), Some(value));
    }
    // Compare with a synthetic physical-only base and the same fire damage
    // explicitly added to that weapon, through the full hit pipeline.
    let mut plain = data.clone();
    plain.intrinsic_weapon_damage.clear();
    let base = plain
        .base_items
        .get_mut("Infernal Crossbow")
        .unwrap()
        .weapon
        .as_mut()
        .unwrap();
    base.physical_min = 18;
    base.physical_max = 106;
    let mut control = loaded.clone();
    control
        .items
        .get_mut(&EquipmentSlot::Weapon1)
        .unwrap()
        .modifier_texts
        .push("Adds 10 to 57 Fire Damage".into());
    let expected = calculate_with_data(&control, &plain, &Default::default()).unwrap();
    assert!(session.output().dps > 0.0);
    assert_eq!(session.output().dps, expected.dps);
    assert_eq!(session.output().ignite_dps, expected.ignite_dps);
}

#[test]
fn intrinsic_ranges_share_the_original_base_and_are_kept_out_of_spells() {
    use pobr_data::constants::DamageType::{Chaos, Cold, Lightning};
    use pobr_rules::skill_env::WeaponBaseLookup;
    let data = test_data();
    let staff = data
        .intrinsic_damage("Runeforged Crescent Quarterstaff")
        .unwrap();
    assert_eq!(staff.physical, [0.0, 0.0]);
    assert_eq!(
        staff.other,
        vec![(Cold, 38.0, 79.0), (Lightning, 38.0, 79.0)]
    );
    let bow = data.intrinsic_damage("Fanatic Bow").unwrap();
    assert_eq!(bow.physical, [45.0, 75.0]);
    assert_eq!(bow.other, vec![(Chaos, 28.0, 64.0)]);
    let mixed = data.intrinsic_damage("Runeforged Sturdy Crossbow").unwrap();
    assert_eq!(mixed.physical, [4.0, 40.0]);
    assert_eq!(mixed.other, vec![(Lightning, 25.0, 297.0)]);
    assert!(data.intrinsic_damage("Runemastered Torment Club").is_none());
    let spell = imported(
        "Weapon 1",
        "Rarity: NORMAL\nFanatic Bow\nImplicits: 0",
        "FireballPlayer",
    );
    let session = calculate_with_data_session(&spell, data, &Default::default()).unwrap();
    assert!(session.mods_named("ChaosDamageMin").is_empty());
}

#[test]
fn manifest_weapon_retains_intrinsic_damage_exactly_once() {
    let data = test_data();
    let run = |source, data: &pobr_build::BuildData| {
        let b = imported("Weapon 1", source, "ManifestWeaponPlayer");
        calculate_with_data(&b, data, &Default::default())
            .unwrap()
            .minions[0]
            .dps
    };
    let mut plain = data.clone();
    plain.intrinsic_weapon_damage.clear();
    let item = "Rarity: NORMAL\nBolting Quarterstaff\nImplicits: 0";
    let explicit = format!("{item}\nAdds 1 to 100 Lightning Damage");
    assert!(run(item, data) > run(item, &plain));
    assert_eq!(run(item, data), run(&explicit, &plain));
}

#[test]
fn manifest_weapon_copies_a_magic_structured_hammer_and_its_local_damage() {
    let data = test_data();
    let magic_text = "Rarity: MAGIC\nSquire's Structured Hammer\nQuality: 20\nImplicits: 1\n40% chance to Daze on Hit\n16% increased Physical Damage\n+20 to Accuracy Rating";
    let magic = imported("Weapon 1", magic_text, "ManifestWeaponPlayer");
    let canonical = imported(
        "Weapon 1",
        &magic_text.replace("Squire's Structured Hammer", "Structured Hammer"),
        "ManifestWeaponPlayer",
    );
    let weapon = &magic.items[&EquipmentSlot::Weapon1];
    let local = weapon_item_contribution(weapon, data).unwrap();
    let base = data.weapon_base("Structured Hammer").unwrap();
    assert!((local.phys_min - f64::from(base.physical_min) * 1.16 * 1.20).abs() < 1e-9);
    assert!((local.phys_max - f64::from(base.physical_max) * 1.16 * 1.20).abs() < 1e-9);
    let run =
        |build: &_| calculate_with_data(build, data, &DataOrchestratorOptions::default()).unwrap();
    let actual = run(&magic);
    let expected = run(&canonical);
    assert_eq!(actual.minions.len(), 1);
    assert!(actual.minions[0].dps > 0.0);
    assert_eq!(actual.minions[0].dps, expected.minions[0].dps);
    assert_eq!(weapon.base.to_string(), "Squire's Structured Hammer");
    assert_eq!(
        weapon.modifier_texts,
        canonical.items[&EquipmentSlot::Weapon1].modifier_texts
    );
}

#[test]
fn base_resolution_keeps_exact_names_and_excludes_false_suffix_matches() {
    let data = test_data();
    for (name, expected) in [
        ("Squire's Structured Hammer", "Structured Hammer"),
        ("Chilled Warden Bow of the Mongoose", "Warden Bow"),
        ("Emerald Ring of the Fox", "Emerald Ring"),
        ("Rotund Emerald Ring of the Ruby", "Emerald Ring"),
        ("Exceptional Ornate Plate", "Ornate Plate"),
        ("Fists of Stone of the Fox", "Fists of Stone"),
        (
            "Runeforged Fists of Stone of the Fox",
            "Runeforged Fists of Stone",
        ),
        (
            "Rotund Runeforged Fists of Stone of the Fox",
            "Runeforged Fists of Stone",
        ),
    ] {
        assert_eq!(data.base_item(name).unwrap().name, expected);
    }
    for name in [
        "Unknown Weapon of the Structured Hammer",
        "Unknown Weapon of Structured Hammer",
        "UnrecognisedStructured Hammer",
        "Squire's Structured Hammer Replica",
        "Squire's Structured Hammer of ",
        "Unknown Gloves of Fists of Stone",
    ] {
        assert!(data.base_item(name).is_none(), "{name}");
    }
    let mut custom = data.clone();
    let mut exact = data.base_items["Ruby"].clone();
    exact.name = "Ruby of the Structured Hammer".into();
    custom.base_items.insert(exact.name.clone(), exact);
    assert_eq!(
        custom
            .base_item("Ruby of the Structured Hammer")
            .unwrap()
            .item_class,
        "Jewel"
    );
}

#[test]
fn decorated_base_with_of_preserves_per_level_defence() {
    let data = test_data();
    let text = "Rarity: MAGIC\nFists of Stone of the Fox\nEnergy Shield: 100\nImplicits: 1\nHas +1 to maximum Energy Shield per player level";
    let mut magic = imported("Gloves", text, "FireballPlayer");
    let mut canonical = imported(
        "Gloves",
        &text.replace("Fists of Stone of the Fox", "Fists of Stone"),
        "FireballPlayer",
    );
    magic.character.level = 100;
    canonical.character.level = 100;
    let run =
        |build: &_| calculate_with_data(build, data, &DataOrchestratorOptions::default()).unwrap();
    assert_eq!(run(&canonical).energy_shield, 100.0);
    assert_eq!(run(&magic).energy_shield, 100.0);
}

#[test]
fn magic_armour_uses_local_defences_once_and_the_base_movement_penalty() {
    let data = test_data();
    let text = "Rarity: MAGIC\nEphemeral Hawker's Jacket of Recuperation\nEvasion: 389\nEnergy Shield: 120\nQuality: 20\nImplicits: 0\n64% increased Evasion and Energy Shield\n21.9 Life Regeneration per second";
    let magic = imported("Body Armour", text, "FireballPlayer");
    let canonical = imported(
        "Body Armour",
        &text.replace(
            "Ephemeral Hawker's Jacket of Recuperation",
            "Hawker's Jacket",
        ),
        "FireballPlayer",
    );
    let run =
        |build: &_| calculate_with_data(build, data, &DataOrchestratorOptions::default()).unwrap();
    let actual = run(&magic);
    let expected = run(&canonical);
    assert!(expected.evasion > 0.0 && expected.energy_shield > 0.0);
    assert_eq!(actual.evasion, expected.evasion);
    assert_eq!(actual.energy_shield, expected.energy_shield);
    assert_eq!(
        actual.effective_movement_speed_mod,
        expected.effective_movement_speed_mod
    );
    assert_eq!(
        magic.items[&EquipmentSlot::BodyArmour].base.to_string(),
        "Ephemeral Hawker's Jacket of Recuperation"
    );
}

#[test]
fn exceptional_normal_armour_uses_existing_base_and_explicit_quality_only() {
    let data = test_data();
    let text = "Rarity: NORMAL\nExceptional Ornate Plate\nArmour: 595\nQuality: 20\nSockets: S S S S\nImplicits: 1\nRegenerate 2.45% of maximum Life per second";
    let exceptional = imported("Body Armour", text, "FireballPlayer");
    let canonical = imported(
        "Body Armour",
        &text.replace("Exceptional Ornate Plate", "Ornate Plate"),
        "FireballPlayer",
    );
    let run =
        |build: &_| calculate_with_data(build, data, &DataOrchestratorOptions::default()).unwrap();
    let actual = run(&exceptional);
    let expected = run(&canonical);
    assert_eq!(actual.armour, expected.armour);
    assert_eq!(
        actual.effective_movement_speed_mod,
        expected.effective_movement_speed_mod
    );
    let item = &exceptional.items[&EquipmentSlot::BodyArmour];
    assert_eq!(item.base.to_string(), "Exceptional Ornate Plate");
    assert_eq!(item.quality, 20);
}
