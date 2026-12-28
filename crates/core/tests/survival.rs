//! Focused survival tests: PoE2 evasion vs explicit/pack accuracy, physical overwhelm floor,
//! block chance & PoE2 50% inherent cap, life/mana regen, explicit-scenario EHP, and honesty
//! about absent inputs.

pub mod common;
use common::{
    activate, add_stat, approx, approx_eps, assert_complete, assert_reason, assert_values, checked,
    complete_metrics, eval_build, eval_pack, link_buff, load_pack, passive_build, passive_pkt,
    set_var,
};

use pobr_core::{BuildSpec, ConditionKey, MetricId::*};

fn evasion_build(base_evasion: f64, accuracy: Option<f64>) -> BuildSpec {
    let mut build = BuildSpec {
        base_evasion,
        ..Default::default()
    };
    build.scenario.enemy_accuracy = accuracy;
    build
}

#[test]
fn armour_grants_use_equipped_totals_before_character_multipliers() {
    use pobr_core::{ArmourOverride, SlotKind};
    let Some(pack) = load_pack() else { return };
    let body = "Metadata/Items/Armours/BodyArmours/FourBodyStrDex1";
    let shield = "Metadata/Items/Armours/Shields/FourShieldStr1";
    let mut b = passive_build(
        "gear",
        &[
            (
                "allies_in_your_presence_gain_armour_and_evasion_rating_equal_to_%_of_respective_stats_from_your_armour_items",
                25.,
            ),
            (
                "base_body_armour_permyriad_to_gain_as_physical_thorns_damage",
                500.,
            ),
            ("thorns_damage_+%", 20.),
            ("add_%_base_armour_on_equipment_to_stun_threshold", 25.),
            ("evasion_rating_%_to_gain_as_ailment_threshold", 25.),
            (
                "gain_%_of_armour_on_equipped_items_as_guard_for_8_seconds_every_8_seconds",
                10.,
            ),
            ("global_armour_evasion_energy_shield_+%", 50.),
            ("vivisection_armour_evasion_energy_shield_+%_final", -20.),
            ("vivisection_spirit_+%_final", -15.),
            ("base_spirit", 100.),
            ("double_evasion_rating_while_sprinting", 1.),
            (
                "energy_shield_recharge_delay_+_ms_if_all_equipped_armour_items_grant_energy_shield",
                -300.,
            ),
            (
                "movement_speed_+%_if_all_equipped_armour_items_grant_evasion",
                5.,
            ),
        ],
    );
    b.base_armour = 100.;
    b.skip_base_implicits = true;
    assert_values(
        b.clone(),
        [(MovementSpeed, 100., 1e-6), (EsRechargeDelay, 4., 1e-6)],
    );
    let equip = |b: &mut BuildSpec, slot, id: &str, values| {
        b.equipped_bases.push((slot, id.into()));
        b.item_armour_overrides
            .push(ArmourOverride(slot, id.into(), values, 0., 0.));
    };
    equip(&mut b, SlotKind::Armour, body, [400., 200., 100., 0.]);
    // Each row compares the chest alone with the shield and sprinting active.
    let cases = [
        (Armour, 600., 744.),
        (Evasion, 240., 480.),
        (StunThreshold, 1100., 1130.),
        (AilmentThreshold, 560., 620.),
        (GuardPool, 40., 52.),
        (EsRechargeDelay, 3.7, 4.),
        (MovementSpeed, 96. * 1.05, 93. * 1.5),
        (MaxEs, 120., 120.),
        (ThornsDamage, 24., 24.),
        (Spirit, 85., 85.),
    ];
    let run = |b| checked(eval_pack(&pack, b, &cases.map(|(metric, ..)| metric)));
    let solo = run(b.clone());
    b.packets.push(passive_pkt("separate", &[
        ("allies_in_your_presence_gain_armour_equal_to_%_of_the_total_armour_on_your_equipped_armour_items", 5.),
        ("allies_in_your_presence_gain_evasion_rating_equal_to_%_of_the_total_evasion_rating_on_your_equipped_armour_items", 10.),
    ]));
    activate(&mut b, ConditionKey::Sprinting);
    equip(&mut b, SlotKind::Shield, shield, [120., 0., 0., 0.]);
    let held = run(b);
    for (metric, chest, both) in cases {
        approx(solo.metrics[&metric], chest);
        approx(held.metrics[&metric], both);
    }
    for (key, chest, both) in [("ally_armour", 100., 156.), ("ally_evasion", 50., 70.)] {
        approx(solo.skill_use[key], chest);
        approx(held.skill_use[key], both);
    }
}

