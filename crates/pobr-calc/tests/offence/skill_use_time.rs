use pobr_calc::calc::skill_use_time::calc_skill_use_time;
use pobr_calc::{CalcConfig, ModDb, Modifier};
use pobr_data::prelude::*;

#[test]
fn skill_speed_bucket_is_additive() {
    let mut db = ModDb::new();
    db.add_mod(Modifier::number("AttackSpeed", ModType::Inc, 20.0));
    db.add_mod(Modifier::number("SkillSpeed", ModType::Inc, 10.0));

    // base use time 1.0s; +30% skill speed → use time 1/1.3 ≈ 0.769s, rate ≈ 1.3/s.
    let result = calc_skill_use_time(&db, &CalcConfig::attack(), 1.0, 0.0, false);

    assert_eq!(result.total_skill_speed, 30.0);
    assert!((result.tooltip_rate - 1.3).abs() < 1e-6);
}

#[test]
fn action_speed_is_an_independent_multiplier() {
    let mut db = ModDb::new();
    db.add_mod(Modifier::number("ActionSpeed", ModType::Inc, 50.0));

    // base rate 2/s (use time 0.5s), action speed *1.5 → 3/s.
    let result = calc_skill_use_time(&db, &CalcConfig::attack(), 0.5, 0.0, false);

    assert_eq!(result.total_action_speed, 50.0);
    assert!((result.effective_rate - 3.0).abs() < 1e-6);
}

#[test]
fn non_channelling_is_capped_at_server_frame_rate() {
    let mut db = ModDb::new();
    db.add_mod(Modifier::number("AttackSpeed", ModType::Inc, 900.0));

    // base 5/s * (1 + 9) = 50/s, capped to ~30.3/s for non-channelling.
    let result = calc_skill_use_time(&db, &CalcConfig::attack(), 0.2, 0.0, false);

    assert!(result.capped_by_server_tick);
    let server_rate = 1.0 / SERVER_TICK_SECONDS;
    assert!((result.effective_rate - server_rate).abs() < 1e-6);
}

#[test]
fn channelling_skills_bypass_the_server_frame_cap() {
    let mut db = ModDb::new();
    db.add_mod(Modifier::number("AttackSpeed", ModType::Inc, 900.0));

    let result = calc_skill_use_time(&db, &CalcConfig::attack(), 0.2, 0.0, true);

    assert!(!result.capped_by_server_tick);
    assert!(result.effective_rate > 1.0 / SERVER_TICK_SECONDS);
}

