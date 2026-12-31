//! Tests for Stage 5 per-hit Ignite, Bleed, Poison, and Shock calculations.
//! Covers PoE2 threshold-derived Ignite/Shock chance, scoped `faster_burn_%`,
//! intrinsic Bleed/Poison chance gating, and enemy resistances.

pub mod common;
use common::{
    activate, approx, assert_complete, assert_pack, assert_values, checked, eval_build, jewellery,
    level_20, main_hand, pack_eval, physical, set_var, spell,
};
use pobr_core::{
    BuildSpec, DamageType,
    DamageType::{Chaos, Fire, Lightning, Physical},
    EvalReport, MetricId,
    MetricId::*,
};

const BLEED_ON_ATTACK: (&str, f64) = ("bleed_on_hit_with_attacks_%", 100.);
const POISON_ON_HIT: (&str, f64) = ("base_chance_to_poison_on_hit_%", 100.);
const ALL_METRICS: &[MetricId] = &[
    CombinedDps,
    IgniteDps,
    IgniteChance,
    BleedDps,
    BleedDuration,
    BleedChance,
    PoisonDps,
    PoisonChance,
    ShockEffect,
    ShockChance,
];

#[track_caller]
fn eval_all(build: BuildSpec) -> EvalReport {
    checked(eval_build(build, ALL_METRICS))
}

fn with_mods(mut b: BuildSpec, id: &str, stats: &[(&str, f64)]) -> BuildSpec {
    if !stats.is_empty() {
        b.packets.push(jewellery(id, stats));
    }
    b
}

fn spell_build(types: &[DamageType], damage_each: f64, stats: &[(&str, f64)]) -> BuildSpec {
    BuildSpec {
        spell_base: Some(spell(types, damage_each)),
        ..with_mods(BuildSpec::default(), "ailment-mods", stats)
    }
}

fn weapon_build(phys: f64, stats: &[(&str, f64)]) -> BuildSpec {
    with_mods(physical(phys), "weapon-mods", stats)
}

#[test]
fn cold_ailments_use_distinct_damage_pools_and_only_one_copy_per_type() {
    let physical = (
        "physical_damage_from_hits_also_contributes_to_chill_and_freeze",
        1.,
    );
    let all = ("all_damage_can_chill", 1.);
    let dagger = ("unique_dagger_freeze_duration_+%_final", -40.);
    for (stats, chill, freeze) in [
        (vec![], 100., 100.),
        (vec![physical], 200., 200.),
        (vec![physical, all], 500., 200.),
        (
            vec![physical, all, ("chaos_damage_can_freeze", 1.)],
            500.,
            300.,
        ),
    ] {
        let b = spell_build(&DamageType::ALL, 100., &stats);
        let b = with_mods(
            b,
            "dagger",
            &[
                dagger,
                ("freeze_duration_+%", 50.),
                ("hit_damage_immobilisation_multiplier_+%", 20.),
            ],
        );
        let expected = [
            (MainHandAvgHit, 500.),
            (FreezeBuildup, freeze * 1.2),
            (FreezeDuration, 4. * 1.5 * 0.6),
        ];
        let r = assert_values(b, expected);
        approx(r.skill_use["freeze_buildup_hit"], freeze * 1.2);
        approx(r.skill_use["chill_magnitude_hit"], chill);
    }

    let b = weapon_build(100., &[physical, ("never_freeze", 1.)]);
    let r = eval_all(b);
    approx(r.skill_use["chill_magnitude_hit"], 100.);
    assert!(!r.skill_use.contains_key("freeze_buildup_hit"));
    let b = spell_build(
        &DamageType::ALL,
        100.,
        &[all, ("cannot_inflict_elemental_ailments", 1.)],
    );
    let r = eval_all(b);
    assert!(!r.skill_use.contains_key("chill_magnitude_hit"));
    assert!(!r.skill_use.contains_key("freeze_buildup_hit"));
}

#[test]
fn damage_contributions_exclude_only_the_named_source() {
    let mut b = spell_build(
        &DamageType::ALL,
        100.,
        &[
            ("global_bleed_on_hit", 1.),
            ("elemental_damage_can_inflict_bleeding", 1.),
            ("fire_damage_can_inflict_bleeding", 1.),
            POISON_ON_HIT,
            ("physical_damage_cannot_poison", 1.),
            ("all_damage_can_chill", 1.),
            ("cold_damage_cannot_chill", 1.),
            ("physical_damage_can_ignite_freeze_shock", 1.),
            ("lightning_damage_cannot_shock", 1.),
        ],
    );
    b.scenario.enemy_ailment_threshold = Some(1000.);
    let r = eval_all(b);
    approx(r.metrics[&BleedDps], 400. * 0.3);
    approx(r.metrics[&PoisonDps], 100. * 0.2);
    approx(r.metrics[&ShockChance], 0.025);
    approx(r.metrics[&IgniteChance], 0.04);
    approx(r.skill_use["chill_magnitude_hit"], 400.);
    approx(r.skill_use["freeze_buildup_hit"], 200.);
    let mut b = weapon_build(
        100.,
        &[
            ("deal_no_elemental_damage", 1.),
            ("physical_damage_can_shock", 1.),
        ],
    );
    b.scenario.enemy_ailment_threshold = Some(1000.);
    assert_values(b, [(ShockChance, 0.025), (ShockEffect, 0.2)]);
    for unknown in [
        "physical_damage_can_ignite_freeze_unknown",
        "physical_damage_can_ignite_or_freeze",
    ] {
        let r = eval_build(weapon_build(100., &[(unknown, 1.)]), &[]);
        common::assert_rejected_stat(&r, "unmapped_stat_id", unknown);
        assert!(!r.skill_use.contains_key("freeze_buildup_hit"));
    }
}

#[test]
fn prohibitions_and_magnitude_follow_the_ailment_category() {
    let b = spell_build(
        &DamageType::ALL,
        100.,
        &[
            ("global_bleed_on_hit", 1.),
            POISON_ON_HIT,
            ("base_chance_to_ignite_%", 100.),
            ("base_chance_to_shock_%", 100.),
            ("base_lightning_damage_can_electrocute", 1.),
            ("base_physical_damage_can_pin", 1.),
            ("spell_elemental_ailment_magnitude_+%", 50.),
        ],
    );
    use pobr_core::TagMask as T;
    // The limit describes possible overlap. A single hit neither stacks its own
    // Shock nor changes its damage retroactively.
    let storm = [
        ("can_apply_additional_chill", 1.),
        ("can_apply_additional_shock", 1.),
        ("stormweaver_shock_effect_+%_final", -25.),
        ("elementalist_chill_maximum_magnitude_override", 35.),
    ];
    let r = assert_values(
        with_mods(b.clone(), "limits", &storm),
        [(ShockEffect, 0.225), (MainHandAvgHit, 500.)],
    );
    approx(r.skill_use["max_shocks"], 2.);
    approx(r.skill_use["max_chills"], 2.);
    approx(r.skill_use["chill_effect_mult"], 150.);
    approx(r.skill_use["max_chill_magnitude_pct"], 35.);
    let scaled = [
        ("active_skill_damaging_ailment_effect_+%_final", -50.),
        ("active_skill_shock_duration_+%_final", 25.),
        ("bleed_duration_+%", 50.),
    ];
    let expected = [
        (IgniteDps, 15.),
        (BleedDps, 15.),
        (PoisonDps, 20.),
        (BleedDuration, 12.),
        (ShockDuration, 10.),
        (ShockEffect, 0.3),
    ];
    assert_values(with_mods(b.clone(), "scaled", &scaled), expected);
    let restrictions: &[(&str, &[T])] = &[
        ("cannot_heavy_stun", &[T::STUN]),
        ("never_shock", &[T::SHOCK]),
        ("never_freeze_or_chill", &[T::FREEZE, T::CHILL]),
        (
            "active_skill_never_freeze_shock_ignite",
            &[T::FREEZE, T::SHOCK, T::IGNITE],
        ),
        (
            "cannot_inflict_elemental_ailments",
            &[T::FREEZE, T::SHOCK, T::IGNITE, T::CHILL, T::ELECTROCUTE],
        ),
        (
            "cannot_immobilise_enemies",
            &[T::STUN, T::PIN, T::FREEZE, T::ELECTROCUTE],
        ),
    ];
    for &(id, blocked) in restrictions {
        let active = |tag| f64::from(!blocked.contains(&tag));
        let expected = [
            (StunBuildup, 100. * active(T::STUN)),
            (FreezeBuildup, 100. * active(T::FREEZE)),
            (FreezeDuration, 4. * active(T::FREEZE)),
            (ShockEffect, 0.3 * active(T::SHOCK)),
            (IgniteDps, 30. * active(T::IGNITE)),
            (PoisonDps, 40.),
            (BleedDps, 30.),
        ];
        let r = assert_values(with_mods(b.clone(), "block", &[(id, 1.)]), expected);
        for (key, tag) in [
            ("electrocute_buildup_hit", T::ELECTROCUTE),
            ("chill_magnitude_hit", T::CHILL),
            ("pin_buildup_hit", T::PIN),
        ] {
            assert_eq!(
                r.skill_use.contains_key(key),
                !blocked.contains(&tag),
                "{id} {key}"
            );
        }
        approx(r.skill_use["chill_effect_mult"], 150. * active(T::CHILL));
    }
}

#[test]
fn spell_pin_uses_only_physical_critical_rolls_and_never_counts_them_twice() {
    let source = ("physical_spell_damage_can_pin_on_critical_hit", 1.);
    let mut b = spell_build(&[Physical, Fire], 100., &[source]);
    b.spell_base.as_mut().unwrap().base_crit_pct = 25.;
    b.scenario.apply_crit_average = true;
    let r = eval_all(b.clone());
    approx(r.skill_use["pin_buildup_hit"], 50.);
    let both = with_mods(
        b.clone(),
        "ordinary",
        &[("support_pin_physical_damage_can_pin", 1.)],
    );
    approx(eval_all(both).skill_use["pin_buildup_hit"], 125.);
    b.scenario.apply_crit_average = false;
    assert!(!eval_all(b).skill_use.contains_key("pin_buildup_hit"));
    let mut attack = weapon_build(100., &[source]);
    attack.weapons[0].base_crit_pct = 100.;
    attack.scenario.apply_crit_average = true;
    assert!(!eval_all(attack).skill_use.contains_key("pin_buildup_hit"));
}

