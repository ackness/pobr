//! MH/OH hand pass integration tests.
//!
//! Focus = I3 single-hand equivalence (test plan ①: a single HandSource's output must be
//! **value-for-value identical** to "fold the weapon base into MinimalInput and run once" —
//! this is the correctness proof for the dual-pass fallback switch) + hand-calculated
//! dual-wield fixture checks (②) + doubleHits not halved (④).
//! Vendor reference: CalcOffence.lua:2369-2449 (passList) / :2451-2545 (combineStat).

use pobr_calc::calc::{
    HandSource, MinimalInput, WeaponBase, calculate_minimal_vs_enemy, combine_mode_for,
    run_hand_passes,
};
use pobr_calc::{CalcConfig, CombineMode, ModDb, ModTag, Modifier};
use pobr_data::prelude::*;

fn attack_db() -> ModDb {
    let mut db = ModDb::new();
    db.add_mod(Modifier::number("PhysicalDamage", ModType::Inc, 50.0));
    db.add_mod(Modifier::number("AttackSpeed", ModType::Inc, 20.0));
    db.add_mod(Modifier::number("Accuracy", ModType::Base, 500.0));
    db.add_mod(Modifier::number(
        "CriticalStrikeChance",
        ModType::Base,
        30.0,
    ));
    db.add_mod(Modifier::number("MaximumLife", ModType::Base, 40.0));
    db
}

fn base_input() -> MinimalInput {
    MinimalInput {
        base_life: 100.0,
        base_mana: 50.0,
        base_accuracy: 100.0,
        enemy_evasion: 400.0,
        base_action_rate: 1.0,
        ..MinimalInput::default()
    }
}

/// I3-empty: `passes = []` must be value-for-value identical to calling
/// `calculate_minimal_vs_enemy` directly; per-hand sub-tables are None (a single "Skill" pass
/// for non-attack skills).
#[test]
fn empty_passes_passthrough_is_identity() {
    let db = attack_db();
    let enemy = ModDb::new();
    let cfg = CalcConfig::attack();
    let input = base_input();

    let direct = calculate_minimal_vs_enemy(&db, &enemy, &cfg, &input);
    let via_pass = run_hand_passes(&db, &enemy, &cfg, &[], &input, false);

    assert_eq!(
        via_pass.combined, direct,
        "empty passes must pass through value-for-value"
    );
    assert!(via_pass.main_hand.is_none());
    assert!(via_pass.off_hand.is_none());
}

/// I3-single-hand: a single MainHand HandSource must be value-for-value identical to
/// "fold the weapon into input and run once" (vendor `not bothWeaponAttack` → every stat
/// passes through via OR, :2453).
#[test]
fn single_hand_source_equals_legacy_input_fold_per_value() {
    let db = attack_db();
    let enemy = ModDb::new();
    let cfg = CalcConfig::attack();
    let input = base_input();

    let weapon = WeaponBase {
        hit_min: 12.0,
        hit_max: 30.0,
        attack_rate: Some(1.4),
        crit_chance: 5.0,
        flags: ModFlags::NONE,
        range: 0.0,
    };

    // Legacy fold semantics: write the weapon base directly into MinimalInput and run once.
    let mut folded = input;
    folded.base_hit_min += weapon.hit_min;
    folded.base_hit_max += weapon.hit_max;
    folded.base_action_rate = 1.4;
    let legacy = calculate_minimal_vs_enemy(&db, &enemy, &cfg, &folded);

    let out = run_hand_passes(
        &db,
        &enemy,
        &cfg,
        &[HandSource::main_hand(weapon)],
        &input,
        false,
    );

    // Value-for-value equal (MinimalOutput derives PartialEq, including breakdown and damage_components).
    assert_eq!(
        out.combined, legacy,
        "single-hand OR pass-through must equal the legacy fold value-for-value"
    );
    let mh = out.main_hand.expect("MainHand sub-table");
    assert!(out.off_hand.is_none());
    assert_eq!(mh.total_dps, legacy.dps);
    assert_eq!(mh.speed, legacy.action_rate);
    assert_eq!(mh.crit_chance, legacy.crit_chance);
    assert_eq!(mh.average_hit, legacy.total_hit_avg);
    assert_eq!(mh.damage_components, legacy.damage_components);
    // Stored family: combined = crit×c + hit×(1−c), consistent with the leg values.
    assert_eq!(mh.stored_combined_avg.len(), mh.stored_hit_avg.len());
    for (((ty, combined), (_, hit)), (_, crit)) in mh
        .stored_combined_avg
        .iter()
        .zip(mh.stored_hit_avg.iter())
        .zip(mh.stored_crit_avg.iter())
    {
        let c = legacy.crit_chance;
        assert!(
            (combined - (crit * c + hit * (1.0 - c))).abs() < 1e-9,
            "{ty:?} StoredCombinedAvg weighted identity"
        );
    }
}

