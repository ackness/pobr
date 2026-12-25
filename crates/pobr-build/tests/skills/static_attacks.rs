use pobr_build::usage::{LineStatus, line_usage};
use pobr_build::{
    Build, CharacterIdentity, DataOrchestratorOptions, SessionDetailExt, SocketGroup,
    calculate_with_data_session, diagnose, parse_build,
};
use pobr_data::item::{EquipmentSlot, Item, ItemBaseId, ItemRarity, RolledDefence};
use pobr_data::prelude::{DamageType, ModFlags};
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
                mod_line_meta: Vec::new(),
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
fn leave_no_trace_distinguishes_detonator_area_from_detonated_damage() {
    // Leave No Trace (52001) and Detonator Area (30803). The Gas Arrow
    // description assigns only the cloud explosion to a Detonator.
    for (skill, weapon, set, gains_type, detonated) in [
        ("GasArrowPlayer", "Crude Bow", 1, true, false),
        ("GasArrowPlayer", "Crude Bow", 2, true, false),
        ("GasArrowPlayer", "Crude Bow", 3, true, true),
        // A timed explosion that already has the Detonator type.
        (
            "ExplosiveGrenadePlayer",
            "Makeshift Crossbow",
            1,
            false,
            false,
        ),
        ("IceShotPlayer", "Crude Bow", 1, false, false),
        ("FlamewalkerPlayer", "Crude Bow", 1, false, false),
        ("RapidAssaultPlayer", "Hardwood Spear", 3, false, true),
    ] {
        let b = build(skill, weapon, set).with_main_socket_group(1);
        let base = run(&with_nodes(b.clone(), "30803"), &[]);
        let active = run(&with_nodes(b, "30803,52001"), &[]);
        assert!(
            active.unsupported_modifier_texts().is_empty(),
            "{skill}: {:?}",
            active.unsupported_modifier_texts()
        );
        let area = active.output().aoe_area_mod - base.output().aoe_area_mod;
        let expected = if gains_type { 0.1 } else { 0.0 };
        assert!((area - expected).abs() < 1e-9, "{skill} {set}: {area}");
        let old = base.output().average_damage;
        if detonated {
            assert!(old > 0.0, "{skill}");
            assert!(
                (active.output().average_damage / old - 1.2).abs() < 1e-6,
                "{skill}"
            );
        } else {
            assert_eq!(active.output().average_damage, old, "{skill} {set}");
        }
    }
}

#[test]
fn coagulation_applies_to_ground_forms_and_transfers_only_bleeding_increases() {
    // Coagulation (9290), ground_surface_area_of_effect_+%_final. The
    // grenade impact and Gas Arrow's cloud are not ground surfaces.
    for (skill, weapon, set, surface) in [
        ("OilGrenadePlayer", "Makeshift Crossbow", 1, false),
        ("OilGrenadePlayer", "Makeshift Crossbow", 2, true),
        ("GasArrowPlayer", "Crude Bow", 2, false),
        ("BladePlungePlayer", "Shortsword", 1, false),
        ("BladePlungePlayer", "Shortsword", 4, true),
    ] {
        let b = build(skill, weapon, set).with_main_socket_group(1);
        let base = run(&b, &[]);
        let b = with_nodes(b, "9290");
        let data = crate::test_data();
        let result = diagnose(&b, data, &DataOrchestratorOptions::default()).unwrap();
        let ledger = line_usage(&result, &b, data);
        let transfer = ledger
            .lines
            .iter()
            .find(|line| {
                line.modifiers
                    .iter()
                    .any(|m| m.name == "BleedMagnitudeAppliesToBloodGround")
            })
            .unwrap();
        let expected = if skill == "BladePlungePlayer" && set == 4 {
            LineStatus::Applied
        } else {
            LineStatus::Inactive
        };
        assert_eq!(transfer.status, expected, "{skill} {set}: {transfer:?}");
        let on = &result.session;
        assert!(on.unsupported_modifier_texts().is_empty(), "{skill}");
        let area = on.output().aoe_area_mod / base.output().aoe_area_mod;
        assert!(
            (area - if surface { 1.2 } else { 1.0 }).abs() < 1e-9,
            "{skill} {set}: {area}"
        );
        assert_eq!(on.output().average_damage, base.output().average_damage);
    }

    // BladePlungeBloodGroundPlayer level 1 has 550 physical damage per
    // minute. Bleeding magnitude shares the same additive bucket as damage.
    let b = build("BladePlungePlayer", "Shortsword", 4).with_main_socket_group(1);
    let lines = [
        "20% increased Damage",
        "50% increased Magnitude of Bleeding",
        "10% reduced Magnitude of Bleeding",
        "100% more Magnitude of Bleeding",
        "30% increased Magnitude of Poison",
    ];
    let off = run(&b, &lines);
    let on = run(&with_nodes(b, "9290"), &lines);
    assert!(
        on.unsupported_modifier_texts().is_empty(),
        "{:?}",
        on.unsupported_modifier_texts()
    );
    assert!((off.output().skill_total_dot - 550.0 / 60.0 * 1.2).abs() < 1e-6);
    assert!((on.output().skill_total_dot - 550.0 / 60.0 * 1.6).abs() < 1e-6);
    assert_eq!(off.output().average_damage, on.output().average_damage);
    let tornado = build("TornadoPlayer", "Shortsword", 1).with_main_socket_group(1);
    let other = run(&tornado, &lines);
    assert!(other.output().skill_total_dot > 0.0);
    assert_eq!(
        other.output().skill_total_dot,
        run(&with_nodes(tornado, "9290"), &lines)
            .output()
            .skill_total_dot
    );
}

#[test]
fn shattering_blow_exposes_both_armour_and_hit_controls_without_enabling_them() {
    // Hammer of the Gods with the armour-break-on-heavy-stun modifier (PoE2 1.0
    // reworked passive node 53527 Shattering Blow to melee damage vs Heavy Stunned
    // enemies, so this test supplies the modifier line directly). The selected hit
    // can Heavy Stun independently of the enemy's configured Armour Break.
    let mut b = build("HammerOfTheGodsPlayer", "Wooden Club", 1);
    b.config
        .global_modifier_texts
        .push("Break 50% of Armour on Heavy Stunning an Enemy".into());
    let data = crate::test_data();
    let options = DataOrchestratorOptions::against_reference_enemy();
    let before = diagnose(&b, data, &options).unwrap();
    let context = pobr_build::api::config_context::collect(&b, data, &before.session);
    assert_eq!(
        context.predicates["if_cond"]["AlwaysHeavyStunning"],
        Some(true)
    );
    assert_eq!(
        context.predicates["if_flag"]["Condition:CanArmourBreak"],
        Some(true)
    );
    assert!(!before.session.config().condition("EnemyArmourFullyBroken"));
    let initial = &before.session.output().effect_terms.armour_break;
    assert_eq!(initial.heavy_stun_percent, 0.0);
    assert!(initial.enemy_armour > 0.0);
    b.config
        .conditions
        .insert("AlwaysHeavyStunning".into(), true);
    for (enabled, expected) in [(true, 50.0), (false, 0.0)] {
        b.config.raw_inputs.values.insert(
            "conditionHitsAlwaysHeavyStun".into(),
            ConfigInputValue::Bool(enabled),
        );
        let current = calculate_with_data_session(&b, data, &options).unwrap();
        let terms = &current.output().effect_terms.armour_break;
        assert_eq!(terms.heavy_stun_percent, expected);
        assert_eq!(
            terms.per_hit(),
            initial.per_hit() + expected * initial.enemy_armour / 100.0
        );
        assert_eq!(
            current.output().average_damage,
            before.session.output().average_damage
        );
    }
}