#[test]
fn blocked_damage_grants_guard_only_to_later_hits_for_four_seconds() {
    use pobr_core::ScenarioVar::{DamageBlocked, SecondsSinceBlock, SecondsSinceRaisedShieldBlock};
    let Some(pack) = load_pack() else { return };
    let mut b = BuildSpec {
        allocated_passives: vec![60095],
        ..Default::default()
    };
    b.scenario.enemy_hit_damage = Some([600., 0., 0., 0., 0.]);
    b.scenario.incoming_chaos_hit = 300.;
    let run = |b: &BuildSpec| eval_pack(&pack, b.clone(), &[GuardPool, PhysMaxHit, ChaosLifeTaken]);
    let preview = checked(run(&b));
    approx(preview.skill_use["guard_per_100_blocked"], 25.);
    approx(preview.metrics[&PhysMaxHit], 1000.);
    assert!(!preview.skill_use.contains_key("guard_on_block"));
    activate(&mut b, ConditionKey::BlockedRecently);
    assert_reason(&run(&b), "missing_scenario_input:damage_blocked");
    set_var(&mut b, DamageBlocked, 800.);
    approx(run(&b).metrics[&GuardPool], 200.);
    for (time, guard) in [(0., 200.), (3.99, 200.), (4., 0.)] {
        set_var(&mut b, SecondsSinceBlock, time);
        let r = checked(run(&b));
        approx(r.skill_use["guard_on_block"], 200.);
        approx(r.metrics[&GuardPool], guard);
        approx(r.metrics[&PhysMaxHit], 1000. + guard);
        approx(r.metrics[&ChaosLifeTaken], 300. - guard);
    }
    b.scenario.conditions.clear();
    b.scenario.vars.remove(&SecondsSinceBlock);
    set_var(&mut b, SecondsSinceRaisedShieldBlock, 1.);
    b.packets.push(passive_pkt(
        "stun",
        &[
            ("gain_X_guard_on_stun", 66.),
            ("gain_X_guard_on_heavy_stun", 300.),
        ],
    ));
    activate(&mut b, ConditionKey::HeavyStunnedEnemyRecently);
    let pending = run(&b);
    approx(pending.metrics[&GuardPool], 300.);
    approx(pending.metrics[&PhysMaxHit], 1200.);
    activate(&mut b, ConditionKey::GuardActive);
    approx(run(&b).metrics[&PhysMaxHit], 1300.);
    set_var(&mut b, DamageBlocked, 0.);
    assert_complete(&run(&b));
    set_var(&mut b, DamageBlocked, -1.);
    assert_reason(&run(&b), "invalid_event_input");
}

#[test]
fn nightguard_reserves_mitigated_damage_once_before_energy_shield_and_life() {
    let Some(pack) = load_pack() else { return };
    let mut b = passive_build(
        "pools",
        &[
            ("base_spirit", 100.),
            ("maximum_darkness", 5.),
            ("base_fire_damage_resistance_%", 50.),
        ],
    );
    b.allocated_passives.push(14793);
    b.level = 99;
    b.base_es = 200.;
    b.base_ward = 100.;
    b.scenario.enemy_hit_damage = Some([0., 500., 0., 0., 50.]);
    b.scenario.incoming_chaos_hit = 1200.;
    let run = |b: &BuildSpec| {
        eval_pack(
            &pack,
            b.clone(),
            &[
                Spirit,
                PhysMaxHit,
                FireMaxHit,
                ChaosMaxHit,
                ChaosEsAbsorbed,
                ChaosLifeTaken,
                GuardPool,
                Ehp,
            ],
        )
    };
    let r = checked(run(&b));
    approx(r.metrics[&Spirit], 0.);
    approx(r.metrics[&GuardPool], 0.);
    approx(r.skill_use["max_darkness"], 35.);
    approx(r.skill_use["max_nightguard"], 1090.);
    approx(r.skill_use["nightguard_before_hit"], 1090.);
    approx(r.skill_use["nightguard_reservation_seconds"], 5.);
    approx(r.skill_use["nightguard_reserved_by_hit"], 300.);
    approx(r.metrics[&PhysMaxHit], 2390.);
    approx(r.metrics[&FireMaxHit], 4780.);
    approx(r.metrics[&ChaosMaxHit], 2290.);
    approx(r.metrics[&ChaosEsAbsorbed], 100.);
    approx(r.metrics[&ChaosLifeTaken], 10.);
    b.level = 10;
    add_stat(&mut b, "repeat", "keystone_darkness", 1.);
    b.scenario.chaos_no_double_es_loss = true;
    b.scenario.enemy_hit_damage = Some([500., 0., 0., 0., 0.]);
    let r = checked(run(&b));
    approx(r.skill_use["max_nightguard"], 200.);
    approx(r.skill_use["nightguard_reserved_by_hit"], 200.);
    approx(r.metrics[&Ehp], 1500.);
    approx(r.metrics[&ChaosEsAbsorbed], 200.);
    approx(r.metrics[&ChaosLifeTaken], 800.);
}

