//! Bonded modifiers of socketed Runes and Idols, through a whole build.
//!
//! "Idols socketed in this item gain the benefits of their Bonded modifiers"
//! is a modifier the Fox Idol gives a Body Armour; its own Bonded modifier is
//! "+5% to Quality of all Skills". Medved's Tending is a Rune whose Bonded
//! modifiers are "3% increased maximum Life" and "3% increased maximum Mana".
//!
//! Quality shows in Archmage's reservation: its quality gives 0.5% Reservation
//! Efficiency per 1% (`base_reservation_efficiency_+%`), a whole number, on a
//! reservation of 100 Spirit. 20% quality reserves 100 / 1.10 = 91, 25%
//! reserves 100 / 1.12 = 89.

use pobr_build::{
    BuildData, DataOrchestratorOptions, calculate_with_data, calculate_with_data_report,
    item_edit::reforge_runes, parse_build,
};
use pobr_calc::calc::OutputTable;
use pobr_gamedata::GameData;

const ARCHMAGE: &str = r#"<Gem gemId="Metadata/Items/Gem/SkillGemArchmage" skillId="ArchmagePlayer" nameSpec="Archmage" level="20" quality="20" enabled="true"/>"#;

const UNLOCK: &str =
    "{enchant}{rune}Idols socketed in this item gain the benefits of their Bonded modifiers";
const QUALITY: &str = "{enchant}{rune}Bonded: +5% to Quality of all Skills";
const LIFE: &str = "{enchant}{rune}Bonded: 3% increased maximum Life";
const MANA: &str = "{enchant}{rune}Bonded: 3% increased maximum Mana";
const SOUL: &str = "{enchant}{rune}Can roll Soul modifiers";

/// "Wisdom of the Maji" on the current passive tree: "Gain the benefits of Bonded
/// modifiers on Runes and Idols".
const WISDOM_OF_THE_MAJI: &str = "42253";

use crate::test_data as data;

/// A Sorceress with Archmage and a Body Armour holding `socketed`, whose
/// socketed things give it `lines`.
fn calculate(data: &BuildData, socketed: &[&str], lines: &[&str], tree: &str) -> OutputTable {
    let mut armour = String::from("Rarity: RARE\nTest Piece\nSacrificial Regalia\n");
    for name in socketed {
        armour.push_str(&format!("Rune: {name}\n"));
    }
    armour.push_str("Implicits: 0\n");
    for line in lines {
        armour.push_str(line);
        armour.push('\n');
    }
    calculate_armour(data, &armour, tree)
}

fn calculate_armour(data: &BuildData, armour: &str, tree: &str) -> OutputTable {
    let xml = format!(
        r#"<PathOfBuilding2>
<Build level="80" className="Sorceress" ascendClassName="None" mainSocketGroup="1"/>
{tree}
<Skills defaultGemLevel="20" activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" mainActiveSkill="1">{ARCHMAGE}</Skill>
</SkillSet></Skills>
<Items activeItemSet="1"><Item id="1">{armour}</Item><ItemSet id="1"><Slot name="Body Armour" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#
    );
    let build = parse_build(&xml).expect("parse synthetic build");
    calculate_with_data(&build, data, &DataOrchestratorOptions::default()).expect("calculate")
}

#[test]
fn the_fox_idol_gives_its_own_quality_and_not_the_runes_life() {
    let data = data();
    let plain = calculate(&data, &[], &[], "");
    assert_eq!(plain.spirit_reserved, 91.0);

    let socketed = ["Fox Idol", "Medved's Tending"];
    let with_idol = calculate(&data, &socketed, &[LIFE, MANA, QUALITY, UNLOCK, SOUL], "");
    assert_eq!(with_idol.spirit_reserved, 89.0);
    assert_eq!(with_idol.life, plain.life);
    assert_eq!(with_idol.mana, plain.mana);
}

#[test]
fn bonded_modifiers_do_nothing_without_their_benefit() {
    let data = data();
    let plain = calculate(&data, &[], &[], "");
    let bonded = calculate(
        &data,
        &["Medved's Tending"],
        &[LIFE, MANA, QUALITY, SOUL],
        "",
    );
    assert_eq!(bonded.spirit_reserved, plain.spirit_reserved);
    assert_eq!(bonded.life, plain.life);
    assert_eq!(bonded.mana, plain.mana);
}