/// Single hand + per-hand conditional mod: a `MainHandAttack` conditional mod takes effect
/// inside the MainHand pass (equivalent to PoB2's weapon1Cfg).
#[test]
fn main_hand_condition_mod_applies_inside_main_hand_pass() {
    let mut db = attack_db();
    db.add_mod(
        Modifier::number("PhysicalDamage", ModType::Inc, 100.0)
            .with_tag(ModTag::condition("MainHandAttack", false)),
    );
    let enemy = ModDb::new();
    let cfg = CalcConfig::attack();
    let input = base_input();
    let weapon = WeaponBase {
        hit_min: 10.0,
        hit_max: 20.0,
        attack_rate: Some(1.0),
        crit_chance: 5.0,
        flags: ModFlags::NONE,
        range: 0.0,
    };

    let without_condition = run_hand_passes(
        &attack_db(),
        &enemy,
        &cfg,
        &[HandSource::main_hand(weapon)],
        &input,
        false,
    );
    let with_condition = run_hand_passes(
        &db,
        &enemy,
        &cfg,
        &[HandSource::main_hand(weapon)],
        &input,
        false,
    );
    assert!(
        with_condition.combined.total_hit_avg > without_condition.combined.total_hit_avg,
        "the MainHandAttack conditional mod must take effect inside the main-hand pass"
    );
}

/// Dual-wield composite fixture (test plan ②): MH mace + OH sword, per-hand mods only route
/// to their own hand, and the combined value is checked by hand against each combine mode
/// (AVERAGE for hit chance / HARMONICMEAN for speed / DPS for damage / CRIT for crit chance).
#[test]
fn dual_wield_combines_per_vendor_modes_hand_calculated() {
    let mut db = attack_db();
    // Per-hand mod: boosts only the main hand.
    db.add_mod(
        Modifier::number("PhysicalDamage", ModType::Inc, 100.0)
            .with_tag(ModTag::condition("MainHandAttack", false)),
    );
    let enemy = ModDb::new();
    let cfg = CalcConfig::attack();
    let input = base_input();

    let mace = WeaponBase {
        hit_min: 10.0,
        hit_max: 20.0,
        attack_rate: Some(1.0),
        crit_chance: 5.0,
        flags: ModFlags::NONE,
        range: 0.0,
    };
    let sword = WeaponBase {
        hit_min: 30.0,
        hit_max: 40.0,
        attack_rate: Some(2.0),
        crit_chance: 5.0,
        flags: ModFlags::NONE,
        range: 0.0,
    };

    let out = run_hand_passes(
        &db,
        &enemy,
        &cfg,
        &[HandSource::main_hand(mace), HandSource::off_hand(sword)],
        &input,
        false,
    );
    let mh = out.main_hand.as_ref().expect("MH sub-table");
    let oh = out.off_hand.as_ref().expect("OH sub-table");

    // Per-hand mod routing: the MH leg gets the extra +100% inc (150%+100%), the OH leg only 150%.
    // MH base avg = 15 × 2.5 = 37.5… (×crit factor); OH base avg = 35 × 1.5.
    assert!(
        mh.average_hit / 15.0 > oh.average_hit / 35.0,
        "a MainHandAttack mod must only enter the MH leg (MH={} OH={})",
        mh.average_hit,
        oh.average_hit
    );

    // Combined value hand-calculated (vendor :2451-2545):
    let avg = |a: f64, b: f64| (a + b) / 2.0;
    let eps = 1e-9;
    // HitChance: AVERAGE (:3024).
    assert!((out.combined.hit_chance - avg(mh.hit_chance, oh.hit_chance)).abs() < eps);
    // Speed: HARMONICMEAN (:3026).
    let harmonic = 2.0 / (1.0 / mh.speed + 1.0 / oh.speed);
    assert!((out.combined.action_rate - harmonic).abs() < 1e-6);
    // AverageDamage / TotalDPS: DPS, non-doubleHits → (MH+OH)/2 (:2541-2545).
    assert!((out.combined.total_hit_avg - avg(mh.average_hit, oh.average_hit)).abs() < eps);
    assert!((out.combined.dps - avg(mh.total_dps, oh.total_dps)).abs() < eps);
    // CritChance: CRIT, non-doubleHits → (MH+OH)/2 (:2459-2464; fraction conversion unchanged).
    assert!((out.combined.crit_chance - avg(mh.crit_chance, oh.crit_chance)).abs() < eps);
    // CritMultiplier: AVERAGE (:4557).
    assert!(
        (out.combined.crit_multiplier - avg(mh.crit_multiplier, oh.crit_multiplier)).abs() < eps
    );
    // Defence stats are hand-agnostic: match the single-pass run.
    assert_eq!(
        out.combined.life, 140.0,
        "100+40, the defence family is unrelated to hand pass"
    );
}

