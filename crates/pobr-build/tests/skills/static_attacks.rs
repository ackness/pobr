use pobr_build::usage::{LineStatus, line_usage};
use pobr_build::{
    Build, CharacterIdentity, DataOrchestratorOptions, SocketGroup, calculate_with_data_session,
    diagnose, parse_build,
};
use pobr_data::item::{EquipmentSlot, Item, ItemBaseId, ItemRarity, RolledDefence};
use pobr_data::prelude::ModFlags;
use pobr_rules::rules::config_interpreter::ConfigInputValue;
use pobr_rules::session::CompletedCalculationSession;

const BOW_RAIN: &str = "Bow Rain Skills fire 50% increased number of Projectiles";
const SAND_AREA: &str = "Sand Disks have 5% increased Area of Effect";
const PARRIED_FREEZE: &str = "220% increased Freeze Buildup inflicted on Parried targets";

fn build(skill: &str, weapon: &str, set: u32) -> Build {
    Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Duelist".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(SocketGroup::new().with_gem_skill_stat_set(skill, 1, set))
        .set_item(
            EquipmentSlot::Weapon1,
            Item {
                base: ItemBaseId::from(weapon),
                rarity: ItemRarity::Normal,
                quality: 0,
                corrupted: false,
                implicit_texts: vec![],
                modifier_texts: vec![],
                enchant_texts: vec![],
                rolled_defence: RolledDefence::default(),
                socketed: vec![],
                parsed_stats: vec![],
            },
        )
}

fn with_nodes(mut build: Build, nodes: &str) -> Build {
    build.tree = parse_build(&format!(
        r#"<PathOfBuilding2><Build level="90" className="Duelist"/><Tree activeSpec="1"><Spec nodes="{nodes}" treeVersion="1_0"/></Tree></PathOfBuilding2>"#
    ))
    .unwrap()
    .tree;
    build
}

fn run(build: &Build, lines: &[&str]) -> CompletedCalculationSession {
    calculate_with_data_session(
        build,
        crate::test_data(),
        &DataOrchestratorOptions {
            extra_modifier_texts: lines.iter().map(|line| (*line).to_owned()).collect(),
            ..Default::default()
        },
    )
    .unwrap()
}

#[test]
fn static_attack_bow_rain_updates_count_and_rain_reader() {
    let rain = build("RainOfArrowsPlayer", "Crude Bow", 1);
    let bare = run(&rain, &[]);
    let modified = run(&rain, &[BOW_RAIN]);
    assert_eq!(bare.output().projectile_count, 30.0);
    assert_eq!(modified.output().projectile_count, 45.0);
    assert_eq!(modified.rain().unwrap().arrows, 45.0);
    let tornado = build("TornadoShotPlayer", "Crude Bow", 1);
    let base_tornado = run(&tornado, &["Skills fire 2 additional Projectiles"]);
    assert!(base_tornado.output().projectile_count >= 2.0);
    assert_eq!(
        run(
            &tornado,
            &[BOW_RAIN, "Skills fire 2 additional Projectiles"]
        )
        .output()
        .projectile_count,
        (base_tornado.output().projectile_count * 1.5).floor(),
    );
    let ballista = run(
        &build("ArtilleryBallistaProjectilePlayer", "Makeshift Crossbow", 1),
        &[],
    );
    for kind in ["Bow", "Rain"] {
        let typ = ballista.config().skill_type_table.from_name(kind).unwrap();
        assert!(ballista.config().skill_types_contain(typ), "{kind}");
    }
    assert!(ModFlags::CROSSBOW.is_subset_of(ballista.config().flags));
    for (skill, weapon) in [
        ("IceShotPlayer", "Crude Bow"),
        ("ArtilleryBallistaProjectilePlayer", "Makeshift Crossbow"),
        ("FireballPlayer", "Crude Bow"),
    ] {
        let other = build(skill, weapon, 1);
        assert_eq!(
            run(&other, &[BOW_RAIN]).output().projectile_count,
            run(&other, &[]).output().projectile_count,
            "{skill}"
        );
    }
}