#[test]
fn immobilisation_stacks_once_and_never_grants_a_control_state() {
    use pobr_core::ConditionKey::*;
    let buildup_and_duration = [
        ("hit_damage_immobilisation_multiplier_+%", 20.),
        ("hit_damage_stun_multiplier_+%", 30.),
        ("hit_damage_pin_multiplier_+%", 10.),
        ("hit_damage_freeze_multiplier_+%", 25.),
        (
            "hit_damage_electrocute_multiplier_+%_vs_shocked_enemies",
            50.,
        ),
        ("electrocute_duration_+%", 20.),
        ("pin_duration_+%", 50.),
        ("electrocuted_enemy_damage_taken_+%", 20.),
    ];
    let mut b = spell_build(&[Physical, Lightning], 100., &buildup_and_duration);
    let keys = [StunBuildup, FreezeBuildup, SkillDuration, MainHandAvgHit];
    let run = |b| eval_build(b, &keys);
    let off = run(b.clone());
    common::assert_rejected_stat(
        &off,
        "missing_control_source",
        "hit_damage_pin_multiplier_+%",
    );
    approx(off.metrics[&StunBuildup], 150.);
    approx(off.metrics[&FreezeBuildup], 145.);
    approx(off.metrics[&SkillDuration], 100.);
    approx(off.metrics[&MainHandAvgHit], 200.);
    assert!(!off.skill_use.contains_key("pin_buildup_hit"));
    b.packets.push(jewellery(
        "eligible",
        &[
            ("support_pin_physical_damage_can_pin", 1.),
            ("support_pin_buildup_pin_instead_of_stun", 1.),
            ("base_lightning_damage_can_electrocute", 1.),
        ],
    ));
    let on = checked(run(b.clone()));
    approx(on.metrics[&StunBuildup], 0.);
    approx(on.skill_use["pin_buildup_hit"], 160.);
    approx(on.skill_use["pin_duration_seconds"], 4.5);
    approx(on.skill_use["electrocute_buildup_hit"], 120.);
    approx(on.skill_use["electrocute_duration_seconds"], 6.);
    approx(on.metrics[&MainHandAvgHit], 200.);
    b.scenario
        .conditions
        .extend([EnemyShocked, EnemyElectrocutedByYou]);
    let r = run(b);
    approx(r.skill_use["electrocute_buildup_hit"], 140. * 1.7);
    approx(r.skill_use["pin_buildup_hit"], 140. * 1.6);
    approx(r.metrics[&MainHandAvgHit], 280.);
    let mut b = spell_build(
        &[Fire, Lightning],
        100.,
        &[("all_damage_can_shock", 1.), ("fire_damage_can_shock", 1.)],
    );
    b.active_buffs.push(level_20("OverwhelmingPresencePlayer"));
    b.scenario.enemy_ailment_threshold = Some(1000.);
    b.minion = Some(Default::default());
    for (quality, distance, stun, elemental) in [
        (0, 40., 0.75, 0.76),
        (20, 40., 0.72, 0.73),
        (20, 41., 1., 1.),
    ] {
        b.active_buff_qualities = vec![("OverwhelmingPresencePlayer".into(), quality)];
        b.scenario.enemy_distance = Some(distance);
        let expected = [
            (StunBuildup, 100. / stun),
            (ShockChance, 0.05 / elemental),
            (IgniteMult, 1.),
        ];
        let r = assert_pack(b.clone(), expected);
        assert!(!r.skill_use.contains_key("minion_pin_buildup_mult"));
        if distance == 40. {
            approx(r.skill_use["minion_stun_buildup_mult"], 100. / stun);
            approx(r.skill_use["minion_freeze_buildup_mult"], 100. / elemental);
        }
    }
}

#[test]
fn rage_uses_one_cap_and_culling_uses_the_actual_enemy_rarity() {
    use pobr_core::{ConditionKey::*, ScenarioVar::Rage};
    let rage_mods = [
        ("kill_enemy_on_hit_if_under_10%_life", 1.),
        ("maximum_rage", 10.),
        ("rage_decay_speed_+%", -20.),
        ("rage_loss_delay_ms_+", 1000.),
        ("rage_loss_delay_recovery_rate_+%", 100.),
        ("stun_threshold_+%_per_rage", 2.),
        (
            "support_rage_attack_speed_+%_while_not_at_maximum_rage",
            10.,
        ),
    ];
    let mut b = weapon_build(100., &rage_mods);
    for (rarity, threshold, rage, speed) in [(EnemyRare, 0.1, 41., 1.), (EnemyMagic, 0.2, 39., 1.1)]
    {
        b.scenario.conditions = [rarity].into();
        set_var(&mut b, Rage, rage);
        let capped = rage.min(40.);
        let dps = (100. + capped) * speed / (1. - threshold);
        let expected = [(CombinedDps, dps), (StunThreshold, 1000. + 20. * capped)];
        let r = assert_values(b.clone(), expected);
        approx(r.skill_use["rage_loss_per_second"], 4.);
        approx(r.skill_use["rage_loss_delay_seconds"], 2.5);
    }
}

#[test]
fn elemental_archon_clocks_give_one_spell_buff_after_resources_settle() {
    use pobr_core::ScenarioVar::*;
    let mut b = spell_build(&[Physical, Fire, Lightning, Chaos], 100., &[]);
    b.allocated_passives = vec![27434, 59070, 31773, 41394, 15991];
    b.scenario.enemy_ailment_threshold = Some(100.);
    let keys = [
        MainHandAvgHit,
        FreezeBuildup,
        IgniteChance,
        ShockChance,
        FireRes,
        SelfImmunityCount,
    ];
    let run = |b| pack_eval(b, &keys);
    let off = run(b.clone());
    approx(off.metrics[&MainHandAvgHit], 400.);
    approx(off.metrics[&FireRes], 0.);
    approx(off.metrics[&SelfImmunityCount], 0.);
    assert_complete(&off);
    approx(off.skill_use["archon_duration_seconds"], 13.);
    approx(off.skill_use["archon_recovery_seconds"], 16.);
    set_var(&mut b, SecondsSinceSpendingMaxMana, 12.99);
    let r = run(b.clone());
    for (key, value) in [
        (MainHandAvgHit, 250.),
        (FreezeBuildup, 200.),
        (IgniteChance, 0.5),
        (ShockChance, 0.625),
        (FireRes, 20.),
        (SelfImmunityCount, 1.),
    ] {
        approx(r.metrics[&key], value);
    }
    b.allocated_passives.push(10612);
    approx(checked(run(b.clone())).metrics[&SelfImmunityCount], 3.);
    set_var(&mut b, SecondsSinceSpendingMaxMana, 13.);
    let expired = run(b.clone());
    approx(expired.metrics[&MainHandAvgHit], 400.);
    approx(expired.metrics[&SelfImmunityCount], 0.);
    set_var(&mut b, SecondsSinceSpendingMaxMana, 0.);
    for (age, hit) in [(15.99, 400.), (16., 250.)] {
        set_var(&mut b, SecondsSinceArchonLost, age);
        approx(run(b.clone()).metrics[&MainHandAvgHit], hit);
    }
    b.base_mana = 0.;
    approx(run(b.clone()).metrics[&MainHandAvgHit], 400.);
    b.allocated_passives.extend([42045, 26214]);
    b.base_es = 100.;
    set_var(&mut b, SecondsSinceEsRechargeStart, 0.);
    let r = run(b.clone());
    approx(r.skill_use["archon_recovery_seconds"], 0.);
    approx(r.metrics[&FreezeBuildup], 134.);
    approx(r.metrics[&FireRes], 6.);
    b.spell_base = None;
    b.weapons = vec![main_hand(100., 1., 0.)];
    approx(run(b).metrics[&FireRes], 0.);
}

#[test]
fn enemy_ailment_ownership_and_player_ground_are_independent() {
    use pobr_core::ConditionKey::*;
    let mut fire = spell_build(
        &[Fire],
        100.,
        &[
            ("ignites_apply_fire_resistance_+", -15.),
            (
                "non_skill_base_all_damage_%_to_gain_as_fire_while_on_ground_fire_burn",
                15.,
            ),
        ],
    );
    fire.scenario
        .conditions
        .extend([EnemyIgnited, EnemyOnIgnitedGround]);
    assert_values(fire.clone(), [(MainHandAvgHit, 100.)]);
    fire.scenario.conditions.clear();
    activate(&mut fire, EnemyIgnitedByYou);
    assert_values(fire.clone(), [(MainHandAvgHit, 115.)]);
    activate(&mut fire, OnIgnitedGround);
    assert_values(fire, [(MainHandAvgHit, 115. * 1.15)]);

    let mut pin = weapon_build(
        100.,
        &[
            ("pinned_enemies_have_damage_+%", -25.),
            ("pinned_enemies_have_hex_time_does_not_tick", 1.),
        ],
    );
    pin.active_buffs.push(level_20("DespairPlayer"));
    activate(&mut pin, EnemyPinned);
    let other = checked(pack_eval(pin.clone(), &[PhysMaxHit]));
    assert!(!other.buff_stats["DespairPlayer"].contains_key("infinite_duration"));
    pin.scenario.conditions.clear();
    activate(&mut pin, EnemyPinnedByYou);
    let own = checked(pack_eval(pin, &[PhysMaxHit]));
    approx(own.buff_stats["DespairPlayer"]["infinite_duration"], 1.);
    approx(own.metrics[&PhysMaxHit], other.metrics[&PhysMaxHit] / 0.75);
}

#[test]
fn elemental_windows_affect_enemies_and_fire_trails_do_not_stack_ignites() {
    let duration_mods = [
        ("ignite_shock_chill_duration_+%", -40.),
        (
            "unique_boots_secondary_ground_ignite_while_moving_base_fire_damage_%_of_life",
            20.,
        ),
        ("cannot_use_charms", 1.),
    ];
    let mut b = spell_build(&[Fire], 100., &duration_mods);
    b.scenario.enemy_ailment_threshold = Some(1.);
    for (age, damage) in [(7.99, 40.), (8., 20.)] {
        set_var(
            &mut b,
            pobr_core::ScenarioVar::SecondsSinceIgnitedGroundDropped,
            age,
        );
        let expected = [
            (IgniteDps, damage),
            (ShockDuration, 4.8),
            (FreezeDuration, 4.),
        ];
        let r = assert_values(b.clone(), expected);
        approx(r.skill_use["ignite_duration_seconds"], 3.);
        approx(r.skill_use["chill_duration_seconds"], 4.8);
    }
    let blocked = with_mods(b, "gear", &[("cannot_inflict_elemental_ailments", 1.)]);
    let r = assert_values(
        blocked,
        [(IgniteDps, 0.), (ShockDuration, 0.), (FreezeDuration, 0.)],
    );
    assert!(!r.skill_use.contains_key("ground_ignite_dps"));
}

#[test]
fn counterexample_absent_threshold_and_zero_base_never_assumes_procs() {
    // Without threshold or explicit base chance, even huge hits with +% inc chance do not proc.
    let b = spell_build(
        &[Physical, Fire, Lightning, Chaos],
        1000.,
        &[("ignite_chance_+%", 50.0), ("shock_chance_+%", 50.0)],
    );
    let chances = [IgniteChance, BleedChance, PoisonChance, ShockChance];
    let effects = [IgniteDps, BleedDps, PoisonDps, ShockEffect];
    let r = eval_all(b);
    for metric in chances.into_iter().chain(effects) {
        approx(r.metrics[&metric], 0.);
    }
}

