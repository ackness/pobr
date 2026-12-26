//! Focused survival tests: PoE2 evasion vs explicit/pack accuracy, physical overwhelm floor,
//! block chance & PoE2 50% inherent cap, life/mana regen, explicit-scenario EHP, and honesty
//! about absent inputs.

mod common;
use common::{eval_pack, load_pack, passive_pkt};

use pobr_core::{BuildSpec, ConditionKey, MetricId, ScenarioInput, Session};

fn approx(actual: f64, expected: f64, eps: f64) {
    assert!(
        (actual - expected).abs() <= eps,
        "expected {expected} ± {eps}, got {actual}"
    );
}

#[test]
fn evasion_absent_accuracy_is_honest_and_exact_with_explicit_accuracy() {
    // Missing enemy_accuracy with evasion > 0 must NOT guess; EvadeChance fails honestly.
    let no_acc = BuildSpec {
        base_evasion: 5000.0,
        ..Default::default()
    };
    let rep = Session::open(no_acc.clone())
        .unwrap()
        .eval(&[MetricId::EvadeChance]);
    assert!(!rep.complete);
    assert!(
        rep.coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "missing_enemy_accuracy")
    );

    // Unrelated metric on the same build stays complete.
    let rep_life = Session::open(no_acc).unwrap().eval(&[MetricId::MaxLife]);
    assert!(rep_life.complete);

    // Zero evasion with no accuracy is honestly 0% evade (always hit).
    let zero_eva = BuildSpec {
        base_evasion: 0.0,
        ..Default::default()
    };
    let rep_zero = Session::open(zero_eva)
        .unwrap()
        .eval(&[MetricId::EvadeChance]);
    assert!(rep_zero.complete);
    approx(rep_zero.metrics[&MetricId::EvadeChance], 0.0, 1e-9);

    // Exact PoE2 formula: 95 * eva / (eva + 4 * acc).
    // Counterexample to old guessed curve (which produced ~88.7% at lvl 90, eva=5000).
    let with_acc = BuildSpec {
        base_evasion: 5000.0,
        scenario: ScenarioInput {
            enemy_accuracy: Some(2821.0),
            ..Default::default()
        },
        ..Default::default()
    };
    let rep_acc = Session::open(with_acc)
        .unwrap()
        .eval(&[MetricId::EvadeChance]);
    assert!(rep_acc.complete);
    approx(
        rep_acc.metrics[&MetricId::EvadeChance],
        95.0 * 5000.0 / (5000.0 + 4.0 * 2821.0),
        1e-9,
    );

    // Zero enemy accuracy caps evade at 95% (5% min monster hit chance).
    let cap_acc = BuildSpec {
        base_evasion: 5000.0,
        scenario: ScenarioInput {
            enemy_accuracy: Some(0.0),
            ..Default::default()
        },
        ..Default::default()
    };
    let rep_cap = Session::open(cap_acc)
        .unwrap()
        .eval(&[MetricId::EvadeChance]);
    assert!(rep_cap.complete);
    approx(rep_cap.metrics[&MetricId::EvadeChance], 95.0, 1e-9);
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
    let rp = eval_pack(&pack, pack_build, &[MetricId::EvadeChance]);
    assert!(rp.complete);
    approx(rp.metrics[&MetricId::EvadeChance], expected_pack, 1e-6);

    // Explicit enemy_accuracy wins over enemy_level pack lookup.
    let override_build = BuildSpec {
        base_evasion: 5000.0,
        scenario: ScenarioInput {
            enemy_level: Some(90),
            enemy_accuracy: Some(1000.0),
            ..Default::default()
        },
        ..Default::default()
    };
    let ro = eval_pack(&pack, override_build, &[MetricId::EvadeChance]);
    assert!(ro.complete);
    approx(
        ro.metrics[&MetricId::EvadeChance],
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
        let r = Session::open(build).unwrap().eval(&[MetricId::PhysMaxHit]);
        assert!(r.complete);
        r.metrics[&MetricId::PhysMaxHit]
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
    let r = Session::open(base_build.clone())
        .unwrap()
        .eval(&[MetricId::BlockChance]);
    assert!(r.complete);
    approx(r.metrics[&MetricId::BlockChance], 36.0, 1e-9);

    // Activating WhileSurrounded adds +50% inc -> 30 * 1.7 = 51%, capped at PoE2 inherent 50%.
    let mut surr = base_build;
    surr.scenario
        .conditions
        .insert(ConditionKey::WhileSurrounded);
    let rs = Session::open(surr).unwrap().eval(&[MetricId::BlockChance]);
    assert!(rs.complete);
    approx(rs.metrics[&MetricId::BlockChance], 50.0, 1e-9);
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
    let r = Session::open(build)
        .unwrap()
        .eval(&[MetricId::LifeRegen, MetricId::ManaRegen]);
    assert!(r.complete);
    approx(r.metrics[&MetricId::LifeRegen], 45.0, 1e-6);
    approx(r.metrics[&MetricId::ManaRegen], 50.0, 1e-6);
}