#[test]
fn one_zero_added_and_minimum_attack_time_apply_to_attacks() {
    use pobr_calc::calc::offence::calculate_minimal_traced;
    use pobr_calc::calc::{Actor, ActorBaseStats, Env, FormulaOp, MinimalInput, perform};
    use pobr_data::catalog::RuntimeConstants;

    let mut one_zero = RuntimeConstants::default();
    one_zero.poe_1_0_enemy_rules = true;
    let mut legacy = RuntimeConstants::default();
    legacy.poe_1_0_enemy_rules = false;

    // 1) Own-base-time / NonWeaponAttack skills also include Added Attack Time in 1.0.
    let mut non_weapon_db = ModDb::new();
    non_weapon_db.add_list([
        Modifier::number("AttackSpeed", ModType::Base, 0.4),
        Modifier::number("AttackSpeed", ModType::Inc, 100.0),
    ]);
    let non_weapon_cfg = CalcConfig::attack()
        .with_skill_types(SkillTypes::NON_WEAPON_ATTACK)
        .with_constants(one_zero.clone());
    // Weapon/own base time 1.0 + 0.4 added = 1.4s -> with 100% inc -> 0.7s -> ~1.42857/s.
    let non_weapon_res = calc_skill_use_time(&non_weapon_db, &non_weapon_cfg, 1.0, 0.0, false);
    assert!((non_weapon_res.tooltip_use_time - 0.7).abs() < 1e-6);
    assert!((non_weapon_res.effective_rate - 1.0 / 0.7).abs() < 1e-6);

    // 2) MinimumAttackTime floors use time after Action Speed in 1.0 only, never speeds up
    // slower attacks, and still lets a longer cooldown limit sustained attack rate.
    let mut min_db = ModDb::new();
    min_db.add_list([
        Modifier::number("AttackSpeed", ModType::Base, 0.4),
        Modifier::number("AttackSpeed", ModType::Inc, 100.0),
        Modifier::number("ActionSpeed", ModType::Inc, 100.0),
        Modifier::number("MinimumAttackTime", ModType::Base, 0.5),
    ]);
    // Without minimum cap: (1.0 + 0.4) / 2 / 2 = 0.35s (2.857/s). With minAttackTime=0.5: 2.0/s.
    let legacy_res = calc_skill_use_time(
        &min_db,
        &CalcConfig::attack().with_constants(legacy.clone()),
        1.0,
        0.0,
        false,
    );
    assert!((legacy_res.effective_rate - 4.0).abs() < 1e-6);

    let min_cfg = CalcConfig::attack().with_constants(one_zero.clone());
    let fast_capped = calc_skill_use_time(&min_db, &min_cfg, 1.0, 0.0, false);
    assert!((fast_capped.effective_rate - 2.0).abs() < 1e-6);

    // Also verify full perform/ActionRate + traced formula + DPS scaling with ActionSpeed slowdown & cooldown.
    let run_rate = |mods: Vec<Modifier>, constants: &RuntimeConstants| {
        let mut actor = Actor::new(
            80,
            ActorBaseStats {
                hit_min: 100.0,
                hit_max: 100.0,
                action_rate: 1.0,
                ..Default::default()
            },
        );
        actor.mod_db.add_list(mods);
        let mut env = Env::new(actor);
        env.cfg = CalcConfig::attack()
            .with_damage_type(DamageType::Physical)
            .with_constants(constants.clone());
        perform(&mut env).unwrap();
        let traced = calculate_minimal_traced(
            &env.player.mod_db,
            &env.cfg,
            &MinimalInput {
                base_hit_min: 100.0,
                base_hit_max: 100.0,
                base_action_rate: 1.0,
                ..Default::default()
            },
        );
        assert!((traced.output.action_rate - env.player.output.action_rate).abs() < 1e-9);
        (env.player.output.action_rate, env.player.output.dps)
    };

    let (rate_uncapped, dps_uncapped) = run_rate(
        vec![
            Modifier::flag("CannotBeEvaded"),
            Modifier::number("AttackSpeed", ModType::Base, 0.4),
            Modifier::number("AttackSpeed", ModType::Inc, 100.0),
            Modifier::number("ActionSpeed", ModType::Inc, 100.0),
        ],
        &one_zero,
    );
    assert!((rate_uncapped - 1.0 / 0.35).abs() < 1e-6);

    let (rate_min, dps_min) = run_rate(
        vec![
            Modifier::flag("CannotBeEvaded"),
            Modifier::number("AttackSpeed", ModType::Base, 0.4),
            Modifier::number("AttackSpeed", ModType::Inc, 100.0),
            Modifier::number("ActionSpeed", ModType::Inc, 100.0),
            Modifier::number("MinimumAttackTime", ModType::Base, 0.5),
        ],
        &one_zero,
    );
    assert!((rate_min - 2.0).abs() < 1e-6);
    assert!((dps_min - dps_uncapped * 0.35 / 0.5).abs() < 1e-4);

    // Slower attack (1.4 / 2 * 1 / 1.0? Use ActionSpeed -50% -> 1.4/2/0.5 = 1.4s -> 1/1.4 < 2.0/s) is not sped up.
    let (rate_slow, _) = run_rate(
        vec![
            Modifier::flag("CannotBeEvaded"),
            Modifier::number("AttackSpeed", ModType::Base, 0.4),
            Modifier::number("AttackSpeed", ModType::Inc, 100.0),
            Modifier::number("ActionSpeed", ModType::More, -50.0),
            Modifier::number("MinimumAttackTime", ModType::Base, 0.5),
        ],
        &one_zero,
    );
    assert!((rate_slow - 1.0 / 1.4).abs() < 1e-6);

    // Longer cooldown still limits sustained rate below 1 / min_attack_time (rounded to server tick).
    let (rate_cd, _) = run_rate(
        vec![
            Modifier::flag("CannotBeEvaded"),
            Modifier::number("AttackSpeed", ModType::Base, 0.4),
            Modifier::number("AttackSpeed", ModType::Inc, 100.0),
            Modifier::number("ActionSpeed", ModType::Inc, 100.0),
            Modifier::number("MinimumAttackTime", ModType::Base, 0.5),
            Modifier::number("SkillCooldownBase", ModType::Base, 1.0),
        ],
        &one_zero,
    );
    assert!(rate_cd > 0.95 && rate_cd <= 1.0, "cooldown rate: {rate_cd}");

    let (rate_cd_stored, _) = run_rate(
        vec![
            Modifier::flag("CannotBeEvaded"),
            Modifier::number("AttackSpeed", ModType::Base, 0.4),
            Modifier::number("AttackSpeed", ModType::Inc, 100.0),
            Modifier::number("ActionSpeed", ModType::Inc, 100.0),
            Modifier::number("MinimumAttackTime", ModType::Base, 0.5),
            Modifier::number("SkillCooldownBase", ModType::Base, 1.0),
            Modifier::number("SkillStoredUsesBase", ModType::Base, 2.0),
        ],
        &one_zero,
    );
    assert!((rate_cd_stored - 1.0).abs() < 1e-6);

    // Formula step records Cap when minimum attack time caps the rate.
    let mut session = pobr_calc::calc::CalculationSession::new(MinimalInput {
        base_hit_min: 100.0,
        base_hit_max: 100.0,
        base_action_rate: 1.0,
        ..Default::default()
    })
    .with_config(min_cfg);
    session.add_modifiers([
        Modifier::number("AttackSpeed", ModType::Base, 0.4),
        Modifier::number("AttackSpeed", ModType::Inc, 100.0),
        Modifier::number("ActionSpeed", ModType::Inc, 100.0),
        Modifier::number("MinimumAttackTime", ModType::Base, 0.5),
    ]);
    session.perform_minimal().unwrap();
    let formula = session.stat_formula("ActionRate").unwrap();
    assert!(formula.steps.iter().any(|s| s.op == FormulaOp::Cap));
}