#[test]
fn consumed_heat_applies_native_bonuses_and_danger_close_to_the_selected_use() {
    use pobr_data::source::SourceKind;

    for (skill, set, active, native_fire, native_ignite) in [
        ("ExplosiveGrenadePlayer", 1, 1, 0.50, false),
        ("ClusterGrenadePlayer", 1, 1, 0.50, false),
        ("ClusterGrenadePlayer", 2, 1, 0.50, false),
        // Crossbow gems list the firing effect first and the ammo loader second.
        ("IncendiaryShotAmmoPlayer", 1, 1, 0.0, true),
        ("IncendiaryShotAmmoPlayer", 1, 2, 0.0, false),
        ("RapidShotAmmoPlayer", 1, 1, 0.0, false),
    ] {
        let mut build = build(skill, "Makeshift Crossbow", set).with_main_socket_group(1);
        build.socket_groups[0].main_active_skill = Some(active);
        let mut with_node = with_nodes(build.clone(), "64326");
        let base = run(&build, &[]);
        let off = run(&with_node, &[]);
        assert!(!off.config().condition("ConsumedHeat"));
        assert!(off.unsupported_modifier_texts().is_empty());
        assert_eq!(off.output().total_hit_avg, base.output().total_hit_avg);
        assert_eq!(off.output().ignite_dps, base.output().ignite_dps);
        build.config.conditions.insert("ConsumedHeat".into(), true);
        with_node
            .config
            .raw_inputs
            .values
            .insert("conditionConsumedHeat".into(), ConfigInputValue::Bool(true));
        let native = run(&build, &[]);
        let on = run(&with_node, &[]);
        let consumes = native_fire > 0.0 || native_ignite;
        assert_eq!(on.config().condition("ConsumedHeat"), consumes, "{skill}");
        let before = off.output().total_hit_avg;
        if !consumes {
            assert_eq!(native.output().total_hit_avg, before, "{skill}");
            assert_eq!(on.output().total_hit_avg, before, "{skill}");
            continue;
        }

        assert!(before > 0.0, "{skill}, set {set}");
        assert!((native.output().total_hit_avg / before - (1.0 + native_fire)).abs() < 1e-6);
        assert!((on.output().total_hit_avg / before - (1.15 + native_fire)).abs() < 1e-6);
        let (modifier, stat) = if native_ignite {
            let magnitude = |session: &CompletedCalculationSession| {
                session.ailment_stage_terms("IgniteDPS").unwrap().passes[0]
                    .1
                    .magnitude_dps
            };
            let before = magnitude(&off);
            let after = magnitude(&native);
            assert!(before > 0.0);
            assert!((after / before - 2.0).abs() < 1e-6, "{before} -> {after}");
            assert!(magnitude(&on) > after);
            assert!(native.output().ignite_dps > off.output().ignite_dps);
            assert!(on.output().ignite_dps > native.output().ignite_dps);
            (
                "AilmentMagnitude",
                "ignite_effect_+%_final_if_heat_is_consumed",
            )
        } else {
            (
                "SkillDamageGainAsFire",
                "active_skill_all_damage_%_as_fire_if_heat_is_consumed",
            )
        };
        assert!(on.mod_db().named(modifier).any(|modifier| {
            modifier.origin.as_ref().is_some_and(|origin| {
                origin.source_id.kind == SourceKind::SkillGem && origin.source_id.id.ends_with(stat)
            })
        }));
    }
}

#[test]
fn consumed_heat_does_not_carry_to_other_effects_or_groups() {
    use pobr_build::calc_orchestrator::{calculate_skill_metrics, full_dps};

    let mut build = with_nodes(
        build("ExplosiveGrenadePlayer", "Makeshift Crossbow", 1)
            .with_main_socket_group(1)
            .add_socket_group(SocketGroup::new().with_gem_skill("ClusterGrenadePlayer", 1)),
        "64326",
    );
    build.socket_groups[0] = build.socket_groups[0]
        .clone()
        .with_gem_skill("ClusterGrenadePlayer", 1);
    build.socket_groups[0].main_active_skill = Some(1);
    for group in &mut build.socket_groups {
        group.include_in_full_dps = true;
    }
    let options = DataOrchestratorOptions::default();
    let data = crate::test_data();
    let off = full_dps::calculate(&build, data, &options).unwrap();
    let metrics_off = calculate_skill_metrics(&build, data, &options).unwrap();
    build
        .config
        .raw_inputs
        .values
        .insert("conditionConsumedHeat".into(), ConfigInputValue::Bool(true));
    let on = full_dps::calculate(&build, data, &options).unwrap();
    let metrics_on = calculate_skill_metrics(&build, data, &options).unwrap();

    assert_eq!(off.skills.len(), 3);
    assert_eq!(on.skills.len(), 3);
    for (before, after) in off.skills.iter().zip(&on.skills) {
        assert!(before.hit_dps > 0.0);
        if before.group_index == 0 && before.active_skill_index == 1 {
            assert!(after.hit_dps > before.hit_dps);
        } else {
            assert_eq!(after.hit_dps, before.hit_dps);
        }
    }
    assert_eq!(metrics_off.skills.len(), 3);
    assert_eq!(metrics_on.skills.len(), 3);
    for (before, after) in metrics_off.skills.iter().zip(&metrics_on.skills) {
        let hit = |row: &pobr_build::calc_orchestrator::SkillMetrics| {
            row.output.as_ref().unwrap().total_hit_avg
        };
        if before.group_index == 0 && before.active_skill_index == 1 {
            assert!(hit(after) > hit(before));
        } else {
            assert_eq!(hit(after), hit(before));
        }
    }
}