#[test]
fn nightguard_observes_only_unexpired_reservations_and_active_guard() {
    use pobr_core::ScenarioVar::{ReservedNightguard, SecondsSinceNightguardReservation as Age};
    let mut b = passive_build(
        "night",
        &[("keystone_darkness", 1.), ("gain_X_guard_on_stun", 50.)],
    );
    b.level = 20;
    b.scenario.conditions.extend([
        ConditionKey::StunnedEnemyRecently,
        ConditionKey::GuardActive,
    ]);
    b.scenario.incoming_chaos_hit = 400.;
    b.scenario.enemy_hit_damage = Some([150., 0., 0., 0., 0.]);
    let run = |b: &BuildSpec| eval_build(b.clone(), &[PhysMaxHit, ChaosLifeTaken, Spirit]);
    for (reserved, age, available) in [
        (300., None, 0.),
        (250., Some(0.), 50.),
        (150., Some(4.999), 150.),
        (250., Some(5.), 300.),
    ] {
        set_var(&mut b, ReservedNightguard, reserved);
        if let Some(t) = age {
            set_var(&mut b, Age, t);
        }
        let r = checked(run(&b));
        approx(r.skill_use["nightguard_before_hit"], available);
        approx(
            r.skill_use["nightguard_reserved_by_hit"],
            available.min(100.),
        );
        approx(r.metrics[&PhysMaxHit], 1050. + available);
        approx(r.metrics[&ChaosLifeTaken], 350. - available);
    }
    b.scenario.conditions.remove(&ConditionKey::GuardActive);
    approx(run(&b).skill_use["nightguard_reserved_by_hit"], 150.);
    for (amount, age) in [(-1., 0.), (301., 1.), (20., -1.)] {
        b.scenario
            .vars
            .extend([(ReservedNightguard, amount), (Age, age)]);
        let r = run(&b);
        assert_reason(&r, "invalid_event_input");
        approx(r.metrics[&PhysMaxHit], 1000.);
    }
    b.scenario.vars.remove(&ReservedNightguard);
    set_var(&mut b, Age, 1.);
    assert_reason(&run(&b), "missing_scenario_input:reserved_nightguard");
    set_var(&mut b, ReservedNightguard, 0.);
    add_stat(&mut b, "mana", "keystone_mana_shield", 1.);
    let r = run(&b);
    assert_reason(&r, "unmodeled_nightguard_mana_order");
    assert!(!r.skill_use.contains_key("nightguard_reserved_by_hit"));
    approx(r.metrics[&PhysMaxHit], 1300.);
    b.packets = vec![passive_pkt(
        "other",
        &[("spirit_does_not_exist", 1.), ("base_spirit", 100.)],
    )];
    let r = checked(run(&b));
    assert!(!r.skill_use.contains_key("max_nightguard"));
    approx(r.metrics[&Spirit], 0.);
    approx(r.metrics[&PhysMaxHit], 1000.);
}

#[test]
fn barkskin_caps_active_hit_losses_before_character_armour_modifiers() {
    use pobr_core::{ArmourOverride, ScenarioVar as V, SlotKind};
    let Some(pack) = load_pack() else { return };
    let body = "Metadata/Items/Armours/BodyArmours/FourBodyStrDex1";
    let id = "BarkskinPlayer";
    let mut b = passive_build("armour", &[("global_armour_evasion_energy_shield_+%", 50.)]);
    b.base_armour = 100.;
    b.base_es = 1000.;
    b.skip_base_implicits = true;
    b.equipped_bases.push((SlotKind::Armour, body.into()));
    b.item_armour_overrides.push(ArmourOverride(
        SlotKind::Armour,
        body.into(),
        [400., 0., 0., 0.],
        0.,
        0.,
    ));
    b.active_buffs.push((id.into(), 20));
    link_buff(&mut b, id, "ProlongedDurationSupportPlayerTwo");
    let run = |b: &BuildSpec| eval_pack(&pack, b.clone(), &[Armour, PhysMaxHit]);
    let missing = run(&b);
    assert_reason(&missing, "missing_scenario_input:barkskin_es_lost");
    approx(missing.metrics[&Armour], 750.);
    approx(missing.buff_stats[id]["duration_seconds"], 8.1);
    approx(missing.buff_stats[id]["armour_limit"], 400.);
    set_var(&mut b, V::MissingEnergyShieldPct, 50.);
    for (loss, added) in [(0., 0.), (200., 124.), (1000., 400.)] {
        set_var(&mut b, V::BarkskinEsLost, loss);
        let r = checked(run(&b));
        approx(r.buff_stats[id]["armour_gained"], added);
        approx(r.metrics[&Armour], (500. + added) * 1.5);
        assert_eq!(
            r.metrics[&PhysMaxHit] > missing.metrics[&PhysMaxHit],
            added > 0.
        );
    }
    set_var(&mut b, V::BarkskinEsLost, -1.);
    assert_reason(&run(&b), "invalid_event_input");
    b.active_buff_qualities.push((id.into(), 20));
    set_var(&mut b, V::BarkskinEsLost, 100.);
    let quality = checked(run(&b));
    approx(quality.buff_stats[id]["armour_gained"], 77.);
    b.equipped_bases.clear();
    b.item_armour_overrides.clear();
    let none = checked(run(&b));
    approx(none.metrics[&Armour], 150.);
}