#[test]
fn static_attack_dagger_roll_is_a_projectile_attack_stat() {
    for (skill, weapon, chance) in [
        ("EtherealKnivesPlayer", "Glass Shank", 20.0),
        ("CobraLashPlayer", "Glass Shank", 20.0),
        ("ViperStrikePlayer", "Glass Shank", 0.0),
        ("FireballPlayer", "Glass Shank", 0.0),
        ("LightningArrowPlayer", "Crude Bow", 0.0),
    ] {
        let build = build(skill, weapon, 1);
        let bare = run(&build, &[]);
        let allocated = run(&with_nodes(build, "62001"), &[]);
        assert_eq!(
            allocated.output().double_projectile_chance,
            chance,
            "{skill}"
        );
        assert_eq!(
            allocated.output().projectile_count,
            bare.output().projectile_count
        );
        assert_eq!(allocated.output().dps, bare.output().dps);
    }
}

#[test]
fn static_attack_empowered_applies_only_to_the_selected_attack() {
    for (skill, weapon, applies) in [
        ("EtherealKnivesPlayer", "Glass Shank", true),
        ("FireballPlayer", "Glass Shank", false),
    ] {
        // Cold damage is already present, so the buildup stat can be tested
        // independently of the gain-as-cold source.
        let lines = ["Gain 10% of Damage as Extra Cold Damage"];
        let mut build = build(skill, weapon, 1);
        let mut allocated = with_nodes(build.clone(), "44974,52501,60700");
        assert_eq!(
            run(&allocated, &lines).output().freeze_buildup_pct,
            run(&build, &lines).output().freeze_buildup_pct,
        );
        for snapshot in [&mut build, &mut allocated] {
            snapshot
                .config
                .raw_inputs
                .values
                .insert("conditionEmpowered".into(), ConfigInputValue::Bool(true));
        }
        let bare = run(&build, &lines);
        let modified = run(&allocated, &lines);
        let expected = if applies { 1.4 } else { 1.0 };
        let ratio = modified.output().freeze_buildup_pct / bare.output().freeze_buildup_pct;
        assert!((ratio - expected).abs() < 1e-5, "{skill}: {ratio}");
        if applies {
            assert!(modified.output().total_hit_avg > bare.output().total_hit_avg);
        } else {
            assert_eq!(modified.output().total_hit_avg, bare.output().total_hit_avg);
        }
    }
}

#[test]
fn static_attack_sand_disk_area_uses_the_selected_dat_stat_set() {
    let data = crate::test_data();
    for (skill, disk, other) in [
        (
            "SandblastPlayer",
            "SandblastSandDiskPlayer",
            "SandblastPlayer",
        ),
        (
            "PerforatePlayer",
            "PerforateFinalStrikeMiniSandPlayer",
            "PerforateFinalStrikeDrillPlayer",
        ),
    ] {
        for (part, applies) in [(disk, true), (other, false)] {
            let set = data.skill_stat_sets[skill]
                .sets
                .iter()
                .find(|set| set.set_id == part)
                .unwrap()
                .vendor_set_index
                .unwrap();
            let build = build(skill, "Shortsword", set);
            let bare = run(&build, &[]);
            let modified = run(&build, &[SAND_AREA]);
            let factor = if applies { 1.05 } else { 1.0 };
            assert!(
                (modified.output().aoe_area_mod / bare.output().aoe_area_mod - factor).abs() < 1e-8,
                "{part}"
            );
            if part == "SandblastSandDiskPlayer" {
                assert_eq!(bare.output().aoe_radius, 30.0);
                assert_eq!(
                    run(&build, &["Sand Disks have 20% reduced Area of Effect"])
                        .output()
                        .aoe_radius,
                    26.0,
                );
            }
            if part == "PerforateFinalStrikeMiniSandPlayer" {
                assert_eq!(bare.output().aoe_area_mod, 2.5);
            }
        }
    }
}