#[test]
fn liberators_chariot_uses_weapon_damage_for_charge_and_explosion() {
    let sword = "Lithe Blade";
    let base = crate::test_data().weapon_base(sword).unwrap();
    for (set, multiplier) in [(1, 8.76), (2, 11.68)] {
        // GrantedEffectStatSets gives the two damage parts separate level-20
        // attack multipliers. Both use the sword, including its local damage.
        let mut chariot = build("MountedChargePlayer", sword, set);
        chariot.socket_groups[0] =
            SocketGroup::new().with_gem_skill_stat_set("MountedChargePlayer", 20, set);
        chariot
            .items
            .get_mut(&EquipmentSlot::Weapon1)
            .unwrap()
            .modifier_texts
            .push("Adds 10 to 20 Physical Damage".into());
        chariot = chariot.set_item(
            EquipmentSlot::Weapon2,
            pobr_rules::parse_pob_xml_item("Rarity: NORMAL\nSplintered Tower Shield").unwrap(),
        );
        let session = run(&chariot, &[]);
        let output = session.output();
        let hand = output.main_hand.as_ref().expect("sword damage source");
        assert!(output.off_hand.is_none(), "shield is not a damage source");
        assert!(ModFlags::SWORD.is_subset_of(session.config().flags));
        assert!(hand.crit_chance > 0.0);
        assert_eq!(output.action_rate, 2.0);
        let damage = output
            .damage_components
            .iter()
            .find(|part| part.damage_type == DamageType::Physical)
            .unwrap();
        assert!((damage.min - (f64::from(base.physical_min) + 10.0) * multiplier).abs() < 1e-6);
        assert!((damage.max - (f64::from(base.physical_max) + 20.0) * multiplier).abs() < 1e-6);
        let faster = run(&chariot, &["50% increased Attack Speed"]);
        assert_eq!(faster.output().action_rate, output.action_rate);
        assert_eq!(faster.output().average_damage, output.average_damage);
    }
}

#[test]
fn liberators_chariot_banner_does_not_hit() {
    let chariot = build("MountedChargePlayer", "Lithe Blade", 3);
    let session = run(&chariot, &["Adds 10 to 20 Fire Damage to Attacks"]);
    assert_eq!(session.output().average_damage, 0.0);
    assert_eq!(session.output().combined_dps, 0.0);
}

#[test]
fn herald_of_chayula_explosion_uses_explicit_decay_without_a_sustained_rate() {
    let herald = "HeraldOfChayulaPlayer";
    let decay_input = "heraldOfChayulaDecayConsumed";
    let added_damage = ["Adds 10 to 20 Chaos Damage to Attacks"];
    let mut explosion = build(herald, "Glass Shank", 2);
    explosion
        .config
        .raw_inputs
        .placeholders
        .insert(decay_input.into(), ConfigInputValue::Number(120.0));

    // The target's Decay must be explicit, even with flat added damage or
    // a placeholder. The Herald's Buff and Dreamer's Wrath deal no damage.
    let unknown = run(&explosion, &added_damage);
    assert_eq!(unknown.output().average_damage, 0.0);
    assert_eq!(unknown.output().dps, 0.0);
    for (skill_id, set) in [(herald, 1), ("HeraldOfChayulaActivePlayer", 1), (herald, 2)] {
        let mut no_hit = build(skill_id, "Glass Shank", set);
        let consumed = if skill_id == herald && set == 2 {
            0.0
        } else {
            120.0
        };
        no_hit
            .config
            .raw_inputs
            .values
            .insert(decay_input.into(), ConfigInputValue::Number(consumed));
        let session = run(&no_hit, &added_damage);
        assert_eq!(session.output().average_damage, 0.0, "{skill_id} {set}");
        assert_eq!(session.output().combined_dps, 0.0, "{skill_id} {set}");
    }

    // GrantedEffectStatSets gives the non-weapon Explosion exactly 1 Chaos
    // damage per Decay consumed. Increased Chaos damage scales the hit.
    for (consumed, lines, expected) in [
        (60.0, &[][..], 60.0),
        (120.0, &[][..], 120.0),
        (120.0, &["50% increased Chaos Damage"][..], 180.0),
    ] {
        explosion
            .config
            .raw_inputs
            .values
            .insert(decay_input.into(), ConfigInputValue::Number(consumed));
        let session = run(&explosion, lines);
        let output = session.output();
        let chaos = output
            .damage_components
            .iter()
            .find(|component| component.damage_type == DamageType::Chaos)
            .unwrap();
        assert_eq!((chaos.min, chaos.max), (expected, expected));
        assert!(output.damage_components.iter().all(|component| {
            component.damage_type == DamageType::Chaos
                || (component.min == 0.0 && component.max == 0.0)
        }));
        assert!(output.average_damage > 0.0);
        assert_eq!(output.effective_action_rate, 0.0);
        assert_eq!(output.skill_trigger_rate, 0.0);
        assert_eq!(output.dps, 0.0);
        assert_eq!(output.combined_dps, 0.0);
    }
}

