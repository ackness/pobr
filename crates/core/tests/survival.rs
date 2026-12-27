//! Focused survival tests: PoE2 evasion vs explicit/pack accuracy, physical overwhelm floor,
//! block chance & PoE2 50% inherent cap, life/mana regen, explicit-scenario EHP, and honesty
//! about absent inputs.

pub mod common;
use common::{
    approx_eps as approx, assert_complete, assert_reason, assert_values, eval_build, eval_pack,
    load_pack, passive_pkt,
};

use pobr_core::{BuildSpec, ConditionKey, MetricId::*, ScenarioInput};

#[test]
fn evasion_absent_accuracy_is_honest_and_exact_with_explicit_accuracy() {
    // Missing enemy_accuracy with evasion > 0 must NOT guess; EvadeChance fails honestly.
    let no_acc = BuildSpec {
        base_evasion: 5000.0,
        ..Default::default()
    };
    let rep = eval_build(no_acc.clone(), &[EvadeChance]);
    assert_reason(&rep, "missing_enemy_accuracy");

    // Unrelated metric on the same build stays complete.
    let rep_life = eval_build(no_acc, &[MaxLife]);
    assert!(rep_life.complete);

    // Zero evasion requires no accuracy. A player with evasion has a 95% cap.
    for (evasion, accuracy, expected) in [
        (0., None, 0.),
        (5000., Some(2821.), 95. * 5000. / (5000. + 4. * 2821.)),
        (5000., Some(0.), 95.),
    ] {
        let mut b = BuildSpec {
            base_evasion: evasion,
            ..Default::default()
        };
        b.scenario.enemy_accuracy = accuracy;
        assert_values(b, [(EvadeChance, expected, 1e-9)]);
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
    let expected_pack = 95.0 * 5000.0 / (5000.0 + 4.0 * f64::from(m90.accuracy));

    let pack_build = BuildSpec {
        base_evasion: 5000.0,
        scenario: ScenarioInput {
            enemy_level: Some(90),
            ..Default::default()
        },
        ..Default::default()
    };
    let rp = eval_pack(&pack, pack_build.clone(), &[EvadeChance]);
    assert!(rp.complete);
    approx(rp.metrics[&EvadeChance], expected_pack, 1e-6);

    // Explicit enemy_accuracy wins over enemy_level pack lookup.
    let mut override_build = pack_build;
    override_build.scenario.enemy_accuracy = Some(1000.);
    let ro = eval_pack(&pack, override_build, &[EvadeChance]);
    assert!(ro.complete);
    approx(
        ro.metrics[&EvadeChance],
        95.0 * 5000.0 / (5000.0 + 4.0 * 1000.0),
        1e-6,
    );
}

#[test]
fn physical_overwhelm_floors_effective_pdr_at_zero() {
    let eval_phys = |armour: f64, overwhelm: f64| -> f64 {
        let build = BuildSpec {
            base_life: 1000.0,
            base_armour: armour,
            scenario: ScenarioInput {
                enemy_phys_overwhelm: overwhelm,
                ..Default::default()
            },
            ..Default::default()
        };
        let r = eval_build(build, &[PhysMaxHit]);
        assert!(r.complete);
        r.metrics[&PhysMaxHit]
    };

    // Counterexample 1: no armour + 15% overwhelm must stay 1000 (not 1000/1.15 = 869.56).
    approx(eval_phys(0.0, 15.0), 1000.0, 1e-9);
    // Counterexample 2: low armour (1000) + 50% overwhelm hits 0% floor (not 716).
    approx(eval_phys(1000.0, 50.0), 1000.0, 1e-9);
    // Counterexample 3: 90% DR cap + 95% overwhelm hits 0% floor.
    approx(eval_phys(1e9, 95.0), 1000.0, 1e-9);
    // Cap regime: 90% DR cap + 15% overwhelm -> 75% DR -> 4000.
    approx(eval_phys(1e9, 15.0), 4000.0, 1e-6);
    // Interior regime: 10000 armour + 15% overwhelm -> self-consistent H = 1372.632346...
    let h = eval_phys(10_000.0, 15.0);
    let armour_dr = 10_000.0 / (10_000.0 + 10.0 * h);
    let taken = 1.0 - (armour_dr.min(0.90) - 0.15).max(0.0);
    approx(h * taken, 1000.0, 1e-6);
}

#[test]
fn block_chance_respects_base_poe2_50_cap_and_surrounded_binding() {
    // Base 25% + 5% additional = 30%, * (1 + 20% inc) = 36%.
    let base_build = BuildSpec {
        base_block_chance: 25.0,
        packets: vec![passive_pkt(
            "blk",
            &[
                ("additional_block_%", 5.0),
                ("block_chance_+%", 20.0),
                ("block_chance_+%_while_surrounded", 50.0),
            ],
        )],
        ..Default::default()
    };
    assert_values(base_build.clone(), [(BlockChance, 36.0, 1e-9)]);

    // Activating WhileSurrounded adds +50% inc -> 30 * 1.7 = 51%, capped at PoE2 inherent 50%.
    let mut surr = base_build;
    surr.scenario
        .conditions
        .insert(ConditionKey::WhileSurrounded);
    assert_values(surr, [(BlockChance, 50.0, 1e-9)]);
}

#[test]
fn life_and_mana_regen_scaling() {
    // Life: (600/min = 10/s flat + 1000 * 120%/min = 20/s) * (1 + 50% inc) = 45/s.
    // Mana: inherent 4%/s * 1000 = 40/s * (1 + 25% inc) = 50/s.
    let build = BuildSpec {
        base_life: 1000.0,
        base_mana: 1000.0,
        packets: vec![passive_pkt(
            "regen",
            &[
                ("base_life_regeneration_rate_per_minute", 600.0),
                ("life_regeneration_rate_per_minute_%", 120.0),
                ("life_regeneration_rate_+%", 50.0),
                ("mana_regeneration_rate_+%", 25.0),
            ],
        )],
        ..Default::default()
    };
    assert_values(build, [(LifeRegen, 45.0, 1e-6), (ManaRegen, 50.0, 1e-6)]);
}

#[test]
fn recovery_needs_a_life_state_and_separates_rate_from_instant_events() {
    use pobr_core::ScenarioVar::*;
    let mut b = BuildSpec {
        packets: vec![passive_pkt(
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
        )],
        ..Default::default()
    };
    let run = |b: &BuildSpec| {
        eval_build(
            b.clone(),
            &[LifeRegen, LifeBeforeHit, PhysMaxHit, LifeOnReachingLowLife],
        )
    };
    assert_eq!(run(&b).coverage_gate.unsupported.len(), 2);
    for (pct, age, regen, life, recovered) in [
        (0., 30., 10., 1000., 1000.),
        (24., 29.9, 11.2, 820., 0.),
        (25., 0., 11.5, 812.5, 0.),
    ] {
        b.scenario
            .vars
            .extend([(MissingLifePct, pct), (SecondsSinceLowLifeRecovery, age)]);
        let r = run(&b);
        assert!(r.complete);
        for (m, v) in [
            (LifeRegen, regen),
            (LifeBeforeHit, life),
            (PhysMaxHit, life),
            (LifeOnReachingLowLife, recovered),
        ] {
            approx(r.metrics[&m], v, 1e-6);
        }
    }
}

#[test]
fn timed_defences_use_hit_and_dot_phases_and_separate_recharge_from_delay() {
    use pobr_core::ScenarioVar::*;
    let mut b = BuildSpec {
        packets: vec![passive_pkt(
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
        )],
        ..Default::default()
    };
    b.scenario
        .vars
        .extend([(MissingEnergyShieldPct, 14.), (NearbyEnemies, 5.)]);
    b.scenario.conditions.insert(ConditionKey::CharmActive);
    for (time, hit, dot) in [
        (None, 90., 90.),
        (Some(0.), 60., 90.),
        (Some(10.), 90., 60.),
        (Some(15.), 75., 75.),
        (Some(20.), 60., 90.),
    ] {
        if let Some(t) = time {
            b.scenario.vars.insert(SecondsSinceRunicInflux, t);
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
        let r = eval_build(b.clone(), &expected.map(|(k, _)| k));
        assert_complete(&r);
        for (m, v) in expected {
            approx(r.metrics[&m], v, 1e-6);
        }
    }
}

#[test]
fn delayed_loss_protects_life_for_one_hit_but_does_not_remove_the_debt() {
    use pobr_core::ScenarioVar::Rage;
    let Some(pack) = load_pack() else { return };
    let mut b = BuildSpec {
        allocated_passives: vec![56162, 60964],
        base_es: 200.,
        packets: vec![passive_pkt("cap", &[("maximum_rage", 100.)])],
        ..Default::default()
    };
    b.scenario.incoming_chaos_hit = 500.;
    b.scenario.enemy_hit_damage = Some([500., 0., 0., 0., 0.]);
    for (rage, pct) in [(0., 25.), (30., 40.), (110., 75.)] {
        b.scenario.vars.insert(Rage, rage);
        let r = eval_pack(&pack, b.clone(), &[PhysMaxHit, Ehp, ChaosLifeTaken]);
        assert_complete(&r);
        approx(
            r.metrics[&PhysMaxHit],
            200. + 1000. / (1. - pct / 100.),
            1e-6,
        );
        approx(r.metrics[&Ehp], 1200., 1e-6);
        approx(r.metrics[&ChaosLifeTaken], 400. - 4. * pct, 1e-6);
        approx(r.skill_use["chaos_hit_life_loss_per_second"], pct, 1e-6);
    }
    b.packets
        .push(passive_pkt("ward", &[("base_maximum_ward", 200.)]));
    for (hit, loss) in [(4600., 999.), (4900., 1000.)] {
        b.scenario.incoming_chaos_hit = hit;
        let r = eval_pack(&pack, b.clone(), &[ChaosMaxHit, ChaosLifeTaken]);
        assert_complete(&r);
        approx(r.metrics[&ChaosLifeTaken], loss, 1e-6);
        approx(r.metrics[&ChaosMaxHit], 4900., 1e-6);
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
    let mut b = BuildSpec {
        allocated_passives: vec![51546],
        packets: vec![passive_pkt("resist", &stats)],
        ..Default::default()
    };
    b.scenario.vars.insert(MountainTeachings, 35.);
    for (cold, age, stacks, taken) in [
        (100., 19., 30., 180.),
        (101., 19., 30., 301.),
        (100., 20., 0., 300.),
    ] {
        b.scenario.vars.insert(SecondsSinceMountainTeaching, age);
        b.scenario.enemy_hit_damage = Some([0., 400., cold, 0., 0.]);
        let metrics = &[PhysMaxHit, Ehp, MainHandAvgHit, DotDamageTakenMult];
        let r = eval_pack(&pack, b.clone(), metrics);
        assert_complete(&r);
        let active = stacks > 0.;
        let hit = if active { 172.5 } else { 150. };
        approx(r.metrics[&PhysMaxHit], 1000. / 1.5, 1e-6);
        approx(r.metrics[&Ehp], (400. + cold) * 1000. / (taken * 1.5), 1e-6);
        approx(r.metrics[&MainHandAvgHit], hit, 1e-6);
        approx(r.metrics[&DotDamageTakenMult], 150., 1e-6);
        approx(r.skill_use["mountain_teachings"], stacks, 1e-6);
        approx(r.skill_use["teachings_per_power"], f64::from(!active), 1e-6);
    }
}

#[test]
fn ehp_requires_explicit_inputs_and_matches_closed_form() {
    // Absent enemy_hit_damage fails honestly for Ehp, while WorstMaxHit stays complete.
    let no_hit = BuildSpec {
        base_life: 1000.0,
        base_es: 200.0,
        scenario: ScenarioInput {
            base_resistance_penalty: -60.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let r_miss = eval_build(no_hit.clone(), &[Ehp, WorstMaxHit]);
    assert_reason(&r_miss, "missing_enemy_hit_damage");
    // Elemental pool = 1200 at -60% res -> 1200 / 1.6 = 750.0 (Chaos has 0% campaign penalty -> 1100).
    approx(r_miss.metrics[&WorstMaxHit], 750.0, 1e-6);

    // enemy_hit_damage present but evasion > 0 with missing enemy_accuracy fails honestly.
    let eva_no_acc = BuildSpec {
        base_life: 1000.0,
        base_evasion: 1000.0,
        scenario: ScenarioInput {
            enemy_hit_damage: Some([500.0, 0.0, 0.0, 0.0, 0.0]),
            ..Default::default()
        },
        ..Default::default()
    };
    let r_ea = eval_build(eva_no_acc, &[Ehp]);
    assert_reason(&r_ea, "missing_enemy_accuracy");

    // Closed-form EHP check:
    // Life 1000, ES 0, Armour 10000, Block 20%, Evasion 4000 vs acc 1000 -> evade = 47.5%.
    // Pure phys hit of 1000 -> armour DR = 0.5 -> taken = 500 -> raw_ehp = 2000.
    // hit_through = (1 - 0.475) * (1 - 0.20) = 0.525 * 0.80 = 0.42.
    // EHP = 2000 / 0.42 = 4761.9047619...
    let phys_ehp = BuildSpec {
        base_life: 1000.0,
        base_armour: 10_000.0,
        base_evasion: 4000.0,
        base_block_chance: 20.0,
        scenario: ScenarioInput {
            enemy_accuracy: Some(1000.0),
            enemy_hit_damage: Some([1000.0, 0.0, 0.0, 0.0, 0.0]),
            ..Default::default()
        },
        ..Default::default()
    };
    let rp = eval_build(phys_ehp.clone(), &[Ehp, PhysMaxHit]);
    assert!(rp.complete);
    approx(rp.metrics[&Ehp], 2000.0 / 0.42, 1e-6);

    // Double armour on 30% of hits means 70% x 500 + 30% x 333.33... = 450.
    let mut rolled = phys_ehp;
    rolled.packets.push(passive_pkt(
        "defend",
        &[("chance_to_double_armour_effect_on_hit_%", 30.)],
    ));
    assert_values(
        rolled,
        [
            (Ehp, 1000. / 0.45 / 0.42, 1e-6),
            (PhysMaxHit, rp.metrics[&PhysMaxHit], 1e-6),
        ],
    );

    // Mixed fire + chaos with chaos pool ES half-effectiveness:
    // Life 1000, ES 200 -> full_pool 1200, chaos_pool 1100.
    // Hit [0, 600, 0, 0, 550] at 0% res -> drain = 600/1200 + 550/1100 = 1.0 -> raw EHP = 1150.
    let mixed_ehp = BuildSpec {
        base_life: 1000.0,
        base_es: 200.0,
        scenario: ScenarioInput {
            enemy_hit_damage: Some([0.0, 600.0, 0.0, 0.0, 550.0]),
            ..Default::default()
        },
        ..Default::default()
    };
    assert_values(mixed_ehp, [(Ehp, 1150.0, 1e-6)]);

    // Invalid negative scenario inputs fail honestly.
    let bad = BuildSpec {
        scenario: ScenarioInput {
            enemy_accuracy: Some(-5.0),
            enemy_hit_damage: Some([-1.0, 0.0, 0.0, 0.0, 0.0]),
            ..Default::default()
        },
        ..Default::default()
    };
    let rb = eval_build(bad, &[Ehp]);
    assert_reason(&rb, "invalid_enemy_accuracy");
    assert_reason(&rb, "invalid_enemy_hit_damage");
}

#[test]
fn flask_recovery_rate_is_independent_of_amount_and_resource() {
    let r = eval_build(
        BuildSpec {
            packets: vec![passive_pkt(
                "rates",
                &[
                    ("flask_mana_recovery_rate_+%", 20.0),
                    ("flask_recovery_speed_+%", 10.0),
                    ("flask_life_to_recover_+%", 35.0),
                ],
            )],
            ..Default::default()
        },
        &[
            FlaskRecoveryMult,
            FlaskManaRecoveryMult,
            FlaskLifeRecoveryRateMult,
            FlaskManaRecoveryRateMult,
        ],
    );
    assert!(r.complete);
    approx(r.metrics[&FlaskRecoveryMult], 135.0, 1e-9);
    approx(r.metrics[&FlaskManaRecoveryMult], 100.0, 1e-9);
    approx(r.metrics[&FlaskLifeRecoveryRateMult], 110.0, 1e-9);
    approx(r.metrics[&FlaskManaRecoveryRateMult], 130.0, 1e-9);
}