#[test]
fn ailment_and_freeze_thresholds_keep_their_own_pools() {
    let mut b = passive_build(
        "thresholds",
        &[
            ("add_%_maximum_energy_shield_to_stun_threshold", 50.),
            ("add_%_maximum_energy_shield_to_ailment_threshold", 25.),
            ("add_%_maximum_energy_shield_to_freeze_threshold", 10.),
            ("ailment_threshold_+%", 20.),
            ("freeze_threshold_+%", 50.),
        ],
    );
    b.base_life = 2000.;
    b.base_es = 400.;
    b.base_mana = 800.;
    for (mana, stun, ailment) in [(false, 2200., 1320.), (true, 2400., 1440.)] {
        if mana {
            add_stat(
                &mut b,
                "will",
                "keystone_add_mana_to_thresholds_instead_of_energy_shield",
                1.,
            );
        }
        assert_values(
            b.clone(),
            [
                (StunThreshold, stun, 1e-6),
                (AilmentThreshold, ailment, 1e-6),
                (FreezeThreshold, (ailment + 40.) * 1.5, 1e-6),
            ],
        );
    }
}

#[test]
fn unwavering_stance_changes_stun_rules_and_only_the_inherent_sprint_bonus() {
    let Some(pack) = load_pack() else { return };
    let mut b = evasion_build(4000., Some(1000.));
    add_stat(&mut b, "boots", "base_movement_velocity_+%", 20.);
    add_stat(&mut b, "sprint", "sprint_movement_speed_+%", 10.);
    for (stance, sprint, speed) in [
        (false, false, 120.),
        (false, true, 180.),
        (true, false, 120.),
        (true, true, 155.),
    ] {
        let mut state = b.clone();
        if stance {
            state.allocated_passives.push(14540);
        }
        if sprint {
            activate(&mut state, ConditionKey::Sprinting);
        }
        let r = checked(eval_pack(
            &pack,
            state,
            &[EvadeChance, StunThreshold, MovementSpeed],
        ));
        approx(r.metrics[&EvadeChance], 47.5);
        approx(r.metrics[&StunThreshold], 1000.);
        approx(r.metrics[&MovementSpeed], speed);
        let stun = |field: &str| {
            r.self_effects
                .get("stun")
                .and_then(|row| row.get(field))
                .copied()
        };
        assert_eq!(stun("light_stun_chance_mult"), stance.then_some(0.));
        assert_eq!(
            stun("heavy_stun_buildup_mult"),
            (stance && sprint).then_some(35.)
        );
    }
}

#[test]
fn light_stun_prevention_checks_the_event_and_is_not_ailment_immunity() {
    use ConditionKey::*;
    let b = passive_build(
        "stun",
        &[
            (
                "cannot_be_light_stunned_if_you_have_been_stunned_recently",
                1.,
            ),
            ("cannot_be_light_stunned_while_attacking", 1.),
            ("cannot_be_light_stunned_while_channelling", 1.),
        ],
    );
    for event in [
        BeenHitRecently,
        StunnedRecently,
        HeavyStunnedRecently,
        Attacking,
        Channelling,
    ] {
        let mut state = b.clone();
        activate(&mut state, event);
        let r = checked(eval_build(state, &[SelfImmunityCount]));
        approx(r.metrics[&SelfImmunityCount], 0.);
        let chance = r
            .self_effects
            .get("stun")
            .and_then(|row| row.get("light_stun_chance_mult"));
        assert_eq!(chance.copied(), (event != BeenHitRecently).then_some(0.));
    }
}

#[test]
fn avoiding_stuns_does_not_change_the_damage_threshold() {
    let mut b = passive_build(
        "avoid",
        &[
            ("base_avoid_stun_%", 20.),
            ("avoid_stun_%_while_channelling", 50.),
            ("avoid_stun_%_for_4_seconds_on_kill", 40.),
            ("stun_threshold_+%_while_channelling", 25.),
        ],
    );
    for (channel, age, avoid, threshold) in [
        (false, 5., 20., 1000.),
        (true, 4., 70., 1250.),
        (true, 3.9, 100., 1250.),
    ] {
        if channel {
            activate(&mut b, ConditionKey::Channelling);
        }
        set_var(&mut b, pobr_core::ScenarioVar::SecondsSinceKill, age);
        let r = checked(eval_build(
            b.clone(),
            &[StunThreshold, SelfAilmentAvoidance],
        ));
        approx(r.metrics[&StunThreshold], threshold);
        approx(r.metrics[&SelfAilmentAvoidance], 0.);
        approx(r.self_effects["stun"]["avoidance_pct"], avoid);
    }
}