#[test]
fn cannot_consume_charges_blocks_removable_charge_consumption_only() {
    use pobr_calc::ModTag;
    use pobr_calc::calc::{CalculationSession, MinimalInput};

    let run_with_types = |skill_types: SkillTypes| {
        let cfg = CalcConfig::attack()
            .with_multiplier("PowerCharge", 3.0)
            .with_multiplier("RemovablePowerCharge", 3.0)
            .with_skill_types(skill_types);
        let mut session = CalculationSession::new(MinimalInput {
            base_hit_min: 100.0,
            base_hit_max: 100.0,
            base_action_rate: 1.0,
            ..Default::default()
        })
        .with_config(cfg);
        session.add_modifiers([
            Modifier::flag("CannotBeEvaded"),
            Modifier::number("AdditionalFlickersPerPowerCharge", ModType::Base, 2.0),
            Modifier::number("Damage", ModType::More, 20.0).with_tag(ModTag::multiplier(
                "RemovablePowerCharge",
                1.0,
                None,
            )),
            Modifier::number("Damage", ModType::More, 10.0).with_tag(ModTag::MultiplierThreshold {
                var: "RemovablePowerCharge".into(),
                threshold: 1.0,
                upper: false,
            }),
            Modifier::number("Damage", ModType::More, 4.0).with_tag(ModTag::multiplier(
                "PowerCharge",
                1.0,
                None,
            )),
            Modifier::number("Damage", ModType::More, 50.0)
                .with_tag(ModTag::multiplier("RemovablePowerCharge", 1.0, None))
                .with_origin(ModifierSource::new(SourceId::new(
                    SourceKind::SkillGem,
                    "buff.Pinnacle.test",
                ))),
        ]);
        session.perform_minimal().unwrap();
        let out = session.output();
        (out.total_hit_avg, out.average_burst_damage)
    };

    let (base_hit, base_burst) = run_with_types(SkillTypes::ATTACK);
    let (inhibited_hit, inhibited_burst) =
        run_with_types(SkillTypes::ATTACK | SkillTypes::CANNOT_CONSUME_CHARGES);

    // Without CannotConsumeCharges: 100 * 1.6 * 1.1 * 1.12 * 2.5 = 492.8 -> rounded to 493, burst = 7 * 493.
    let expected_base = (100.0 * 1.6 * 1.1 * 1.12 * 2.5_f64).round();
    assert!(
        (base_hit - expected_base).abs() < 1e-6,
        "unexpected base_hit={base_hit}"
    );
    assert!(
        (base_burst - (7.0 * base_hit).round()).abs() < 1e-6,
        "unexpected base_burst={base_burst} vs base_hit={base_hit}"
    );

    // With CannotConsumeCharges: main-skill RemovablePowerCharge mods and flicker burst are zeroed,
    // while held PowerCharge (1.12) and the independent buff origin (2.5) stay intact.
    assert!(
        (inhibited_hit - 100.0 * 1.12 * 2.5).abs() < 1e-6,
        "unexpected inhibited_hit={inhibited_hit}"
    );
    assert!(
        (inhibited_burst - inhibited_hit).abs() < 1e-6,
        "unexpected inhibited_burst={inhibited_burst} vs inhibited_hit={inhibited_hit}"
    );

    // ConditionAnyOf and Multiplier.limit_var also honor CannotConsumeCharges.
    let mut cfg = CalcConfig::attack()
        .with_multiplier("PowerCharge", 5.0)
        .with_multiplier("RemovablePowerCharge", 5.0)
        .with_skill_types(SkillTypes::ATTACK | SkillTypes::CANNOT_CONSUME_CHARGES);
    let any_of = Modifier::number("Damage", ModType::More, 25.0).with_tag(ModTag::ConditionAnyOf {
        vars: vec!["OtherFlag".into(), "CannotConsumeCharges".into()],
        negated: false,
    });
    let limited = Modifier::number("Damage", ModType::More, 10.0).with_tag(ModTag::Multiplier {
        var: "PowerCharge".into(),
        div: 1.0,
        limit: None,
        actor: None,
        limit_var: Some("RemovablePowerCharge".into()),
        limit_actor: None,
        invert: false,
        limit_total: false,
    });
    assert!(any_of.matches(&cfg));
    let mut db_cap = ModDb::new();
    db_cap.add_list([any_of, limited]);
    let mult = db_cap.more_by_name(&cfg, &["Damage"]);
    // any_of applies (+25% -> 1.25), limited is capped at RemovablePowerCharge=0 (* 1.0).
    assert!((mult - 1.25).abs() < 1e-6, "mult={mult}");

    cfg.skill_types = SkillTypes::ATTACK;
    assert!((db_cap.more_by_name(&cfg, &["Damage"]) - 1.5).abs() < 1e-6);
}