/// doubleHits (test plan ④): for `doubleHitsWhenDualWielding` skills, DPS = MH + OH,
/// not halved (:2541-2545); CritChance uses the doubleHits cross-term formula (:2459-2461).
#[test]
fn double_hits_dps_is_sum_not_halved() {
    let db = attack_db();
    let enemy = ModDb::new();
    let cfg = CalcConfig::attack();
    let input = base_input();
    let mace = WeaponBase {
        hit_min: 10.0,
        hit_max: 20.0,
        attack_rate: Some(1.0),
        crit_chance: 5.0,
        flags: ModFlags::NONE,
        range: 0.0,
    };
    let sword = WeaponBase {
        hit_min: 30.0,
        hit_max: 40.0,
        attack_rate: Some(2.0),
        crit_chance: 5.0,
        flags: ModFlags::NONE,
        range: 0.0,
    };
    let passes = [HandSource::main_hand(mace), HandSource::off_hand(sword)];

    let normal = run_hand_passes(&db, &enemy, &cfg, &passes, &input, false);
    let double = run_hand_passes(&db, &enemy, &cfg, &passes, &input, true);

    let mh = double.main_hand.as_ref().unwrap();
    let oh = double.off_hand.as_ref().unwrap();
    let eps = 1e-9;
    assert!((double.combined.dps - (mh.total_dps + oh.total_dps)).abs() < eps);
    assert!(
        (normal.combined.dps - (mh.total_dps + oh.total_dps) / 2.0).abs() < eps,
        "non-doubleHits divides by 2"
    );
    // CritChance doubleHits: MH% + OH% − MH%×OH%/100 (in percentage space).
    let mh_pct = mh.crit_chance * 100.0;
    let oh_pct = oh.crit_chance * 100.0;
    let expected = (mh_pct + oh_pct - mh_pct * oh_pct / 100.0) / 100.0;
    assert!((double.combined.crit_chance - expected).abs() < 1e-9);
}