#[test]
fn poe2_threshold_derived_ignite_and_shock_chance_without_explicit_base() {
    // PoE2 threshold formula:
    // Ignite: hit 1000 / threshold 1000 * 20 = 20%; with +50% ignite_chance_+% -> 30%.
    // Shock:  hit 1000 / threshold 1000 * 25 = 25%; with +100% shock_chance_+% -> 50%.
    let scaled = [
        ("ignite_chance_+%", 50.0),
        ("shock_chance_+%", 100.0),
        ("ailment_effect_+%", 50.0),
    ];
    for (stats, ignite, dps, shock, effect) in [
        (&[][..], 0.20, 1000.0 * 0.20 * 0.20, 0.25, 0.20),
        (&scaled, 0.30, 1000.0 * 0.20 * 1.50 * 0.30, 0.50, 0.30),
    ] {
        let mut b = spell_build(&[Fire, Lightning], 1000., stats);
        b.scenario.enemy_ailment_threshold = Some(1000.0);
        for (rate, expected) in [(1., dps), (0., 0.)] {
            b.spell_base.as_mut().unwrap().base_cast_rate = rate;
            let m = eval_all(b.clone()).metrics;
            approx(m[&IgniteChance], ignite);
            approx(m[&IgniteDps], expected);
            approx(m[&ShockChance], shock);
            approx(m[&ShockEffect], effect);
        }
    }
}

#[test]
fn counterexample_faster_burn_accelerates_ignite_only_never_bleed_or_poison() {
    for (extra, bleed, duration, poison) in [
        (None, 300., 8., 200.),
        (Some(("faster_burn_%", 100.)), 300., 8., 200.),
        (
            Some(("damaging_ailments_deal_damage_+%_faster", 50.)),
            450.,
            8. / 1.5,
            300.,
        ),
    ] {
        let mut mods = vec![BLEED_ON_ATTACK, POISON_ON_HIT];
        mods.extend(extra);
        let hit = eval_all(weapon_build(1000., &mods)).metrics;
        approx(hit[&BleedDps], bleed);
        approx(hit[&BleedDuration], duration);
        approx(hit[&PoisonDps], poison);
    }
}

#[test]
fn player_ignite_scales_defences_and_fire_damage_independently_of_the_enemy() {
    use pobr_core::ConditionKey::{EnemyIgnited, WhileIgnited};
    let mut b = spell_build(
        &[Fire],
        100.,
        &[
            ("armour_+%_while_ignited", 50.),
            ("fire_damage_+%_while_ignited", 50.),
            ("base_maximum_fire_damage_resistance_%_while_ignited", 2.),
            ("base_fire_damage_resistance_%", 120.),
        ],
    );
    b.base_armour = 200.;
    activate(&mut b, EnemyIgnited);
    assert_values(
        b.clone(),
        [(Armour, 200.), (FireRes, 75.), (MainHandAvgHit, 100.)],
    );
    activate(&mut b, WhileIgnited);
    assert_values(b, [(Armour, 300.), (FireRes, 77.), (MainHandAvgHit, 150.)]);
}

#[test]
fn critical_magnitude_adds_to_the_same_ailment_only_on_critical_hits() {
    for (crit, bleed, poison) in [(0., 300., 200.), (100., 900., 400.)] {
        let mut b = weapon_build(
            1000.,
            &[
                BLEED_ON_ATTACK,
                POISON_ON_HIT,
                ("critical_hit_bleeding_effect_+%", 50.),
            ],
        );
        b.weapons[0].base_crit_pct = crit;
        b.scenario.apply_crit_average = true;
        assert_values(b, [(BleedDps, bleed), (PoisonDps, poison)]);
    }
    for (crit, inc, ignite, shock) in [
        (0., 0., 200., 0.2),
        (50., 0., 500., 0.3),
        (100., 100., 1200., 0.6),
    ] {
        let ailment_chances = [
            ("base_chance_to_ignite_%", 100.),
            ("base_chance_to_shock_%", 100.),
            ("ailment_effect_+%", inc),
            ("critical_hit_damaging_ailment_effect_+%", 100.),
            ("shock_effect_+%_with_critical_strikes", 50.),
            ("non_damaging_ailment_effect_+%_with_critical_strikes", 50.),
        ];
        let mut b = spell_build(&[Fire, Lightning], 1000., &ailment_chances);
        let spell = b.spell_base.as_mut().unwrap();
        spell.base_crit_pct = crit;
        spell.base_cast_rate = 0.2;
        b.scenario.apply_crit_average = true;
        for threshold in [Some(1000.), None] {
            b.scenario.enemy_ailment_threshold = threshold;
            let r = eval_all(b.clone());
            approx(r.metrics[&IgniteDps], ignite);
            approx(r.metrics[&ShockEffect], shock);
            approx(r.skill_use["critical_chill_effect_mult"], 150. + inc);
        }
    }
}

#[test]
fn ignite_scales_with_base_chance_effect_faster_burn_and_enemy_res() {
    let ignite_mods = [
        ("base_chance_to_ignite_%", 50.0),
        ("base_ignite_effect_+%", 100.0),
        ("faster_burn_%", 50.0),
    ];
    let mut b = spell_build(&[Fire], 1000., &ignite_mods);
    // 1000 * 0.20 * 2.0 (effect) * 1.5 (faster burn) * 0.5 (chance) = 300.0
    let boosted = eval_all(b.clone()).metrics;
    approx(boosted[&IgniteChance], 0.50);
    approx(boosted[&IgniteDps], 300.0);
    b.scenario.enemy_resists[Fire.idx()] = 50.0;
    approx(eval_all(b).metrics[&IgniteDps], 150.0);
}

#[test]
fn lightning_can_ignite_and_bleed_aggravate_and_conversion_flags() {
    let mut b_lit = spell_build(&[Lightning], 1000., &[("base_chance_to_ignite_%", 100.0)]);
    approx(eval_all(b_lit.clone()).metrics[&IgniteDps], 0.0);
    b_lit
        .packets
        .push(jewellery("lci", &[("lightning_damage_can_ignite", 1.0)]));
    approx(eval_all(b_lit).metrics[&IgniteDps], 200.0);

    let crimson = weapon_build(
        1000.,
        &[
            BLEED_ON_ATTACK,
            ("keystone_crimson_assault", 1.),
            ("bleed_duration_+%", 50.),
            ("faster_bleed_%", 25.),
            POISON_ON_HIT,
        ],
    );
    assert_values(
        crimson,
        [
            (BleedDps, 300. * 2. * 1.5 * 1.25),
            (BleedDuration, 1.5 / 1.25),
            (PoisonDps, 200.),
        ],
    );

    // An on-hit roll can aggravate an existing bleed, not the new one.
    use pobr_core::ConditionKey::{BleedAggravated, EnemyMoving};
    let aggravation = [
        BLEED_ON_ATTACK,
        ("base_aggravate_bleeding_on_attack_hit_chance_%", 100.),
    ];
    let mut bleed = weapon_build(1000., &aggravation);
    for (conditions, dps) in [
        (&[][..], 300.),
        (&[EnemyMoving], 600.),
        (&[BleedAggravated], 600.),
        (&[EnemyMoving, BleedAggravated], 600.),
    ] {
        bleed.scenario.conditions = conditions.iter().copied().collect();
        let r = eval_all(bleed.clone());
        approx(r.metrics[&BleedDps], dps);
        approx(r.metrics[&BleedDuration], 8.);
        approx(r.skill_use["aggravate_on_hit_pct"], 100.);
    }
    let aggravation = [
        BLEED_ON_ATTACK,
        ("aggravate_bleeding_older_than_ms_on_hit", 1000.),
        ("base_aggravate_bleeding_when_inflicted_chance_%", 50.),
    ];
    let mut aged = weapon_build(1000., &aggravation);
    let mut jagged = aged.clone();
    common::add_stat(
        &mut jagged,
        "ground",
        "aggravate_bleeding_when_inflicted_vs_enemies_on_jagged_ground_chance_%",
        20.,
    );
    approx(eval_all(jagged.clone()).metrics[&BleedDps], 450.);
    common::activate(&mut jagged, pobr_core::ConditionKey::EnemyOnJaggedGround);
    approx(eval_all(jagged).metrics[&BleedDps], 510.);
    for (age, chance) in [(1., None), (1.01, Some(&100.))] {
        set_var(&mut aged, pobr_core::ScenarioVar::EnemyBleedAge, age);
        let r = eval_all(aged.clone());
        approx(r.metrics[&BleedDps], 450.);
        assert_eq!(r.skill_use.get("aggravate_on_hit_pct"), chance);
    }

    let bleed_from_poison = ("base_bleed_chance_is_poison_chance_instead", 1.);
    let poison_from_bleed = ("base_poison_chance_is_bleed_chance_instead", 1.);
    let original = weapon_build(
        1000.,
        &[("bleed_on_hit_with_attacks_%", 60.), bleed_from_poison],
    );
    let mut b2p_slow = with_mods(original.clone(), "swap", &[poison_from_bleed]);
    // With only the first replacement, both use the original zero poison chance.
    assert_values(original, [(BleedChance, 0.), (PoisonChance, 0.)]);
    // At 1.0 APS over 4s duration, 60% chance sustains min(2.4, 1.0) = 1.0 stack (200 DPS).
    let b2p_fast = eval_all(b2p_slow.clone()).metrics;
    approx(b2p_fast[&BleedChance], 0.0);
    approx(b2p_fast[&BleedDps], 0.0);
    approx(b2p_fast[&PoisonChance], 0.60);
    approx(b2p_fast[&PoisonDps], 200.0);
    // At 0.25 APS (1 hit per 4s poison duration), 60% chance sustains 0.60 stacks (120 DPS).
    b2p_slow.weapons[0].base_aps = 0.25;
    approx(eval_all(b2p_slow).metrics[&PoisonDps], 120.0);

    // Each destination reads its source's original base, including local weapon chance.
    let mut base = weapon_build(100., &[("base_chance_to_poison_on_hit_%", 20.)]);
    base.packets.push(common::item_pkt(
        "weapon",
        pobr_core::SlotKind::WeaponMain,
        &[("local_chance_to_bleed_on_hit_%", 60., true)],
    ));
    for (stat, bleed, poison) in [(bleed_from_poison, 0.2, 0.2), (poison_from_bleed, 0.6, 0.6)] {
        let r = eval_all(with_mods(base.clone(), "replace", &[stat]));
        approx(r.metrics[&BleedChance], bleed);
        approx(r.metrics[&PoisonChance], poison);
    }
    base.weapons[0].base_aps = 0.25;
    base.skill_level = Some(level_20("GasArrowPlayer"));
    common::link_main_support(&mut base, "SupportMaladyPlayer");
    let r = checked(pack_eval(base, ALL_METRICS));
    approx(r.metrics[&BleedChance], 0.2);
    approx(r.metrics[&PoisonChance], 0.6);
    approx(r.metrics[&PoisonDps], 94. * 0.2 * 0.6);
}

