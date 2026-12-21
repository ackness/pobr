//! Static equipment predicates for Dance with Death (14226) and Tolerant Equipment (2843).

use pobr_build::{
    Build, CharacterIdentity, DataOrchestratorOptions, SocketGroup, WeaponSet,
    calculate_with_data_session, parse_build,
};
use pobr_data::item::{EquipmentSlot, Item, ItemBaseId, ItemRarity, RolledDefence};
use pobr_rules::session::CompletedCalculationSession;

use crate::test_data as data;

const SPEED: &str = "25% more Skill Speed while Off Hand is empty and you have\na [One-Handed] [MartialWeapon|Martial Weapon] equipped in your Main Hand";
const BLEED: &str =
    "Immune to [Bleeding] if Equipped Helmet has higher [Armour] than [Evasion] Rating";
const POISON: &str =
    "Immune to [Poison] if Equipped Helmet has higher [Evasion] Rating than [Armour]";

#[test]
fn resistance_per_equipped_item_counts_modifier_presence_in_the_current_set() {
    const LINE: &str =
        "+7% to Fire and Cold Resistances per Equipped Item with a Lightning Resistance Modifier";
    let check = |build: &Build, expected: f64| {
        let plain = run(build, &[]);
        let boosted = run(build, &[LINE]);
        assert!(
            boosted.unsupported_modifier_texts().is_empty(),
            "{:?}",
            boosted.unsupported_modifier_texts()
        );
        assert_eq!(
            boosted
                .config()
                .multiplier("EquippedItemsWithLightningResistance"),
            expected
        );
        for stat in ["FireResistance", "ColdResistance"] {
            assert_eq!(
                boosted.base_sum(stat) - plain.base_sum(stat),
                7.0 * expected
            );
        }
        assert_eq!(
            boosted.output().fire_resistance - plain.output().fire_resistance,
            7.0 * expected
        );
        assert_eq!(
            boosted.output().cold_resistance - plain.output().cold_resistance,
            7.0 * expected
        );
        assert_eq!(
            boosted.output().lightning_resistance,
            plain.output().lightning_resistance
        );
    };
    for (lines, expected) in [
        (vec!["+10% to Lightning Resistance"], 1.0),
        (vec!["-10% to Lightning Resistance"], 1.0),
        (vec!["+0% to Lightning Resistance"], 0.0),
        (
            vec![
                "+10% to Lightning Resistance",
                "-10% to Lightning Resistance",
            ],
            1.0,
        ),
        (
            vec![
                "+4% to all Elemental Resistances",
                "-4% to all Elemental Resistances",
            ],
            1.0,
        ),
        (vec!["+10% to Lightning Resistance while on Low Life"], 1.0),
        (
            vec!["+10% to all Elemental Resistances per Socket filled"],
            1.0,
        ),
        (vec!["+10% to Fire Resistance"], 0.0),
        (vec!["+1% to maximum Lightning Resistance"], 0.0),
        (
            vec!["Allies in your Presence have +10% to Lightning Resistance"],
            0.0,
        ),
        (vec!["Minions have +10% to Lightning Resistance"], 0.0),
    ] {
        let mut example =
            build("FireballPlayer").set_item(EquipmentSlot::Ring1, item("Gold Ring", &lines));
        example.config.conditions.insert("LowLife".into(), false);
        check(&example, expected);
        if lines[0].contains("Low Life") || lines[0].contains("Socket filled") {
            assert_eq!(
                run(&example, &[]).base_sum("LightningResistance"),
                run(&build("FireballPlayer"), &[]).base_sum("LightningResistance")
            );
        }
    }
    let mut combined = build("FireballPlayer")
        .set_item(
            EquipmentSlot::Ring1,
            item(
                "Gold Ring",
                &[
                    "+10% to Lightning Resistance",
                    "-10% to Lightning Resistance",
                ],
            ),
        )
        .set_item(
            EquipmentSlot::Boots,
            item("Iron Greaves", &["-5% to Lightning Resistance"]),
        )
        .set_item(
            EquipmentSlot::Helmet,
            item("Iron Hat", &["+5% to all Elemental Resistances"]),
        )
        .set_item(
            EquipmentSlot::Gloves,
            item(
                "Rawhide Gloves",
                &["+7% to Lightning Resistance while on Low Life"],
            ),
        )
        .set_item(
            EquipmentSlot::BodyArmour,
            item(
                "Plate Vest",
                &["+10% to all Elemental Resistances per Socket filled"],
            ),
        );
    combined.config.conditions.insert("LowLife".into(), false);
    let mut weapon = item("Wooden Club", &[]);
    weapon
        .implicit_texts
        .push("+8% to Lightning Resistance".into());
    weapon
        .enchant_texts
        .push("+9% to Lightning Resistance".into());
    combined.items.insert(EquipmentSlot::Weapon1, weapon);
    combined.jewels.push((
        pobr_build::build::JewelSocket::Tree,
        item("Sapphire", &["+3% to Lightning Resistance"]),
    ));
    for slot in ["Flask 1", "Charm 1"] {
        combined.utility_slots.push((
            slot.into(),
            item("Golden Charm", &["+3% to Lightning Resistance"]),
        ));
    }
    check(&combined, 6.0);
    let doubled = run(&combined, &[LINE, LINE]);
    assert_eq!(
        doubled.base_sum("FireResistance") - run(&combined, &[]).base_sum("FireResistance"),
        14.0 * 6.0
    );

    for active in [1, 2] {
        for second in [false, true] {
            let xml = format!(
                r#"<PathOfBuilding2><Build level="80" className="Warrior"/>
<Skills><Skill><Gem skillId="FireballPlayer" level="20"/></Skill></Skills>
<Items activeItemSet="{active}"><Item id="1">Rarity: NORMAL
Gold Ring
+10% to Lightning Resistance
</Item><Item id="2">Rarity: NORMAL
Wooden Club
</Item><Item id="3">Rarity: NORMAL
Wooden Club
-10% to Lightning Resistance
</Item><ItemSet id="1" useSecondWeaponSet="{second}"><Slot name="Ring 1" itemId="1"/><Slot name="Weapon 1" itemId="2"/><Slot name="Weapon 1 Swap" itemId="3"/></ItemSet>
<ItemSet id="2" useSecondWeaponSet="{second}"><Slot name="Weapon 1" itemId="2"/><Slot name="Weapon 1 Swap" itemId="3"/></ItemSet></Items></PathOfBuilding2>"#
            );
            check(
                &parse_build(&xml).unwrap(),
                f64::from(active == 1) + f64::from(second),
            );
        }
    }
}

#[test]
fn damage_per_different_companion_counts_prepared_identities_in_presence() {
    const LINE: &str = "24% increased Damage per each different Companion in your Presence";
    let check = |build: &Build, expected: f64| {
        let plain = run(build, &[]);
        let boosted = run(build, &[LINE]);
        assert!(boosted.unsupported_modifier_texts().is_empty());
        assert_eq!(
            boosted.config().multiplier("DifferentCompanionsInPresence"),
            expected
        );
        assert_eq!(boosted.base_sum("Damage"), plain.base_sum("Damage"));
        let increase = boosted.mod_db().sum(
            pobr_data::modifier::ModType::Inc,
            boosted.config(),
            &[pobr_data::modifier::ModName::from("Damage")],
        ) - plain.mod_db().sum(
            pobr_data::modifier::ModType::Inc,
            plain.config(),
            &[pobr_data::modifier::ModName::from("Damage")],
        );
        assert_eq!(increase, 24.0 * expected);
        if expected == 0.0 {
            assert_eq!(boosted.output().dps, plain.output().dps);
        } else {
            assert!(boosted.output().dps > plain.output().dps);
        }
    };
    let bare = build("FireballPlayer");
    check(&bare, 0.0);
    let mut wolf = SocketGroup::new().with_gem_skill("WolfPackPlayer", 20);
    wolf.gem_skills[0].quality = 20; // Seven wolves are one different Companion.
    let one = bare.clone().add_socket_group(wolf.clone());
    check(&one, 1.0);
    check(&one.clone().add_socket_group(wolf.clone()), 1.0);
    check(
        &one.clone().add_socket_group(
            SocketGroup::new().with_gem_skill("SummonSkeletalWarriorsPlayer", 20),
        ),
        1.0,
    );
    check(
        &one.clone()
            .add_socket_group(SocketGroup::new().with_gem_skill("WildProtectorPlayer", 20)),
        2.0,
    );
    let mut inactive = one.clone();
    inactive.socket_groups[1].enabled = false;
    check(&inactive, 0.0);
    inactive = one.clone();
    inactive.socket_groups[1].gem_skills[0].enabled = false;
    check(&inactive, 0.0);
    for name in ["SummonedMinion", "MinionPresenceCount"] {
        let mut zero = one.clone();
        zero.config.multipliers.insert(name.into(), 0.0);
        check(&zero, 0.0);
    }
    let mut absent = one.clone();
    absent
        .config
        .conditions
        .insert("CompanionInPresence".into(), false);
    check(&absent, 0.0);
    let mut alternate = one.clone();
    alternate.socket_groups[1].weapon_set = Some(2);
    check(&alternate, 0.0);
    alternate.weapon_set = WeaponSet::Second;
    check(&alternate, 1.0);

    // A chosen beast's identity matters even when both use Tame Beast.
    let beast = |id: &str| {
        let mut group = SocketGroup::new().with_gem_skill("SummonBeastPlayer", 20);
        group.gem_skills[0].minion = Some(id.into());
        group
    };
    let a = beast("Metadata/Monsters/Quadrilla/Quadrilla");
    let b = beast("Metadata/Monsters/Werewolves/WerewolfPack1");
    check(
        &bare
            .clone()
            .add_socket_group(a.clone())
            .add_socket_group(a.clone()),
        1.0,
    );
    check(&bare.add_socket_group(a).add_socket_group(b), 2.0);
}