#[test]
fn simultaneous_dual_wielding_averages_scaled_speed_before_added_attack_time() {
    let mut cfg = CalcConfig::attack();
    std::sync::Arc::make_mut(&mut cfg.constants).poe_1_0_enemy_rules = true;
    let mut db = ModDb::new();
    db.add_mod(Modifier::flag("CannotBeEvaded"));
    db.add_mod(
        Modifier::number("AttackSpeed", ModType::Inc, 50.0)
            .with_tag(ModTag::condition("OffHandAttack", false)),
    );
    let weapon = |damage, speed| WeaponBase {
        hit_min: damage,
        hit_max: damage,
        attack_rate: Some(speed),
        ..WeaponBase::default()
    };
    let hands = [
        HandSource::main_hand(weapon(10.0, 1.0)),
        HandSource::off_hand(weapon(30.0, 2.0)),
    ];
    let run = |db: &ModDb, cfg: &CalcConfig, double_hits| {
        run_hand_passes(
            db,
            &ModDb::new(),
            cfg,
            &hands,
            &MinimalInput::default(),
            double_hits,
        )
    };
    let simultaneous = run(&db, &cfg, true);
    assert_eq!(simultaneous.combined.action_rate, 2.0);
    assert_eq!(simultaneous.main_hand.unwrap().total_dps, 20.0);
    assert_eq!(simultaneous.off_hand.unwrap().total_dps, 60.0);
    assert_eq!(simultaneous.combined.dps, 80.0);
    let alternating = run(&db, &cfg, false);
    assert_eq!(alternating.combined.action_rate, 1.5);
    assert_eq!(alternating.main_hand.unwrap().total_dps, 7.5);
    assert_eq!(alternating.off_hand.unwrap().total_dps, 22.5);
    assert_eq!(alternating.combined.dps, 30.0);
    assert_eq!(run(&db, &CalcConfig::attack(), false).combined.dps, 50.0);

    db.add_mod(Modifier::number("TotalAttackTime", ModType::Base, 0.5));
    let timed = run(&db, &cfg, true);
    // Average the two scoped speeds (1/s and 3/s), then add 0.5s to one use.
    assert_eq!(timed.combined.action_rate, 1.0);
    assert_eq!(timed.combined.dps, 40.0);

    db.add_mod(Modifier::number("AttackSpeed", ModType::Base, 0.25));
    let timed = run(&db, &cfg, true);
    // Hand rates are 1/(1+0.25) and 1.5/(0.5+0.25), averaging 1.4/s.
    // Add the final 0.5s once per simultaneous action: 1/(1/1.4+0.5) = 14/17.
    assert!((timed.combined.action_rate - 14.0 / 17.0).abs() < 1e-8);
    assert!((timed.combined.dps - 40.0 * 14.0 / 17.0).abs() < 1e-6);
}

