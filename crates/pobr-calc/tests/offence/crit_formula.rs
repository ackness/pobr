//! The displayed steps of crit chance and crit multiplier for the cases the
//! plain base / flat / increased / more chain does not cover: an increase on
//! the enemy, a skill that cannot crit, and crits without extra damage.

use pobr_calc::calc::{CalculationSession, FormulaOp, MinimalInput, StatFormula};
use pobr_calc::{CalcConfig, Modifier};
use pobr_data::prelude::*;

fn session(cfg: CalcConfig, player: Vec<Modifier>, enemy: Vec<Modifier>) -> CalculationSession {
    let mut session = CalculationSession::new(MinimalInput {
        base_life: 100.0,
        base_mana: 0.0,
        base_fire_resistance: 0.0,
        base_cold_resistance: 0.0,
        base_lightning_resistance: 0.0,
        base_accuracy: 0.0,
        enemy_evasion: 0.0,
        base_hit_min: 100.0,
        base_hit_max: 200.0,
        base_action_rate: 1.0,
    })
    .with_config(cfg);
    session.add_modifiers(player);
    session.add_enemy_modifiers(enemy);
    session.perform_minimal().expect("perform");
    session
}

fn ops(formula: &StatFormula) -> Vec<FormulaOp> {
    formula.steps.iter().map(|step| step.op).collect()
}

/// The enemy's increase adds to the player's: 10 × (1 + (50 + 30) / 100) = 18,
/// shown as the player's step (15) and the enemy's on top of it.
#[test]
fn enemy_increase_to_crit_chance_is_its_own_step() {
    let session = session(
        CalcConfig::spell().with_mode_effective(true),
        vec![
            Modifier::number("CriticalStrikeChance", ModType::Base, 10.0),
            Modifier::number("CriticalStrikeChance", ModType::Inc, 50.0),
        ],
        vec![Modifier::number("SelfCritChance", ModType::Inc, 30.0)],
    );
    let formula = session.stat_formula("CritChance").expect("formula");
    assert_eq!(
        ops(&formula),
        [
            FormulaOp::Flat,
            FormulaOp::Increased,
            FormulaOp::EnemyIncreaseAdded
        ]
    );
    let results: Vec<f64> = formula.steps.iter().map(|step| step.result).collect();
    assert!((results[1] - 15.0).abs() < 1e-9 && (results[2] - 18.0).abs() < 1e-9);
    assert!((session.output().crit_chance * 100.0 - 18.0).abs() < 1e-9);
    assert_eq!(formula.value, session.output().crit_chance * 100.0);
}

#[test]
fn critical_weakness_final_points_do_not_move_other_enemy_bonuses_or_bypass_caps() {
    let mut cfg = CalcConfig::spell().with_mode_effective(true);
    std::sync::Arc::make_mut(&mut cfg.constants).poe_1_0_enemy_rules = true;
    for (cap, prohibited, expected) in [
        (100.0, false, 74.0),
        (70.0, false, 70.0),
        (100.0, true, 0.0),
    ] {
        let mut player = vec![
            Modifier::number("CriticalStrikeChance", ModType::Base, 10.0),
            Modifier::number("CriticalStrikeChance", ModType::Inc, 200.0),
            Modifier::number("CriticalStrikeChance", ModType::More, 100.0),
            Modifier::number("CritChanceCap", ModType::Override, cap),
        ];
        if prohibited {
            player.push(Modifier::flag("NeverCrit"));
        }
        let s = session(
            cfg.clone(),
            player,
            vec![
                Modifier::number("SelfCritChance", ModType::Base, 2.0),
                Modifier::number("CriticalWeaknessFinalChance", ModType::Base, 2.0),
            ],
        );
        let f = s.stat_formula("CritChance").unwrap();
        assert!((s.output().crit_chance * 100.0 - expected).abs() < 1e-8);
        assert!((f.value - expected).abs() < 1e-8);
        if !prohibited {
            let enemy_steps: Vec<_> = f
                .steps
                .iter()
                .filter(|s| s.op == FormulaOp::EnemyFlat)
                .map(|s| s.result)
                .collect();
            assert_eq!(enemy_steps, [12.0, 74.0]);
        }
    }
}