#[test]
fn companion_presence_default_requires_an_enabled_companion_skill() {
    for enabled in [None, Some(false), Some(true)] {
        for explicit in [None, Some(false), Some(true)] {
            let skill = enabled.map_or_default(|enabled| {
                format!(
                    r#"<Skill enabled="{enabled}"><Gem skillId="WolfPackPlayer" level="20" enabled="true"/></Skill>"#,
                )
            });
            let input = explicit.map_or_default(|value| {
                format!(r#"<Input name="companionInPresence" boolean="{value}"/>"#)
            });
            let xml = format!(
                r#"<PathOfBuilding2><Build level="80" className="Druid" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill>{skill}</Skills>
<Config>{input}</Config></PathOfBuilding2>"#,
            );
            let build = parse_build(&xml).unwrap();
            assert_eq!(
                build.config.conditions.get("CompanionInPresence").copied(),
                explicit
            );
            let session = run(
                &build,
                &[
                    "+100 to maximum Energy Shield",
                    "40% increased Armour, Evasion and Energy Shield while your Companion is in your Presence",
                ],
            );
            let active = explicit.unwrap_or(enabled == Some(true));
            assert_eq!(session.config().condition("CompanionInPresence"), active);
            assert_eq!(
                session.output().energy_shield,
                if active { 140.0 } else { 100.0 }
            );
        }
    }
}

fn item(base: &str, mods: &[&str]) -> Item {
    Item {
        base: ItemBaseId::from(base),
        rarity: ItemRarity::Rare,
        quality: 0,
        corrupted: false,
        implicit_texts: vec![],
        modifier_texts: mods.iter().map(|line| (*line).into()).collect(),
        enchant_texts: vec![],
        rolled_defence: RolledDefence::default(),
        socketed: vec![],
        parsed_stats: vec![],
        mod_line_meta: Vec::new(),
    }
}

fn build(skill: &str) -> Build {
    Build::new()
        .with_character(CharacterIdentity {
            level: 80,
            class_name: "Warrior".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(SocketGroup::new().with_active_skill(skill, 20))
}

fn run(build: &Build, lines: &[&str]) -> CompletedCalculationSession {
    calculate_with_data_session(
        build,
        data(),
        &DataOrchestratorOptions {
            extra_modifier_texts: lines.iter().map(|line| (*line).into()).collect(),
            ..Default::default()
        },
    )
    .unwrap()
}

fn assert_speed(build: &Build, active: bool) {
    let plain = run(build, &[]);
    let bonus = run(build, &[SPEED]);
    assert!(bonus.unsupported_modifier_texts().is_empty());
    assert!(plain.output().action_rate > 0.0);
    let ratio = bonus.output().action_rate / plain.output().action_rate;
    assert!(
        (ratio - if active { 1.25 } else { 1.0 }).abs() < 1e-9,
        "{ratio}"
    );
}

#[test]
fn dance_with_death_requires_a_one_handed_martial_main_hand_and_empty_offhand() {
    // Skill speed also affects spells: test the equipment predicate independently
    // of the skill's weapon damage flags, then check an actual mace attack.
    for (weapon, eligible) in [
        ("Wooden Club", true),
        ("Hardwood Spear", true),
        ("Dull Hatchet", true),
        ("Shortsword", true),
        ("Splintered Flail", true),
        ("Crude Claw", true),
        ("Ethereal Blade", true),
        ("Withered Wand", false),
        ("Rattling Sceptre", false),
        ("Ashen Staff", false),
        ("Wrapped Quarterstaff", false),
        ("Changeling Talisman", false),
        ("Crude Bow", false),
        ("Makeshift Crossbow", false),
        ("Felled Greatclub", false),
        ("Splitting Greataxe", false),
        ("Corroded Longsword", false),
    ] {
        assert!(data().base_items.contains_key(weapon), "{weapon}");
        let build = build("FireballPlayer").set_item(EquipmentSlot::Weapon1, item(weapon, &[]));
        assert_speed(&build, eligible);
    }
    assert_speed(&build("FireballPlayer"), false);
    let main =
        build("MeleeMaceMacePlayer").set_item(EquipmentSlot::Weapon1, item("Wooden Club", &[]));
    assert_speed(&main, true);
    for offhand in [
        "Wooden Club",
        "Golden Shield",
        "Leather Buckler",
        "Twig Focus",
        "Broadhead Quiver",
        "Rattling Sceptre",
        "Unknown Offhand",
    ] {
        assert_speed(
            &main
                .clone()
                .set_item(EquipmentSlot::Weapon2, item(offhand, &[])),
            false,
        );
    }
    // A one-handed weapon in the other hand does not qualify the main hand.
    assert_speed(
        &build("FireballPlayer").set_item(EquipmentSlot::Weapon2, item("Wooden Club", &[])),
        false,
    );
    let giants_blood = build("MeleeMaceMacePlayer").set_item(
        EquipmentSlot::Weapon1,
        item(
            "Felled Greatclub",
            &["You can wield Two-Handed Axes, Maces and Swords in one hand"],
        ),
    );
    assert!(run(&giants_blood, &[]).has_flag("GiantsBlood"));
    assert_speed(&giants_blood, false);
}

#[test]
fn dance_with_death_uses_the_imported_skills_selected_weapon_set() {
    for second in [false, true] {
        let xml = format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true" set1="{}" set2="{second}"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1">
<Item id="1">Rarity: RARE
Test Mace
Wooden Club
Implicits: 0
</Item>
<Item id="2">Rarity: RARE
Test Shield
Golden Shield
Implicits: 0
</Item>
<ItemSet id="1" useSecondWeaponSet="false">
<Slot name="Weapon 1" itemId="1"/>
<Slot name="Weapon 2" itemId="2"/>
<Slot name="Weapon 1 Swap" itemId="1"/>
</ItemSet></Items></PathOfBuilding2>"#,
            !second,
        );
        let build = parse_build(&xml).unwrap();
        assert_eq!(
            build.weapon_set,
            if second {
                WeaponSet::Second
            } else {
                WeaponSet::First
            }
        );
        assert_speed(&build, second);
    }
}

#[test]
fn helmet_immunities_compare_local_final_ratings_strictly() {
    for (helmet, bleed, poison) in [
        (None, false, false),
        (Some(item("Golden Visage", &[])), false, false),
        (
            Some(item(
                "Golden Visage",
                &["+100 to Armour", "+100 to Evasion Rating"],
            )),
            false,
            false,
        ),
        (
            Some(item("Golden Visage", &["+100 to Armour"])),
            true,
            false,
        ),
        (Some(item("Shabby Hood", &[])), false, true),
        (
            Some(item(
                "Shabby Hood",
                &["+10 to Armour", "100% increased Armour"],
            )),
            true,
            false,
        ),
    ] {
        let mut build = build("FireballPlayer");
        if let Some(mut helmet) = helmet {
            helmet.quality = 20;
            // Known game bases ignore stale imported display totals.
            helmet.rolled_defence.armour = Some(1.0);
            helmet.rolled_defence.evasion = Some(99999.0);
            build = build.set_item(EquipmentSlot::Helmet, helmet);
        }
        let plain = run(&build, &[]);
        assert!(!plain.has_flag("BleedImmune") && !plain.has_flag("PoisonImmune"));
        let result = run(&build, &[BLEED, POISON, "10000% increased Evasion Rating"]);
        assert!(result.unsupported_modifier_texts().is_empty());
        assert_eq!(result.has_flag("BleedImmune"), bleed);
        assert_eq!(result.has_flag("PoisonImmune"), poison);
        assert_eq!(
            result.output().avoid_bleeding,
            if bleed { 100.0 } else { 0.0 }
        );
        assert_eq!(
            result.output().avoid_poison,
            if poison { 100.0 } else { 0.0 }
        );
    }
}

#[test]
fn tolerant_equipment_grants_poison_immunity_in_the_second_weapon_set() {
    let mut build = parse_build(r#"<PathOfBuilding2>
<Build level="80" className="Mercenary" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes="2843"/></Tree>
<Skills><Skill set1="false" set2="true"><Gem skillId="FireballPlayer" level="20"/></Skill></Skills>
<Items activeItemSet="1">
<Item id="1">Rarity: NORMAL
Shabby Hood
Implicits: 0
</Item>
<Item id="2">Rarity: NORMAL
Staunching Charm
Implicits: 1
Grants Immunity to Bleeding
</Item>
<ItemSet id="1"><Slot name="Helmet" itemId="1"/><Slot name="Charm 1" itemId="2" active="true"/></ItemSet>
</Items></PathOfBuilding2>"#).unwrap();
    assert_eq!(build.weapon_set, WeaponSet::Second);
    let immune = run(&build, &["+1 Charm Slot"]);
    assert_eq!(immune.output().avoid_poison, 100.0);
    assert!(immune.has_flag("PoisonImmune"));
    build.tree.allocated_nodes.retain(|node| node.0 != 2843);
    let without = run(&build, &["+1 Charm Slot"]);
    assert!(!without.has_flag("PoisonImmune"));
    assert_eq!(without.output().avoid_poison, 0.0);
    // The activated Staunching Charm supplies Bleeding immunity independently.
    assert_eq!(immune.output().avoid_bleeding, 100.0);
    assert_eq!(
        immune.output().avoid_bleeding,
        without.output().avoid_bleeding
    );
}

#[test]
fn unmet_equipment_predicates_remain_inactive_without_missing_condition_leads() {
    let build = build("FireballPlayer").set_item(
        EquipmentSlot::Amulet,
        item("Gold Amulet", &[SPEED, BLEED, POISON]),
    );
    let diagnosis =
        pobr_build::diagnose(&build, data(), &DataOrchestratorOptions::default()).unwrap();
    let ledger = pobr_build::usage::line_usage(&diagnosis, &build, data());
    for condition in [
        "UsingOneHandedWeapon",
        "OffHandIsEmpty",
        "HelmetArmourHigherThanEvasion",
        "HelmetEvasionHigherThanArmour",
    ] {
        assert!(ledger.condition_states.contains(condition), "{condition}");
        assert!(
            !ledger
                .conditions
                .iter()
                .any(|entry| entry.condition == condition)
        );
    }
    for text in [SPEED, BLEED, POISON] {
        let row = ledger
            .lines
            .iter()
            .find(|line| line.text.as_deref() == Some(text))
            .unwrap();
        assert_eq!(
            row.status,
            pobr_build::usage::LineStatus::Inactive,
            "{row:?}"
        );
    }
}

#[test]
fn season_1_0_threshold_life_cost_reservation_and_martial_spell_rules() {
    // 1. Add #% of maximum Energy Shield to Stun / Ailment / Freeze Thresholds (individually)
    // and Indomitable Will (node 16498) switching Stun & Ailment additions to Mana while Freeze keeps ES.
    let es_base = build("FireballPlayer");
    let plain_es = run(&es_base, &["+200 to maximum Energy Shield"]);
    let stun_only = run(
        &es_base,
        &[
            "+200 to maximum Energy Shield",
            "Add 12% of maximum Energy Shield to your Stun Threshold",
        ],
    );
    let ailment_only = run(
        &es_base,
        &[
            "+200 to maximum Energy Shield",
            "Add 12% of maximum Energy Shield to your Ailment Threshold",
        ],
    );
    let freeze_only = run(
        &es_base,
        &[
            "+200 to maximum Energy Shield",
            "Add 15% of maximum Energy Shield to your Freeze Threshold",
        ],
    );
    assert!(
        (stun_only.output().stun_threshold - plain_es.output().stun_threshold - 24.0).abs() < 1e-6
    );
    assert!(
        (ailment_only.output().ailment_threshold - plain_es.output().ailment_threshold - 24.0)
            .abs()
            < 1e-6
    );
    assert!(
        (freeze_only.output().limit_views.freeze_threshold
            - plain_es.output().limit_views.freeze_threshold
            - 30.0)
            .abs()
            < 1e-6
    );

    let mut indomitable = es_base.clone();
    indomitable
        .tree
        .allocated_nodes
        .push(pobr_data::passive_tree::NodeId(16498));
    let indom_plain = run(
        &indomitable,
        &["+200 to maximum Energy Shield", "+200 to maximum Mana"],
    );
    assert!(indom_plain.unsupported_modifier_texts().is_empty());
    let mana = indom_plain.output().mana;
    assert!(
        (mana - 200.0).abs() > 50.0,
        "expected Mana != ES, got {mana}"
    );
    let indom_all = run(
        &indomitable,
        &[
            "+200 to maximum Energy Shield",
            "+200 to maximum Mana",
            "Add 12% of maximum Energy Shield to your Stun Threshold",
            "Add 12% of maximum Energy Shield to your Ailment Threshold",
            "Add 15% of maximum Energy Shield to your Freeze Threshold",
        ],
    );
    assert!(indom_all.unsupported_modifier_texts().is_empty());
    let expected_mana_add = (mana * 0.12).ceil();
    assert!(
        (indom_all.output().stun_threshold
            - indom_plain.output().stun_threshold
            - expected_mana_add)
            .abs()
            < 1e-6,
        "Indomitable Will stun addition: {} -> {} (expected +{expected_mana_add})",
        indom_plain.output().stun_threshold,
        indom_all.output().stun_threshold
    );
    assert!(
        (indom_all.output().ailment_threshold
            - indom_plain.output().ailment_threshold
            - expected_mana_add)
            .abs()
            < 1e-6,
        "Indomitable Will ailment addition: {} -> {} (expected +{expected_mana_add})",
        indom_plain.output().ailment_threshold,
        indom_all.output().ailment_threshold
    );
    assert!(
        (indom_all.output().limit_views.freeze_threshold_added
            - indom_plain.output().limit_views.freeze_threshold_added
            - 30.0)
            .abs()
            < 1e-6,
        "Freeze threshold addition must still add from ES (200 * 15% = 30): {} -> {}",
        indom_plain.output().limit_views.freeze_threshold_added,
        indom_all.output().limit_views.freeze_threshold_added
    );
    assert!(
        (indom_all.output().limit_views.freeze_threshold
            - indom_plain.output().limit_views.freeze_threshold
            - (expected_mana_add + 30.0))
            .abs()
            < 1e-6,
        "Freeze threshold must equal (ailment_threshold + freeze_threshold_added): {} -> {}",
        indom_plain.output().limit_views.freeze_threshold,
        indom_all.output().limit_views.freeze_threshold
    );

    // Attribution (line_usage) and detail queries (evaluated_stat_mods / stat_totals) must also
    // report the Mana-based contribution while direct Freeze threshold stays on ES, even at ES = 0.
    let stun_line = "Add 12% of maximum Energy Shield to your Stun Threshold";
    let ailment_line = "Add 12% of maximum Energy Shield to your Ailment Threshold";
    let freeze_line = "Add 15% of maximum Energy Shield to your Freeze Threshold";
    for has_es in [true, false] {
        let mut lines = vec!["+200 to maximum Mana", stun_line, ailment_line, freeze_line];
        if has_es {
            lines.insert(0, "+200 to maximum Energy Shield");
        }
        let diag = pobr_build::diagnose(
            &indomitable,
            data(),
            &DataOrchestratorOptions {
                extra_modifier_texts: lines.iter().map(|s| (*s).into()).collect(),
                ..Default::default()
            },
        )
        .unwrap();
        let mana_used = diag.session.output().mana;
        let expected_add = (mana_used * 0.12).ceil();
        let expected_freeze_status = if has_es {
            (
                pobr_build::usage::LineStatus::Applied,
                pobr_build::usage::ModifierStatus::Applied,
                Some(30.0),
            )
        } else {
            (
                pobr_build::usage::LineStatus::Inactive,
                pobr_build::usage::ModifierStatus::Inactive,
                None,
            )
        };
        assert_eq!(
            diag.session.output().energy_shield,
            if has_es { 200.0 } else { 0.0 }
        );
        assert_eq!(diag.session.stat_totals("StunThreshold").0, expected_add);
        assert_eq!(diag.session.stat_totals("AilmentThreshold").0, expected_add);
        let detail = pobr_build::breakdown::detail::stat_detail(&diag.session, "AilmentThreshold")
            .expect("AilmentThreshold detail");
        assert_eq!(
            detail.kind,
            pobr_build::breakdown::detail::DetailKind::Sources
        );
        assert_eq!(detail.sources.len(), 1);
        assert_eq!(detail.sources[0].base_total, expected_add);
        let detail_added = detail.sources[0]
            .mods
            .iter()
            .find(|m| m.mod_type == "BASE")
            .unwrap();
        assert!(detail_added.active, "has_es={has_es}");
        assert_eq!(detail_added.value, Some(expected_add), "has_es={has_es}");
        for stat in ["StunThreshold", "AilmentThreshold"] {
            let rows = diag.session.evaluated_stat_mods(stat);
            let added_row = rows
                .iter()
                .find(|r| r.modifier.mod_type == pobr_data::prelude::ModType::Base)
                .unwrap();
            assert!(added_row.active, "{stat}, has_es={has_es}");
            assert_eq!(
                added_row.value,
                Some(expected_add),
                "{stat}, has_es={has_es}"
            );
        }
        let usage = pobr_build::usage::line_usage(&diag, &indomitable, data());
        for (line_text, line_status, mod_status, expected_applied) in [
            (
                stun_line,
                pobr_build::usage::LineStatus::Applied,
                pobr_build::usage::ModifierStatus::Applied,
                Some(expected_add),
            ),
            (
                ailment_line,
                pobr_build::usage::LineStatus::Applied,
                pobr_build::usage::ModifierStatus::Applied,
                Some(expected_add),
            ),
            (
                freeze_line,
                expected_freeze_status.0,
                expected_freeze_status.1,
                expected_freeze_status.2,
            ),
        ] {
            let entry = usage
                .lines
                .iter()
                .find(|l| l.text.as_deref() == Some(line_text))
                .unwrap_or_else(|| panic!("missing usage line `{line_text}`"));
            assert_eq!(entry.status, line_status, "{line_text}, has_es={has_es}");
            assert_eq!(
                entry.modifiers[0].status, mod_status,
                "{line_text}, has_es={has_es}"
            );
            assert_eq!(
                entry.modifiers[0].applied, expected_applied,
                "{line_text}, has_es={has_es}"
            );
        }
    }

    // 2. Karui Artefacts: Attacks gain added Physical damage equal to #% of their Life Cost.
    let attack_build =
        build("BoneshatterPlayer").set_item(EquipmentSlot::Weapon1, item("Wooden Club", &[]));
    let plain_life_cost = run(&attack_build, &["Skill Mana Costs Converted to Life Costs"]);
    let boosted_life_cost = run(
        &attack_build,
        &[
            "Skill Mana Costs Converted to Life Costs",
            "Attacks gain added Physical damage equal to 15% of their Life Cost",
        ],
    );
    assert!(boosted_life_cost.unsupported_modifier_texts().is_empty());
    assert!(plain_life_cost.config().stat("LifeCost") > 0.0);
    assert!(
        boosted_life_cost.output().total_hit_avg > plain_life_cost.output().total_hit_avg,
        "added phys from LifeCost should raise hit damage: {} -> {}",
        plain_life_cost.output().total_hit_avg,
        boosted_life_cost.output().total_hit_avg
    );

    // 3. The Soul Meridian / Lord of the Wilds: non-Minion Reservation Efficiency.
    let non_minion = Build::new()
        .with_character(CharacterIdentity {
            level: 80,
            class_name: "Warrior".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(SocketGroup::new().with_gem_skill("BlinkReservationPlayer", 20));
    let minion_only = Build::new()
        .with_character(CharacterIdentity {
            level: 80,
            class_name: "Witch".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(SocketGroup::new().with_gem_skill("DeadRingerPlayer", 20));
    let blink_plain = run(&non_minion, &[]);
    let blink_inc = run(
        &non_minion,
        &["10% increased Reservation Efficiency of non-Minion Skills"],
    );
    let blink_less = run(
        &non_minion,
        &["Non-Minion Skills have 50% less Reservation Efficiency"],
    );
    assert_eq!(blink_plain.output().spirit_reserved, 60.0);
    assert_eq!(blink_inc.output().spirit_reserved, 55.0);
    assert_eq!(blink_less.output().spirit_reserved, 120.0);

    let minion_plain = run(&minion_only, &[]);
    let minion_inc = run(
        &minion_only,
        &["10% increased Reservation Efficiency of non-Minion Skills"],
    );
    let minion_less = run(
        &minion_only,
        &["Non-Minion Skills have 50% less Reservation Efficiency"],
    );
    assert!(minion_plain.output().spirit_reserved > 0.0);
    assert_eq!(
        minion_inc.output().spirit_reserved,
        minion_plain.output().spirit_reserved
    );
    assert_eq!(
        minion_less.output().spirit_reserved,
        minion_plain.output().spirit_reserved
    );

    // 4. UsingMartialWeapon: applies with Bow, Mace, or TrapTool, never with Wand or caster Staff.
    const MARTIAL_SPELL: &str = "15% increased Spell Damage while wielding a Martial Weapon";
    for (weapon_base, should_apply) in [
        ("Crude Bow", true),
        ("Wooden Club", true),
        ("Basket Trap", true),
        ("Withered Wand", false),
        ("Ashen Staff", false),
    ] {
        let spell_build =
            build("FireballPlayer").set_item(EquipmentSlot::Weapon1, item(weapon_base, &[]));
        let plain = run(&spell_build, &[]);
        let modded = run(&spell_build, &[MARTIAL_SPELL]);
        if weapon_base == "Basket Trap" {
            assert_eq!(
                modded.unsupported_modifier_texts(),
                &[
                    "Weapon weapon1: unsupported weapon flag TrapTool; generic weapon classification and UsingTrapTool conditions remain available"
                ]
            );
        } else {
            assert!(
                modded.unsupported_modifier_texts().is_empty(),
                "{weapon_base}: {:?}",
                modded.unsupported_modifier_texts()
            );
        }
        assert_eq!(
            modded.config().condition("UsingMartialWeapon"),
            should_apply,
            "{weapon_base}"
        );
        assert_eq!(
            modded.config().condition("UsingMeleeWeapon"),
            weapon_base == "Wooden Club",
            "{weapon_base}"
        );
        if weapon_base == "Basket Trap" {
            assert!(modded.config().condition("UsingTrapTool"));
            let trap_attack = run(
                &build("FireTrapPlayer").set_item(EquipmentSlot::Weapon1, item("Basket Trap", &[])),
                &[],
            );
            let flags = trap_attack.config().flags;
            assert!(flags.intersects(pobr_data::modifier::ModFlags::WEAPON));
            assert!(flags.intersects(pobr_data::modifier::ModFlags::WEAPON_2H));
            assert!(flags.intersects(pobr_data::modifier::ModFlags::WEAPON_RANGED));
        }
        if should_apply {
            assert!(
                modded.output().dps > plain.output().dps,
                "{weapon_base}: {} -> {}",
                plain.output().dps,
                modded.output().dps
            );
        } else {
            assert_eq!(modded.output().dps, plain.output().dps, "{weapon_base}");
        }
    }

    // Swapping between Withered Wand (Set 1) and Basket Trap (Set 2) toggles UsingMartialWeapon.
    let swap_trap_xml = |use_second: bool| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" ascendClassName="None" mainSocketGroup="1"/>
<Items activeItemSet="1">
<Item id="1">Rarity: NORMAL
Withered Wand
</Item>
<Item id="2">Rarity: NORMAL
Basket Trap
</Item>
<ItemSet id="1" useSecondWeaponSet="{use_second}">
<Slot name="Weapon 1" itemId="1"/>
<Slot name="Weapon 1 Swap" itemId="2"/>
</ItemSet>
</Items>
<Skills activeSkillSet="1"><SkillSet id="1">
<Skill enabled="true"><Gem enabled="true" level="20" nameSpec="Fireball" quality="0" skillId="FireballPlayer"/></Skill>
</SkillSet></Skills>
</PathOfBuilding2>"#
        )
    };
    let swap_wand = run(
        &parse_build(&swap_trap_xml(false)).unwrap(),
        &[MARTIAL_SPELL],
    );
    let swap_trap = run(
        &parse_build(&swap_trap_xml(true)).unwrap(),
        &[MARTIAL_SPELL],
    );
    assert!(!swap_wand.config().condition("UsingMartialWeapon"));
    assert!(swap_trap.config().condition("UsingMartialWeapon"));
    assert!(swap_trap.output().total_hit_avg / swap_wand.output().total_hit_avg > 1.05);
}

#[test]
fn season_1_0_batch_2a_ballista_falcon_fissure_fragment_and_warcry_rules() {
    // 1. +1 to Ballista Totem Limit raises Mortar Cannon ballista totems only, not Spell Totem.
    let mut ballista = parse_build(
        r#"<PathOfBuilding2>
<Build level="80" className="Warrior" ascendClassName="None" mainSocketGroup="1"/>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Makeshift Crossbow
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true" mainActiveSkill="2">
<Gem skillId="MetaMortarCannonPlayer" enabled="true" level="20" quality="0"/>
<Gem skillId="ClusterGrenadePlayer" enabled="true" level="20" quality="0"/>
</Skill></SkillSet></Skills></PathOfBuilding2>"#,
    )
    .unwrap();
    ballista.socket_groups[0].main_active_skill = Some(2);
    let spell_totem = parse_build(
        r#"<PathOfBuilding2>
<Build level="80" className="Sorceress" ascendClassName="None" mainSocketGroup="1"/>
<Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true" mainActiveSkill="2">
<Gem skillId="SummonMetaTotemSpellTotemPlayer" enabled="true" level="20" quality="0"/>
<Gem skillId="FireballPlayer" enabled="true" level="20" quality="0"/>
</Skill></SkillSet></Skills></PathOfBuilding2>"#,
    )
    .unwrap();
    let ballista_base = run(&ballista, &[]);
    let ballista_plus = run(&ballista, &["+1 to Ballista Totem Limit"]);
    assert!(ballista_plus.unsupported_modifier_texts().is_empty());
    assert!(ballista_base.output().active_totem_limit > 0.0);
    assert_eq!(
        ballista_plus.output().active_totem_limit - ballista_base.output().active_totem_limit,
        1.0
    );
    let spell_totem_base = run(&spell_totem, &[]);
    assert!(spell_totem_base.output().active_totem_limit > 0.0);
    assert_eq!(
        run(&spell_totem, &["+1 to Ballista Totem Limit"])
            .output()
            .active_totem_limit,
        spell_totem_base.output().active_totem_limit
    );

    // 2. Falcon Technique: 1% Attack Speed per 20 Dexterity, capped at 12%.
    let atk = build("BoneshatterPlayer").set_item(EquipmentSlot::Weapon1, item("Wooden Club", &[]));
    let falcon_line = "1% increased Attack Speed per 20 Dexterity, up to a maximum of 12%";
    let atk_at_240 = run(&atk, &["+240 to Dexterity"]);
    let falcon_at_240 = run(&atk, &["+240 to Dexterity", falcon_line]);
    let falcon_at_600 = run(&atk, &["+600 to Dexterity", falcon_line]);
    assert!(falcon_at_240.unsupported_modifier_texts().is_empty());
    let ratio_240 = falcon_at_240.output().action_rate / atk_at_240.output().action_rate;
    assert!(
        (ratio_240 - 1.12).abs() < 1e-6,
        "240+ Dex should grant full 12% attack speed cap, got {ratio_240}"
    );
    assert!(
        (falcon_at_600.output().action_rate - falcon_at_240.output().action_rate).abs() < 1e-9,
        "600 Dex must remain capped at 12%: {} vs {}",
        falcon_at_240.output().action_rate,
        falcon_at_600.output().action_rate
    );

    // 3. Skills which create Fissures deal #% increased Damage boosts Earthshatter only.
    const FISSURE_DMG: &str = "Skills which create Fissures deal 12% increased Damage";
    let fissure_skill =
        build("EarthshatterPlayer").set_item(EquipmentSlot::Weapon1, item("Wooden Club", &[]));
    let fissure_plain = run(&fissure_skill, &[]);
    let fissure_modded = run(&fissure_skill, &[FISSURE_DMG]);
    assert!(fissure_modded.unsupported_modifier_texts().is_empty());
    let fissure_ratio =
        fissure_modded.output().total_hit_avg / fissure_plain.output().total_hit_avg;
    assert!(
        (fissure_ratio - 1.12).abs() < 1e-6,
        "Fissure ratio {fissure_ratio}"
    );
    let non_fissure =
        build("BoneshatterPlayer").set_item(EquipmentSlot::Weapon1, item("Wooden Club", &[]));
    assert_eq!(
        run(&non_fissure, &[FISSURE_DMG]).output().total_hit_avg,
        run(&non_fissure, &[]).output().total_hit_avg
    );

    // 4. Fragment Skills deal #% increased Damage boosts IceFragmentsPlayer only.
    const FRAGMENT_DMG: &str = "Fragment Skills deal 50% increased Damage";
    let fragment_skill =
        build("IceFragmentsPlayer").set_item(EquipmentSlot::Weapon1, item("Crude Bow", &[]));
    let frag_plain = run(&fragment_skill, &[]);
    let frag_modded = run(&fragment_skill, &[FRAGMENT_DMG]);
    assert!(frag_modded.unsupported_modifier_texts().is_empty());
    assert!(frag_plain.output().total_hit_avg > 0.0);
    let frag_ratio = frag_modded.output().total_hit_avg / frag_plain.output().total_hit_avg;
    assert!(
        (frag_ratio - 1.50).abs() < 1e-6,
        "Fragment ratio {frag_ratio}"
    );
    let spell_skill = build("FireballPlayer");
    assert_eq!(
        run(&spell_skill, &[FRAGMENT_DMG]).output().total_hit_avg,
        run(&spell_skill, &[]).output().total_hit_avg
    );

    // 5. Warcries do not expend their Cooldown when used bypasses Warcry cooldown cap,
    // including melee empowerment uptime, while leaving the melee skill's own cooldown intact.
    let cry = build("SeismicCryPlayer");
    let cry_plain = run(&cry, &[]);
    let cry_bypass = run(&cry, &["Warcries do not expend their Cooldown when used"]);
    assert!(cry_bypass.unsupported_modifier_texts().is_empty());
    assert!(
        cry_bypass.output().action_rate > cry_plain.output().action_rate * 5.0,
        "Warcry cooldown bypass should raise action rate: {} -> {}",
        cry_plain.output().action_rate,
        cry_bypass.output().action_rate
    );

    let warcry_gain = |sess: &pobr_calc::calc::CalculationSession| -> f64 {
        sess.mods_named("DamageGainAsFire")
            .iter()
            .filter(|m| m.source.as_deref() == Some("Uptime Scaled Infernal Cry"))
            .filter_map(|m| m.value.as_number())
            .sum()
    };
    let fast_melee_with_infernal = build("BoneshatterPlayer")
        .set_item(EquipmentSlot::Weapon1, item("Wooden Club", &[]))
        .add_socket_group(SocketGroup::new().with_gem_skill("InfernalCryPlayer", 20));
    let melee_plain = run(&fast_melee_with_infernal, &[]);
    let melee_bypass = run(
        &fast_melee_with_infernal,
        &["Warcries do not expend their Cooldown when used"],
    );
    let plain_warcry_gain = warcry_gain(&melee_plain);
    let bypass_warcry_gain = warcry_gain(&melee_bypass);
    assert!(
        plain_warcry_gain > 0.0 && plain_warcry_gain < 25.0,
        "expected sub-100% baseline Infernal Cry uptime gain on fast melee, got {plain_warcry_gain}"
    );
    assert_eq!(
        bypass_warcry_gain, 49.0,
        "Warcry CooldownBypass should lift Infernal Cry empowerment uptime to 100%: {plain_warcry_gain} -> {bypass_warcry_gain}"
    );
    assert!(
        melee_bypass.output().average_damage > melee_plain.output().average_damage
            && melee_bypass.output().total_hit_avg > melee_plain.output().total_hit_avg,
        "Melee damage should rise with 100% Infernal Cry uptime"
    );

    // The melee attack's own cooldown must remain intact when Warcries bypass their cooldown.
    let forge_with_infernal = build("ForgeHammerPlayer")
        .set_item(EquipmentSlot::Weapon1, item("Wooden Club", &[]))
        .add_socket_group(SocketGroup::new().with_gem_skill("InfernalCryPlayer", 20));
    let forge_plain = run(&forge_with_infernal, &[]);
    let forge_bypass = run(
        &forge_with_infernal,
        &["Warcries do not expend their Cooldown when used"],
    );
    assert_eq!(
        forge_bypass.output().cooldown,
        forge_plain.output().cooldown
    );
    assert!(forge_bypass.output().cooldown >= 7.9);
    assert_eq!(
        forge_bypass.output().action_rate,
        forge_plain.output().action_rate
    );

    // The reverse direction: Flicker Strike's own SkillConsumesPowerChargesOnUse
    // CooldownBypass must stay local to Flicker Strike and never bypass Infernal Cry's cooldown.
    let flicker_with_infernal = build("FlickerStrikePlayer")
        .set_item(EquipmentSlot::Weapon1, item("Wrapped Quarterstaff", &[]))
        .add_socket_group(SocketGroup::new().with_gem_skill("InfernalCryPlayer", 20));
    let flicker_plain = run(&flicker_with_infernal, &[]);
    let flicker_bypass = run(
        &flicker_with_infernal,
        &["Warcries do not expend their Cooldown when used"],
    );
    let flicker_plain_gain = warcry_gain(&flicker_plain);
    let flicker_bypass_gain = warcry_gain(&flicker_bypass);
    assert!(
        flicker_plain_gain > 0.0 && flicker_plain_gain < 10.0,
        "Flicker Strike CooldownBypass must not bypass Infernal Cry cooldown, got {flicker_plain_gain}"
    );
    assert!(
        flicker_bypass_gain > flicker_plain_gain * 5.0 && flicker_bypass_gain > 40.0,
        "Warcry CooldownBypass should still lift Infernal Cry with Flicker Strike: {flicker_plain_gain} -> {flicker_bypass_gain}"
    );
}

#[test]
fn season_1_0_past_8_seconds_predicates_are_distinct_from_held_charges_and_flasks() {
    use pobr_rules::rules::config_interpreter::ConfigInputValue;

    // 1. Charges: holding 2 removable Endurance Charges does NOT satisfy "consumed in the past 8 seconds",
    // whereas spending the last charge (0 remaining, consumed recently=1) or checking the 8s input does.
    let charge_mod =
        "10% increased Armour if you've consumed an Endurance Charge in the past 8 seconds";
    let base_armour = "+500 to Armour";

    let charge_none = build("FireballPlayer");
    assert_eq!(
        run(&charge_none, &[base_armour, charge_mod])
            .output()
            .armour,
        500.0
    );

    let mut charge_held = charge_none.clone();
    charge_held
        .config
        .raw_inputs
        .values
        .insert("useEnduranceCharges".into(), ConfigInputValue::Bool(true));
    charge_held.config.raw_inputs.values.insert(
        "overrideEnduranceCharges".into(),
        ConfigInputValue::Number(2.0),
    );
    let held_sess = run(&charge_held, &[base_armour, charge_mod]);
    assert_eq!(held_sess.output().armour, 500.0);
    assert!(
        !held_sess
            .config()
            .condition("ConsumedEnduranceChargePast8Seconds")
    );

    let mut charge_spent_last = charge_none.clone();
    charge_spent_last.config.raw_inputs.values.insert(
        "multiplierEnduranceChargesConsumedRecently".into(),
        ConfigInputValue::Number(1.0),
    );
    let spent_sess = run(&charge_spent_last, &[base_armour, charge_mod]);
    assert_eq!(spent_sess.output().armour, 550.0);
    assert!(
        spent_sess
            .config()
            .condition("ConsumedEnduranceChargePast8Seconds")
    );

    let mut charge_explicit_8s = charge_none.clone();
    charge_explicit_8s.config.raw_inputs.values.insert(
        "conditionConsumedEnduranceChargePast8Seconds".into(),
        ConfigInputValue::Bool(true),
    );
    let explicit_sess = run(&charge_explicit_8s, &[base_armour, charge_mod]);
    assert_eq!(explicit_sess.output().armour, 550.0);

    // 2. Legacy Power Charge recently wording preserves existing usePowerCharges/overridePowerCharges behavior.
    let legacy_power =
        "20% increased Critical Damage Bonus if you've consumed a Power Charge recently";
    let power_plain = run(&charge_none, &[]);
    let mut power_held = charge_none.clone();
    power_held
        .config
        .raw_inputs
        .values
        .insert("usePowerCharges".into(), ConfigInputValue::Bool(true));
    power_held
        .config
        .raw_inputs
        .values
        .insert("overridePowerCharges".into(), ConfigInputValue::Number(1.0));
    let power_with_charge = run(&power_held, &[legacy_power]);
    assert!(power_with_charge.output().crit_multiplier > power_plain.output().crit_multiplier);

    // 3. Flasks: expired Life/Mana flask inside 8s triggers generic 8s without requiring an active flask,
    // and an active equipped Life Flask implies both Life Flask 8s and generic Flask 8s.
    let flask_lines = [
        "10% increased Attack Speed if you've used a Flask in the past 8 seconds",
        "20% increased Damage if you've used a Life Flask in the past 8 seconds",
        "12% increased Spell Damage if you've used a Mana Flask in the past 8 seconds",
    ];
    let attack_build =
        build("BoneshatterPlayer").set_item(EquipmentSlot::Weapon1, item("Wooden Club", &[]));
    let attack_none = run(&attack_build, &flask_lines);
    assert!(!attack_none.config().condition("UsedFlaskPast8Seconds"));
    assert!(!attack_none.config().condition("UsedLifeFlaskPast8Seconds"));
    assert!(!attack_none.config().condition("UsedManaFlaskPast8Seconds"));

    let mut expired_life = attack_build.clone();
    expired_life.config.raw_inputs.values.insert(
        "conditionUsedLifeFlaskPast8Seconds".into(),
        ConfigInputValue::Bool(true),
    );
    let expired_life_sess = run(&expired_life, &flask_lines);
    assert!(
        expired_life_sess
            .config()
            .condition("UsedLifeFlaskPast8Seconds")
    );
    assert!(
        expired_life_sess
            .config()
            .condition("UsedFlaskPast8Seconds")
    );
    assert!(
        !expired_life_sess
            .config()
            .condition("UsedManaFlaskPast8Seconds")
    );
    assert!(expired_life_sess.output().action_rate > attack_none.output().action_rate);

    let mut expired_mana = build("FireballPlayer");
    let spell_none = run(&expired_mana, &flask_lines);
    expired_mana.config.raw_inputs.values.insert(
        "conditionUsedManaFlaskPast8Seconds".into(),
        ConfigInputValue::Bool(true),
    );
    let expired_mana_sess = run(&expired_mana, &flask_lines);
    assert!(
        expired_mana_sess
            .config()
            .condition("UsedManaFlaskPast8Seconds")
    );
    assert!(
        expired_mana_sess
            .config()
            .condition("UsedFlaskPast8Seconds")
    );
    assert!(
        !expired_mana_sess
            .config()
            .condition("UsedLifeFlaskPast8Seconds")
    );
    assert!(expired_mana_sess.output().total_hit_avg > spell_none.output().total_hit_avg);

    let active_life_flask = parse_build(
        r#"<PathOfBuilding2>
<Build level="80" className="Warrior" ascendClassName="None"/>
<Items activeItemSet="1">
<Item id="1">Rarity: NORMAL
Ultimate Life Flask
</Item>
<Item id="2">Rarity: NORMAL
Wooden Club
</Item>
<ItemSet id="1">
<Slot name="Flask 1" itemId="1" active="true"/>
<Slot name="Weapon 1" itemId="2"/>
</ItemSet>
</Items>
<Skills activeSkillSet="1"><SkillSet id="1">
<Skill enabled="true"><Gem enabled="true" level="20" nameSpec="Boneshatter" quality="0" skillId="BoneshatterPlayer"/></Skill>
</SkillSet></Skills>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let active_flask_sess = run(&active_life_flask, &flask_lines);
    assert!(active_flask_sess.config().condition("UsingLifeFlask"));
    assert!(active_flask_sess.config().condition("UsingFlask"));
    assert!(
        active_flask_sess
            .config()
            .condition("UsedLifeFlaskPast8Seconds")
    );
    assert!(
        active_flask_sess
            .config()
            .condition("UsedFlaskPast8Seconds")
    );
    assert!(
        !active_flask_sess
            .config()
            .condition("UsedManaFlaskPast8Seconds")
    );
    assert!(active_flask_sess.output().action_rate > attack_none.output().action_rate);

    // 4. Reverie constant Life Flask effect keeps during-effect modifiers active even when prohibited/unselected,
    // but creates zero uses and must NOT enable "used a [Life] Flask in the past 8 seconds" modifiers.
    for flask_active in [false, true] {
        let reverie_build = parse_build(&format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Warrior" ascendClassName="None"/>
<Items activeItemSet="1">
<Item id="1">Rarity: UNIQUE
Reverie
Shaman Mantle
Implicits: 0
Cannot use Life Flasks
Non-Unique Life Flasks apply their Effects constantly
</Item>
<Item id="2">Rarity: NORMAL
Ultimate Life Flask
Implicits: 0
+40% to Fire Resistance during effect
</Item>
<Item id="3">Rarity: NORMAL
Wooden Club
</Item>
<ItemSet id="1">
<Slot name="Body Armour" itemId="1"/>
<Slot name="Flask 1" itemId="2" active="{flask_active}"/>
<Slot name="Weapon 1" itemId="3"/>
</ItemSet>
</Items>
<Skills activeSkillSet="1"><SkillSet id="1">
<Skill enabled="true"><Gem enabled="true" level="20" nameSpec="Boneshatter" quality="0" skillId="BoneshatterPlayer"/></Skill>
</SkillSet></Skills>
</PathOfBuilding2>"#
        ))
        .unwrap();
        let reverie_sess = run(&reverie_build, &flask_lines);
        assert_eq!(reverie_sess.output().utility_stats["Flask1Uses"], 0.0);
        assert!(reverie_sess.config().condition("UsingLifeFlask"));
        assert!(reverie_sess.config().condition("UsingFlask"));
        assert!(
            !reverie_sess.config().condition("UsedLifeFlaskPast8Seconds"),
            "flask_active={flask_active}"
        );
        assert!(
            !reverie_sess.config().condition("UsedFlaskPast8Seconds"),
            "flask_active={flask_active}"
        );
        assert_eq!(
            reverie_sess.output().action_rate,
            attack_none.output().action_rate
        );
        let flask_fire: f64 = reverie_sess
            .mods_named("FireResistance")
            .iter()
            .filter(|m| {
                m.origin
                    .as_ref()
                    .is_some_and(|o| o.source_id.id == "flask.flask1")
            })
            .filter_map(|m| m.value.as_number())
            .sum();
        assert_eq!(flask_fire, 40.0);
    }

    // 5. Legacy conditionUsingFlask models an active effect only without inventing a past-8s use.
    let mut active_effect_only = attack_build.clone();
    active_effect_only
        .config
        .raw_inputs
        .values
        .insert("conditionUsingFlask".into(), ConfigInputValue::Bool(true));
    let effect_only_sess = run(&active_effect_only, &flask_lines);
    assert!(effect_only_sess.config().condition("UsingFlask"));
    assert!(!effect_only_sess.config().condition("UsedFlaskPast8Seconds"));
    assert!(
        !effect_only_sess
            .config()
            .condition("UsedLifeFlaskPast8Seconds")
    );
    assert!(
        !effect_only_sess
            .config()
            .condition("UsedManaFlaskPast8Seconds")
    );
    assert_eq!(
        effect_only_sess.output().action_rate,
        attack_none.output().action_rate
    );
}

#[test]
fn season_1_0_boosted_ambushing_and_stealth_conditions_gate_bonuses() {
    use pobr_data::modifier::{ModName, ModType};
    use pobr_rules::rules::config_interpreter::ConfigInputValue;

    let run_1_0 = |b: &Build, lines: &[&str]| {
        let mut d = data().clone();
        std::sync::Arc::make_mut(&mut d.constants).poe_1_0_enemy_rules = true;
        calculate_with_data_session(
            b,
            &d,
            &DataOrchestratorOptions {
                extra_modifier_texts: lines.iter().map(|s| (*s).to_string()).collect(),
                ..Default::default()
            },
        )
        .unwrap()
    };

    // 1. Boosted Skills: implied from active AncestrallyBoosted, respects explicit Boosted=false,
    // and can be enabled explicitly on non-Ancestral skills.
    let boosted_lines = [
        "Boosted Skills deal 15% increased Damage",
        "Boosted Skills have 8% increased Area of Effect",
    ];
    let slam_with_fist = || {
        Build::new()
            .with_character(CharacterIdentity {
                level: 80,
                class_name: "Warrior".into(),
                ascendancy_name: String::new(),
            })
            .set_item(
                EquipmentSlot::Weapon1,
                Item {
                    base: ItemBaseId::from("Wooden Club"),
                    rarity: ItemRarity::Normal,
                    quality: 0,
                    corrupted: false,
                    implicit_texts: vec![],
                    modifier_texts: vec![],
                    enchant_texts: vec![],
                    rolled_defence: RolledDefence::default(),
                    socketed: Vec::new(),
                    parsed_stats: vec![],
                    mod_line_meta: Vec::new(),
                },
            )
            .add_socket_group(
                SocketGroup::new()
                    .with_gem_skill("EarthshatterPlayer", 20)
                    .with_gem_skill("FistOfWarSupportPlayer", 1),
            )
    };

    let slam_unboosted_ref = run_1_0(&slam_with_fist(), &[]);
    let slam_default_with_mods = run_1_0(&slam_with_fist(), &boosted_lines);
    assert!(
        slam_default_with_mods
            .unsupported_modifier_texts()
            .is_empty()
    );
    assert!(!slam_default_with_mods.config().condition("Boosted"));
    assert_eq!(
        slam_default_with_mods.output().dps,
        slam_unboosted_ref.output().dps
    );
    assert_eq!(
        slam_default_with_mods.output().aoe_area_mod,
        slam_unboosted_ref.output().aoe_area_mod
    );

    let mut slam_ancestral = slam_with_fist();
    slam_ancestral.config.raw_inputs.values.insert(
        "conditionAncestrallyBoosted".into(),
        ConfigInputValue::Bool(true),
    );
    let ancestral_no_lines = run_1_0(&slam_ancestral, &[]);
    let ancestral_implied_boosted = run_1_0(&slam_ancestral, &boosted_lines);
    assert!(
        ancestral_implied_boosted
            .config()
            .condition("AncestrallyBoosted")
    );
    assert!(ancestral_implied_boosted.config().condition("Boosted"));
    assert!(
        ancestral_implied_boosted.output().dps > ancestral_no_lines.output().dps,
        "Boosted Damage should apply when AncestrallyBoosted implies Boosted"
    );
    assert!(
        (ancestral_implied_boosted.output().aoe_area_mod
            - ancestral_no_lines.output().aoe_area_mod
            - 0.08)
            .abs()
            < 1e-6,
        "Boosted AoE should add +8%: {} -> {}",
        ancestral_no_lines.output().aoe_area_mod,
        ancestral_implied_boosted.output().aoe_area_mod
    );

    let mut slam_explicit_off = slam_ancestral;
    slam_explicit_off.config.raw_inputs.values.insert(
        "conditionSkillIsBoosted".into(),
        ConfigInputValue::Bool(false),
    );
    let ancestral_boosted_off = run_1_0(&slam_explicit_off, &boosted_lines);
    assert!(
        ancestral_boosted_off
            .config()
            .condition("AncestrallyBoosted")
    );
    assert!(!ancestral_boosted_off.config().condition("Boosted"));
    assert_eq!(
        ancestral_boosted_off.output().dps,
        ancestral_no_lines.output().dps
    );
    assert_eq!(
        ancestral_boosted_off.output().aoe_area_mod,
        ancestral_no_lines.output().aoe_area_mod
    );

    let spell_base = build("FireballPlayer");
    let spell_plain = run_1_0(&spell_base, &boosted_lines);
    assert!(!spell_plain.config().condition("Boosted"));
    let mut spell_boosted = spell_base;
    spell_boosted.config.raw_inputs.values.insert(
        "conditionSkillIsBoosted".into(),
        ConfigInputValue::Bool(true),
    );
    let spell_on = run_1_0(&spell_boosted, &boosted_lines);
    assert!(spell_on.config().condition("Boosted"));
    assert!(spell_on.output().dps > spell_plain.output().dps);
    assert!(
        (spell_on.output().aoe_area_mod - spell_plain.output().aoe_area_mod - 0.08).abs() < 1e-6
    );

    // 2. Ambushing Skills + explicit [DNT] SupportSurpriseAttackPlayer: isolated from Stealth and off by default.
    let ambush_lines = [
        "20% increased Damage with Ambushing Skills",
        "40% increased Critical Damage Bonus with Ambushing Skills",
        "30% increased Critical Hit Chance with Ambushing Skills",
        "20% increased Immobilisation Buildup with Ambushing Skills",
    ];
    let ambush_build = || {
        Build::new()
            .with_character(CharacterIdentity {
                level: 80,
                class_name: "Warrior".into(),
                ascendancy_name: String::new(),
            })
            .set_item(
                EquipmentSlot::Weapon1,
                Item {
                    base: ItemBaseId::from("Wooden Club"),
                    rarity: ItemRarity::Normal,
                    quality: 0,
                    corrupted: false,
                    implicit_texts: vec![],
                    modifier_texts: vec![],
                    enchant_texts: vec![],
                    rolled_defence: RolledDefence::default(),
                    socketed: Vec::new(),
                    parsed_stats: vec![],
                    mod_line_meta: Vec::new(),
                },
            )
            .add_socket_group(
                SocketGroup::new()
                    .with_gem_skill("BoneshatterPlayer", 20)
                    .with_gem_skill("SupportSurpriseAttackPlayer", 1),
            )
    };
    let ambush_off = run_1_0(&ambush_build(), &ambush_lines);
    assert!(ambush_off.unsupported_modifier_texts().is_empty());
    assert!(!ambush_off.config().condition("AmbushingSkill"));
    assert_eq!(
        ambush_off.mod_db().sum(
            ModType::Inc,
            ambush_off.config(),
            &[ModName::from("EnemyImmobilisationBuildup")]
        ),
        0.0
    );

    let mut ambush_only_stealth = ambush_build();
    ambush_only_stealth
        .config
        .raw_inputs
        .values
        .insert("conditionInStealth".into(), ConfigInputValue::Bool(true));
    let stealth_not_ambush = run_1_0(&ambush_only_stealth, &ambush_lines);
    assert!(!stealth_not_ambush.config().condition("AmbushingSkill"));
    assert_eq!(
        stealth_not_ambush.output().crit_chance,
        ambush_off.output().crit_chance
    );
    assert_eq!(
        stealth_not_ambush.output().crit_multiplier,
        ambush_off.output().crit_multiplier
    );
    assert_eq!(stealth_not_ambush.output().dps, ambush_off.output().dps);

    let mut ambush_active = ambush_build();
    ambush_active.config.raw_inputs.values.insert(
        "conditionAmbushingSkill".into(),
        ConfigInputValue::Bool(true),
    );
    let ambush_on = run_1_0(&ambush_active, &ambush_lines);
    assert!(ambush_on.config().condition("AmbushingSkill"));
    // SupportSurpriseAttackPlayer adds +20% MORE crit chance & +50% MORE crit bonus on top of +30% INC / +40% INC.
    assert!(
        (ambush_on.output().crit_chance / ambush_off.output().crit_chance - 1.3 * 1.2).abs() < 1e-6,
        "Ambushing crit chance scaling: {} -> {}",
        ambush_off.output().crit_chance,
        ambush_on.output().crit_chance
    );
    assert!(
        ambush_on.output().crit_multiplier > ambush_off.output().crit_multiplier * 1.3,
        "Ambushing crit multiplier should include Surprise Attack +40% INC & +50% MORE: {} -> {}",
        ambush_off.output().crit_multiplier,
        ambush_on.output().crit_multiplier
    );
    assert!(ambush_on.output().dps > ambush_off.output().dps);
    assert_eq!(
        ambush_on.mod_db().sum(
            ModType::Inc,
            ambush_on.config(),
            &[ModName::from("EnemyImmobilisationBuildup")]
        ),
        20.0
    );

    // 3. Stealth: isolated from AmbushingSkill and off by default.
    let stealth_lines = [
        "8% increased Movement Speed while in Stealth",
        "40% increased Mana Regeneration rate while in Stealth",
    ];
    let stealth_off = run_1_0(&build("FireballPlayer"), &stealth_lines);
    assert!(stealth_off.unsupported_modifier_texts().is_empty());
    assert!(!stealth_off.config().condition("InStealth"));

    let mut stealth_only_ambush = build("FireballPlayer");
    stealth_only_ambush.config.raw_inputs.values.insert(
        "conditionAmbushingSkill".into(),
        ConfigInputValue::Bool(true),
    );
    let ambush_not_stealth = run_1_0(&stealth_only_ambush, &stealth_lines);
    assert!(!ambush_not_stealth.config().condition("InStealth"));
    assert_eq!(
        ambush_not_stealth.output().limit_views.movement_speed_mod,
        stealth_off.output().limit_views.movement_speed_mod
    );
    assert_eq!(
        ambush_not_stealth.output().mana_regen,
        stealth_off.output().mana_regen
    );

    let mut stealth_active = build("FireballPlayer");
    stealth_active
        .config
        .raw_inputs
        .values
        .insert("conditionInStealth".into(), ConfigInputValue::Bool(true));
    let stealth_on = run_1_0(&stealth_active, &stealth_lines);
    assert!(stealth_on.config().condition("InStealth"));
    assert!(
        (stealth_on.output().limit_views.movement_speed_mod
            - stealth_off.output().limit_views.movement_speed_mod
            - 0.08)
            .abs()
            < 1e-6,
        "Stealth movement speed should add +8%: {} -> {}",
        stealth_off.output().limit_views.movement_speed_mod,
        stealth_on.output().limit_views.movement_speed_mod
    );
    assert!(
        (stealth_on.output().mana_regen / stealth_off.output().mana_regen - 1.4).abs() < 1e-3,
        "Stealth mana regen should scale 1.4x: {} -> {}",
        stealth_off.output().mana_regen,
        stealth_on.output().mana_regen
    );
}

#[test]
fn surprise_attack_catalog_and_name_lookup_both_resolve_to_support_blind() {
    use pobr_rules::rules::config_interpreter::ConfigInputValue;

    let catalog = pobr_build::api::catalog::gem_catalog_entries(
        data(),
        &Default::default(),
        &Default::default(),
    );
    let entry = catalog
        .iter()
        .find(|e| e.name == "Surprise Attack")
        .expect("Surprise Attack catalog entry");
    assert_eq!(entry.skill_id, "SupportBlindPlayer");

    let run_xml = |gem_attr: &str, ambushing: bool| {
        let ambush_xml = if ambushing {
            r#"<Input name="conditionAmbushingSkill" boolean="true"/>"#
        } else {
            ""
        };
        let xml = format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Warrior" ascendClassName="None" mainSocketGroup="1"/>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" mainActiveSkill="1">
    <Gem skillId="BoneshatterPlayer" level="20" quality="0" enabled="true"/>
    {gem_attr}
  </Skill>
</SkillSet></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Wooden Club
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Config>{ambush_xml}</Config>
</PathOfBuilding2>"#
        );
        let build = parse_build(&xml).unwrap();
        let opts = DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "20% increased Damage with Ambushing Skills".into(),
                "40% increased Critical Damage Bonus with Ambushing Skills".into(),
            ],
            ..Default::default()
        };
        let mut alt = build;
        if ambushing {
            alt.config.raw_inputs.values.insert(
                "conditionAmbushingSkill".into(),
                ConfigInputValue::Bool(true),
            );
        }
        pobr_build::diagnose(&alt, data(), &opts).unwrap()
    };

    let bare_off = run_xml("", false);
    let name_off = run_xml(
        r#"<Gem nameSpec="Surprise Attack" level="1" enabled="true"/>"#,
        false,
    );
    let name_on = run_xml(
        r#"<Gem nameSpec="Surprise Attack" level="1" enabled="true"/>"#,
        true,
    );
    let catalog_off = run_xml(
        &format!(
            r#"<Gem skillId="{}" level="1" enabled="true"/>"#,
            entry.skill_id
        ),
        false,
    );
    let catalog_on = run_xml(
        &format!(
            r#"<Gem skillId="{}" level="1" enabled="true"/>"#,
            entry.skill_id
        ),
        true,
    );
    let legacy_blind = run_xml(r#"<Gem nameSpec="Blind" level="1" enabled="true"/>"#, true);
    assert!(bare_off.session.output().mana_cost > 0.0);
    // SupportBlindPlayer applies 10% mana cost multiplier (whereas SupportSurpriseAttackPlayer has none).
    assert!(name_off.session.output().mana_cost > bare_off.session.output().mana_cost);
    assert_eq!(
        name_off.session.output().mana_cost,
        catalog_off.session.output().mana_cost
    );
    assert_eq!(
        name_on.session.output().crit_chance,
        catalog_on.session.output().crit_chance
    );
    assert_eq!(
        name_on.session.output().crit_multiplier,
        catalog_on.session.output().crit_multiplier
    );
    // With SupportBlindPlayer (NOT [DNT] SurpriseAttack), Ambushing crit bonus comes only from +40% INC,
    // without the extra +20% MORE crit chance or +50% MORE crit bonus.
    assert_eq!(
        name_on.session.output().crit_chance,
        name_off.session.output().crit_chance
    );
    assert_eq!(
        name_on.session.output().dps,
        catalog_on.session.output().dps
    );
    assert_eq!(
        legacy_blind.session.output().dps,
        catalog_on.session.output().dps
    );
}

#[test]
fn ambushing_and_boosted_stay_scoped_in_mixed_builds_full_dps_and_triggers() {
    use pobr_build::calc_orchestrator::full_dps;
    use pobr_rules::rules::config_interpreter::ConfigInputValue;

    let full_group = |mut group: SocketGroup| {
        group.include_in_full_dps = true;
        group
    };
    let mut data_1_0 = data().clone();
    std::sync::Arc::make_mut(&mut data_1_0.constants).poe_1_0_enemy_rules = true;

    let run_full =
        |mut build: Build, texts: &[&str], boosted: bool, ambushing: bool, ancestral: bool| {
            if boosted {
                build.config.raw_inputs.values.insert(
                    "conditionSkillIsBoosted".into(),
                    ConfigInputValue::Bool(true),
                );
            }
            if ambushing {
                build.config.raw_inputs.values.insert(
                    "conditionAmbushingSkill".into(),
                    ConfigInputValue::Bool(true),
                );
            }
            if ancestral {
                build.config.raw_inputs.values.insert(
                    "conditionAncestrallyBoosted".into(),
                    ConfigInputValue::Bool(true),
                );
            }
            let opts = DataOrchestratorOptions {
                extra_modifier_texts: texts.iter().map(|s| (*s).to_string()).collect(),
                ..Default::default()
            };
            full_dps::calculate(&build, &data_1_0, &opts).unwrap()
        };

    let skill_dps = |out: &pobr_calc::calc::output::FullDpsOutput, id: &str| -> f64 {
        out.skills.iter().find(|s| s.skill_id == id).unwrap().dps
    };

    // 1. AmbushingSkill scopes to eligible primary group and excludes DoesNotBreakStealth skills
    // both in secondary Full DPS and when selected directly.
    let mixed_ambush = Build::new()
        .with_character(CharacterIdentity {
            level: 80,
            class_name: "Ranger".into(),
            ascendancy_name: String::new(),
        })
        .set_item(EquipmentSlot::Weapon1, item("Glass Shank", &[]))
        .with_main_socket_group(1)
        .add_socket_group(full_group(
            SocketGroup::new().with_gem_skill("ViperStrikePlayer", 20),
        ))
        .add_socket_group(full_group(
            SocketGroup::new().with_gem_skill("EtherealKnivesPlayer", 20),
        ));
    let ek_mods = [
        "200% increased Damage with Ambushing Skills",
        "Boosted Skills deal 200% increased Damage",
    ];
    let ek_full_off = run_full(mixed_ambush.clone(), &ek_mods, false, false, false);
    let ek_full_on = run_full(mixed_ambush.clone(), &ek_mods, false, true, false);
    assert!(skill_dps(&ek_full_off, "ViperStrikePlayer") > 0.0);
    assert!(skill_dps(&ek_full_off, "EtherealKnivesPlayer") > 0.0);
    assert!(
        skill_dps(&ek_full_on, "ViperStrikePlayer") > skill_dps(&ek_full_off, "ViperStrikePlayer")
    );
    assert_eq!(
        skill_dps(&ek_full_on, "EtherealKnivesPlayer"),
        skill_dps(&ek_full_off, "EtherealKnivesPlayer")
    );

    // Selecting Ethereal Knives directly still blocks AmbushingSkill via DoesNotBreakStealth.
    let mut ek_direct = Build::new()
        .with_character(CharacterIdentity {
            level: 80,
            class_name: "Ranger".into(),
            ascendancy_name: String::new(),
        })
        .set_item(EquipmentSlot::Weapon1, item("Glass Shank", &[]))
        .add_socket_group(SocketGroup::new().with_gem_skill("EtherealKnivesPlayer", 20));
    ek_direct.config.raw_inputs.values.insert(
        "conditionAmbushingSkill".into(),
        ConfigInputValue::Bool(true),
    );
    let ek_sess = calculate_with_data_session(
        &ek_direct,
        data(),
        &DataOrchestratorOptions {
            extra_modifier_texts: vec!["200% increased Damage with Ambushing Skills".into()],
            ..Default::default()
        },
    )
    .unwrap();
    assert!(!ek_sess.config().condition("AmbushingSkill"));

    // 2. Trap detonations in the primary group preserve Ambushing eligibility (FireTrapPlayer in Full DPS),
    // while manual Boosted stays isolated from secondary Full DPS groups.
    let trap_and_spell = Build::new()
        .with_character(CharacterIdentity {
            level: 80,
            class_name: "Ranger".into(),
            ascendancy_name: String::new(),
        })
        .set_item(EquipmentSlot::Weapon1, item("Basket Trap", &[]))
        .with_main_socket_group(1)
        .add_socket_group(full_group(
            SocketGroup::new()
                .with_gem_skill("FireTrapThrowPlayer", 20)
                .with_main_active_skill(2),
        ))
        .add_socket_group(full_group(
            SocketGroup::new().with_gem_skill("FireballPlayer", 20),
        ));
    let trap_off = run_full(trap_and_spell.clone(), &ek_mods, true, true, false);
    let trap_base = run_full(trap_and_spell.clone(), &ek_mods, false, false, false);
    assert!(skill_dps(&trap_base, "FireTrapPlayer") > 0.0);
    assert!(skill_dps(&trap_base, "FireballPlayer") > 0.0);
    assert!(
        skill_dps(&trap_off, "FireTrapPlayer") > skill_dps(&trap_base, "FireTrapPlayer"),
        "Trap detonation in primary group must receive Ambushing/Boosted"
    );
    assert_eq!(
        skill_dps(&trap_off, "FireballPlayer"),
        skill_dps(&trap_base, "FireballPlayer"),
        "Secondary Full DPS group must not inherit primary Ambushing/Boosted checkboxes"
    );

    // 3. Automatic Ancestral Boost remains local per skill: Slam group gains Boosted while Fireball does not.
    let slam_and_spell = Build::new()
        .with_character(CharacterIdentity {
            level: 80,
            class_name: "Warrior".into(),
            ascendancy_name: String::new(),
        })
        .set_item(EquipmentSlot::Weapon1, item("Wooden Club", &[]))
        .with_main_socket_group(1)
        .add_socket_group(full_group(
            SocketGroup::new()
                .with_gem_skill("EarthshatterPlayer", 20)
                .with_gem_skill("FistOfWarSupportPlayer", 1),
        ))
        .add_socket_group(full_group(
            SocketGroup::new().with_gem_skill("FireballPlayer", 20),
        ));
    let anc_off = run_full(slam_and_spell.clone(), &ek_mods, false, false, false);
    let anc_on = run_full(slam_and_spell, &ek_mods, false, false, true);
    assert!(skill_dps(&anc_on, "EarthshatterPlayer") > skill_dps(&anc_off, "EarthshatterPlayer"));
    assert_eq!(
        skill_dps(&anc_on, "FireballPlayer"),
        skill_dps(&anc_off, "FireballPlayer")
    );

    // 4. Trigger source isolation: primary Boosted/Ambushing checkboxes on a Cast on Critical Comet
    // must not change the trigger rate calculated from a separate Spark trigger source.
    let make_coc_build = |with_checks: bool| {
        let xml = r#"<PathOfBuilding2>
<Build level="82" className="Sorceress" ascendClassName="None" mainSocketGroup="1"/>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" mainActiveSkill="2">
    <Gem skillId="MetaCastOnCritPlayer" nameSpec="Cast on Critical" level="20" quality="0" enabled="true"/>
    <Gem skillId="CometPlayer" nameSpec="Comet" level="20" quality="0" enabled="true"/>
  </Skill>
  <Skill enabled="true" mainActiveSkill="1">
    <Gem skillId="SparkPlayer" nameSpec="Spark" level="20" quality="0" enabled="true"/>
  </Skill>
</SkillSet></Skills>
</PathOfBuilding2>"#;
        let mut b = parse_build(xml).unwrap();
        if with_checks {
            b.config.raw_inputs.values.insert(
                "conditionSkillIsBoosted".into(),
                ConfigInputValue::Bool(true),
            );
            b.config.raw_inputs.values.insert(
                "conditionAmbushingSkill".into(),
                ConfigInputValue::Bool(true),
            );
        }
        b
    };
    let coc_opts = DataOrchestratorOptions {
        enemy_level: 82,
        enemy_tier: pobr_data::monster::EnemyTier::Pinnacle,
        mode_effective: true,
        extra_modifier_texts: vec![
            "10000% increased Spell Damage".into(),
            "Boosted Skills deal 200% increased Damage".into(),
            "200% increased Damage with Ambushing Skills".into(),
            "500% increased Critical Hit Chance with Ambushing Skills".into(),
        ],
        ..Default::default()
    };
    let coc_plain = calculate_with_data_session(&make_coc_build(false), data(), &coc_opts).unwrap();
    let coc_checked =
        calculate_with_data_session(&make_coc_build(true), data(), &coc_opts).unwrap();
    assert!(coc_plain.output().skill_trigger_rate > 0.0);
    assert_eq!(
        coc_checked.output().skill_trigger_rate,
        coc_plain.output().skill_trigger_rate,
        "Trigger source Spark must not inherit Comet's Boosted/Ambushing checkboxes"
    );
    assert!(coc_checked.output().average_damage > coc_plain.output().average_damage);

    // 5. Reverse direction in Full DPS (M3): when primary group 1 (Spark) feeds secondary group 2
    // (Cast on Critical Comet), Spark's Ambushing crit snapshot must reach the nested trigger-source
    // calc while Comet itself and unrelated group 3 (Fireball) stay unboosted.
    let make_spark_primary_build = |with_ambushing: bool| {
        let xml = r#"<PathOfBuilding2>
<Build level="82" className="Sorceress" ascendClassName="None" mainSocketGroup="1"/>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" includeInFullDPS="true" mainActiveSkill="1">
    <Gem skillId="SparkPlayer" nameSpec="Spark" level="20" quality="0" enabled="true"/>
  </Skill>
  <Skill enabled="true" includeInFullDPS="true" mainActiveSkill="2">
    <Gem skillId="MetaCastOnCritPlayer" nameSpec="Cast on Critical" level="20" quality="0" enabled="true"/>
    <Gem skillId="CometPlayer" nameSpec="Comet" level="20" quality="0" enabled="true"/>
  </Skill>
  <Skill enabled="true" includeInFullDPS="true" mainActiveSkill="1">
    <Gem skillId="FireballPlayer" nameSpec="Fireball" level="20" quality="0" enabled="true"/>
  </Skill>
</SkillSet></Skills>
</PathOfBuilding2>"#;
        let mut b = parse_build(xml).unwrap();
        if with_ambushing {
            b.config.raw_inputs.values.insert(
                "conditionAmbushingSkill".into(),
                ConfigInputValue::Bool(true),
            );
        }
        b
    };
    let d = data();
    let spark_plain_sess =
        calculate_with_data_session(&make_spark_primary_build(false), d, &coc_opts).unwrap();
    let spark_checked_sess =
        calculate_with_data_session(&make_spark_primary_build(true), d, &coc_opts).unwrap();
    assert!(
        spark_checked_sess.output().crit_chance > spark_plain_sess.output().crit_chance,
        "Spark should benefit from Ambushing crit chance"
    );

    let full_plain = full_dps::calculate(&make_spark_primary_build(false), d, &coc_opts).unwrap();
    let full_checked = full_dps::calculate(&make_spark_primary_build(true), d, &coc_opts).unwrap();
    let row_hit = |f: &pobr_calc::calc::output::FullDpsOutput, id: &str| {
        f.skills
            .iter()
            .find(|s| s.skill_id == id)
            .map(|s| s.hit_dps)
            .unwrap()
    };
    assert!(
        row_hit(&full_checked, "SparkPlayer") > row_hit(&full_plain, "SparkPlayer"),
        "Primary Spark Full DPS must increase with Ambushing"
    );
    assert!(
        row_hit(&full_checked, "CometPlayer") > row_hit(&full_plain, "CometPlayer"),
        "Secondary Comet fed by primary Spark must reflect Spark's boosted crits"
    );
    assert_eq!(
        row_hit(&full_checked, "FireballPlayer"),
        row_hit(&full_plain, "FireballPlayer"),
        "Unrelated secondary Fireball group must remain unboosted"
    );

    let mut comet_only = parse_build(
        r#"<PathOfBuilding2>
<Build level="82" className="Sorceress" ascendClassName="None" mainSocketGroup="1"/>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" mainActiveSkill="2">
    <Gem skillId="MetaCastOnCritPlayer" nameSpec="Cast on Critical" level="20" quality="0" enabled="true"/>
    <Gem skillId="CometPlayer" nameSpec="Comet" level="20" quality="0" enabled="true"/>
  </Skill>
</SkillSet></Skills>
</PathOfBuilding2>"#,
    )
    .unwrap();
    comet_only.config.raw_inputs.values.clear();
    let comet_own = calculate_with_data_session(
        &comet_only,
        d,
        &DataOrchestratorOptions {
            energy_triggers: false,
            ..coc_opts.clone()
        },
    )
    .unwrap();
    let thr = f64::from(d.constants.monster_scaling.ailment_threshold_at(82));
    let src = spark_checked_sess.output();
    let energy = 20.0 * src.crit_hit_avg / thr * 1.57;
    let hits_to_fill = (240.0 / energy).ceil();
    assert!(
        hits_to_fill > 1.0,
        "expected uncapped multi-crit trigger rate"
    );
    let expected_rate = src.effective_action_rate * src.hit_chance * src.crit_chance / hits_to_fill;
    let expected_comet_hit_dps =
        comet_own.output().dps * expected_rate / comet_own.output().effective_action_rate;
    let actual_comet_hit_dps = row_hit(&full_checked, "CometPlayer");
    assert!(
        (actual_comet_hit_dps / expected_comet_hit_dps - 1.0).abs() < 1e-6,
        "Comet Full DPS {actual_comet_hit_dps} != expected from Spark source {expected_comet_hit_dps}"
    );

    // Both direct and nested evaluations use the primary group's snapshot.
    // Discipline supplies no hits, leaving Spark as the only source.
    let mut siblings = make_spark_primary_build(true);
    siblings.socket_groups.pop();
    siblings.socket_groups[0] = full_group(
        SocketGroup::new()
            .with_gem_skill("DisciplinePlayer", 20)
            .with_gem_skill("SparkPlayer", 20)
            .with_main_active_skill(1),
    );
    let aura_selected = full_dps::calculate(&siblings, d, &coc_opts).unwrap();
    siblings.socket_groups[0].main_active_skill = Some(2);
    let spark_selected = full_dps::calculate(&siblings, d, &coc_opts).unwrap();
    for id in ["SparkPlayer", "CometPlayer"] {
        assert!(row_hit(&spark_selected, id) > 0.0);
        assert_eq!(
            row_hit(&aura_selected, id),
            row_hit(&spark_selected, id),
            "{id}"
        );
    }
}

fn supported_attack(weapon: &str, skill: &str, supports: &[&str]) -> Build {
    let mut b = build(skill).set_item(EquipmentSlot::Weapon1, item(weapon, &[]));
    let mut group = SocketGroup::new().with_gem_skill(skill, 20);
    for id in supports {
        group = group.with_gem_skill(*id, 1);
    }
    group.include_in_full_dps = true;
    b.socket_groups[0] = group;
    b
}

fn weapon_rejection(session: &CompletedCalculationSession, id: &str) -> bool {
    session
        .unsupported_modifier_texts()
        .iter()
        .any(|line| line.contains(id) && line.contains("incompatible weapon class"))
}

#[test]
fn rejected_weapon_support_does_not_count_for_uhtred_levels() {
    for (lineage, spear, bow) in [
        ("SupportUhtredOmenPlayer", 0, 2),
        ("SupportUhtredExodusPlayer", 3, 0),
    ] {
        for (weapon, expected) in [("Hardwood Spear", spear), ("Crude Bow", bow)] {
            let mut b = supported_attack(
                weapon,
                "FragmentsOfThePastPlayer",
                &[lineage, "SupportHyrrisDrawPlayer"],
            );
            for ordinal in [1, 2] {
                b.socket_groups[0].main_active_skill = Some(ordinal);
                let diag = pobr_build::diagnose(&b, data(), &Default::default()).unwrap();
                assert_eq!(
                    diag.main_skill.unwrap().bonus_levels,
                    expected,
                    "{weapon} {lineage} {ordinal}"
                );
                assert!(
                    diag.skills
                        .iter()
                        .all(|skill| skill.bonus_levels == expected)
                );
                assert_eq!(
                    weapon_rejection(&diag.session, "SupportHyrrisDrawPlayer"),
                    weapon == "Hardwood Spear"
                );
            }
        }
    }
}

#[test]
fn rejected_weapon_support_cannot_trigger_its_granted_shockwave() {
    use pobr_build::calc_orchestrator::full_dps;
    for (shield, accepted) in [("Hardwood Targe", false), ("Splintered Tower Shield", true)] {
        let mut b = supported_attack(
            "Wooden Club",
            "ShieldChargePlayer",
            &["SupportStompingGroundPlayer"],
        )
        .set_item(EquipmentSlot::Weapon2, item(shield, &[]));
        assert_eq!(
            weapon_rejection(&run(&b, &[]), "SupportStompingGroundPlayer"),
            !accepted
        );
        b.socket_groups[0].main_active_skill = Some(2);
        assert_eq!(
            pobr_build::resolve_main_skill_selection(&b, data()).is_some(),
            accepted
        );
        let full = full_dps::calculate(&b, data(), &Default::default()).unwrap();
        let wave = &full.skills[1];
        assert_eq!(wave.skill_id, "StompingGroundShockwavePlayer");
        assert_eq!(wave.active_skill_index, 2);
        if accepted {
            // The shield enables the hit, but attack speed cannot supply footsteps.
            assert!(run(&b, &[]).output().average_damage > 0.0);
            assert!(
                wave.error.is_none() && wave.unsupported_modifiers.is_empty(),
                "{wave:?}"
            );
            assert_eq!(wave.hit_dps, 0.0);
            assert_eq!(
                pobr_build::diagnose(&b, data(), &Default::default())
                    .unwrap()
                    .main_skill
                    .unwrap()
                    .gem_level,
                20
            );
        } else {
            assert_eq!(wave.dps, 0.0, "{wave:?}");
            assert!(
                wave.unsupported_modifiers
                    .iter()
                    .any(|msg| msg.contains("incompatible weapon class"))
            );
            assert!(weapon_rejection(
                &run(&b, &[]),
                "SupportStompingGroundPlayer"
            ));
        }
    }
}

#[test]
fn proxy_weapon_restriction_excludes_conflicting_bow_support() {
    let mut b = supported_attack("Felled Greatclub", "AncestralWarriorTotemPlayer", &[]);
    let group = b.socket_groups[0]
        .clone()
        .with_gem_skill("FragmentsOfThePastPlayer", 20)
        .with_main_active_skill(2);
    b.socket_groups[0] = group.clone();
    let base = run(&b, &[]);
    assert!(
        base.config()
            .skill_types_contain(pobr_data::skill::SkillTypes::USED_BY_TOTEM)
    );
    b.socket_groups[0] = group.with_gem_skill("SupportHyrrisDrawPlayer", 1);
    for order in [false, true] {
        if order {
            b.socket_groups[0].gem_skills.swap(0, 2);
            b.socket_groups[0].main_active_skill = Some(1);
        }
        let result = run(&b, &[]);
        assert!(
            result
                .config()
                .skill_types_contain(pobr_data::skill::SkillTypes::USED_BY_TOTEM)
        );
        assert_eq!(
            result.output().projectile_count,
            base.output().projectile_count
        );
        assert_eq!(result.output().action_rate, base.output().action_rate);
        assert!(weapon_rejection(&result, "SupportHyrrisDrawPlayer"));
    }
}

#[test]
fn provisional_offhand_does_not_enable_a_blade_support_without_giants_blood() {
    let b = supported_attack(
        "Felled Greatclub",
        "GuillotineDropPlayer",
        &["SupportWindBladesPlayer"],
    )
    .set_item(EquipmentSlot::Weapon2, item("Splitting Greataxe", &[]));
    let plain = run(&b, &[]);
    assert!(plain.output().off_hand.is_none());
    assert!(weapon_rejection(&plain, "SupportWindBladesPlayer"));
    assert_eq!(plain.config().multiplier("ConnectedGreenSupportGems"), 0.0);
    let dual = run(&b, &["Giant's Blood"]);
    assert!(dual.output().off_hand.is_some());
    assert!(!weapon_rejection(&dual, "SupportWindBladesPlayer"));
    assert_eq!(dual.config().multiplier("ConnectedGreenSupportGems"), 1.0);
    let granted = b.set_item(EquipmentSlot::Ring1, item("Iron Ring", &["Giant's Blood"]));
    let by_item = run(&granted, &[]);
    assert!(by_item.output().off_hand.is_some());
    assert_eq!(
        by_item.config().multiplier("ConnectedGreenSupportGems"),
        1.0
    );
}

#[test]
fn weapon_warning_accounts_for_active_children_of_compatible_supports() {
    let mut b = supported_attack(
        "Glass Shank",
        "ShieldChargePlayer",
        &["SupportWindBladesPlayer"],
    )
    .set_item(EquipmentSlot::Weapon2, item("Hardwood Targe", &[]));
    assert!(weapon_rejection(&run(&b, &[]), "SupportWindBladesPlayer"));
    // Shield Charge lacks Jumping, so Crater's child cannot suppress the warning.
    let mut invalid = b.clone();
    invalid.socket_groups[0] = invalid.socket_groups[0]
        .clone()
        .with_gem_skill("SupportCraterPlayer", 1);
    assert!(weapon_rejection(
        &run(&invalid, &[]),
        "SupportWindBladesPlayer"
    ));
    b.socket_groups[0] = b.socket_groups[0]
        .clone()
        .with_gem_skill("SupportConcussiveRunesPlayer", 1);
    assert!(pobr_build::support::support_group_compatible(
        &b.socket_groups[0],
        data()
    ));
    assert!(!weapon_rejection(&run(&b, &[]), "SupportWindBladesPlayer"));
    b.socket_groups[0].main_active_skill = Some(2);
    let child = run(&b, &[]);
    assert!(!weapon_rejection(&child, "SupportWindBladesPlayer"));
    assert_eq!(child.stat_totals("SupportManaMultiplier").2, 1.2);
    b.socket_groups[0].main_active_skill = Some(1);
    b.socket_groups[0].gem_skills[2].enabled = false;
    assert!(weapon_rejection(&run(&b, &[]), "SupportWindBladesPlayer"));
    assert!(!pobr_build::support::support_group_compatible(
        &b.socket_groups[0],
        data()
    ));
}

#[test]
fn skill_metrics_keep_ambushing_local_to_the_original_group() {
    use pobr_build::calc_orchestrator::calculate_skill_metrics;
    use pobr_rules::rules::config_interpreter::ConfigInputValue;

    let b = Build::new()
        .with_character(CharacterIdentity {
            level: 80,
            class_name: "Shadow".into(),
            ascendancy_name: String::new(),
        })
        .set_item(
            EquipmentSlot::Weapon1,
            item(
                "Simple Dagger",
                &[
                    "Ambushing Hits with this weapon Break 1728 Armour",
                    "Damage of Ambushing Hits with this weapon is Lucky",
                ],
            ),
        )
        .add_socket_group(SocketGroup::new().with_gem_skill("BladeOfNightPlayer", 20))
        .add_socket_group(SocketGroup::new().with_gem_skill("CobraLashPlayer", 20));
    for primary in [0, 1] {
        let mut b = b.clone().with_main_socket_group(primary + 1);
        b.config.raw_inputs.values.insert(
            "conditionAmbushingSkill".into(),
            ConfigInputValue::Bool(true),
        );
        let report = calculate_skill_metrics(&b, data(), &Default::default()).unwrap();
        for group in [0, 1] {
            let row = report
                .skills
                .iter()
                .find(|r| r.group_index == group && r.active_skill_index == 1)
                .unwrap();
            let out = row.output.as_ref().unwrap();
            assert!(out.dps > 0.0, "{}", row.skill_id);
            assert_eq!(
                out.effect_terms.armour_break.flat,
                if primary == group { 1728.0 } else { 0.0 },
                "primary {primary}, group {group}"
            );
        }
    }
}