#[test]
fn sustained_flammability_uses_each_hands_landed_hits() {
    use pobr_calc::HandTag;
    use pobr_calc::calc::{
        actor::{Actor, ActorBaseStats},
        env::Env,
        hand_pass::SIMULTANEOUS_DUAL_WIELD_ATTACK,
        perform::perform,
    };

    let run = |(main_rate, off_rate), both_hit, off_hand_block, off_hand_magnitude| {
        let mut env = Env::new(Actor::new(1, ActorBaseStats::default()));
        env.cfg = CalcConfig::attack().with_condition("SustainedFlammability", true);
        env.cfg.mode_effective = true;
        let constants = std::sync::Arc::make_mut(&mut env.cfg.constants);
        constants.poe_1_0_enemy_rules = true;
        constants.monster_scaling.ailment_threshold = vec![1000];
        let weapon = |magnitude, rate| WeaponBase {
            hit_min: magnitude * 50.0,
            hit_max: magnitude * 50.0,
            attack_rate: Some(rate),
            ..WeaponBase::default()
        };
        env.hand_sources = vec![
            HandSource::main_hand(weapon(10.0, main_rate)),
            HandSource::off_hand(weapon(off_hand_magnitude, off_rate)),
        ];
        env.player.mod_db.add_mod(Modifier::flag("CannotBeEvaded"));
        env.player.mod_db.add_mod(Modifier::number(
            "PhysicalDamageConvertToFire",
            ModType::Base,
            100.0,
        ));
        if both_hit {
            env.player
                .mod_db
                .add_mod(Modifier::flag(SIMULTANEOUS_DUAL_WIELD_ATTACK));
        }
        env.enemy.mod_db.add_mod(
            Modifier::number("BlockChance", ModType::Base, off_hand_block)
                .with_tag(ModTag::condition("OffHandAttack", false)),
        );
        perform(&mut env).unwrap();
        let terms = env
            .player
            .output
            .ailment_terms
            .into_iter()
            .find(|(kind, _)| *kind == AilmentType::Ignite)
            .unwrap()
            .1;
        let [(HandTag::MainHand, main), (HandTag::OffHand, off)] = terms.passes.as_slice() else {
            panic!("expected both weapon passes");
        };
        [*main, *off]
    };
    #[track_caller]
    fn check(actual: f64, expected: f64) {
        assert!((actual - expected).abs() < 1e-8, "{actual} != {expected}");
    }

    // Both weapons attack once per second, either by alternating or per use.
    // BaseFlammabilityDuration is 8 s. The inspected hit is included once.
    for (rates, both_hit) in [((1.5, 3.0), false), ((0.75, 1.25), true)] {
        let [main, off] = run(rates, both_hit, 0.0, 1.0);
        check(main.apply_chance, 0.88);
        check(off.apply_chance, 0.88);
        check(main.prior_flammability, 78.0);
        check(off.prior_flammability, 87.0);

        let [main, off] = run(rates, both_hit, 50.0, 1.0);
        check(main.hit_chance, 1.0);
        check(off.hit_chance, 0.5);
        check(main.apply_chance, 0.84);
        check(off.apply_chance, 0.84);
        check(main.prior_flammability, 74.0);
        check(off.prior_flammability, 83.0);
    }

    // Half an expected off-hand hit adds 60 points from its raw 120-point
    // magnitude. Capping the individual hit at 100 first would yield 50.
    let [main, off] = run((0.125, 0.125), true, 50.0, 120.0);
    check(main.prior_flammability, 60.0);
    check(main.apply_chance, 0.70);
    check(off.apply_chance, 1.0);
}

/// Per-hand weapon-flag routing: a mod carrying a weapon flag (the MACE flag produced by
/// dual-writing `with Maces`) only routes to the hand whose weapon matches — the MH mace leg
/// gets the damage bonus, the OH sword leg does not (vendor weapon1Cfg/weapon2Cfg flags are
/// isolated per hand).
#[test]
fn weapon_flag_mod_routes_to_matching_hand_only() {
    let mace_flags = ModFlags::weapon_flags("One Hand Mace", "Mace", true, true);
    let sword_flags = ModFlags::weapon_flags("One Hand Sword", "Sword", true, true);

    let mut db = attack_db();
    // Weapon-flag mod (the flag channel for "100% increased Physical Damage with Maces").
    db.add_mod(Modifier::number("PhysicalDamage", ModType::Inc, 100.0).with_flags(ModFlags::MACE));
    let enemy = ModDb::new();
    // Global cfg carries the MH (mace) weapon flag — the global supply from the dual-write
    // channel; the per-hand substitution must swap the OH leg's mace flag for the sword flag
    // (the global flag must not leak into the OH pass).
    let mut cfg = CalcConfig::attack();
    cfg.flags |= mace_flags;
    let input = base_input();

    let mace = WeaponBase {
        hit_min: 10.0,
        hit_max: 20.0,
        attack_rate: Some(1.0),
        crit_chance: 5.0,
        flags: mace_flags,
        range: 0.0,
    };
    let sword = WeaponBase {
        hit_min: 10.0,
        hit_max: 20.0,
        attack_rate: Some(1.0),
        crit_chance: 5.0,
        flags: sword_flags,
        range: 0.0,
    };

    let out = run_hand_passes(
        &db,
        &enemy,
        &cfg,
        &[HandSource::main_hand(mace), HandSource::off_hand(sword)],
        &input,
        false,
    );
    let mh = out.main_hand.as_ref().expect("MH sub-table");
    let oh = out.off_hand.as_ref().expect("OH sub-table");

    // Both hands share the same base (10-20, average 15): MH leg inc = 50% (flagless base)
    // + 100% (MACE flag), OH leg only 50% → hit ratio = 2.5/1.5.
    let ratio = mh.average_hit / oh.average_hit;
    let expected = 2.5 / 1.5;
    assert!(
        (ratio - expected).abs() < 1e-9,
        "a MACE-flagged mod must only enter the MH leg: MH/OH = {ratio} (expected {expected})"
    );
}