/// `NeverCrit` zeroes the chance and the multiplier whatever the lines say.
#[test]
fn a_skill_that_cannot_crit_says_so() {
    let session = session(
        CalcConfig::spell(),
        vec![
            Modifier::number("CriticalStrikeChance", ModType::Base, 10.0),
            Modifier::number("CriticalStrikeMultiplier", ModType::Base, 50.0),
            Modifier::flag("NeverCrit"),
        ],
        vec![],
    );
    for (stat, shown) in [
        ("CritChance", session.output().crit_chance),
        ("CritMultiplier", session.output().crit_multiplier),
    ] {
        let formula = session.stat_formula(stat).expect("formula");
        assert_eq!(ops(&formula), [FormulaOp::NeverCrit], "{stat}");
        assert_eq!((formula.value, shown), (0.0, 0.0), "{stat}");
    }
}

/// `NoCritMultiplier` leaves the chance alone and pins the multiplier at 1.
#[test]
fn crits_without_extra_damage_say_so() {
    let session = session(
        CalcConfig::spell(),
        vec![
            Modifier::number("CriticalStrikeChance", ModType::Base, 10.0),
            Modifier::number("CriticalStrikeMultiplier", ModType::Base, 50.0),
            Modifier::flag("NoCritMultiplier"),
        ],
        vec![],
    );
    let formula = session.stat_formula("CritMultiplier").expect("formula");
    assert_eq!(ops(&formula), [FormulaOp::NoCritBonus]);
    assert_eq!(
        (formula.value, session.output().crit_multiplier),
        (1.0, 1.0)
    );
    let chance = session.stat_formula("CritChance").expect("chance formula");
    assert_eq!(chance.value, 10.0);
}

/// "Chance to Hit with Attacks can exceed 100%" and "Gain additional Critical
/// Hit Chance equal to 25% of excess chance to Hit with Attacks": 3000
/// accuracy against 968 evasion is 3750 / 3290.4 = 114% to hit, so 14 in
/// excess and 3.5% more chance to crit on a base of 5%.
#[test]
fn excess_chance_to_hit_becomes_critical_hit_chance() {
    use pobr_calc::ModTag;

    let crit_chance = |cfg: CalcConfig, can_exceed: bool| {
        let mut mods = vec![
            Modifier::number("Accuracy", ModType::Base, 3000.0),
            Modifier::number("CriticalStrikeChance", ModType::Base, 5.0),
            Modifier::number("CriticalStrikeChance", ModType::Base, 0.25)
                .with_tag(ModTag::multiplier("ExcessHitChance", 1.0, None)),
        ];
        if can_exceed {
            mods.push(Modifier::flag("Condition:HitChanceCanExceed100"));
        }
        let mut session = CalculationSession::new(MinimalInput {
            base_life: 100.0,
            base_mana: 0.0,
            base_fire_resistance: 0.0,
            base_cold_resistance: 0.0,
            base_lightning_resistance: 0.0,
            base_accuracy: 0.0,
            enemy_evasion: 968.0,
            base_hit_min: 100.0,
            base_hit_max: 200.0,
            base_action_rate: 1.0,
        })
        .with_config(cfg);
        session.add_modifiers(mods);
        session.perform_minimal().expect("perform").crit_chance
    };
    let close = |actual: f64, expected: f64| {
        assert!((actual - expected).abs() < 1e-9, "{actual} != {expected}");
    };
    close(crit_chance(CalcConfig::attack(), true), 0.085);
    // The chance to hit of a character without it stops at 100%.
    close(crit_chance(CalcConfig::attack(), false), 0.05);
    // A spell makes no accuracy check: it has no chance to hit to exceed.
    close(crit_chance(CalcConfig::spell(), true), 0.05);
}