#[test]
fn incoming_hit_kind_selects_armour_separately_from_critical_damage() {
    use pobr_core::ScenarioVar::IncomingCritBonus;
    let mut b = passive_build(
        "armour",
        &[
            ("defend_with_%_armour_against_critical_strikes", 200.),
            ("defend_with_%_armour_against_ranged_attacks", 120.),
            ("base_self_critical_strike_multiplier_-%", 50.),
            ("base_enemy_critical_strike_chance_+%_against_self", 30.),
        ],
    );
    b.base_armour = 10_000.;
    b.scenario.enemy_hit_damage = Some([1000., 0., 0., 0., 0.]);
    let run = |b| eval_build(b, &[Armour, CritDamageReduction, Ehp, FireMaxHit]);
    for (projectile, bonus, armour, multiplier) in [
        (false, None, 10_000., 1.),
        (true, None, 12_000., 1.),
        (false, Some(0.), 20_000., 1.),
        (false, Some(100.), 20_000., 1.5),
    ] {
        let mut state = b.clone();
        if projectile {
            activate(&mut state, ConditionKey::IncomingProjectileAttack);
        }
        if let Some(value) = bonus {
            set_var(&mut state, IncomingCritBonus, value);
        }
        let r = checked(run(state));
        approx(r.metrics[&Armour], armour);
        approx(r.metrics[&CritDamageReduction], 50.);
        approx(r.skill_use["enemy_crit_chance_mult"], 130.);
        approx(r.metrics[&FireMaxHit], 1000. / multiplier);
        let hit = 1000. * multiplier;
        approx(
            r.metrics[&Ehp],
            1000. * (1. + armour / (10. * hit)) / multiplier,
        );
    }
    set_var(&mut b, IncomingCritBonus, -1.);
    assert_reason(&run(b.clone()), "invalid_event_input");
    set_var(&mut b, IncomingCritBonus, 100.);
    let mut both = b.clone();
    activate(&mut both, ConditionKey::IncomingProjectileAttack);
    for _ in 0..2 {
        let r = run(both.clone());
        assert_reason(&r, "unverified_armour_overlap");
        approx(r.metrics[&Armour], 20_000.);
        both.packets[0].slots.reverse();
    }
    add_stat(
        &mut b,
        "safe",
        "self_take_no_extra_damage_from_critical_strikes",
        1.,
    );
    let r = checked(run(b));
    approx(r.metrics[&CritDamageReduction], 100.);
    approx(r.metrics[&Ehp], 3000.);
}

#[test]
fn defence_conditions_use_current_es_and_the_final_life_pool() {
    let mut b = passive_build(
        "shield",
        &[
            ("additional_strength", 50.),
            ("stun_threshold_+_per_strength", 3.),
            ("recover_%_of_maximum_life_on_block", 4.),
            ("defend_with_%_armour_while_you_have_energy_shield", 180.),
        ],
    );
    b.base_es = 100.;
    b.base_armour = 1000.;
    for (missing, armour) in [(99., 1800.), (100., 1000.)] {
        set_var(
            &mut b,
            pobr_core::ScenarioVar::MissingEnergyShieldPct,
            missing,
        );
        assert_values(
            b.clone(),
            [
                (StunThreshold, 1250., 1e-6),
                (LifeOnBlock, 44., 1e-6),
                (Armour, armour, 1e-6),
            ],
        );
    }
}

#[test]
fn evasion_absent_accuracy_is_honest_and_exact_with_explicit_accuracy() {
    // Missing enemy_accuracy with evasion > 0 must NOT guess; EvadeChance fails honestly.
    let no_acc = evasion_build(5000.0, None);
    let rep = eval_build(no_acc.clone(), &[EvadeChance]);
    assert_reason(&rep, "missing_enemy_accuracy");

    // Unrelated metric on the same build stays complete.
    assert_complete(&eval_build(no_acc, &[MaxLife]));

    // Zero evasion requires no accuracy. A player with evasion has a 95% cap.
    for (evasion, accuracy, expected) in [
        (0., None, 0.),
        (5000., Some(2821.), 95. * 5000. / (5000. + 4. * 2821.)),
        (5000., Some(0.), 95.),
    ] {
        assert_values(
            evasion_build(evasion, accuracy),
            [(EvadeChance, expected, 1e-9)],
        );
    }
}

#[test]
fn evasion_uses_pack_monster_level_accuracy_and_respects_explicit_override() {
    let Some(pack) = load_pack() else { return };
    let m90 = pack
        .monster_levels
        .iter()
        .find(|m| m.level == 90)
        .expect("level 90 monster row");

    // Explicit enemy_accuracy wins over enemy_level pack lookup.
    for (accuracy, effective) in [(None, f64::from(m90.accuracy)), (Some(1000.), 1000.)] {
        let mut build = evasion_build(5000.0, accuracy);
        build.scenario.enemy_level = Some(90);
        let values = complete_metrics(eval_pack(&pack, build, &[EvadeChance]));
        approx(values[&EvadeChance], 95. * 5000. / (5000. + 4. * effective));
    }
}