/// A HandSource with empty weapon flags (e.g. Shield Wall-style non-weapon attack sources):
/// per-hand substitution is a no-op — the cfg's upstream flags pass through into the leg
/// unchanged (the "empty supply doesn't clear upstream flags" equivalence branch).
#[test]
fn empty_weapon_flags_keep_upstream_cfg_flags() {
    let mut db = attack_db();
    // A mod that only reads the ATTACK flag: the cfg's upstream flag isn't cleared by the empty weapon-flag supply.
    db.add_mod(
        Modifier::number("PhysicalDamage", ModType::Inc, 100.0).with_flags(ModFlags::ATTACK),
    );
    let enemy = ModDb::new();
    let cfg = CalcConfig::attack();
    let input = base_input();
    let weapon = WeaponBase {
        hit_min: 10.0,
        hit_max: 20.0,
        attack_rate: Some(1.0),
        crit_chance: 5.0,
        flags: ModFlags::NONE,
        range: 0.0,
    };

    let baseline = run_hand_passes(
        &attack_db(),
        &enemy,
        &cfg,
        &[HandSource::main_hand(weapon)],
        &input,
        false,
    )
    .combined
    .total_hit_avg;
    let boosted = run_hand_passes(
        &db,
        &enemy,
        &cfg,
        &[HandSource::main_hand(weapon)],
        &input,
        false,
    );
    assert!(
        boosted.combined.total_hit_avg > baseline,
        "an ATTACK-flagged mod must still take effect when the weapon-flag supply is empty"
    );
}

/// Pins the COMBINE_TABLE (mirrors the vendor call sites verbatim; see the table comments in hand_pass.rs for line numbers).
#[test]
fn combine_table_modes_match_vendor_call_sites() {
    assert_eq!(
        combine_mode_for("HitChance", false),
        Some(CombineMode::Average)
    );
    assert_eq!(
        combine_mode_for("Speed", false),
        Some(CombineMode::HarmonicMean)
    );
    assert_eq!(combine_mode_for("HitSpeed", false), Some(CombineMode::Or));
    assert_eq!(
        combine_mode_for("CritChance", true),
        Some(CombineMode::Crit { double_hits: true })
    );
    assert_eq!(
        combine_mode_for("CritMultiplier", true),
        Some(CombineMode::Average)
    );
    assert_eq!(
        combine_mode_for("TotalDPS", true),
        Some(CombineMode::Dps { double_hits: true })
    );
    assert_eq!(
        combine_mode_for("AverageDamage", false),
        Some(CombineMode::Dps { double_hits: false })
    );
    assert_eq!(combine_mode_for("NotAStat", false), None);
}