#[test]
fn wither_requires_an_eligible_hit_and_independently_configured_stacks() {
    let evaluate = |id, weapon, node, ambush, necrotic, stacks| {
        let mut b = with_nodes(build(id, weapon, 1), node);
        for (input, value) in [
            ("conditionAmbushingSkill", ConfigInputValue::Bool(ambush)),
            ("conditionEnemyPoisoned", ConfigInputValue::Bool(true)),
            (
                "multiplierNecroticPoisonsOnEnemy",
                ConfigInputValue::Number(necrotic),
            ),
            (
                "multiplierWitheredStackCount",
                ConfigInputValue::Number(stacks),
            ),
        ] {
            b.config.raw_inputs.values.insert(input.into(), value);
        }
        let session = calculate_with_data_session(
            &b,
            crate::test_data(),
            &DataOrchestratorOptions {
                extra_modifier_texts: vec![
                    "100% chance to Poison on Hit".into(),
                    "Adds 100 to 100 Physical Damage".into(),
                ],
                ..DataOrchestratorOptions::against_reference_enemy()
            },
        )
        .unwrap();
        (
            session.has_flag("Condition:CanWither"),
            session.output().poison_dps,
        )
    };
    let dagger = |ambush, stacks| {
        evaluate(
            "CobraLashPlayer",
            "Glass Shank",
            "4423",
            ambush,
            0.0,
            stacks,
        )
    };
    assert!(!dagger(false, 10.0).0);
    assert!(dagger(true, 0.0).0);
    assert!(dagger(true, 10.0).1 > dagger(true, 0.0).1);
    assert!(
        !evaluate(
            "EtherealKnivesPlayer",
            "Glass Shank",
            "4423",
            true,
            0.0,
            10.0
        )
        .0
    );
    assert!(!evaluate("LightningArrowPlayer", "Crude Bow", "4423", true, 0.0, 10.0).0);
    let venom = |necrotic| {
        evaluate(
            "CobraLashPlayer",
            "Glass Shank",
            "33755",
            false,
            necrotic,
            10.0,
        )
    };
    assert!(!venom(0.0).0);
    assert!(venom(1.0).0);
    assert!(venom(1.0).1 > venom(0.0).1);
}

#[test]
fn static_attack_fissure_branches_are_scoped_and_do_not_create_hits() {
    for (skill, weapon, expected) in [
        ("VolcanicFissurePlayer", "Felled Greatclub", 112.0),
        ("GlacialCascadePlayer", "Wrapped Quarterstaff", 112.0),
        ("Melee2HMacePlayer", "Felled Greatclub", 0.0),
        ("EntanglePlayer", "Wrapped Quarterstaff", 0.0),
    ] {
        let build = with_nodes(build(skill, weapon, 1), "18262");
        let bare = run(&build, &[]);
        assert_eq!(
            bare.output().additional_fissure_branch_chance,
            if expected > 0.0 { 100.0 } else { 0.0 },
            "{skill}",
        );
        let stacked = run(
            &build,
            &[
                "12% Surpassing Chance for Fissures to Branch an additional time",
                "15% Surpassing Chance to create an additional Fissure",
            ],
        );
        assert_eq!(
            stacked.output().additional_fissure_branch_chance,
            expected,
            "{skill}"
        );
        assert_eq!(stacked.output().dps, bare.output().dps);
        assert_eq!(
            stacked.output().additional_fissure_chance,
            if expected > 0.0 { 15.0 } else { 0.0 }
        );
    }
}

#[test]
fn static_attack_recent_parry_does_not_establish_a_parried_target() {
    let mut build = build("EtherealKnivesPlayer", "Glass Shank", 1);
    build.config.raw_inputs.values.insert(
        "conditionParriedRecently".into(),
        ConfigInputValue::Bool(true),
    );
    let cold = "Gain 10% of Damage as Extra Cold Damage";
    let bare = run(&build, &[cold]);
    build
        .items
        .get_mut(&EquipmentSlot::Weapon1)
        .unwrap()
        .modifier_texts
        .push(PARRIED_FREEZE.into());
    let data = crate::test_data();
    let diagnosis = diagnose(
        &build,
        data,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec![cold.into()],
            ..Default::default()
        },
    )
    .unwrap();
    assert!(bare.output().freeze_buildup_avg > 0.0);
    assert_eq!(
        diagnosis.session.output().freeze_buildup_avg,
        bare.output().freeze_buildup_avg
    );
    let usage = line_usage(&diagnosis, &build, data);
    let line = usage
        .lines
        .iter()
        .find(|row| row.text.as_deref() == Some(PARRIED_FREEZE))
        .expect("Parried modifier remains in the line usage ledger");
    assert_eq!(line.status, LineStatus::Inactive);
    build
        .config
        .raw_inputs
        .values
        .insert("parryActive".into(), ConfigInputValue::Bool(true));
    let active = run(&build, &[cold]);
    assert!(
        (active.output().freeze_buildup_avg / bare.output().freeze_buildup_avg - 3.2).abs() < 1e-6
    );
    build.config.conditions.insert("ParryActive".into(), true);
    build
        .config
        .raw_inputs
        .values
        .insert("parryActive".into(), ConfigInputValue::Bool(false));
    assert_eq!(
        run(&build, &[cold]).output().freeze_buildup_avg,
        bare.output().freeze_buildup_avg
    );
}