#[test]
fn poison_sources_distinguish_hits_gas_and_spread() {
    let ailment_flags = [
        ("global_bleed_on_hit", 1.),
        ("global_poison_on_hit", 1.),
        ("poisons_you_inflict_can_stack_infintely", 1.),
    ];
    let b = weapon_build(100., &ailment_flags);
    assert_values(b, [(BleedChance, 1.), (PoisonChance, 1.), (PoisonDps, 80.)]);
    let part = |id, index, mods: &[(&str, f64)]| {
        let mut b = weapon_build(100., mods);
        b.skill_level = Some(level_20(id));
        b.skill_set_index = index;
        pack_eval(b, ALL_METRICS)
    };
    let extra = [(common::EXTRA_POISON_STACKS, 2.)];
    for (id, damage, stacks) in [
        ("GasArrowPlayer", 779., 1.),
        ("AcidicConcoctionPlayer", 320. * 6.53, 1.),
        ("PoisonBurstArrowPlayer", 274., 3.),
    ] {
        let r = part(id, 1, &extra);
        approx(r.metrics[&PoisonDps], damage * 0.2 * stacks);
        approx(r.metrics[&CombinedDps], r.metrics[&PoisonDps]);
        approx(r.skill_use["poison_active_stacks"], stacks);
    }
    let knives = "PestilentVolleyPlayer";
    for index in [0, 1, 3] {
        let r = part(
            knives,
            index,
            &[POISON_ON_HIT, ("poison_on_critical_strike", 1.)],
        );
        approx(r.metrics[&PoisonChance], 0.);
        approx(r.metrics[&PoisonDps], 0.);
    }
    let spread = part(knives, 2, &[]);
    common::assert_rejected_stat(
        &spread,
        "complex_mechanic",
        "display_fake_attack_hit_gas_poison",
    );
    approx(spread.metrics[&CombinedDps], 0.);
}

#[test]
fn reflected_ignite_uses_one_application_and_the_players_fire_resistance() {
    let mut b = spell_build(
        &[Fire],
        100.,
        &[
            ("ignites_reflected_to_self", 1.),
            ("base_chance_to_ignite_%", 50.),
            ("base_fire_damage_resistance_%", 25.),
            ("base_self_ignite_duration_-%", 50.),
            ("faster_burn_%", 25.),
        ],
    );
    b.scenario.enemy_resists[Fire.idx()] = 60.;
    let r = assert_values(b.clone(), [(IgniteDps, 5.), (FireRes, 25.)]);
    let row = &r.self_effects["ignite"];
    approx(row["reflected_dps_per_stack"], 20. * 1.25 * 0.75);
    approx(row["reflected_duration_seconds"], 5. / 1.25 * 0.5);
    let immune = with_mods(b, "immune", &[("base_cannot_be_ignited", 1.)]);
    let blocked = assert_values(immune, [(IgniteDps, 5.)]);
    approx(
        blocked.self_effects["ignite"]["reflected_dps_per_stack"],
        0.,
    );
}

#[test]
fn reflected_poison_uses_the_players_mitigation_and_observed_stacks() {
    use pobr_core::ScenarioVar::{PoisonStacksOnEnemy, PoisonStacksOnSelf};
    let reflected_poison = [
        POISON_ON_HIT,
        ("poison_reflected_to_self", 1.),
        ("chaos_damage_resistance_%_per_poison_stack", 10.),
        ("damage_+%_per_poison_up_to_75%", 30.),
        ("movement_speed_+%_per_poison_up_to_50%", 20.),
        ("self_poison_duration_+%", -25.),
    ];
    let mut b = weapon_build(100., &reflected_poison);
    b.scenario.enemy_resists[Chaos.idx()] = 50.;
    set_var(&mut b, PoisonStacksOnEnemy, 9.);
    for (count, hit, speed, taken) in [(0., 100., 100., 20.), (3., 175., 150., 24.5)] {
        set_var(&mut b, PoisonStacksOnSelf, count);
        let expected = [
            (MainHandAvgHit, hit),
            (PoisonDps, hit * 0.1),
            (MovementSpeed, speed),
        ];
        let r = assert_values(b.clone(), expected);
        approx(r.self_effects["poison"]["reflected_dps_per_stack"], taken);
        approx(r.self_effects["poison"]["reflected_duration_seconds"], 3.);
    }
    b.weapons[0].base_aps = 0.;
    let idle = assert_values(b, [(PoisonDps, 0.)]);
    approx(idle.self_effects["poison"]["reflected_dps_per_stack"], 24.5);
}

#[test]
fn reflected_poison_can_apply_without_dealing_damage() {
    for (protection, count, applies) in [
        (("cannot_be_poisoned", 1.), 1., false),
        (("base_avoid_poison_%", 100.), 0., false),
        (("base_unaffected_by_poison", 1.), 0., true),
        (("keystone_chaos_inoculation", 1.), 1., true),
    ] {
        let b = weapon_build(
            100.,
            &[POISON_ON_HIT, ("poison_reflected_to_self", 1.), protection],
        );
        let r = assert_values(b, [(SelfImmunityCount, count), (PoisonDps, 20.)]);
        let row = &r.self_effects["poison"];
        approx(row["reflected_dps_per_stack"], 0.);
        assert_eq!(
            row.get("reflected_duration_seconds").copied(),
            applies.then_some(4.)
        );
    }
}

#[test]
fn current_actions_are_distinct_from_recent_actions() {
    use pobr_core::ConditionKey::*;
    let stats = [
        ("base_slow_potency_+%", -20.),
        ("slows_have_no_potency_on_you_while_dodge_rolling", 1.),
        ("attack_damage_+%_if_been_heavy_stunned_recently", 25.),
    ];
    for (action, hit, slow) in [
        (DodgeRolledRecently, 100., 80.),
        (DodgeRolling, 100., 0.),
        (HeavyStunnedRecently, 125., 80.),
    ] {
        let mut b = weapon_build(100., &stats);
        activate(&mut b, action);
        let r = assert_values(b, [(MainHandAvgHit, hit)]);
        approx(r.self_effects["slow"]["effect_mult"], slow);
    }
}

#[test]
fn self_curses_respect_magnitude_and_immunity() {
    for (immune, res, hit) in [(0., -22., 110.), (1., 0., 100.)] {
        let curse_mods = [
            ("you_are_cursed_with_despair", 1.),
            ("curse_effect_on_self_+%", -25.),
            ("damage_+%_per_active_curse_on_self", 10.),
            ("immune_to_curses", immune),
        ];
        let b = weapon_build(100., &curse_mods);
        assert_values(b, [(ChaosRes, res), (MainHandAvgHit, hit)]);
    }
}

#[test]
fn curse_time_only_changes_slowed_recipients() {
    let chains = "TemporalChainsPlayer";
    let ailment_mods = [
        POISON_ON_HIT,
        ("poison_reflected_to_self", 1.),
        ("base_elemental_status_ailment_duration_+%", 25.),
        ("enemies_chaos_resistance_%_while_cursed", -3.),
    ];
    let mut base = weapon_build(100., &ailment_mods);
    base.active_buffs = vec![level_20("ElementalWeaknessPlayer"), level_20(chains)];
    let overrides = [
        ("number_of_additional_curses_allowed", 1.),
        ("unique_no_curse_delay", 1.),
        ("curse_effect_+%", 300.),
    ];
    let hex = [("keystone_hex_master", 1.)];
    for (stats, speed, delay, cap) in [
        (&[][..], 1., 1., 1.),
        (&hex[..], 0.75, 2., 2.),
        (&overrides[..], 0.25, 0., 2.),
    ] {
        let expected = [
            (CurseDelayMult, 100. * delay),
            (BleedDuration, 8. / speed),
            (ShockDuration, 10. / speed),
            (PoisonDps, 20.6),
        ];
        let r = assert_pack(with_mods(base.clone(), "curse", stats), expected);
        approx(r.buff_stats[chains]["curse_delay_seconds"], 1.5 * delay);
        approx(r.buff_stats[chains]["duration_seconds"], 9.);
        approx(r.skill_use["curse_limit"], cap);
        approx(r.skill_use["poison_duration_seconds"], 4. / speed);
        approx(r.self_effects["poison"]["reflected_duration_seconds"], 4.);
    }
}

#[test]
fn poison_stack_doubling_follows_flat_limits_and_observed_target_state() {
    let mods = [
        ("chance_to_poison_on_hit_with_attacks_%", 100.),
        (common::EXTRA_POISON_STACKS, 1.),
        ("double_number_of_poison_you_can_inflict", 1.),
        ("pathfinder_poison_duration_+%_final", -50.),
        ("poison_effect_+%_vs_non_poisoned_enemies", 60.),
    ];
    let mut b = weapon_build(100., &mods);
    b.weapons[0].base_aps = 3.;
    // Six potential applications in two seconds, capped at (1 + 1) * 2.
    approx(eval_all(b.clone()).metrics[&PoisonDps], 128.);
    set_var(&mut b, pobr_core::ScenarioVar::PoisonStacksOnEnemy, 1.);
    approx(eval_all(b.clone()).metrics[&PoisonDps], 80.);
    b.weapons[0].base_aps = 1.;
    approx(eval_all(b).metrics[&PoisonDps], 40.);
    approx(
        eval_all(spell_build(&[Physical], 100., &mods)).metrics[&PoisonChance],
        0.,
    );
}

#[test]
fn non_channelled_spell_bonuses_use_whole_life_steps_and_offensive_context() {
    use pobr_core::{ConditionKey as C, ScenarioVar as V};
    let mut b = spell_build(
        &[Fire],
        100.,
        &[
            (
                "spell_damage_+%_per_100_max_life_with_non_channelling_skills",
                7.,
            ),
            (
                "spell_critical_strike_chance_+%_per_100_max_life_with_non_channelling_skills",
                1.,
            ),
            (
                "spell_ailment_magnitude_+%_per_100_max_life_with_non_channelling_skills",
                3.,
            ),
            (
                "critical_strike_multiplier_+_per_enemy_pinned_in_past_8_seconds",
                10.,
            ),
            ("base_spirit", 29.),
            ("spell_damage_+%_per_10_spirit", 15.),
            ("base_chance_to_ignite_%", 100.),
            (
                "ignites_you_inflict_on_blinded_targets_deal_damage_+%_faster",
                50.,
            ),
            ("cast_speed_+%_while_chilled", 10.),
        ],
    );
    b.base_life = 1099.;
    b.spell_base.as_mut().unwrap().base_crit_pct = 10.;
    b.scenario.apply_crit_average = false;
    set_var(&mut b, V::EnemiesPinnedLastEightSeconds, 7.);
    activate(&mut b, C::WhileChilled);
    activate(&mut b, C::EnemyBlinded);
    assert_values(
        b.clone(),
        [
            (MainHandAvgHit, 200.),
            (CritChance, 0.11),
            (CritMult, 2.5),
            (IgniteDps, 78.),
            (CombinedAps, 1.1),
        ],
    );
    b.active_skill_types.push("Channel".into());
    set_var(&mut b, V::EnemiesPinnedLastEightSeconds, 2.);
    assert_values(
        b,
        [
            (MainHandAvgHit, 130.),
            (CritChance, 0.1),
            (CritMult, 2.2),
            (IgniteDps, 39.),
        ],
    );
}