#[test]
fn physical_overwhelm_floors_effective_pdr_at_zero() {
    let eval_phys = |armour: f64, overwhelm: f64| -> f64 {
        let mut build = BuildSpec {
            base_life: 1000.0,
            base_armour: armour,
            ..Default::default()
        };
        build.scenario.enemy_phys_overwhelm = overwhelm;
        complete_metrics(eval_build(build, &[PhysMaxHit]))[&PhysMaxHit]
    };

    for (armour, overwhelm) in [
        // Counterexample 1: no armour + 15% overwhelm must stay 1000 (not 1000/1.15 = 869.56).
        (0.0, 15.0),
        // Counterexample 2: low armour (1000) + 50% overwhelm hits 0% floor (not 716).
        (1000.0, 50.0),
        // Counterexample 3: 90% DR cap + 95% overwhelm hits 0% floor.
        (1e9, 95.0),
    ] {
        approx_eps(eval_phys(armour, overwhelm), 1000.0, 1e-9);
    }
    // Cap regime: 90% DR cap + 15% overwhelm -> 75% DR -> 4000.
    approx(eval_phys(1e9, 15.0), 4000.0);
    // Interior regime: 10000 armour + 15% overwhelm -> self-consistent H = 1372.632346...
    let h = eval_phys(10_000.0, 15.0);
    let armour_dr = 10_000.0 / (10_000.0 + 10.0 * h);
    let taken = 1.0 - (armour_dr.min(0.90) - 0.15).max(0.0);
    approx(h * taken, 1000.0);
}

#[test]
fn block_chance_respects_base_poe2_50_cap_and_surrounded_binding() {
    // Base 25% + 5% additional = 30%, * (1 + 20% inc) = 36%.
    let mut b = passive_build(
        "blk",
        &[
            ("additional_block_%", 5.0),
            ("block_chance_+%", 20.0),
            ("block_chance_+%_while_surrounded", 50.0),
        ],
    );
    b.base_block_chance = 25.0;
    assert_values(b.clone(), [(BlockChance, 36.0, 1e-9)]);

    // Activating WhileSurrounded adds +50% inc -> 30 * 1.7 = 51%, capped at PoE2 inherent 50%.
    activate(&mut b, ConditionKey::WhileSurrounded);
    assert_values(b, [(BlockChance, 50.0, 1e-9)]);
}

#[test]
fn life_and_mana_regen_scaling() {
    // Life: (600/min = 10/s flat + 1000 * 120%/min = 20/s) * (1 + 50% inc) = 45/s.
    // Mana: inherent 4%/s * 1000 = 40/s * (1 + 25% inc) = 50/s.
    let mut build = passive_build(
        "regen",
        &[
            ("base_life_regeneration_rate_per_minute", 600.0),
            ("life_regeneration_rate_per_minute_%", 120.0),
            ("life_regeneration_rate_+%", 50.0),
            ("mana_regeneration_rate_+%", 25.0),
        ],
    );
    build.base_life = 1000.0;
    build.base_mana = 1000.0;
    assert_values(build, [(LifeRegen, 45.0, 1e-6), (ManaRegen, 50.0, 1e-6)]);
}

#[test]
fn recovery_needs_a_life_state_and_separates_rate_from_instant_events() {
    use pobr_core::ScenarioVar::*;
    let mut b = passive_build(
        "recovery",
        &[
            ("base_life_regeneration_rate_per_minute", 600.),
            ("life_recovery_rate_+%_per_5%_missing_life", 3.),
            ("missing_life_%_gained_as_life_before_hit", 25.),
            (
                "recover_%_maximum_life_over_10_seconds_on_reaching_low_life_once_per_30_seconds",
                100.,
            ),
        ],
    );
    let metrics = [LifeRegen, LifeBeforeHit, PhysMaxHit, LifeOnReachingLowLife];
    let run = |b: &BuildSpec| eval_build(b.clone(), &metrics);
    assert_eq!(run(&b).coverage_gate.unsupported.len(), 2);
    for (pct, age, regen, life, recovered) in [
        (0., 30., 10., 1000., 1000.),
        (24., 29.9, 11.2, 820., 0.),
        (25., 0., 11.5, 812.5, 0.),
    ] {
        b.scenario
            .vars
            .extend([(MissingLifePct, pct), (SecondsSinceLowLifeRecovery, age)]);
        let values = complete_metrics(run(&b));
        approx(values[&LifeRegen], regen);
        approx(values[&LifeBeforeHit], life);
        approx(values[&PhysMaxHit], life);
        approx(values[&LifeOnReachingLowLife], recovered);
    }
}