#[test]
fn static_attack_bow_rain_updates_count_and_rain_reader() {
    let rain = build("RainOfArrowsPlayer", "Crude Bow", 1);
    let bare = run(&rain, &[]);
    let modified = run(&rain, &[BOW_RAIN]);
    assert_eq!(bare.output().projectile_count, 30.0);
    assert_eq!(modified.output().projectile_count, 45.0);
    assert_eq!(modified.rain().unwrap().arrows, 45.0);
    let arrow = "Rain Skills fire an additional Projectile";
    let extra = run(&rain, &[arrow]);
    assert_eq!(extra.rain().unwrap().arrows, 31.0);
    assert_eq!(
        run(&rain, &[arrow, BOW_RAIN]).output().projectile_count,
        46.0
    );
    let ice = build("IceShotPlayer", "Crude Bow", 1);
    assert_eq!(
        run(&ice, &[arrow]).output().projectile_count,
        run(&ice, &[]).output().projectile_count
    );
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
fn malice_applies_corrupted_blood_only_to_eligible_ambushing_hits() {
    // Weapon Mastery: Malice (8478), ambushing_strikes_inflict_corrupted_blood_%_damage_dealt.
    let calculate = |skill, ambush| {
        let mut b = with_nodes(build(skill, "Wooden Club", 1), "8478");
        b.config.raw_inputs.values.insert(
            "conditionAmbushingSkill".into(),
            ConfigInputValue::Bool(ambush),
        );
        calculate_with_data_session(
            &b,
            crate::test_data(),
            &DataOrchestratorOptions {
                extra_modifier_texts: vec!["Adds 100 to 100 Fire Damage".into()],
                ..DataOrchestratorOptions::against_reference_enemy()
            },
        )
        .unwrap()
    };
    let plain = calculate("EarthshatterPlayer", false);
    let active = calculate("EarthshatterPlayer", true);
    let out = active.output();
    assert!(active.unsupported_modifier_texts().is_empty());
    assert_eq!(plain.output().effect_terms.corrupted_blood_per_hit, 0.0);
    assert_eq!(out.dps, plain.output().dps);
    assert_eq!(out.bleed_dps, plain.output().bleed_dps);
    let hand = out.main_hand.as_ref().unwrap();
    let dealt: f64 = hand.mitigated_avg.iter().map(|(_, damage)| damage).sum();
    assert!(dealt > 0.0);
    assert!((pobr_build::display_value(out, "CorruptedBloodPerHit") - dealt * 0.3).abs() < 1e-9);
    let excluded = calculate("EtherealKnivesPlayer", true);
    assert_eq!(excluded.output().effect_terms.corrupted_blood_per_hit, 0.0);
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
        // Entangle is a CreatesFissure spell. Only the earlier Surpassing
        // modifier requires an attack.
        let line = "Skills which create Fissures have a 43% chance to create an additional Fissure";
        let ordinary = run(&build, &[line]);
        let creates_fissure = skill != "Melee2HMacePlayer";
        assert_eq!(
            ordinary.output().additional_fissure_chance,
            if creates_fissure { 43.0 } else { 0.0 },
            "{skill}"
        );
        let combined = run(
            &build,
            &[
                line,
                line,
                line,
                "15% Surpassing Chance to create an additional Fissure",
            ],
        );
        assert_eq!(
            combined.output().additional_fissure_chance,
            if creates_fissure { 100.0 } else { 0.0 } + stacked.output().additional_fissure_chance
        );
        assert_eq!(ordinary.output().dps, bare.output().dps);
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

#[test]
fn ready_stance_passives_use_independent_inputs_and_report_static_echo_chance() {
    use pobr_data::modifier::ModType;

    // Locked passives: two 15% nodes, a 10% node with Crit, AoE + Extra Physical, and Sword Echo.
    let mut sword = with_nodes(
        build("EarthrendPlayer", "Shortsword", 1),
        "3516,62039,39564,23227,46565",
    );
    let off = run(&sword, &[]);
    assert!(off.unsupported_modifier_texts().is_empty());
    let sum = |session: &CompletedCalculationSession, kind, name| {
        session
            .mod_db()
            .sum_by_name(kind, session.config(), &[name])
    };
    assert_eq!(sum(&off, ModType::Inc, "Damage"), 0.0);
    assert_eq!(sum(&off, ModType::Base, "DamageGainAsPhysical"), 0.0);
    assert_eq!(
        off.output().action_effects.ready_stance_sword_echo_chance,
        0.0
    );

    sword.config.raw_inputs.values.insert(
        "conditionUsedFromReadyStance".into(),
        ConfigInputValue::Bool(true),
    );
    let readied = run(&sword, &[]);
    assert!(!readied.config().condition("UsedReadyStanceSkillRecently"));
    assert_eq!(sum(&readied, ModType::Inc, "Damage"), 0.0);
    assert_eq!(sum(&readied, ModType::Base, "DamageGainAsPhysical"), 5.0);
    assert!((readied.output().aoe_area_mod - off.output().aoe_area_mod - 0.1).abs() < 1e-8);
    let base_crit_bonus = off.output().crit_multiplier - 1.0;
    assert!((readied.output().crit_multiplier - 1.0 - base_crit_bonus * 1.1).abs() < 1e-8);
    assert!(readied.output().average_damage > off.output().average_damage);
    assert_eq!(readied.output().action_rate, off.output().action_rate);
    assert_eq!(
        pobr_build::display::catalog::display_value(readied.output(), "ReadyStanceSwordEchoChance"),
        20.0
    );
    let without_echo = with_nodes(sword.clone(), "3516,62039,39564,23227");
    assert_eq!(readied.output().dps, run(&without_echo, &[]).output().dps);

    sword.config.raw_inputs.values.insert(
        "conditionUsedReadyStanceSkillRecently".into(),
        ConfigInputValue::Bool(true),
    );
    sword.config.raw_inputs.values.insert(
        "conditionUsedFromReadyStance".into(),
        ConfigInputValue::Bool(false),
    );
    sword
        .config
        .conditions
        .insert("UsedFromReadyStance".into(), true);
    let recently = run(&sword, &[]);
    assert!(!recently.config().condition("UsedFromReadyStance"));
    assert_eq!(sum(&recently, ModType::Inc, "Damage"), 40.0);
    assert_eq!(
        recently.output().crit_multiplier,
        off.output().crit_multiplier
    );
    assert_eq!(recently.output().aoe_area_mod, off.output().aoe_area_mod);
    assert_eq!(
        recently
            .output()
            .action_effects
            .ready_stance_sword_echo_chance,
        0.0
    );

    for (skill, weapon) in [
        ("FireballPlayer", "Shortsword"),
        ("ParryPlayer", "Shortsword"),
    ] {
        let mut other = build(skill, weapon, 1);
        if skill == "ParryPlayer" {
            let shield = build(skill, "Leather Buckler", 1);
            other.items.insert(
                EquipmentSlot::Weapon2,
                shield.items[&EquipmentSlot::Weapon1].clone(),
            );
        }
        let mut other = with_nodes(other, "39564,23227,46565");
        other.config.raw_inputs.values.insert(
            "conditionUsedFromReadyStance".into(),
            ConfigInputValue::Bool(true),
        );
        let result = run(&other, &[]);
        assert_eq!(
            result.config().condition("UsedFromReadyStance"),
            skill == "ParryPlayer"
        );
        assert_eq!(
            result
                .output()
                .action_effects
                .ready_stance_sword_echo_chance,
            0.0
        );
    }
}

#[test]
fn ready_stance_snapshot_stays_with_primary_group_and_history_applies_to_both() {
    use pobr_build::calc_orchestrator::{calculate_skill_metrics, full_dps};

    let mut sword = with_nodes(
        build("EarthrendPlayer", "Shortsword", 1),
        "23227,39564,46565",
    );
    sword = sword
        .with_main_socket_group(1)
        .add_socket_group(SocketGroup::new().with_gem_skill("ChargedSlashPlayer", 1));
    for group in &mut sword.socket_groups {
        group.include_in_full_dps = true;
    }
    let options = DataOrchestratorOptions::default();
    let data = crate::test_data();
    let off = full_dps::calculate(&sword, data, &options).unwrap();
    let row_dps = |result: &pobr_calc::calc::output::FullDpsOutput, skill| {
        result
            .skills
            .iter()
            .find(|row| row.skill_id == skill)
            .unwrap()
            .dps
    };
    let primary = "EarthrendPlayer";
    let secondary = "ChargedSlashPlayer";
    assert!(row_dps(&off, primary) > 0.0);
    assert!(row_dps(&off, secondary) > 0.0);

    sword
        .config
        .conditions
        .insert("UsedFromReadyStance".into(), true);
    let on = full_dps::calculate(&sword, data, &options).unwrap();
    assert!(row_dps(&on, primary) > row_dps(&off, primary));
    assert_eq!(row_dps(&on, secondary), row_dps(&off, secondary));
    let overview = calculate_skill_metrics(&sword, data, &options).unwrap();
    let echo = |skill| {
        overview
            .skills
            .iter()
            .find(|row| row.skill_id == skill)
            .unwrap()
            .output
            .as_ref()
            .unwrap()
            .action_effects
            .ready_stance_sword_echo_chance
    };
    assert_eq!(echo(primary), 20.0);
    assert_eq!(echo(secondary), 0.0);

    sword
        .config
        .conditions
        .insert("UsedReadyStanceSkillRecently".into(), true);
    let history = full_dps::calculate(&sword, data, &options).unwrap();
    assert!(row_dps(&history, primary) > row_dps(&on, primary));
    assert!(row_dps(&history, secondary) > row_dps(&on, secondary));
}

#[test]
fn ready_stance_critical_damage_tiers_and_general_buried_blade_damage_are_distinct() {
    use pobr_data::modifier::ModType;
    let mut sword = with_nodes(build("EarthrendPlayer", "Shortsword", 1), "38663,49618");
    let base = run(&sword, &[]).output().crit_multiplier - 1.0;
    sword
        .config
        .conditions
        .insert("UsedFromReadyStance".into(), true);
    let ready = run(&sword, &[]);
    assert!((ready.output().crit_multiplier - 1.0 - base * 1.7).abs() < 1e-8);
    let mut fire = with_nodes(build("FireballPlayer", "Shortsword", 1), "2993,53600");
    for (count, bonus) in [(0.0, 0.0), (1.0, 12.0), (4.0, 12.0), (5.0, 47.0)] {
        fire.config.raw_inputs.values.insert(
            "multiplierBuriedBladesInPresence".into(),
            ConfigInputValue::Number(count),
        );
        let session = run(&fire, &[]);
        assert_eq!(
            session
                .mod_db()
                .sum_by_name(ModType::Inc, session.config(), &["Damage"]),
            bonus
        );
    }
}

#[test]
fn ready_stance_bleeding_magnitude_does_not_scale_the_hit() {
    let mut sword = with_nodes(build("EarthrendPlayer", "Shortsword", 1), "33216");
    let lines = ["100% chance to cause Bleeding on Hit"];
    let off = run(&sword, &lines);
    sword
        .config
        .conditions
        .insert("UsedFromReadyStance".into(), true);
    let on = run(&sword, &lines);
    assert!(off.output().bleed_dps > 0.0);
    assert!((on.output().bleed_dps / off.output().bleed_dps - 1.4).abs() < 1e-6);
    assert_eq!(on.output().total_hit_avg, off.output().total_hit_avg);
}

#[test]
fn ready_stance_batch_buried_blades_gate_lightning_at_five_and_keep_diagnostics() {
    use pobr_data::modifier::ModType;

    let mut spark = with_nodes(build("SparkPlayer", "Shortsword", 1), "21816");
    let off = run(&spark, &[]);
    assert!(off.output().average_damage > 0.0);
    let options = DataOrchestratorOptions::default();
    let data = crate::test_data();
    let diagnosis = diagnose(&spark, data, &options).unwrap();
    let usage = line_usage(&diagnosis, &spark, data);
    let blades = usage
        .lines
        .iter()
        .find(|line| {
            line.text
                .as_deref()
                .is_some_and(|text| text.contains("Buried Blades"))
        })
        .unwrap();
    assert_eq!(blades.status, LineStatus::Inactive);
    assert_eq!(
        blades.modifiers[0]
            .read_gate
            .as_ref()
            .unwrap()
            .config_option
            .as_deref(),
        Some("multiplierBuriedBladesInPresence")
    );

    for (count, expected) in [(0.0, 0.0), (4.0, 0.0), (5.0, 35.0), (6.0, 35.0), (5.5, 0.0)] {
        spark.config.raw_inputs.values.insert(
            "multiplierBuriedBladesInPresence".into(),
            ConfigInputValue::Number(count),
        );
        let session = run(&spark, &[]);
        assert_eq!(
            session
                .mod_db()
                .sum_by_name(ModType::Inc, session.config(), &["LightningDamage"]),
            expected
        );
        assert_eq!(
            session.output().average_damage > off.output().average_damage,
            expected > 0.0
        );
    }
}

#[test]
fn conditional_affixes_apply_only_to_the_matching_attack_and_count() {
    let run_count = |skill, weapon, node, key: &str, count| {
        let mut b = with_nodes(build(skill, weapon, 1), node);
        b.config
            .raw_inputs
            .values
            .insert(key.to_owned(), ConfigInputValue::Number(count));
        run(&b, &[]).output().clone()
    };
    let sword = |n| {
        run_count(
            "ChargedSlashPlayer",
            "Shortsword",
            "59263",
            "multiplierKilledRecently",
            n,
        )
        .action_rate
    };
    assert!(sword(0.0) > 0.0);
    assert_eq!(sword(0.0), sword(-1.0));
    assert!((sword(4.0) / sword(0.0) - 1.08).abs() < 1e-6);
    assert!((sword(10.0) / sword(0.0) - 1.2).abs() < 1e-6);
    assert_eq!(sword(10.0), sword(14.0));
    let attack = |key, n| {
        run_count(
            "Melee2HMacePlayer",
            "Felled Greatclub",
            "59263,52684,15606",
            key,
            n,
        )
    };
    assert_eq!(
        attack("multiplierKilledRecently", 10.0).action_rate,
        attack("multiplierKilledRecently", 0.0).action_rate
    );
    let base = attack("multiplierBlindedEnemiesInPresence", 0.0).average_damage;
    assert!(base > 0.0);
    for (count, factor) in [(0.5, 1.0), (-1.0, 1.0), (2.0, 1.1), (5.0, 1.25)] {
        assert!(
            (attack("multiplierBlindedEnemiesInPresence", count).average_damage / base - factor)
                .abs()
                < 1e-6
        );
    }
    for (count, factor) in [(0.0, 1.0), (5.0, 1.15), (20.0, 1.6), (100.0, 1.6)] {
        assert!(
            (attack("multiplierGloryConsumedPast6Seconds", count).average_damage / base - factor)
                .abs()
                < 1e-6
        );
    }
}

#[test]
fn conditional_affixes_buried_blades_scale_rage_and_shock_separately() {
    let mut b = with_nodes(
        build("Melee2HMacePlayer", "Felled Greatclub", 1),
        "53237,49770",
    );
    b.config.conditions.insert("CanGainRage".into(), true);
    b.config
        .raw_inputs
        .values
        .insert("multiplierRage".into(), ConfigInputValue::Number(20.0));
    let mut test = |count| {
        b.config.raw_inputs.values.insert(
            "multiplierBuriedBladesInPresence".into(),
            ConfigInputValue::Number(count),
        );
        run(&b, &["Adds 10 to 20 Lightning Damage to Attacks"])
    };
    let off = test(0.0);
    let on = test(5.0);
    assert_eq!(on.output().rage, 20.0);
    assert_eq!(on.config().multiplier("RageEffect"), 22.0);
    assert!(on.output().average_damage > off.output().average_damage);
    assert!(on.output().shock_effect_mod > off.output().shock_effect_mod);
}

#[test]
fn buried_blades_presence_uses_the_enabled_source_limit_and_global_bonuses() {
    let mut b = with_nodes(build("ChargedSlashPlayer", "Shortsword", 1), "53237,49770");
    b.config.conditions.insert("CanGainRage".into(), true);
    b.config
        .raw_inputs
        .values
        .insert("multiplierRage".into(), ConfigInputValue::Number(20.0));
    b.config.raw_inputs.values.insert(
        "multiplierBuriedBladesInPresence".into(),
        ConfigInputValue::Number(40.0),
    );

    let base_pillar_limit = |skill_id: &str| {
        crate::test_data()
            .effect_stats(skill_id, 1, 0, None)
            .all()
            .find(|s| s.stat == "base_maximum_number_of_blade_pillars_allowed")
            .map(|s| s.value)
            .expect("base_maximum_number_of_blade_pillars_allowed")
    };
    let low_limit = base_pillar_limit("TriggeredBladePillarPlayer");
    let high_limit = base_pillar_limit("TriggeredBladePillarPlayerHighLimit");
    assert!(high_limit > low_limit);
    let rage_for = |count: f64| (20.0 * (1.0 + 0.02 * count)).floor();

    let check = |b: &Build, count: f64| {
        let session = run(b, &["Adds 10 to 20 Lightning Damage to Attacks"]);
        assert_eq!(session.config().multiplier("BuriedBladesInPresence"), count);
        assert_eq!(session.config().multiplier("RageEffect"), rage_for(count));
        assert!((session.output().shock_effect_mod - (1.0 + 0.02 * count)).abs() < 1e-8);
        assert!(session.unsupported_modifier_texts().is_empty());
    };

    check(&b, 40.0);
    b = b.add_socket_group(SocketGroup::new().with_gem_skill("EarthrendPlayer", 1));
    check(&b, low_limit);
    b = b.add_socket_group(SocketGroup::new().with_gem_skill("RainOfSteelPlayer", 1));
    check(&b, high_limit);
    b.socket_groups[2].weapon_set = Some(2);
    check(&b, low_limit);

    // Both +1 small passives and the +3 notable use the same raw stat as the sword suffix.
    b = with_nodes(b, "53237,49770,19245,32979,57376");
    check(&b, low_limit + 5.0);
    b.items
        .get_mut(&EquipmentSlot::Weapon1)
        .unwrap()
        .modifier_texts
        .push("+3 to Buried Blade Limit".into());
    check(&b, low_limit + 8.0);

    b.socket_groups[2].weapon_set = None;
    check(&b, high_limit + 8.0);
    b.socket_groups[1].enabled = false;
    b.socket_groups[2].gem_skills[0].enabled = false;
    check(&b, 40.0);

    b = b.add_socket_group(
        SocketGroup::new()
            .with_gem_skill("SparkPlayer", 1)
            .with_gem_skill("SupportBladeEruptionPlayer", 1),
    );
    check(&b, 40.0);
    b.socket_groups[3].gem_skills[0].skill_id = "Melee1HSwordPlayer".into();
    check(&b, low_limit + 8.0);
}

#[test]
fn conditional_affixes_moving_changes_the_penalty_and_projectile_count() {
    let mut b = build("IceShotPlayer", "Crude Bow", 1);
    let flat = run(&b, &[]);
    let line =
        "Projectile Attacks have a 14% chance to fire two additional Projectiles while moving";
    assert_eq!(
        run(&b, &[line]).output().projectile_count,
        flat.output().projectile_count
    );
    b.config
        .raw_inputs
        .values
        .insert("conditionMoving".into(), ConfigInputValue::Bool(true));
    let moving = run(&b, &[line]);
    assert!(
        (moving.output().projectile_count - flat.output().projectile_count - 0.28).abs() < 1e-6
    );
    let penalty = run(&with_nodes(b, "3608"), &[]);
    assert!(flat.output().movement_speed_while_using_skill > 0.0);
    assert!(
        penalty.output().movement_speed_while_using_skill
            < flat.output().movement_speed_while_using_skill
    );
    assert_eq!(
        penalty.output().effective_movement_speed_mod,
        flat.output().effective_movement_speed_mod
    );
}

#[test]
fn righteous_descent_impales_only_with_the_empowered_stat_set() {
    let check = |set| {
        let b = with_nodes(
            build("RighteousDescentPlayer", "Seaglass Spear", set),
            "8478",
        );
        let s = run(&b, &[]);
        assert!(s.output().dps > 0.0);
        (
            s.config().condition("Empowered"),
            pobr_build::display_value(s.output(), "ImpaleDamagePerStack"),
        )
    };
    assert_eq!(check(1), (false, 0.0));
    let (active, stored) = check(2);
    assert!(active && stored > 0.0);
}

#[test]
fn rage_charm_allows_stated_rage_only_when_the_charm_can_be_used() {
    let check = |nodes, current, extra: &str| {
        let xml = format!(
            r#"<PathOfBuilding2><Build level="75" className="Ranger" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="IceShotPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: UNIQUE
Ngamahu's Chosen
Ruby Charm
Implicits: 0
Grants up to your maximum Rage on use
{extra}
</Item><Item id="2">Rarity: NORMAL
Rawhide Belt
Implicits: 1
Has 1 Charm Slot
</Item><Item id="3">Rarity: NORMAL
Crude Bow
</Item><ItemSet id="1"><Slot name="Charm 1" itemId="1" active="false"/><Slot name="Belt" itemId="2"/><Slot name="Weapon 1" itemId="3"/></ItemSet></Items>
<Tree activeSpec="1"><Spec nodes="{nodes}" treeVersion="1_0"/></Tree>
<Config><Input name="multiplierRage" number="{current}"/></Config></PathOfBuilding2>"#
        );
        let b = parse_build(&xml).unwrap();
        let s = run(&b, &[]);
        let out = s.output();
        (out.rage, out.dps, out.utility_stats["Charm1RageOnUse"])
    };
    let (rage, base, grant) = check("", 0, "");
    assert_eq!((rage, grant), (0.0, 30.0));
    assert!(base > 0.0);
    let (rage, dps, grant) = check("", 30, "");
    assert_eq!((rage, grant), (30.0, 0.0));
    assert!((dps / base - 1.3).abs() < 1e-6);
    for (nodes, extra) in [("25100", ""), ("", "80% reduced Charges")] {
        let (rage, dps, grant) = check(nodes, 10, extra);
        assert_eq!((rage, grant), (0.0, 0.0), "{nodes} {extra}");
        assert_eq!(dps, base);
    }
}

#[test]
fn aftershock_surpassing_stacks_by_hand_without_scaling_impact_or_speed() {
    // PassiveSkills Earthbreaker (42275), Split the Earth (13980), Mace
    // Aftershock Chance (12276), Rhythm of Fire (37619). The game keyword
    // Surpassing Chance gives two guaranteed events and a 15% roll at 215%.
    let base = build("LeapSlamPlayer", "Felled Greatclub", 1);
    let bare = run(&base, &[]);
    let own = "147% Surpassing chance for Slam Skills you use yourself to cause an Aftershock";
    let tree = with_nodes(base, "42275,13980,12276,37619");
    let result = run(&tree, &[own]);
    let out = result.output();
    assert_eq!(pobr_build::display_value(out, "AftershockChance"), 215.0);
    assert_eq!(pobr_build::display_value(out, "AftershockHits"), 2.15);
    assert_eq!(out.average_damage, bare.output().average_damage);
    assert_eq!(out.action_rate, bare.output().action_rate);
    assert!(bare.output().dps > 0.0);
    assert!((out.dps / bare.output().dps - 3.15).abs() < 1e-8);

    // Non-Mace melee Slam, its projectile form, and a non-Slam Mace attack.
    // The global 5% remains on proxies and triggered Slams.
    for (skill, weapon, set, expected) in [
        ("FallingThunderPlayer", "Wrapped Quarterstaff", 1, 40.0),
        ("FallingThunderPlayer", "Wrapped Quarterstaff", 2, 0.0),
        ("Melee2HMacePlayer", "Felled Greatclub", 1, 0.0),
        ("ShockwaveTotemQuakePlayer", "Felled Greatclub", 1, 5.0),
        (
            "TriggeredThunderousImpactPlayer",
            "Felled Greatclub",
            1,
            5.0,
        ),
        ("EarthshatterPlayer", "Felled Greatclub", 2, 0.0),
    ] {
        let b = with_nodes(build(skill, weapon, set), "42275,13980,12276,37619");
        let s = run(&b, &[]);
        assert_eq!(
            pobr_build::display_value(s.output(), "AftershockChance"),
            expected,
            "{skill} {set}"
        );
    }
}

#[test]
fn aftershock_area_and_mountain_splitter_follow_the_selected_target() {
    // PassiveSkills Aftershocks (50253) = your_aftershock_area_of_effect_+%,
    // Mountain Splitter (59540) = num_cascade_aftershocks_every_third_slam.
    // LeapSlamPlayer has a base radius of 25. Increased area is additive.
    let base = build("LeapSlamPlayer", "Felled Greatclub", 1);
    let area = ["20% increased Area of Effect"];
    let bare = run(&base, &area);
    let mut b = with_nodes(base, "50253,59540,42275");
    let data = crate::test_data();
    let diag = diagnose(&b, data, &DataOrchestratorOptions::default()).unwrap();
    let context = pobr_build::api::config_context::collect(&b, data, &diag.session);
    for input in ["AftershockOverlap", "ThirdSlamAftershockHits"] {
        assert_eq!(context.predicates["if_mult"][input], Some(true));
    }
    let full = run(&b, &area);
    let out = full.output();
    assert_eq!(out.aoe_area_mod, 1.2);
    assert_eq!(out.aoe_radius, bare.output().aoe_radius);
    assert_eq!(pobr_build::display_value(out, "AftershockAreaMod"), 1.5);
    assert_eq!(
        pobr_build::display_value(out, "AftershockRadiusMetres"),
        3.0
    );
    assert!((out.dps / bare.output().dps - 2.35).abs() < 1e-8);

    for (overlap, displaced, expected) in [
        (100.0, 0.0, 0.35),
        (50.0, 1.0, (0.35 + 1.0 / 3.0) * 0.5),
        (0.0, 3.0, 0.0),
        (145.0, 9.0, 1.35),
    ] {
        for (name, value) in [
            ("multiplierAftershockOverlap", overlap),
            ("multiplierThirdSlamAftershockHits", displaced),
        ] {
            b.config
                .raw_inputs
                .values
                .insert(name.into(), ConfigInputValue::Number(value));
        }
        let result = run(&b, &area);
        let out = result.output();
        assert!((pobr_build::display_value(out, "AftershockHits") - expected).abs() < 1e-9);
        assert!((out.dps / bare.output().dps - (1.0 + expected)).abs() < 1e-8);
        assert_eq!(out.aftershock_radius, 30.0);
        assert_eq!(out.action_rate, bare.output().action_rate);
        assert_eq!(out.average_damage, bare.output().average_damage);
    }
}

#[test]
fn aftershock_fissure_damage_and_extra_channel_stages_do_not_multiply_each_other() {
    // VolcanicFissurePlayer has CreatesFissure and
    // active_skill_aftershock_damage_+%_final = -70. Aftershock II supplies
    // slam_aftershock_chance_% = 35 and Earthbreaker supplies another 35.
    let mut b = build("VolcanicFissurePlayer", "Felled Greatclub", 1);
    b.socket_groups[0] = SocketGroup::new()
        .with_gem_skill("VolcanicFissurePlayer", 1)
        .with_gem_skill("SupportAftershockChancePlayerTwo", 1);
    let b = with_nodes(b, "59540,42275");
    let result = run(&b, &[]);
    let out = result.output();
    let aftershock_more = crate::test_data()
        .effect_stats("VolcanicFissurePlayer", 1, 0, None)
        .all()
        .find(|s| s.stat == "active_skill_aftershock_damage_+%_final")
        .map(|s| s.value)
        .expect("VolcanicFissurePlayer aftershock damage final");
    let expected_dps_mult = 1.0 + 0.7 * (1.0 + aftershock_more / 100.0);
    assert_eq!(pobr_build::display_value(out, "AftershockHits"), 0.7);
    assert!(
        (pobr_build::display_value(out, "DpsMultiplier") - expected_dps_mult).abs() < 1e-9,
        "got {}, expected {expected_dps_mult} (aftershock_more={aftershock_more})",
        pobr_build::display_value(out, "DpsMultiplier")
    );
    assert_eq!(out.hit_calcs.dps.hit_rate_multiplier, 1.7);
    let reference = calculate_with_data_session(
        &b,
        crate::test_data(),
        &DataOrchestratorOptions {
            slam_aftershocks: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        pobr_build::display_value(reference.output(), "DpsMultiplier"),
        1.0
    );

    // SuperchargedSlamAftershockPlayer overrides the first radius to 12.
    // channelled_slam_max_stages = 3. Earthquake's delayed eruption is
    // already an Aftershock, so it cannot produce a copy of the eruption.
    for (skill, set, impact, hits) in [
        ("SuperchargedSlamPlayer", 1, 1.0, 3.35),
        ("SuperchargedSlamPlayer", 2, 0.0, 3.35),
        ("EarthquakePlayer", 1, 1.0, 0.35),
        ("EarthquakePlayer", 2, 0.0, 1.0),
    ] {
        let mut b = with_nodes(build(skill, "Felled Greatclub", set), "42275");
        for overlap in [1.0, 0.5, 0.0] {
            b.config.raw_inputs.values.insert(
                "multiplierAftershockOverlap".into(),
                ConfigInputValue::Number(overlap * 100.0),
            );
            let s = run(&b, &[]);
            let out = s.output();
            assert!(
                (pobr_build::display_value(out, "DpsMultiplier") - (impact + hits * overlap)).abs()
                    < 1e-9,
                "{skill} {set}: {:?}",
                out.hit_calcs.dps
            );
            if skill == "SuperchargedSlamPlayer" {
                assert_eq!(out.aftershock_radius, 12.0);
            }
        }
    }
}

#[test]
fn aftershock_tectonic_slams_applies_cascade_hits_damage_area_and_attack_speed() {
    // SupportSlamAftershocksPlayer ("Tectonic Slams"):
    // number_of_dual_cascade_aftershocks = 1,
    // aftershock_damage_+%_final_from_support_dual_cascade_aftershocks = -35,
    // aftershock_area_of_effect_+%_final_from_support_dual_cascade_aftershocks = -30,
    // support_dual_cascade_aftershocks_attack_speed_+%_final = -15.
    // PassiveSkills Echoes of Ferocity (18972, 15%) and Shapeshifted Aftershock
    // Chance (34490, 10%) require SkillType:Shapeshift; Earthbreaker (42275, 35%)
    // and Split the Earth (13980, 20% Mace) check SelfUsedSlam / Mace hand.
    let area = ["20% increased Area of Effect"];
    let base_leap = with_nodes(
        build("LeapSlamPlayer", "Felled Greatclub", 1),
        "42275,13980,18972,34490",
    );
    let without_support = run(&base_leap, &area);
    assert_eq!(
        pobr_build::display_value(without_support.output(), "AftershockChance"),
        55.0
    );
    let chance_sources = without_support.detail_sources("AftershockChance");
    assert_eq!(chance_sources.len(), 1);
    assert_eq!(chance_sources[0].totals.0, 55.0);

    let mut supported = base_leap.clone();
    supported.socket_groups[0] = SocketGroup::new()
        .with_gem_skill("LeapSlamPlayer", 1)
        .with_gem_skill("SupportSlamAftershocksPlayer", 1);
    let data = crate::test_data();
    let diag = diagnose(&supported, data, &DataOrchestratorOptions::default()).unwrap();
    let context = pobr_build::api::config_context::collect(&supported, data, &diag.session);
    for input in ["AftershockOverlap", "CascadeAftershockHits"] {
        assert_eq!(context.predicates["if_mult"][input], Some(true));
    }

    let with_support = run(&supported, &area);
    let out = with_support.output();
    let bare_out = without_support.output();
    assert_eq!(out.average_damage, bare_out.average_damage);
    assert!((out.action_rate / bare_out.action_rate - 0.85).abs() < 1e-6);
    assert_eq!(out.aoe_area_mod, bare_out.aoe_area_mod);
    assert_eq!(out.aoe_radius, bare_out.aoe_radius);
    assert_eq!(pobr_build::display_value(out, "AftershockAreaMod"), 0.84);
    assert_eq!(
        pobr_build::display_value(out, "AftershockRadiusMetres"),
        2.2
    );
    assert!((pobr_build::display_value(out, "AftershockHits") - 1.55).abs() < 1e-9);
    assert!((pobr_build::display_value(out, "DpsMultiplier") - (1.0 + 1.55 * 0.65)).abs() < 1e-9);
    assert!((out.hit_calcs.dps.hit_rate_multiplier - 2.55).abs() < 1e-9);

    for (overlap, cascade, expected_hits) in [
        (100.0, 0.0, 0.55),
        (50.0, 1.0, 1.55 * 0.5),
        (100.0, 4.0, 1.55),
        (0.0, 1.0, 0.0),
    ] {
        for (name, value) in [
            ("multiplierAftershockOverlap", overlap),
            ("multiplierCascadeAftershockHits", cascade),
        ] {
            supported
                .config
                .raw_inputs
                .values
                .insert(name.into(), ConfigInputValue::Number(value));
        }
        let s = run(&supported, &area);
        let o = s.output();
        assert!(
            (pobr_build::display_value(o, "AftershockHits") - expected_hits).abs() < 1e-9,
            "overlap={overlap} cascade={cascade}"
        );
        assert!(
            (pobr_build::display_value(o, "DpsMultiplier") - (1.0 + expected_hits * 0.65)).abs()
                < 1e-9
        );
    }

    // Shapeshift Slam (BearRampagePlayer, Talisman) picks up 18972 + 34490
    // (25%) and rejects Mace-only Split the Earth (13980).
    let mut bear = with_nodes(
        build("BearRampagePlayer", "Changeling Talisman", 1),
        "42275,13980,18972,34490",
    );
    bear.socket_groups[0] = SocketGroup::new()
        .with_gem_skill("BearRampagePlayer", 1)
        .with_gem_skill("SupportSlamAftershocksPlayer", 1);
    let bear_out = run(&bear, &[]);
    assert_eq!(
        pobr_build::display_value(bear_out.output(), "AftershockChance"),
        60.0
    );
    assert!((pobr_build::display_value(bear_out.output(), "AftershockHits") - 1.6).abs() < 1e-9);
    assert_eq!(
        pobr_build::display_value(bear_out.output(), "AftershockAreaMod"),
        0.7
    );

    // CreatesFissure excludes Tectonic Slams via SupportSlamAftershocksPlayer's
    // exclude_skill_types, so Volcanic Fissure keeps its own speed, hits and AoE.
    let fissure_base = build("VolcanicFissurePlayer", "Felled Greatclub", 1);
    let mut fissure_linked = fissure_base.clone();
    fissure_linked.socket_groups[0] = SocketGroup::new()
        .with_gem_skill("VolcanicFissurePlayer", 1)
        .with_gem_skill("SupportSlamAftershocksPlayer", 1);
    let fb = run(&fissure_base, &[]);
    let fl = run(&fissure_linked, &[]);
    assert_eq!(fl.output().action_rate, fb.output().action_rate);
    assert_eq!(
        pobr_build::display_value(fl.output(), "AftershockHits"),
        0.0
    );
    assert_eq!(
        fl.output().aftershock_area_mod,
        fb.output().aftershock_area_mod
    );
}