#[test]
fn all_damage_can_poison_and_stack_limit_and_faster_poison() {
    // Elemental hit with all_damage_can_poison + +2 additional poison stacks (cap=3) + 100% chance:
    // 1000 fire spell hit at 1.0 cast/s, 4s poison dur -> min(1.0*1.0*4.0, 3.0) = 3 stacks.
    // Per stack = 1000 * 0.20 = 200 -> 3 stacks = 600 DPS.
    let mut mods = vec![
        POISON_ON_HIT,
        ("all_damage_can_poison", 1.),
        (common::EXTRA_POISON_STACKS, 2.),
    ];
    let fire = |mods: &[(&str, f64)]| eval_all(spell_build(&[Fire], 1000., mods)).metrics;
    let psn = fire(&mods);
    approx(psn[&PoisonChance], 1.0);
    approx(psn[&PoisonDps], 600.0);

    // Resistance changes belong to the target, but ignoring resistance on hit does not.
    use pobr_core::ConditionKey;
    let zero = "enemies_in_presence_have_no_chaos_resistance";
    let mark = "marked_enemy_damage_taken_+%";
    for (stat, marked, hit, poison) in [
        (("hits_ignore_enemy_chaos_resistance", 1.), false, 100., 10.),
        ((zero, 1.), false, 100., 20.),
        ((mark, 10.), false, 50., 10.),
        ((mark, 10.), true, 55., 11.),
    ] {
        let mut b = spell_build(&[Chaos], 100., &[POISON_ON_HIT, stat]);
        activate(&mut b, ConditionKey::EnemyInPresence);
        if marked {
            activate(&mut b, ConditionKey::EnemyMarked);
        }
        b.scenario.enemy_resists[Chaos.idx()] = 50.;
        assert_values(b, [(MainHandAvgHit, hit), (PoisonDps, poison)]);
    }

    // +100% faster_poison_% doubles per-stack DPS (400) and halves duration (2s -> 2 stacks at 1 APS)
    // => 400 * 2 = 800 DPS.
    mods.push(("faster_poison_%", 100.));
    approx(fire(&mods)[&PoisonDps], 800.0);
}

#[test]
fn the_strongest_ailments_rank_critical_and_normal_rolls_together() {
    let rolls = |lo, hi, aps, crit| {
        let mut b = weapon_build(lo, &[POISON_ON_HIT]);
        b.weapons[0] = main_hand(lo, aps, crit);
        b.weapons[0].base_phys_max = hi;
        b.scenario.apply_crit_average = true;
        b
    };
    // Among four 100-200 rolls a critical always wins. With j critical hits the
    // best of them averages 2 * (100 + 100j / (j + 1)). No critical gives 180.
    let mixed = 202.734625;
    let mut ends = rolls(100., 200., 1., 0.);
    let only_ends = "local_damage_roll_always_min_or_max";
    ends.packets.push(common::local_roll(
        "ends",
        pobr_core::SlotKind::WeaponMain,
        only_ends,
        1.,
    ));
    for (mut b, extra, total) in [
        (rolls(100., 200., 1., 0.), 0., 180.),
        (ends, 0., 200. - 100. / 16.), // Only four low rolls in a row miss the maximum.
        (rolls(100., 200., 1., 0.), 1., 180. + 160.),
        (rolls(100., 200., 1., 5.), 0., mixed),
        // Two rolls on [0,100] or [0,200]. Like pairs average 100, mixed pairs 325/3.
        (rolls(0., 100., 0.5, 50.), 0., (100. + 325. / 3.) / 2.),
        // The best two include 0/1/2 critical hits with probabilities 1/16, 4/16, 11/16.
        (rolls(100., 100., 1., 50.), 1., 200. + 100. * 26. / 16.),
    ] {
        if extra > 0. {
            common::add_stat(&mut b, "second", common::EXTRA_POISON_STACKS, extra);
        }
        approx(eval_all(b).metrics[&PoisonDps], total * 0.2);
    }
    // Four guaranteed Ignites compete for one slot over five seconds.
    let mut b = rolls(100., 200., 0.8, 5.);
    b.scenario.enemy_ailment_threshold = Some(100.);
    let fire = [
        ("base_chance_to_ignite_%", 100.),
        ("all_damage_can_ignite", 1.),
    ];
    approx(
        eval_all(with_mods(b, "fire", &fire)).metrics[&IgniteDps],
        mixed * 0.2,
    );
}

#[test]
fn rejected_pin_effect_is_not_double_rejected_and_bleed_uses_enemy_phys_res_once() {
    // Stage 2 rejects missing nearby_enemies; Stage 4 must skip it rather than underflow modeled_slots.
    let b = weapon_build(
        100.,
        &[(
            "hit_damage_pin_multiplier_+%_while_there_no_enemies_surrounding_you",
            50.,
        )],
    );
    let r = eval_build(b, &[MainHandAvgHit]);
    assert!(!r.complete);
    assert_eq!(r.coverage_gate.modeled_slots, 0);
    assert_eq!(r.coverage_gate.unsupported.len(), 1);
    assert_eq!(
        r.coverage_gate.unsupported[0].reason,
        "missing_scenario_input:nearby_enemies"
    );

    // Enemy physical DR in enemy_resists[0] applies once to Bleed DoT (never double-counted).
    let mut bleed = weapon_build(100., &[("bleed_on_hit_with_attacks_%", 100.)]);
    let base_bleed = checked(eval_build(bleed.clone(), &[BleedDps])).metrics[&BleedDps];
    bleed.scenario.enemy_resists[0] = 40.;
    let r_bleed = checked(eval_build(bleed, &[MainHandAvgHit, BleedDps]));
    approx(r_bleed.metrics[&MainHandAvgHit], 60.);
    approx(r_bleed.metrics[&BleedDps], base_bleed * 0.6);
}

#[test]
fn blackflame_chaos_ignite_double_flammability_cover_in_ash_and_local_opening_ignite() {
    use pobr_core::{ConditionKey::*, ScenarioVar::*, SlotKind::*, WeaponSpec};

    // Blackflame Covenant converts 100% Fire -> Chaos on Fire Spells, lets Chaos hit build Flammability,
    // and deals Chaos Ignite DoT (mitigated by enemy Chaos res, not Fire res).
    let mut fire_sp = spell_build(
        &[Fire],
        100.,
        &[("keystone_fire_spells_become_chaos_spells", 1.)],
    );
    fire_sp.scenario.enemy_resists = [0., 75., 0., 0., 0.];
    fire_sp.scenario.enemy_ailment_threshold = Some(200.);
    let r_bf = checked(eval_build(
        fire_sp,
        &[MainHandAvgHit, IgniteChance, IgniteDps],
    ));
    // 100 Chaos hit vs 0% Chaos res = 100.0; flammability = 100/200 * 20 = 10%;
    // single-hit expected Chaos Ignite DPS = 100 * 0.20 * 0.10 = 2.0 (not 0.5 vs 75% Fire res).
    approx(r_bf.metrics[&MainHandAvgHit], 100.);
    approx(r_bf.metrics[&IgniteChance], 0.10);
    approx(r_bf.metrics[&IgniteDps], 2.);

    // Ineligible: a non-Fire Chaos Spell (like Chaos Bolt) never gains Fire-Spell Chaos Flammability.
    let mut chaos_sp = spell_build(
        &[Chaos],
        100.,
        &[("keystone_fire_spells_become_chaos_spells", 1.)],
    );
    chaos_sp.scenario.enemy_ailment_threshold = Some(200.);
    let r_chaos_sp = checked(eval_build(chaos_sp, &[IgniteChance, IgniteDps]));
    approx(r_chaos_sp.metrics[&IgniteChance], 0.);
    approx(r_chaos_sp.metrics[&IgniteDps], 0.);

    // Blackflame ring (`base_ignite_deals_chaos_instead`): Fire attack hit stays Fire, Ignite deals Chaos DoT.
    let mut ring = weapon_build(
        100.,
        &[
            (
                "active_skill_base_physical_damage_%_to_convert_to_fire",
                100.,
            ),
            ("base_chance_to_ignite_%", 100.),
            ("base_ignite_deals_chaos_instead", 1.),
        ],
    );
    ring.scenario.enemy_resists = [0., 75., 0., 0., -25.];
    let r_ring = checked(eval_build(ring, &[MainHandAvgHit, IgniteChance, IgniteDps]));
    approx(r_ring.metrics[&MainHandAvgHit], 25.);
    approx(r_ring.metrics[&IgniteChance], 1.);
    // 100 pre-mitigation Fire * 0.20 * 1.25 (-25% Chaos res) = 25.0 DPS (not 5.0 vs 75% Fire res).
    approx(r_ring.metrics[&IgniteDps], 25.);

    // Doubled Flammability (`chance_to_ignite_is_doubled`, idempotent) + PoE2 Cover in Ash (+100% target Flammability).
    let mut ash = spell_build(
        &[Fire],
        100.,
        &[
            ("chance_to_ignite_is_doubled", 1.),
            ("fire_skills_cover_in_ash_for_x_seconds_on_hit", 4.),
        ],
    );
    ash.packets.push(jewellery(
        "dup_double",
        &[("chance_to_ignite_is_doubled", 1.)],
    ));
    ash.scenario.enemy_ailment_threshold = Some(200.);
    let r_first = checked(eval_build(ash.clone(), &[IgniteChance]));
    // First hit before Cover in Ash lands: 10% * 2 (idempotent flag) = 20%.
    approx(r_first.metrics[&IgniteChance], 0.20);
    approx(r_first.skill_use["cover_in_ash_on_hit_pct"], 100.);
    approx(r_first.skill_use["cover_in_ash_duration_seconds"], 4.);

    set_var(&mut ash, SecondsSinceHitOnTarget, 2.);
    let r_after = checked(eval_build(ash, &[IgniteChance]));
    assert!(r_after.derived_conditions.contains(&EnemyCoveredInAsh));
    // Subsequent hit within 4s: 10% * 2 (doubled) * 2 (Covered in Ash) = 40%.
    approx(r_after.metrics[&IgniteChance], 0.40);

    // Non-Fire skills do not inflict Cover in Ash from `fire_skills_cover_in_ash_for_x_seconds_on_hit`.
    let non_fire = checked(eval_build(
        spell_build(
            &[Lightning],
            100.,
            &[("fire_skills_cover_in_ash_for_x_seconds_on_hit", 4.)],
        ),
        &[MainHandAvgHit],
    ));
    assert!(!non_fire.skill_use.contains_key("cover_in_ash_on_hit_pct"));

    // Per-weapon `local_always_ignite_on_full_life`: only the bearing hand always ignites on full life.
    let mut dual_ign = BuildSpec {
        weapons: vec![
            main_hand(100., 1., 0.),
            WeaponSpec {
                slot: WeaponOff,
                ..main_hand(250., 1., 0.)
            },
        ],
        packets: vec![
            jewellery(
                "conv",
                &[(
                    "active_skill_base_physical_damage_%_to_convert_to_fire",
                    100.,
                )],
            ),
            common::local_roll("mh_ign", WeaponMain, "local_always_ignite_on_full_life", 1.),
        ],
        ..Default::default()
    };
    let r_no_full = checked(eval_build(dual_ign.clone(), &[IgniteChance, IgniteDps]));
    approx(r_no_full.metrics[&IgniteChance], 0.);
    approx(r_no_full.metrics[&IgniteDps], 0.);

    activate(&mut dual_ign, EnemyFullLife);
    let r_full = checked(eval_build(dual_ign, &[IgniteChance, IgniteDps]));
    approx(r_full.metrics[&IgniteChance], 1.);
    // Only main hand (100 Fire -> 20.0 Ignite DPS) ignites; off-hand (250 Fire) has 0% ignite chance.
    approx(r_full.metrics[&IgniteDps], 20.);
}