#[test]
fn timed_defences_use_hit_and_dot_phases_and_separate_recharge_from_delay() {
    use pobr_core::ScenarioVar::*;
    let mut b = passive_build(
        "defences",
        &[
            ("has_alternating_damage_taken_+%_final", 1.),
            ("chaos_damage_taken_over_time_+%", 20.),
            ("energy_shield_recharge_rate_+%", 50.),
            (
                "energy_shield_recharge_rate_+%_per_5%_missing_energy_shield",
                3.,
            ),
            ("energy_shield_delay_-%", 50.),
            ("energy_shield_recharge_starts_X_ms_sooner", 1000.),
            ("dodge_roll_travel_distance_+_while_surrounded", 6.),
            ("consecrated_ground_while_stationary_radius", 25.),
            ("charm_create_consecrated_ground_when_used", 1.),
        ],
    );
    b.scenario
        .vars
        .extend([(MissingEnergyShieldPct, 14.), (NearbyEnemies, 5.)]);
    activate(&mut b, ConditionKey::CharmActive);
    for (time, hit, dot) in [
        (None, 90., 90.),
        (Some(0.), 60., 90.),
        (Some(10.), 90., 60.),
        (Some(15.), 75., 75.),
        (Some(20.), 60., 90.),
    ] {
        if let Some(t) = time {
            set_var(&mut b, SecondsSinceRunicInflux, t);
        }
        let expected = [
            (PhysMaxHit, 100000. / hit),
            (FireMaxHit, 100000. / hit),
            (ChaosMaxHit, 100000. / hit),
            (HitDamageTakenMult, hit),
            (DotDamageTakenMult, dot),
            (ChaosDotDamageTakenMult, 1.2 * dot),
            (EsRechargeDelay, 2.),
            (EsRechargeRateMult, 156.),
            (DodgeRollDistanceBonus, 6.),
            (LifeRegen, 50.),
            (CurseEffectOnSelf, 50.),
        ];
        assert_values(
            b.clone(),
            expected.map(|(metric, value)| (metric, value, 1e-6)),
        );
    }
}

#[test]
fn delayed_loss_protects_life_for_one_hit_but_does_not_remove_the_debt() {
    use pobr_core::ScenarioVar::Rage;
    let Some(pack) = load_pack() else { return };
    let mut b = passive_build("cap", &[("maximum_rage", 100.)]);
    b.allocated_passives = vec![56162, 60964];
    b.base_es = 200.;
    b.scenario.incoming_chaos_hit = 500.;
    b.scenario.enemy_hit_damage = Some([500., 0., 0., 0., 0.]);
    for (rage, pct) in [(0., 25.), (30., 40.), (110., 75.)] {
        set_var(&mut b, Rage, rage);
        let r = checked(eval_pack(
            &pack,
            b.clone(),
            &[PhysMaxHit, Ehp, ChaosLifeTaken],
        ));
        approx(r.metrics[&PhysMaxHit], 200. + 1000. / (1. - pct / 100.));
        approx(r.metrics[&Ehp], 1200.);
        approx(r.metrics[&ChaosLifeTaken], 400. - 4. * pct);
        approx(r.skill_use["chaos_hit_life_loss_per_second"], pct);
    }
    add_stat(&mut b, "ward", "base_maximum_ward", 200.);
    for (hit, loss) in [(4600., 999.), (4900., 1000.)] {
        b.scenario.incoming_chaos_hit = hit;
        let values = complete_metrics(eval_pack(&pack, b.clone(), &[ChaosMaxHit, ChaosLifeTaken]));
        approx(values[&ChaosLifeTaken], loss);
        approx(values[&ChaosMaxHit], 4900.);
    }
}

#[test]
fn mountain_teachings_check_the_whole_mitigated_hit_before_damage_taken() {
    use pobr_core::ScenarioVar::*;
    let Some(pack) = load_pack() else { return };
    let stats = [
        ("base_fire_damage_resistance_%", 50.),
        ("damage_taken_+%", 50.),
    ];
    let mut b = passive_build("resist", &stats);
    b.allocated_passives.push(51546);
    set_var(&mut b, MountainTeachings, 35.);
    for (cold, age, stacks, taken) in [
        (100., 19., 30., 180.),
        (101., 19., 30., 301.),
        (100., 20., 0., 300.),
    ] {
        set_var(&mut b, SecondsSinceMountainTeaching, age);
        b.scenario.enemy_hit_damage = Some([0., 400., cold, 0., 0.]);
        let metrics = &[PhysMaxHit, Ehp, MainHandAvgHit, DotDamageTakenMult];
        let r = checked(eval_pack(&pack, b.clone(), metrics));
        let active = stacks > 0.;
        let hit = if active { 172.5 } else { 150. };
        approx(r.metrics[&PhysMaxHit], 1000. / 1.5);
        approx(r.metrics[&Ehp], (400. + cold) * 1000. / (taken * 1.5));
        approx(r.metrics[&MainHandAvgHit], hit);
        approx(r.metrics[&DotDamageTakenMult], 150.);
        approx(r.skill_use["mountain_teachings"], stacks);
        approx(r.skill_use["teachings_per_power"], f64::from(!active));
    }
}