#[test]
fn recovery_needs_a_life_state_and_separates_rate_from_instant_events() {
    use MetricId::*;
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
        Session::open(b.clone()).unwrap().eval(&[
            LifeRegen,
            LifeBeforeHit,
            PhysMaxHit,
            LifeOnReachingLowLife,
        ])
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
    use MetricId::*;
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
        let r = Session::open(b.clone())
            .unwrap()
            .eval(&expected.map(|(k, _)| k));
        assert!(r.complete, "{:?}", r.coverage_gate.unsupported);
        for (m, v) in expected {
            approx(r.metrics[&m], v, 1e-6);
        }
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
    let r_miss = Session::open(no_hit.clone())
        .unwrap()
        .eval(&[MetricId::Ehp, MetricId::WorstMaxHit]);
    assert!(!r_miss.complete);
    assert!(
        r_miss
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "missing_enemy_hit_damage")
    );
    // Elemental pool = 1200 at -60% res -> 1200 / 1.6 = 750.0 (Chaos has 0% campaign penalty -> 1100).
    approx(r_miss.metrics[&MetricId::WorstMaxHit], 750.0, 1e-6);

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
    let r_ea = Session::open(eva_no_acc).unwrap().eval(&[MetricId::Ehp]);
    assert!(!r_ea.complete);
    assert!(
        r_ea.coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "missing_enemy_accuracy")
    );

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
    let rp = Session::open(phys_ehp).unwrap().eval(&[MetricId::Ehp]);
    assert!(rp.complete);
    approx(rp.metrics[&MetricId::Ehp], 2000.0 / 0.42, 1e-6);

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
    let rm = Session::open(mixed_ehp).unwrap().eval(&[MetricId::Ehp]);
    assert!(rm.complete);
    approx(rm.metrics[&MetricId::Ehp], 1150.0, 1e-6);

    // Invalid negative scenario inputs fail honestly.
    let bad = BuildSpec {
        scenario: ScenarioInput {
            enemy_accuracy: Some(-5.0),
            enemy_hit_damage: Some([-1.0, 0.0, 0.0, 0.0, 0.0]),
            ..Default::default()
        },
        ..Default::default()
    };
    let rb = Session::open(bad).unwrap().eval(&[MetricId::Ehp]);
    assert!(!rb.complete);
    assert!(
        rb.coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "invalid_enemy_accuracy")
    );
    assert!(
        rb.coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "invalid_enemy_hit_damage")
    );
}

#[test]
fn flask_recovery_rate_is_independent_of_amount_and_resource() {
    use MetricId::{
        FlaskLifeRecoveryRateMult, FlaskManaRecoveryMult, FlaskManaRecoveryRateMult,
        FlaskRecoveryMult,
    };
    let r = Session::open(BuildSpec {
        packets: vec![passive_pkt(
            "rates",
            &[
                ("flask_mana_recovery_rate_+%", 20.0),
                ("flask_recovery_speed_+%", 10.0),
                ("flask_life_to_recover_+%", 35.0),
            ],
        )],
        ..Default::default()
    })
    .unwrap()
    .eval(&[
        FlaskRecoveryMult,
        FlaskManaRecoveryMult,
        FlaskLifeRecoveryRateMult,
        FlaskManaRecoveryRateMult,
    ]);
    assert!(r.complete);
    approx(r.metrics[&FlaskRecoveryMult], 135.0, 1e-9);
    approx(r.metrics[&FlaskManaRecoveryMult], 100.0, 1e-9);
    approx(r.metrics[&FlaskLifeRecoveryRateMult], 110.0, 1e-9);
    approx(r.metrics[&FlaskManaRecoveryRateMult], 130.0, 1e-9);
}