#[test]
fn wither_on_hit_surpassing_threshold_infinite_expiry_curses_and_corrosion_break() {
    use pobr_core::{ConditionKey::*, SlotKind::WeaponMain};

    // Surpassing Wither from Chaos hit threshold + flat Wither stacks + overridden duration + Ignite infinite expiry.
    let mut wither = spell_build(
        &[Chaos],
        1500.,
        &[
            (
                "withered_on_hit_chance_%_for_every_100%_target_ailment_threshold_dealt_as_chaos_damage",
                175.,
            ),
            ("wither_on_hit_chance_rollovercapped", 1.),
            ("support_withered_base_duration_ms", 4000.),
            ("enemies_you_ignite_wither_does_not_expire", 1.),
        ],
    );
    wither.scenario.enemy_ailment_threshold = None;
    let r_no_thresh = eval_build(wither.clone(), &[MainHandAvgHit]);
    assert!(!r_no_thresh.complete);
    assert_eq!(
        r_no_thresh.coverage_gate.unsupported[0].reason,
        "missing_scenario_input:enemy_ailment_threshold"
    );
    wither.scenario.enemy_ailment_threshold = Some(0.);
    assert_eq!(
        eval_build(wither.clone(), &[MainHandAvgHit])
            .coverage_gate
            .unsupported[0]
            .reason,
        "missing_scenario_input:enemy_ailment_threshold"
    );

    // Non-hitting skills fail closed on WitherStacksOnHit, WitherThresholdChance, and SurpassingWither.
    for stat in [
        "apply_x_wither_on_hit",
        "withered_on_hit_chance_%_for_every_100%_target_ailment_threshold_dealt_as_chaos_damage",
        "wither_on_hit_chance_rollovercapped",
    ] {
        let mut no_hit = spell_build(&[Chaos], 100., &[(stat, 1.)]);
        no_hit.deals_no_hit_damage = true;
        no_hit.scenario.enemy_ailment_threshold = Some(1000.);
        common::assert_rejected_stat(
            &eval_build(no_hit, &[CombinedDps]),
            "unexecuted_mod_key",
            stat,
        );
    }

    wither.scenario.enemy_ailment_threshold = Some(1000.);
    let r_w1 = checked(eval_build(wither.clone(), &[MainHandAvgHit]));
    // 1500 / 1000 * 175% = 262.5% => 100% chance on hit, 2.625 expected stacks with rollover, 4.0s duration.
    approx(r_w1.skill_use["wither_on_hit_pct"], 100.);
    approx(r_w1.skill_use["expected_wither_per_hit"], 2.625);
    approx(r_w1.skill_use["wither_duration_seconds"], 4.);
    assert!(!r_w1.skill_use.contains_key("wither_infinite_duration"));

    wither.packets.push(common::skill_pkt(
        "cb_wither",
        "WeaponGrantedChaosboltPlayer",
        &[
            ("apply_x_wither_on_hit", 2.),
            ("active_skill_withered_base_duration_ms", 10_000.),
        ],
    ));
    let r_w2 = checked(eval_build(wither.clone(), &[MainHandAvgHit]));
    approx(r_w2.skill_use["expected_wither_per_hit"], 4.625);
    approx(r_w2.skill_use["wither_duration_seconds"], 10.);

    activate(&mut wither, EnemyIgnited);
    let r_winf = checked(eval_build(wither, &[MainHandAvgHit]));
    approx(r_winf.skill_use["wither_infinite_duration"], 1.);
    assert!(!r_winf.skill_use.contains_key("wither_duration_seconds"));

    // Ambushing Dagger Wither on Hit requires both Dagger weapon class and Ambushing condition;
    // both wither_on_hit_pct and expected_wither_per_hit remain strictly per landed hit when hit_chance < 1.0.
    let mut dagger = weapon_build(
        100.,
        &[("withered_on_hit_%_chance_with_ambushing_dagger_skills", 50.)],
    );
    dagger.equipped_bases = vec![(
        WeaponMain,
        "Metadata/Items/Weapons/OneHandWeapons/Daggers/FourDagger1".into(),
    )];
    dagger.skip_base_implicits = true;
    let r_no_amb = checked(pack_eval(dagger.clone(), &[MainHandAvgHit]));
    assert!(!r_no_amb.skill_use.contains_key("wither_on_hit_pct"));

    activate(&mut dagger, Ambushing);
    let r_amb = checked(pack_eval(dagger.clone(), &[MainHandAvgHit]));
    approx(r_amb.skill_use["wither_on_hit_pct"], 50.);
    approx(r_amb.skill_use["expected_wither_per_hit"], 0.5);
    approx(r_amb.skill_use["wither_duration_seconds"], 4.);

    let mut evasive = dagger.clone();
    evasive.scenario.enemy_evasion = Some(3000.);
    let r_evasive = checked(pack_eval(evasive, &[MainHandAvgHit]));
    assert!(r_evasive.metrics[&MainHandAvgHit] < r_amb.metrics[&MainHandAvgHit]);
    approx(r_evasive.skill_use["wither_on_hit_pct"], 50.);
    approx(r_evasive.skill_use["expected_wither_per_hit"], 0.5);

    dagger.equipped_bases[0].1 =
        "Metadata/Items/Weapons/OneHandWeapons/OneHandSwords/FourOneHandSword10Endgame".into();
    let r_sword = checked(pack_eval(dagger, &[MainHandAvgHit]));
    assert!(!r_sword.skill_use.contains_key("wither_on_hit_pct"));

    // Curses never expire (`curses_never_expire`): sets infinite_duration on Curse buffs without non-finite metrics.
    let mut curse = weapon_build(100., &[("curses_never_expire", 1.)]);
    curse.active_buffs = vec![level_20("DespairPlayer")];
    let r_curse = pack_eval(curse, &[CombinedDps]);
    approx(r_curse.skill_use["curses_never_expire"], 1.);
    approx(r_curse.buff_stats["DespairPlayer"]["infinite_duration"], 1.);
    assert!(!r_curse.buff_stats["DespairPlayer"].contains_key("duration_seconds"));

    // Corrosion (`armour_break_for_%_of_poison_damage_over_poison_duration`): scales with Poison DPS and ArmourBreakAmount.
    let mut corrosion = weapon_build(
        100.,
        &[
            POISON_ON_HIT,
            (
                "armour_break_for_%_of_poison_damage_over_poison_duration",
                30.,
            ),
            ("armour_break_amount_+%", 50.),
        ],
    );
    let r_corr = checked(eval_build(corrosion.clone(), &[PoisonDps]));
    let expected_rate = r_corr.metrics[&PoisonDps] * 0.30 * 1.50;
    approx(
        r_corr.skill_use["poison_armour_break_per_second"],
        expected_rate,
    );
    approx(
        r_corr.skill_use["poison_armour_break_total"],
        expected_rate * r_corr.skill_use["poison_duration_seconds"],
    );

    corrosion
        .packets
        .push(jewellery("no_break", &[("cannot_break_armour", 1.)]));
    let r_nobreak = checked(eval_build(corrosion, &[PoisonDps]));
    assert!(
        !r_nobreak
            .skill_use
            .contains_key("poison_armour_break_per_second")
    );
}

#[test]
fn wave2b_lethal_venom_blocks_non_necrotic_poison_restacking() {
    // High APS + 50% crit chance with +2 PoisonStackLimit:
    // Baseline stacks 3 poisons and benefits from multi-roll strongest selection.
    let mut base = weapon_build(
        100.,
        &[
            POISON_ON_HIT,
            ("number_of_additional_poison_stacks", 2.),
            ("critical_strike_chance_+%", 400.),
        ],
    );
    base.weapons[0].base_aps = 5.0;
    base.weapons[0].base_crit_pct = 10.0;
    base.scenario.apply_crit_average = true;
    let r_base = checked(eval_build(base.clone(), &[PoisonDps]));
    approx(r_base.skill_use["poison_active_stacks"], 3.);

    // Single-stack baseline with restacking allowed still selects the strongest of 10 rolls (all crits).
    let mut one_restack = weapon_build(100., &[POISON_ON_HIT, ("critical_strike_chance_+%", 400.)]);
    one_restack.weapons[0].base_aps = 5.0;
    one_restack.weapons[0].base_crit_pct = 10.0;
    one_restack.scenario.apply_crit_average = true;
    let r_one_restack = checked(eval_build(one_restack, &[PoisonDps]));
    approx(r_one_restack.skill_use["poison_active_stacks"], 1.);

    // Lethal Venom (`cannot_poison_enemies_poisoned_by_non_necrotic_poison`):
    // caps non-Necrotic poison at 1 renewal cycle (`R*D / (1 + R*D) = 20/21` duty cycle) AND
    // removes multi-roll strongest selection (1 draw per cycle).
    let mut lethal = base.clone();
    lethal.packets.push(jewellery(
        "lethal_venom",
        &[("cannot_poison_enemies_poisoned_by_non_necrotic_poison", 1.)],
    ));
    let r_lethal = checked(eval_build(lethal.clone(), &[PoisonDps]));
    let expected_duty = 20.0 / 21.0;
    approx(r_lethal.skill_use["poison_active_stacks"], expected_duty);
    assert!(
        r_lethal.metrics[&PoisonDps] < r_one_restack.metrics[&PoisonDps],
        "blocking restacking must drop PoisonDps from best-of-10 ({}) to single-draw renewal ({})",
        r_one_restack.metrics[&PoisonDps],
        r_lethal.metrics[&PoisonDps]
    );
    // Exact single-draw mean * duty cycle: 100 phys * 20% * (0.5 * 1.0 + 0.5 * 2.0) * (20/21).
    approx(r_lethal.metrics[&PoisonDps], 30. * expected_duty);

    // Necrotic Poison (`poisons_you_inflict_can_stack_infintely`) is NOT restricted by Lethal Venom.
    lethal.packets.push(common::skill_pkt(
        "necrotic",
        "NecroticSkill",
        &[("poisons_you_inflict_can_stack_infintely", 1.)],
    ));
    let r_necrotic = checked(eval_build(lethal, &[PoisonDps]));
    assert!(r_necrotic.skill_use["poison_active_stacks"] > 1.);
    assert!(r_necrotic.metrics[&PoisonDps] > r_base.metrics[&PoisonDps]);
}