#[test]
fn ehp_requires_explicit_inputs_and_matches_closed_form() {
    // Absent enemy_hit_damage fails honestly for Ehp, while WorstMaxHit stays complete.
    let mut no_hit = BuildSpec {
        base_life: 1000.0,
        base_es: 200.0,
        ..Default::default()
    };
    no_hit.scenario.base_resistance_penalty = -60.0;
    let r_miss = eval_build(no_hit, &[Ehp, WorstMaxHit]);
    assert_reason(&r_miss, "missing_enemy_hit_damage");
    // Elemental pool = 1200 at -60% res -> 1200 / 1.6 = 750.0 (Chaos has 0% campaign penalty -> 1100).
    approx(r_miss.metrics[&WorstMaxHit], 750.0);

    let incoming_hit = |damage| {
        let mut b = BuildSpec {
            base_life: 1000.0,
            ..Default::default()
        };
        b.scenario.enemy_hit_damage = Some(damage);
        b
    };
    // enemy_hit_damage present but evasion > 0 with missing enemy_accuracy fails honestly.
    let mut eva_no_acc = incoming_hit([500.0, 0.0, 0.0, 0.0, 0.0]);
    eva_no_acc.base_evasion = 1000.0;
    let r_ea = eval_build(eva_no_acc, &[Ehp]);
    assert_reason(&r_ea, "missing_enemy_accuracy");

    // Closed-form EHP check:
    // Life 1000, ES 0, Armour 10000, Block 20%, Evasion 4000 vs acc 1000 -> evade = 47.5%.
    // Pure phys hit of 1000 -> armour DR = 0.5 -> taken = 500 -> raw_ehp = 2000.
    // hit_through = (1 - 0.475) * (1 - 0.20) = 0.525 * 0.80 = 0.42.
    // EHP = 2000 / 0.42 = 4761.9047619...
    let mut phys_ehp = incoming_hit([1000.0, 0.0, 0.0, 0.0, 0.0]);
    phys_ehp.base_armour = 10_000.0;
    phys_ehp.base_evasion = 4000.0;
    phys_ehp.base_block_chance = 20.0;
    phys_ehp.scenario.enemy_accuracy = Some(1000.0);
    let base = complete_metrics(eval_build(phys_ehp.clone(), &[Ehp, PhysMaxHit]));
    approx(base[&Ehp], 2000.0 / 0.42);

    // Double armour on 30% of hits means 70% x 500 + 30% x 333.33... = 450.
    add_stat(
        &mut phys_ehp,
        "defend",
        "chance_to_double_armour_effect_on_hit_%",
        30.,
    );
    assert_values(
        phys_ehp,
        [
            (Ehp, 1000. / 0.45 / 0.42, 1e-6),
            (PhysMaxHit, base[&PhysMaxHit], 1e-6),
        ],
    );

    // Mixed fire + chaos with chaos pool ES half-effectiveness:
    // Life 1000, ES 200 -> full_pool 1200, chaos_pool 1100.
    // Hit [0, 600, 0, 0, 550] at 0% res -> drain = 600/1200 + 550/1100 = 1.0 -> raw EHP = 1150.
    let mut mixed_ehp = incoming_hit([0.0, 600.0, 0.0, 0.0, 550.0]);
    mixed_ehp.base_es = 200.0;
    assert_values(mixed_ehp, [(Ehp, 1150.0, 1e-6)]);

    // Invalid negative scenario inputs fail honestly.
    let mut bad = incoming_hit([-1.0, 0.0, 0.0, 0.0, 0.0]);
    bad.scenario.enemy_accuracy = Some(-5.0);
    let rb = eval_build(bad, &[Ehp]);
    assert_reason(&rb, "invalid_enemy_accuracy");
    assert_reason(&rb, "invalid_enemy_hit_damage");
}

#[test]
fn flask_recovery_rate_is_independent_of_amount_and_resource() {
    let build = passive_build(
        "rates",
        &[
            ("flask_mana_recovery_rate_+%", 20.0),
            ("flask_recovery_speed_+%", 10.0),
            ("flask_life_to_recover_+%", 35.0),
        ],
    );
    assert_values(
        build,
        [
            (FlaskRecoveryMult, 135.0, 1e-9),
            (FlaskManaRecoveryMult, 100.0, 1e-9),
            (FlaskLifeRecoveryRateMult, 110.0, 1e-9),
            (FlaskManaRecoveryRateMult, 130.0, 1e-9),
        ],
    );
}