/// With the passive, a Rune's Bonded modifiers are worth what the same lines
/// are worth as ordinary modifiers of the item.
#[test]
fn the_passive_gives_the_bonded_modifiers_of_runes_too() {
    let data = data();
    let tree = |nodes: &str| {
        format!(r#"<Tree activeSpec="1"><Spec nodes="{nodes}" treeVersion="1_0"/></Tree>"#)
    };
    let socketed = ["Medved's Tending"];
    let ordinary = [
        "{enchant}{rune}3% increased maximum Life",
        "{enchant}{rune}3% increased maximum Mana",
        SOUL,
    ];
    let expected = calculate(&data, &socketed, &ordinary, &tree(""));
    let without = calculate(&data, &socketed, &[LIFE, MANA, SOUL], &tree(""));
    let with = calculate(
        &data,
        &socketed,
        &[LIFE, MANA, SOUL],
        &tree(WISDOM_OF_THE_MAJI),
    );
    assert!(without.life < expected.life && without.mana < expected.mana);
    assert_eq!(with.life, expected.life);
    assert_eq!(with.mana, expected.mana);
}

#[test]
fn reforged_iron_rune_bonds_life_and_mana_only_with_the_passive() {
    let data = data();
    let game = GameData::new(pobr_gamedata::current_data_dir());
    let rune = data
        .base_items
        .values()
        .find(|base| base.id == "Metadata/Items/SoulCores/RuneEnhance")
        .expect("target rune base");
    let armour = "Rarity: RARE\nTest Piece\nSacrificial Regalia\nSockets: S\nImplicits: 0";
    let draft = reforge_runes(
        armour,
        std::slice::from_ref(&rune.name),
        None,
        str::to_owned,
        data,
        &game,
    )
    .expect("socket the target rune");
    let reforged = draft.build_raw();
    assert!(reforged.contains("Bonded: +20 to maximum Life"));
    assert!(reforged.contains("Bonded: +20 to maximum Mana"));

    let tree = format!(
        r#"<Tree activeSpec="1"><Spec nodes="{WISDOM_OF_THE_MAJI}" treeVersion="1_0"/></Tree>"#
    );
    let plain = calculate_armour(data, armour, "");
    let plain_with_passive = calculate_armour(data, armour, &tree);
    let without = calculate_armour(data, &reforged, "");
    let with = calculate_armour(data, &reforged, &tree);
    let ordinary = calculate_armour(data, &reforged.replace("Bonded: ", ""), &tree);
    assert_eq!(without.life, plain.life);
    assert_eq!(without.mana, plain.mana);
    assert!(with.life > plain_with_passive.life);
    assert!(with.mana > plain_with_passive.mana);
    assert_eq!(with.life, ordinary.life);
    assert_eq!(with.mana, ordinary.mana);
    assert!(without.energy_shield > plain.energy_shield);
    assert_eq!(with.energy_shield, without.energy_shield);
}

#[test]
fn reforged_stone_rune_adds_to_both_thresholds_without_bonding() {
    let data = data();
    let game = GameData::new(pobr_gamedata::current_data_dir());
    let armour = "Rarity: RARE\nTest Piece\nSacrificial Regalia\nSockets: S\nImplicits: 0";
    let plain = calculate_armour(data, armour, "");
    // The armour packet carries stun_and_ailment_threshold_+ on all four tiers.
    for (rune, amount) in [
        ("Lesser Stone Rune", 50.0),
        ("Stone Rune", 80.0),
        ("Greater Stone Rune", 110.0),
        ("Perfect Stone Rune", 140.0),
    ] {
        let draft = reforge_runes(armour, &[rune.into()], None, str::to_owned, data, &game)
            .expect("socket the Stone Rune");
        let with = calculate_armour(data, &draft.build_raw(), "");
        assert_eq!(with.stun_threshold - plain.stun_threshold, amount);
        assert_eq!(with.ailment_threshold - plain.ailment_threshold, amount);
        assert_eq!(with.life, plain.life);
    }
}

#[test]
fn darkness_enthroned_selects_armour_bonuses_and_preserves_finished_rolls() {
    // Mods.local_item_benefit_socketable_as_if_{helmet,body_armour,gloves,boots,shield},
    // local_socketed_items_effect_+%, and the corresponding runes.json slots.
    let game = GameData::new(pobr_gamedata::current_data_dir());
    let belt = |as_if: &str, effect: u32| {
        format!(
            "Rarity: UNIQUE\nDarkness Enthroned\nFine Belt\nSockets: S S\nImplicits: 0\n{effect}% increased effect of Socketed Augment Items\nThis item gains bonuses from Socketed Items as though it was {as_if}"
        )
    };
    let run_report = |text: &str, nodes: &str| {
        let build = parse_build(&format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Sorceress"/>
<Tree activeSpec="1"><Spec nodes="{nodes}" treeVersion="1_0"/></Tree>
<Items><Item id="1">{text}</Item><ItemSet id="1"><Slot name="Belt" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#
        ))
        .unwrap();
        calculate_with_data_report(&build, data(), &DataOrchestratorOptions::default()).unwrap()
    };
    let run = |text: &str, nodes: &str| run_report(text, nodes).session.output().clone();
    let helmet = belt("a Helmet", 100);
    let bare = run(&helmet, "");
    let runes = [
        "Saqawal's Rune of Memory".into(),
        "Greater Desert Rune".into(),
    ];
    let names = format!("{helmet}\nRune: {}\nRune: {}", runes[0], runes[1]);
    let rolled = reforge_runes(&helmet, &runes, None, str::to_owned, data(), &game)
        .unwrap()
        .build_raw();
    assert!(rolled.contains("+36% to Fire Resistance"), "{rolled}");
    for text in [names.as_str(), rolled.as_str()] {
        let report = run_report(text, "");
        assert_eq!(
            report.session.output().fire_resistance_total,
            bare.fire_resistance_total + 36.0
        );
        assert!(
            !report
                .session
                .unsupported_modifier_texts()
                .iter()
                .any(|m| m.contains("as though it was")),
            "{:?}",
            report.session.unsupported_modifier_texts()
        );
        let bonded = run(text, WISDOM_OF_THE_MAJI);
        assert_eq!(
            bonded.fire_resistance_total,
            bare.fire_resistance_total + 56.0
        );
        assert_eq!(
            bonded.life,
            run(&format!("{helmet}\n+40 to maximum Life"), "").life
        );
    }
    let body = belt("a Body Armour", 99);
    assert!(reforge_runes(&body, &runes, None, str::to_owned, data(), &game).is_err());
    let regen = ["Tecrod's Gaze".into(), "Perfect Rebirth Rune".into()];
    let rolled = reforge_runes(&body, &regen, None, str::to_owned, data(), &game)
        .unwrap()
        .build_raw();
    assert!(rolled.contains("Regenerate 2.98%"), "{rolled}");
    assert!(rolled.contains("Regenerate 0.98%"), "{rolled}");
    let named = format!("{body}\nRune: {}\nRune: {}", regen[0], regen[1]);
    let calc = run(&rolled, "");
    assert!(calc.life_regen > bare.life_regen);
    assert_eq!(calc.life_regen, run(&named, "").life_regen);
    assert_eq!(
        calc.life_regen,
        run(
            &format!("{body}\n{{rune}}Regenerate 3.96% of maximum Life per second"),
            ""
        )
        .life_regen
    );
    // Gloves / Boots / Shield variants (no "a " before Gloves/Boots).
    let gloves = belt("Gloves", 100);
    let gloves_rolled = reforge_runes(
        &gloves,
        &["The Greatwolf's Rune of Claws".into()],
        None,
        str::to_owned,
        data(),
        &game,
    )
    .unwrap()
    .build_raw();
    assert!(
        gloves_rolled.contains("Adds 10 to 24 Physical Damage to Attacks"),
        "{gloves_rolled}"
    );
    let boots = belt("Boots", 50);
    let boots_rolled = reforge_runes(
        &boots,
        &["Farrul's Rune of the Chase".into()],
        None,
        str::to_owned,
        data(),
        &game,
    )
    .unwrap()
    .build_raw();
    assert!(
        boots_rolled.contains("7% increased Movement Speed"),
        "{boots_rolled}"
    );
    let shield = belt("a Shield", 100);
    let shield_rolled = reforge_runes(
        &shield,
        &["Ox Idol".into()],
        None,
        str::to_owned,
        data(),
        &game,
    )
    .unwrap()
    .build_raw();
    assert!(
        shield_rolled.contains("30% increased Block chance"),
        "{shield_rolled}"
    );
}