#[test]
fn wave3_lethal_venom_poison_reapplication_steady_state() {
    // 1. Hand-checked closed-form renewal steady state with Lethal Venom (`AscendancyShadow1Notable3`, id 22050):
    //    faster_poison_% = 30 -> psn_f = 1.3, D = 4 / 1.3 = 40/13 s, R = 2.0/s,
    //    T = D + 1/R = 93/26 s, lambda = 26/93 expiries/s,
    //    normal_stacks = D * lambda = 80/93, nec_stacks = 0.5 * (26/93) * 16 = 208/93,
    //    per_stack = 100 * 0.2 * 1.3 = 26.0, total_stacks = 288/93, PoisonDps = (288/93) * 26.0.
    let mut b = weapon_build(100., &[POISON_ON_HIT, (common::EXTRA_POISON_STACKS, 2.)]);
    b.weapons[0].base_aps = 2.0;
    b.weapons[0].base_crit_pct = 0.0;
    b.allocated_passives = vec![22050];
    let r = checked(pack_eval(b.clone(), &[PoisonDps]));
    let expected_stacks = 288.0 / 93.0;
    approx(r.skill_use["poison_active_stacks"], expected_stacks);
    approx(r.skill_use["poison_dps_per_stack"], 26.0);
    approx(r.metrics[&PoisonDps], expected_stacks * 26.0);

    // 1b. Low-frequency renewal (`R = 0.1/s`, `D = 2.0s` via `faster_poison_% = 100`):
    //     R*D = 0.2, normal = 0.2/1.2 = 1/6, lambda = 1/12, nec = 0.5 * 16 / 12 = 2/3, total = 5/6.
    let mut low_freq = weapon_build(
        100.,
        &[
            POISON_ON_HIT,
            ("faster_poison_%", 100.),
            ("cannot_poison_enemies_poisoned_by_non_necrotic_poison", 1.),
            ("non_necrotic_poison_%_chance_to_reapply_on_expiry", 50.),
        ],
    );
    low_freq.weapons[0].base_aps = 0.1;
    low_freq.weapons[0].base_crit_pct = 0.0;
    let r_low = checked(eval_build(low_freq, &[PoisonDps]));
    approx(r_low.skill_use["poison_active_stacks"], 5.0 / 6.0);
    approx(r_low.skill_use["poison_dps_per_stack"], 40.0);
    approx(r_low.metrics[&PoisonDps], (5.0 / 6.0) * 40.0);

    // 1c. High-frequency renewal (`R = 50/s`, `D = 40/13 s` via passive 22050):
    //     R*D = 2000/13, normal = 2000/2013, nec = 5200/2013, total = 7200/2013 (approaches 1 + 2.6 = 3.6).
    let mut high_freq = b.clone();
    high_freq.weapons[0].base_aps = 50.0;
    let r_high = checked(pack_eval(high_freq, &[PoisonDps]));
    let expected_high = 7200.0 / 2013.0;
    approx(r_high.skill_use["poison_active_stacks"], expected_high);
    approx(r_high.metrics[&PoisonDps], expected_high * 26.0);
    assert!((r_high.skill_use["poison_active_stacks"] - 3.6).abs() < 0.03);

    // 2. Necrotic Poison (`poisons_you_inflict_can_stack_infintely`) produces 0 non-necrotic poisons,
    //    so expiry reapplication contributes 0 extra stacks.
    let mut necrotic_no_reapply = weapon_build(
        100.,
        &[
            POISON_ON_HIT,
            ("faster_poison_%", 30.),
            ("cannot_poison_enemies_poisoned_by_non_necrotic_poison", 1.),
            ("poisons_you_inflict_can_stack_infintely", 1.),
        ],
    );
    necrotic_no_reapply.weapons[0].base_aps = 2.0;
    necrotic_no_reapply.weapons[0].base_crit_pct = 0.0;
    let r_nec_base = checked(eval_build(necrotic_no_reapply.clone(), &[PoisonDps]));
    necrotic_no_reapply.packets.push(jewellery(
        "reapply",
        &[("non_necrotic_poison_%_chance_to_reapply_on_expiry", 50.)],
    ));
    let r_nec_with = checked(eval_build(necrotic_no_reapply, &[PoisonDps]));
    approx(
        r_nec_with.metrics[&PoisonDps],
        r_nec_base.metrics[&PoisonDps],
    );
    approx(
        r_nec_with.skill_use["poison_active_stacks"],
        r_nec_base.skill_use["poison_active_stacks"],
    );

    // 3. Gas Arrow cloud (`CreatesGasCloud` + `deals_no_hit_damage`, BD#63) inflicts cloud/necrotic
    //    poison (0 non-necrotic poisons), so Lethal Venom's reapply chance adds 0 extra stacks and
    //    produces zero unsupported entries from passive 22050.
    let mut gas_base = weapon_build(100., &[("faster_poison_%", 30.)]);
    gas_base.skill_level = Some(level_20("GasArrowPlayer"));
    gas_base.skill_set_index = 1;
    let r_gas_base = pack_eval(gas_base, &[PoisonDps]);
    let mut gas_lv = weapon_build(100., &[]);
    gas_lv.skill_level = Some(level_20("GasArrowPlayer"));
    gas_lv.skill_set_index = 1;
    gas_lv.allocated_passives = vec![22050];
    let r_gas_lv = pack_eval(gas_lv, &[PoisonDps]);
    assert!(
        !r_gas_lv
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.instance_id.0.contains("22050")),
        "Lethal Venom passive must have zero unsupported stats: {:?}",
        r_gas_lv.coverage_gate.unsupported
    );
    approx(r_gas_lv.metrics[&PoisonDps], r_gas_base.metrics[&PoisonDps]);
    approx(r_gas_lv.skill_use["poison_active_stacks"], 1.0);

    // 4. Negative reapply chance must fail closed as `unexecuted_mod_key`.
    let mut neg = weapon_build(100., &[POISON_ON_HIT]);
    neg.packets.push(jewellery(
        "neg_reapply",
        &[("non_necrotic_poison_%_chance_to_reapply_on_expiry", -10.)],
    ));
    let r_neg = eval_build(neg, &[PoisonDps]);
    common::assert_rejected_stat(
        &r_neg,
        "unexecuted_mod_key",
        "non_necrotic_poison_%_chance_to_reapply_on_expiry",
    );
}

#[test]
fn haunted_on_blind_scales_damaging_ailments_only() {
    use pobr_core::ConditionKey::EnemyHaunted;
    use pobr_core::ScenarioVar::SecondsSinceBlindingTarget;

    // 1. Bleed + Poison physical hit with apply_haunted_for_x_ms_on_blind = 6000ms.
    let mut b = weapon_build(
        100.,
        &[
            BLEED_ON_ATTACK,
            POISON_ON_HIT,
            ("apply_haunted_for_x_ms_on_blind", 6000.),
        ],
    );
    let base = checked(eval_build(b.clone(), &[HitDps, BleedDps, PoisonDps]));
    assert!(base.relevant_conditions.contains(&EnemyHaunted));
    assert!(base.relevant_vars.contains(&SecondsSinceBlindingTarget));
    approx(base.skill_use["haunted_on_blind_seconds"], 6.);
    assert!(
        !base
            .skill_use
            .contains_key("enemy_haunted_ailment_more_pct")
    );

    // Within 6s of blinding target -> Haunted active (+10% more Bleed & Poison, Hit unchanged).
    set_var(&mut b, SecondsSinceBlindingTarget, 5.5);
    let r_on = checked(eval_build(b.clone(), &[HitDps, BleedDps, PoisonDps]));
    approx(r_on.skill_use["enemy_haunted_ailment_more_pct"], 10.);
    approx(r_on.metrics[&HitDps], base.metrics[&HitDps]);
    approx(r_on.metrics[&BleedDps], base.metrics[&BleedDps] * 1.1);
    approx(r_on.metrics[&PoisonDps], base.metrics[&PoisonDps] * 1.1);

    // Past 6s -> Haunted expired.
    set_var(&mut b, SecondsSinceBlindingTarget, 6.5);
    let r_off = checked(eval_build(b, &[BleedDps, PoisonDps]));
    assert!(
        !r_off
            .skill_use
            .contains_key("enemy_haunted_ailment_more_pct")
    );
    approx(r_off.metrics[&BleedDps], base.metrics[&BleedDps]);
    approx(r_off.metrics[&PoisonDps], base.metrics[&PoisonDps]);

    // 2. Non-ailment skill DoT is NOT scaled by Haunted, while Ignite IS.
    let mut ed = common::skill("ContagionPlayer", 20);
    let ed_base = pack_eval(ed.clone(), &[CombinedDps, HitDps]);
    assert!(ed_base.metrics[&CombinedDps] > 0.);
    activate(&mut ed, EnemyHaunted);
    let ed_haunted = pack_eval(ed, &[CombinedDps, HitDps]);
    approx(
        ed_haunted.metrics[&CombinedDps],
        ed_base.metrics[&CombinedDps],
    );

    let mut ign = spell_build(&[Fire], 200., &[]);
    ign.scenario.enemy_ailment_threshold = Some(1000.);
    let ign_base = checked(eval_build(ign.clone(), &[IgniteDps, HitDps]));
    assert!(ign_base.metrics[&IgniteDps] > 0.);
    activate(&mut ign, EnemyHaunted);
    let ign_haunted = checked(eval_build(ign, &[IgniteDps, HitDps]));
    approx(ign_haunted.metrics[&HitDps], ign_base.metrics[&HitDps]);
    approx(
        ign_haunted.metrics[&IgniteDps],
        ign_base.metrics[&IgniteDps] * 1.1,
    );
}