#[test]
fn inevitable_critical_hits_uses_50_percent_missed_crit_penalty_in_1_0() {
    use pobr_data::catalog::RuntimeConstants;
    use pobr_data::prelude::ModFlags;

    let mut legacy = RuntimeConstants::default();
    legacy.poe_1_0_enemy_rules = false;
    let mut one_zero = RuntimeConstants::default();
    one_zero.poe_1_0_enemy_rules = true;

    let run = |constants: &RuntimeConstants,
               cfg: CalcConfig,
               crit_pct: f64,
               bifurcate: bool,
               attack_only: bool| {
        let mut mods = vec![
            Modifier::number("CriticalStrikeChance", ModType::Base, crit_pct),
            Modifier::flag("CannotBeEvaded"),
        ];
        let flag = Modifier::flag("InevitableCriticalHits");
        mods.push(if attack_only {
            flag.with_flags(ModFlags::ATTACK)
        } else {
            flag
        });
        if bifurcate {
            mods.push(Modifier::flag("BifurcateCrit"));
        }
        let mut session = CalculationSession::new(MinimalInput {
            base_life: 100.0,
            base_hit_min: 100.0,
            base_hit_max: 100.0,
            base_action_rate: 1.0,
            ..Default::default()
        })
        .with_config(
            cfg.with_mode_effective(true)
                .with_constants(constants.clone()),
        );
        session.add_modifiers(mods);
        session.perform_minimal().expect("perform")
    };

    let close = |actual: f64, expected: f64| {
        assert!((actual - expected).abs() < 1e-9, "{actual} != {expected}");
    };

    // 10% crit: pre-1.0 loses 30%/miss -> -80% more crit bonus; 1.0 loses 50%/miss -> -86%.
    // With +100% CritMultiplier, expected crit multiplier is 1 + 1 * (1 + bonus / 100).
    let out_legacy_10 = run(&legacy, CalcConfig::attack(), 10.0, false, false);
    let out_1_0_10 = run(&one_zero, CalcConfig::attack(), 10.0, false, false);
    close(out_legacy_10.crit_chance, 1.0);
    close(out_legacy_10.crit_multiplier, 1.20);
    close(out_1_0_10.crit_chance, 1.0);
    close(out_1_0_10.crit_multiplier, 1.14);

    // 50% crit: pre-1.0 -> -27% (mult 1.73); 1.0 -> 0.5 + 0.5 * 0.5 * 0.5 = 0.625 -> -38% (mult 1.62).
    close(
        run(&legacy, CalcConfig::attack(), 50.0, false, false).crit_multiplier,
        1.73,
    );
    close(
        run(&one_zero, CalcConfig::attack(), 50.0, false, false).crit_multiplier,
        1.62,
    );

    // 100% crit: 0 misses -> no penalty in either ruleset.
    close(
        run(&one_zero, CalcConfig::attack(), 100.0, false, false).crit_multiplier,
        2.0,
    );

    // Bifurcate Crit scales the 1.0 geometric series by 2 * pre_bifurcate_pct / crit_pct.
    // Pre-bifurcate 50% -> effective non-bifurcated crit 75% (c = 0.75, nc = 0.25):
    // 1.0 base series = 0.75 + 0.5 * 0.25 * 0.75 = 0.84375; * (2 * 50 / 75) = 1.125 -> +13% crit bonus.
    close(
        run(&one_zero, CalcConfig::attack(), 50.0, true, false).crit_multiplier,
        2.13,
    );

    // Attack-scoped InevitableCriticalHits applies to attacks and not spells.
    let atk = run(&one_zero, CalcConfig::attack(), 50.0, false, true);
    let spl = run(&one_zero, CalcConfig::spell(), 50.0, false, true);
    close(atk.crit_chance, 1.0);
    close(atk.crit_multiplier, 1.62);
    close(spl.crit_chance, 0.5);
    close(spl.crit_multiplier, 2.0);
}