#[test]
fn dual_wield_preserves_off_hand_only_damage_types() {
    let mut db = ModDb::new();
    db.add_mod(Modifier::flag("CannotBeEvaded"));
    db.add_mod(Modifier::number(
        "CriticalStrikeChance",
        ModType::Base,
        50.0,
    ));
    db.add_mod(
        Modifier::number("FireDamageMin", ModType::Base, 100.0)
            .with_tag(ModTag::condition("OffHandAttack", false)),
    );
    db.add_mod(
        Modifier::number("FireDamageMax", ModType::Base, 100.0)
            .with_tag(ModTag::condition("OffHandAttack", false)),
    );
    let enemy = ModDb::new();
    let cfg = CalcConfig::attack().with_mode_effective(true);
    let input = MinimalInput {
        base_action_rate: 1.0,
        ..MinimalInput::default()
    };
    let weapon = WeaponBase {
        hit_min: 100.0,
        hit_max: 100.0,
        attack_rate: Some(1.0),
        crit_chance: 0.0,
        flags: ModFlags::NONE,
        range: 0.0,
    };
    let passes = [HandSource::main_hand(weapon), HandSource::off_hand(weapon)];

    let find_type = |slice: &[(DamageType, f64)], ty: DamageType| -> Option<f64> {
        slice.iter().find(|(t, _)| *t == ty).map(|(_, v)| *v)
    };
    let eps = 1e-9;

    // Alternating: MH=[Phys 150], OH=[Phys 150, Fire 150] -> combined Phys=150, Fire=75.
    let alt = run_hand_passes(&db, &enemy, &cfg, &passes, &input, false);
    assert!(
        (find_type(&alt.combined.stored_combined_avg, DamageType::Physical).unwrap() - 150.0).abs()
            < eps
    );
    assert!(
        (find_type(&alt.combined.stored_combined_avg, DamageType::Fire).unwrap() - 75.0).abs()
            < eps
    );
    assert!((find_type(&alt.combined.mitigated_avg, DamageType::Fire).unwrap() - 75.0).abs() < eps);
    assert!((find_type(&alt.combined.crit_avg, DamageType::Fire).unwrap() - 50.0).abs() < eps);

    // Double hits: MH=[Phys 150], OH=[Phys 150, Fire 150] -> combined Phys=300, Fire=150.
    let dbl = run_hand_passes(&db, &enemy, &cfg, &passes, &input, true);
    assert!(
        (find_type(&dbl.combined.stored_combined_avg, DamageType::Physical).unwrap() - 300.0).abs()
            < eps
    );
    assert!(
        (find_type(&dbl.combined.stored_combined_avg, DamageType::Fire).unwrap() - 150.0).abs()
            < eps
    );
    assert!(
        (find_type(&dbl.combined.mitigated_avg, DamageType::Fire).unwrap() - 150.0).abs() < eps
    );
    assert!((find_type(&dbl.combined.crit_avg, DamageType::Fire).unwrap() - 100.0).abs() < eps);
}

#[test]
fn preset_hand_conditions_do_not_leak_across_passes() {
    use pobr_calc::HandTag;
    use pobr_calc::calc::HandCfg;

    let mut db = ModDb::new();
    db.add_mod(Modifier::flag("CannotBeEvaded"));
    db.add_mod(
        Modifier::number("PhysicalDamage", ModType::Inc, 100.0)
            .with_tag(ModTag::condition("MainHandAttack", false)),
    );
    db.add_mod(
        Modifier::number("PhysicalDamage", ModType::Inc, 200.0)
            .with_tag(ModTag::condition("OffHandAttack", false)),
    );
    let enemy = ModDb::new();
    // Both hand conditions pre-set on the caller's config.
    let cfg = CalcConfig::attack()
        .with_condition("MainHandAttack", true)
        .with_condition("OffHandAttack", true);
    let input = MinimalInput {
        base_action_rate: 1.0,
        ..MinimalInput::default()
    };
    let weapon = WeaponBase {
        hit_min: 100.0,
        hit_max: 100.0,
        attack_rate: Some(1.0),
        crit_chance: 0.0,
        flags: ModFlags::NONE,
        range: 0.0,
    };

    let out = run_hand_passes(
        &db,
        &enemy,
        &cfg,
        &[HandSource::main_hand(weapon), HandSource::off_hand(weapon)],
        &input,
        false,
    );
    let mh = out.main_hand.as_ref().unwrap();
    let oh = out.off_hand.as_ref().unwrap();
    assert!(
        (mh.average_hit - 200.0).abs() < 1e-9,
        "MH={}",
        mh.average_hit
    );
    assert!(
        (oh.average_hit - 300.0).abs() < 1e-9,
        "OH={}",
        oh.average_hit
    );

    // Even a raw HandSource without explicit cfg_overrides clears the opposite hand flag.
    let raw_oh = HandSource {
        label: HandTag::OffHand,
        weapon,
        cfg_overrides: HandCfg::default(),
    };
    let single_oh = run_hand_passes(&db, &enemy, &cfg, &[raw_oh], &input, false);
    assert!(
        (single_oh.combined.total_hit_avg - 300.0).abs() < 1e-9,
        "raw OH={}",
        single_oh.combined.total_hit_avg
    );
}