#[test]
fn non_positive_speed_factors_stay_finite_and_non_negative() {
    use pobr_calc::calc::MinimalInput;
    use pobr_calc::calc::hand_pass::{HandSource, WeaponBase, run_hand_passes};

    let mut db = ModDb::new();
    db.add_mod(Modifier::number("AttackSpeed", ModType::Inc, -150.0));
    let neg = calc_skill_use_time(&db, &CalcConfig::attack(), 1.0, 0.2, false);
    assert!(neg.tooltip_use_time.is_finite() && neg.tooltip_use_time >= 0.0);
    assert_eq!(neg.tooltip_rate, 0.0);
    assert_eq!(neg.effective_rate, 0.0);

    let mut db_zero = ModDb::new();
    db_zero.add_list([
        Modifier::number("AttackSpeed", ModType::Base, 0.5),
        Modifier::number("AttackSpeed", ModType::More, -100.0),
    ]);
    let mut one_zero = pobr_data::catalog::RuntimeConstants::default();
    one_zero.poe_1_0_enemy_rules = true;
    let zero_more = calc_skill_use_time(
        &db_zero,
        &CalcConfig::attack().with_constants(one_zero.clone()),
        1.0,
        0.0,
        false,
    );
    assert_eq!(zero_more.tooltip_use_time, 0.0);
    assert_eq!(zero_more.tooltip_rate, 0.0);
    assert_eq!(zero_more.effective_rate, 0.0);

    // Opposite-sign or negative dual-wield rates must never trigger HarmonicMean division by zero.
    let mut dw_db = ModDb::new();
    dw_db.add_list([
        Modifier::flag("CannotBeEvaded"),
        Modifier::number("AttackSpeed", ModType::Inc, -200.0)
            .with_tag(pobr_calc::ModTag::condition("MainHandAttack", false)),
    ]);
    let hands = [
        HandSource::main_hand(WeaponBase {
            hit_min: 10.0,
            hit_max: 10.0,
            attack_rate: Some(1.0),
            ..Default::default()
        }),
        HandSource::off_hand(WeaponBase {
            hit_min: 10.0,
            hit_max: 10.0,
            attack_rate: Some(1.0),
            ..Default::default()
        }),
    ];
    let out = run_hand_passes(
        &dw_db,
        &ModDb::new(),
        &CalcConfig::attack().with_constants(one_zero),
        &hands,
        &MinimalInput::default(),
        false,
    );
    assert!(out.combined.action_rate.is_finite() && out.combined.action_rate >= 0.0);
    assert!(out.combined.dps.is_finite() && out.combined.dps >= 0.0);
}