#[test]
fn volatility_on_abyssal_wasting_kill_grants_volatile_power_extra_chaos() {
    use pobr_core::ScenarioVar::{SecondsSinceHitOnTarget, VolatilePowerStacks};

    let base = checked(eval_build(
        spell_build(&[Fire], 100., &[]),
        &[MainHandAvgHit],
    ));

    // Volatile Power from an earlier kill persists when the target changes.
    let mut b = spell_build(
        &[Fire],
        100.,
        &[(
            "enemies_killed_while_afflicted_by_abyssal_wasting_grant_x_volatility",
            1.,
        )],
    );
    set_var(&mut b, VolatilePowerStacks, 25.);
    let r_no_wasting = checked(eval_build(b.clone(), &[MainHandAvgHit]));
    assert!(r_no_wasting.relevant_vars.contains(&VolatilePowerStacks));
    approx(
        r_no_wasting.metrics[&MainHandAvgHit],
        base.metrics[&MainHandAvgHit] * 1.25,
    );

    // With EnemyWasting (derived via abyssal_wasting_on_hit + recent hit), 25 stacks -> +25% Extra Chaos.
    common::add_stat(&mut b, "wasting", "abyssal_wasting_on_hit", 1.);
    set_var(&mut b, SecondsSinceHitOnTarget, 2.);
    let r_active = checked(eval_build(b.clone(), &[MainHandAvgHit]));
    approx(r_active.skill_use["volatility_on_wasting_kill"], 1.);
    approx(r_active.skill_use["volatile_power_stacks"], 25.);
    approx(r_active.skill_use["max_volatility_stacks"], 200.);
    approx(r_active.skill_use["volatile_power_duration_seconds"], 10.);
    approx(r_active.skill_use["volatile_power_extra_chaos_pct"], 25.);
    approx(
        r_active.skill_use["volatility_detonation_phys_damage"],
        2500.,
    );
    approx(
        r_active.metrics[&MainHandAvgHit],
        base.metrics[&MainHandAvgHit] * 1.25,
    );

    // Stacks clamp at default maximum of 200.
    set_var(&mut b, VolatilePowerStacks, 350.);
    let r_cap = checked(eval_build(b, &[MainHandAvgHit]));
    approx(r_cap.skill_use["volatile_power_stacks"], 200.);
    approx(
        r_cap.metrics[&MainHandAvgHit],
        base.metrics[&MainHandAvgHit] * 3.0,
    );
}

#[test]
fn coagulation_applies_bleed_increases_only_to_blood_ground() {
    // Blood Ground + Coagulation (passive 9290: +20% more Ground Surface AoE,
    //    Increases/Reductions to Bleeding Magnitude also apply to Blood Ground Physical DoT).
    for (skill_id, set_idx) in [
        ("BladePlungePlayer", 3u8),
        ("TriggeredSandDiskBloodGroundPlayer", 0u8),
    ] {
        let mut bg = BuildSpec {
            skill_set_index: set_idx,
            ..common::skill(skill_id, 20)
        };
        if skill_id == "TriggeredSandDiskBloodGroundPlayer" {
            common::set_var(&mut bg, pobr_core::ScenarioVar::TriggerRate, 1.0);
        }
        let r_base = pack_eval(bg.clone(), &[CombinedDps, AreaOfEffect]);
        if skill_id == "TriggeredSandDiskBloodGroundPlayer" {
            assert_complete(&r_base);
        }
        let base_dot = r_base.skill_use["physical_dot_dps"];
        assert!(base_dot > 0.);
        approx(r_base.metrics[&AreaOfEffect], 100.);

        // Allocate passive 9290 (`Coagulation`) and add +50% bleed inc, +30% generic ailment inc,
        // +50% MORE bleed magnitude (Deep Cuts), and +100% critical damaging ailment inc.
        // Only unconditional/non-crit Inc applies: 1 + (50 + 30) / 100 = 1.80x DoT, and 120% Ground AoE.
        bg.allocated_passives = vec![9290];
        bg.packets.push(jewellery(
            "bleed-mods",
            &[
                ("bleeding_effect_+%", 50.),
                ("ailment_effect_+%", 30.),
                ("support_deep_cuts_bleeding_effect_+%_final", 50.),
                ("critical_hit_damaging_ailment_effect_+%", 100.),
            ],
        ));
        let r_coag = pack_eval(bg, &[CombinedDps, AreaOfEffect]);
        common::assert_same_unsupported(&r_coag, &r_base);
        approx(r_coag.metrics[&AreaOfEffect], 120.);
        approx(r_coag.skill_use["physical_dot_dps"], base_dot * 1.80);
        approx(
            r_coag.metrics[&CombinedDps],
            r_coag.skill_use["physical_dot_dps"],
        );
    }

    // Non-blood-ground Physical DoT and non-ground skills do NOT receive Blood Ground scaling or Ground Surface AoE.
    let mut plain_phys_dot = BuildSpec {
        allocated_passives: vec![9290],
        packet_targets: [("active_skill:plain-dot".into(), 13)].into(),
        packets: vec![
            common::skill_pkt(
                "active_skill:plain-dot",
                "PlainDot",
                &[("base_physical_damage_to_deal_per_minute", 6000.)],
            ),
            jewellery("bleed-inc", &[("bleeding_effect_+%", 100.)]),
        ],
        ..Default::default()
    };
    let r_plain_dot = checked(pack_eval(
        plain_phys_dot.clone(),
        &[CombinedDps, AreaOfEffect],
    ));
    approx(r_plain_dot.skill_use["physical_dot_dps"], 100.);
    approx(r_plain_dot.metrics[&AreaOfEffect], 100.);
    plain_phys_dot.active_skill_types = vec!["CreatesGroundEffect".into()];
    approx(
        checked(pack_eval(plain_phys_dot, &[AreaOfEffect])).metrics[&AreaOfEffect],
        120.,
    );
}

#[test]
fn ignite_spread_uses_the_igniting_weapon_and_faster_burn() {
    use pobr_core::SlotKind::{WeaponMain, WeaponOff};
    // Local Ignite proliferation (`local_ignite_proliferation_radius` = 1 -> 2.0m on striking weapon)
    //    and faster burn delay (`ignite_faster_burn_%_applies_to_ignite_proliferation_delay_ms` -> 0.5s / speed).
    let base_hand = |slot| pobr_core::WeaponSpec {
        slot,
        base_aps: 1.,
        ..Default::default()
    };
    let local_fire_pkt = |id: &str, slot, with_spread: bool| {
        let mut stats = vec![
            ("local_minimum_added_fire_damage", 100., true),
            ("local_maximum_added_fire_damage", 100., true),
        ];
        if with_spread {
            stats.push(("local_ignite_proliferation_radius", 1., true));
        }
        common::entity_item_pkt(id, slot, "", true, &stats)
    };
    let mut tribal = BuildSpec {
        weapons: vec![base_hand(WeaponMain)],
        packets: vec![
            local_fire_pkt("tribal-local", WeaponMain, true),
            jewellery(
                "tribal-global",
                &[
                    (
                        "ignite_faster_burn_%_applies_to_ignite_proliferation_delay_ms",
                        1.,
                    ),
                    ("faster_burn_%", 100.),
                ],
            ),
        ],
        ..Default::default()
    };
    tribal.scenario.enemy_ailment_threshold = Some(100.);
    let r_tribal = checked(eval_build(tribal.clone(), &[IgniteDps]));
    approx(r_tribal.skill_use["ignite_spread_radius_m"], 2.0);
    approx(r_tribal.skill_use["ignite_spread_delay_seconds"], 0.25);

    // Combining 2.0m local spread with 1.5m global spread takes max (2.0m), scaled by +44% AoE (sqrt(1.44) = 1.2 -> 2.4m).
    let mut tribal_aoe = tribal.clone();
    tribal_aoe.packets.push(jewellery(
        "aoe-and-15",
        &[
            ("ignite_proliferation_radius_15", 1.),
            ("base_skill_area_of_effect_+%", 44.),
        ],
    ));
    let r_tribal_aoe = checked(eval_build(tribal_aoe, &[IgniteDps]));
    approx(r_tribal_aoe.skill_use["ignite_spread_radius_m"], 2.4);

    // Dual-wield hand isolation: if WeaponMain with local spread deals only Physical (0 Ignite contribution)
    // and WeaponOff deals Fire without local spread, the off-hand hit does NOT borrow WeaponMain's local spread.
    let mut dw_isolated = BuildSpec {
        weapons: vec![main_hand(100., 1., 0.), base_hand(WeaponOff)],
        packets: vec![
            common::local_roll(
                "mh-local",
                WeaponMain,
                "local_ignite_proliferation_radius",
                1.,
            ),
            local_fire_pkt("oh-fire", WeaponOff, false),
        ],
        ..Default::default()
    };
    dw_isolated.scenario.enemy_ailment_threshold = Some(100.);
    let r_dw_iso = checked(eval_build(dw_isolated, &[IgniteDps]));
    assert!(r_dw_iso.metrics[&IgniteDps] > 0.);
    assert!(!r_dw_iso.skill_use.contains_key("ignite_spread_radius_m"));
    assert!(
        !r_dw_iso
            .skill_use
            .contains_key("ignite_spread_delay_seconds")
    );

    // Spell isolation: a Fire Spell while holding the local-spread weapon does NOT inherit weapon-local Ignite spread.
    let mut spell_iso = BuildSpec {
        spell_base: Some(spell(&[Fire], 100.)),
        weapons: vec![base_hand(WeaponMain)],
        packets: vec![local_fire_pkt("mh-local", WeaponMain, true)],
        ..Default::default()
    };
    spell_iso.scenario.enemy_ailment_threshold = Some(100.);
    let r_spell_iso = checked(eval_build(spell_iso, &[IgniteDps]));
    assert!(!r_spell_iso.skill_use.contains_key("ignite_spread_radius_m"));

    // Active Flamewalker Ignited Ground buff also reports scaled `ignite_spread_delay_seconds` when faster-burn spread is active.
    let mut fw_delay = spell_build(
        &[Fire],
        100.,
        &[
            (
                "ignite_faster_burn_%_applies_to_ignite_proliferation_delay_ms",
                1.,
            ),
            ("faster_burn_%", 100.),
        ],
    );
    fw_delay.active_buffs.push(("FlamewalkerPlayer".into(), 19));
    let r_fw_delay = checked(pack_eval(fw_delay, &[MainHandAvgHit]));
    approx(
        r_fw_delay.buff_stats["FlamewalkerPlayer"]["ignite_spread_radius_m"],
        2.0,
    );
    approx(
        r_fw_delay.buff_stats["FlamewalkerPlayer"]["ignite_spread_delay_seconds"],
        0.25,
    );

    // Non-weapon, Squire, and invalid-value `local_ignite_proliferation_radius` fail closed as `unexecuted_mod_key`.
    let mut bad_squire = physical(100.);
    bad_squire.squire_weapons.push(base_hand(WeaponMain));
    bad_squire.packet_targets.insert("sq-spread".into(), 2);
    bad_squire.packets.push(common::local_roll(
        "sq-spread",
        WeaponMain,
        "local_ignite_proliferation_radius",
        1.,
    ));
    common::assert_rejected_stat(
        &eval_build(bad_squire, &[IgniteDps]),
        "unexecuted_mod_key",
        "local_ignite_proliferation_radius",
    );

    let bad_ring = spell_build(&[Fire], 100., &[("local_ignite_proliferation_radius", 1.)]);
    common::assert_rejected_stat(
        &eval_build(bad_ring, &[IgniteDps]),
        "unexecuted_mod_key",
        "local_ignite_proliferation_radius",
    );

    let mut bad_val = physical(100.);
    bad_val.packets.push(common::local_roll(
        "bad-local-spread",
        WeaponMain,
        "local_ignite_proliferation_radius",
        2.,
    ));
    common::assert_rejected_stat(
        &eval_build(bad_val, &[IgniteDps]),
        "unexecuted_mod_key",
        "local_ignite_proliferation_radius",
    );
}
