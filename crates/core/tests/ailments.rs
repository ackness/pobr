//! Tests for Stage 5 per-hit Ignite, Bleed, Poison, and Shock calculations.
//! Covers PoE2 threshold-derived Ignite/Shock chance, scoped `faster_burn_%`,
//! intrinsic Bleed/Poison chance gating, and enemy resistances.

pub mod common;
use common::{approx, assert_complete, eval_build, main_hand};
use pobr_core::{
    BuildSpec, MetricId, MetricId::*, ScenarioInput, SlotKind, SourceDomain, SourcePacket,
    SpellSpec,
};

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

fn eval_all(build: BuildSpec) -> std::collections::BTreeMap<MetricId, f64> {
    let rep = eval_build(build, ALL_METRICS);
    assert_complete(&rep);
    rep.metrics
}

fn item_packet(id: &str, stats: &[(&str, f64)]) -> SourcePacket {
    common::nonlocal_pkt(
        id,
        SourceDomain::Item {
            slot: SlotKind::Jewellery,
            is_local_section: false,
        },
        stats,
    )
}

fn spell_build(
    fire: f64,
    phys: f64,
    lightning: f64,
    chaos: f64,
    stats: &[(&str, f64)],
) -> BuildSpec {
    let mut b = BuildSpec {
        spell_base: Some(SpellSpec {
            base_phys: phys,
            base_fire: fire,
            base_cold: 0.0,
            base_lightning: lightning,
            base_chaos: chaos,
            base_cast_rate: 1.0,
            base_crit_pct: 0.0,
            ..Default::default()
        }),
        ..BuildSpec::default()
    };
    if !stats.is_empty() {
        b.packets.push(item_packet("ailment-mods", stats));
    }
    b
}

fn weapon_build(phys: f64, stats: &[(&str, f64)]) -> BuildSpec {
    let mut b = BuildSpec {
        weapons: vec![main_hand(phys, 1.0, 0.0)],
        ..BuildSpec::default()
    };
    if !stats.is_empty() {
        b.packets.push(item_packet("weapon-mods", stats));
    }
    b
}

#[test]
fn immobilisation_stacks_once_and_never_grants_a_control_state() {
    use pobr_core::ConditionKey::*;
    let mut b = spell_build(
        0.,
        100.,
        100.,
        0.,
        &[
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
        ],
    );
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
    b.packets.push(item_packet(
        "eligible",
        &[
            ("support_pin_physical_damage_can_pin", 1.),
            ("support_pin_buildup_pin_instead_of_stun", 1.),
            ("base_lightning_damage_can_electrocute", 1.),
        ],
    ));
    let on = run(b.clone());
    assert_complete(&on);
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
    approx(r.skill_use["electrocute_buildup_hit"], 170.);
    approx(r.metrics[&MainHandAvgHit], 280.);
    let Some(pack) = common::load_pack() else {
        return;
    };
    let mut b = spell_build(
        100.,
        0.,
        100.,
        0.,
        &[("all_damage_can_shock", 1.), ("fire_damage_can_shock", 1.)],
    );
    b.active_buffs
        .push(common::level_20("OverwhelmingPresencePlayer"));
    b.scenario.enemy_ailment_threshold = Some(1000.);
    let r = common::eval_pack(&pack, b, &[StunBuildup, ShockChance, IgniteMult]);
    assert_complete(&r);
    approx(r.metrics[&StunBuildup], 100. / 0.75);
    approx(r.metrics[&ShockChance], 0.05 / 0.76);
    approx(r.metrics[&IgniteMult], 1.);
}

#[test]
fn rage_uses_one_cap_and_culling_uses_the_actual_enemy_rarity() {
    use pobr_core::{ConditionKey::*, ScenarioVar::Rage};
    let mut b = weapon_build(
        100.,
        &[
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
        ],
    );
    for (rarity, threshold, rage, speed) in [(EnemyRare, 0.1, 41., 1.), (EnemyMagic, 0.2, 39., 1.1)]
    {
        b.scenario.conditions = [rarity].into();
        b.scenario.vars.insert(Rage, rage);
        let r = eval_build(b.clone(), &[CombinedDps, StunThreshold]);
        assert_complete(&r);
        approx(
            r.metrics[&CombinedDps],
            (100. + rage.min(40.)) * speed / (1. - threshold),
        );
        approx(r.metrics[&StunThreshold], 1000. + 20. * rage.min(40.));
        approx(r.skill_use["rage_loss_per_second"], 4.);
        approx(r.skill_use["rage_loss_delay_seconds"], 2.5);
    }
}

#[test]
fn elemental_archon_clocks_give_one_spell_buff_after_resources_settle() {
    use pobr_core::ScenarioVar::*;
    let Some(pack) = common::load_pack() else {
        return;
    };
    let mut b = spell_build(100., 100., 100., 100., &[]);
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
    let run = |b| common::eval_pack(&pack, b, &keys);
    let off = run(b.clone());
    approx(off.metrics[&MainHandAvgHit], 400.);
    approx(off.metrics[&FireRes], 0.);
    assert_complete(&off);
    approx(off.skill_use["archon_duration_seconds"], 13.);
    approx(off.skill_use["archon_recovery_seconds"], 16.);
    b.scenario.vars.insert(SecondsSinceSpendingMaxMana, 12.99);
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
    b.scenario.vars.insert(SecondsSinceSpendingMaxMana, 13.);
    approx(run(b.clone()).metrics[&MainHandAvgHit], 400.);
    b.scenario.vars.insert(SecondsSinceSpendingMaxMana, 0.);
    b.scenario.vars.insert(SecondsSinceArchonLost, 15.99);
    approx(run(b.clone()).metrics[&MainHandAvgHit], 400.);
    b.scenario.vars.insert(SecondsSinceArchonLost, 16.);
    approx(run(b.clone()).metrics[&MainHandAvgHit], 250.);
    b.base_mana = 0.;
    approx(run(b.clone()).metrics[&MainHandAvgHit], 400.);
    b.allocated_passives.extend([42045, 26214]);
    b.base_es = 100.;
    b.scenario.vars.insert(SecondsSinceEsRechargeStart, 0.);
    let r = run(b.clone());
    approx(r.skill_use["archon_recovery_seconds"], 0.);
    approx(r.metrics[&FreezeBuildup], 134.);
    approx(r.metrics[&FireRes], 6.);
    b.spell_base = None;
    b.weapons = weapon_build(100., &[]).weapons;
    approx(run(b).metrics[&FireRes], 0.);
}

#[test]
fn elemental_windows_affect_enemies_and_fire_trails_do_not_stack_ignites() {
    let mut b = spell_build(
        100.,
        0.,
        0.,
        0.,
        &[
            ("ignite_shock_chill_duration_+%", -40.),
            (
                "unique_boots_secondary_ground_ignite_while_moving_base_fire_damage_%_of_life",
                20.,
            ),
            ("cannot_use_charms", 1.),
        ],
    );
    b.scenario.enemy_ailment_threshold = Some(1.);
    for (age, damage) in [(7.99, 40.), (8., 20.)] {
        b.scenario.vars.insert(
            pobr_core::ScenarioVar::SecondsSinceIgnitedGroundDropped,
            age,
        );
        let r = eval_build(b.clone(), &[IgniteDps, ShockDuration, FreezeDuration]);
        assert_complete(&r);
        approx(r.metrics[&IgniteDps], damage);
        approx(r.metrics[&ShockDuration], 4.8);
        approx(r.metrics[&FreezeDuration], 4.);
        approx(r.skill_use["ignite_duration_seconds"], 3.);
        approx(r.skill_use["chill_duration_seconds"], 4.8);
    }
}

#[test]
fn counterexample_absent_threshold_and_zero_base_never_assumes_procs() {
    // Without threshold or explicit base chance, even huge hits with +% inc chance do not proc.
    let m = eval_all(spell_build(
        1000.0,
        1000.0,
        1000.0,
        1000.0,
        &[("ignite_chance_+%", 50.0), ("shock_chance_+%", 50.0)],
    ));
    approx(m[&IgniteChance], 0.0);
    approx(m[&BleedChance], 0.0);
    approx(m[&PoisonChance], 0.0);
    approx(m[&ShockChance], 0.0);
    approx(m[&IgniteDps], 0.0);
    approx(m[&BleedDps], 0.0);
    approx(m[&PoisonDps], 0.0);
    approx(m[&ShockEffect], 0.0);
}

#[test]
fn poe2_threshold_derived_ignite_and_shock_chance_without_explicit_base() {
    // PoE2 threshold formula:
    // Ignite: hit 1000 / threshold 1000 * 20 = 20%; with +50% ignite_chance_+% -> 30%.
    // Shock:  hit 1000 / threshold 1000 * 25 = 25%; with +100% shock_chance_+% -> 50%.
    let mut b = spell_build(1000.0, 0.0, 1000.0, 0.0, &[]);
    b.scenario.enemy_ailment_threshold = Some(1000.0);
    let base = eval_all(b);
    approx(base[&IgniteChance], 0.20);
    approx(base[&IgniteDps], 1000.0 * 0.20 * 0.20);
    approx(base[&ShockChance], 0.25);
    approx(base[&ShockEffect], 0.20);

    let mut scaled = spell_build(
        1000.0,
        0.0,
        1000.0,
        0.0,
        &[
            ("ignite_chance_+%", 50.0),
            ("shock_chance_+%", 100.0),
            ("ailment_effect_+%", 50.0),
        ],
    );
    scaled.scenario.enemy_ailment_threshold = Some(1000.0);
    let m = eval_all(scaled);
    approx(m[&IgniteChance], 0.30);
    approx(m[&IgniteDps], 1000.0 * 0.20 * 1.50 * 0.30);
    approx(m[&ShockChance], 0.50);
    approx(m[&ShockEffect], 0.30);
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
        let mut mods = vec![
            ("bleed_on_hit_with_attacks_%", 100.),
            ("base_chance_to_poison_on_hit_%", 100.),
        ];
        mods.extend(extra);
        let hit = eval_all(weapon_build(1000., &mods));
        approx(hit[&BleedDps], bleed);
        approx(hit[&BleedDuration], duration);
        approx(hit[&PoisonDps], poison);
    }
}

#[test]
fn ignite_scales_with_base_chance_effect_faster_burn_and_enemy_res() {
    let mut resisted_build = spell_build(
        1000.0,
        0.0,
        0.0,
        0.0,
        &[
            ("base_chance_to_ignite_%", 50.0),
            ("base_ignite_effect_+%", 100.0),
            ("faster_burn_%", 50.0),
        ],
    );
    let boosted = eval_all(resisted_build.clone());
    // 1000 * 0.20 * 2.0 (effect) * 1.5 (faster burn) * 0.5 (chance) = 300.0
    approx(boosted[&IgniteChance], 0.50);
    approx(boosted[&IgniteDps], 300.0);

    resisted_build.scenario = ScenarioInput {
        enemy_resists: [0.0, 50.0, 0.0, 0.0, 0.0],
        ..ScenarioInput::default()
    };
    let resisted = eval_all(resisted_build);
    approx(resisted[&IgniteDps], 150.0);
}

#[test]
fn lightning_can_ignite_and_bleed_aggravate_and_conversion_flags() {
    let mut b_lit = spell_build(0.0, 0.0, 1000.0, 0.0, &[("base_chance_to_ignite_%", 100.0)]);
    approx(eval_all(b_lit.clone())[&IgniteDps], 0.0);

    b_lit
        .packets
        .push(item_packet("lci", &[("lightning_damage_can_ignite", 1.0)]));
    approx(eval_all(b_lit)[&IgniteDps], 200.0);

    // An on-hit roll can aggravate an existing bleed, not the new one.
    use pobr_core::ConditionKey::{BleedAggravated, EnemyMoving};
    let mut bleed = weapon_build(
        1000.,
        &[
            ("bleed_on_hit_with_attacks_%", 100.),
            ("base_aggravate_bleeding_on_attack_hit_chance_%", 100.),
        ],
    );
    for (conditions, dps) in [
        (&[][..], 300.),
        (&[EnemyMoving], 600.),
        (&[BleedAggravated], 600.),
        (&[EnemyMoving, BleedAggravated], 600.),
    ] {
        bleed.scenario.conditions = conditions.iter().copied().collect();
        let r = eval_build(bleed.clone(), ALL_METRICS);
        assert_complete(&r);
        approx(r.metrics[&BleedDps], dps);
        approx(r.metrics[&BleedDuration], 8.);
        approx(r.skill_use["aggravate_on_hit_pct"], 100.);
    }
    let mut aged = weapon_build(
        1000.,
        &[
            ("bleed_on_hit_with_attacks_%", 100.),
            ("aggravate_bleeding_older_than_ms_on_hit", 1000.),
            ("base_aggravate_bleeding_when_inflicted_chance_%", 50.),
        ],
    );
    for (age, chance) in [(1., None), (1.01, Some(&100.))] {
        aged.scenario
            .vars
            .insert(pobr_core::ScenarioVar::EnemyBleedAge, age);
        let r = eval_build(aged.clone(), ALL_METRICS);
        assert_complete(&r);
        approx(r.metrics[&BleedDps], 450.);
        assert_eq!(r.skill_use.get("aggravate_on_hit_pct"), chance);
    }

    let mut b2p_slow = weapon_build(
        1000.0,
        &[
            ("bleed_on_hit_with_attacks_%", 60.0),
            ("base_bleed_chance_is_poison_chance_instead", 1.0),
        ],
    );
    // At 1.0 APS over 4s duration, 60% chance sustains min(2.4, 1.0) = 1.0 stack (200 DPS).
    let b2p_fast = eval_all(b2p_slow.clone());
    approx(b2p_fast[&BleedChance], 0.0);
    approx(b2p_fast[&BleedDps], 0.0);
    approx(b2p_fast[&PoisonChance], 0.60);
    approx(b2p_fast[&PoisonDps], 200.0);
    // At 0.25 APS (1 hit per 4s poison duration), 60% chance sustains 0.60 stacks (120 DPS).
    b2p_slow.weapons[0].base_aps = 0.25;
    approx(eval_all(b2p_slow)[&PoisonDps], 120.0);
}

#[test]
fn reflected_poison_uses_the_players_mitigation_and_observed_stacks() {
    use pobr_core::ScenarioVar::{PoisonStacksOnEnemy, PoisonStacksOnSelf};
    let mut b = weapon_build(
        100.,
        &[
            ("base_chance_to_poison_on_hit_%", 100.),
            ("poison_reflected_to_self", 1.),
            ("chaos_damage_resistance_%_per_poison_stack", 10.),
            ("damage_+%_per_poison_up_to_75%", 30.),
            ("movement_speed_+%_per_poison_up_to_50%", 20.),
            ("self_poison_duration_+%", -25.),
        ],
    );
    b.scenario.enemy_resists[4] = 50.;
    b.scenario.vars.insert(PoisonStacksOnEnemy, 9.);
    for (count, hit, speed, taken) in [(0., 100., 100., 20.), (3., 175., 150., 24.5)] {
        b.scenario.vars.insert(PoisonStacksOnSelf, count);
        let r = eval_build(b.clone(), &[MainHandAvgHit, PoisonDps, MovementSpeed]);
        assert_complete(&r);
        approx(r.metrics[&MainHandAvgHit], hit);
        approx(r.metrics[&MovementSpeed], speed);
        approx(r.metrics[&PoisonDps], hit * 0.1);
        approx(r.self_effects["poison"]["reflected_dps_per_stack"], taken);
        approx(r.self_effects["poison"]["reflected_duration_seconds"], 3.);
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
        b.scenario.conditions.insert(action);
        let r = eval_build(b, &[MainHandAvgHit]);
        assert_complete(&r);
        approx(r.metrics[&MainHandAvgHit], hit);
        approx(r.self_effects["slow"]["effect_mult"], slow);
    }
}

#[test]
fn self_curses_respect_magnitude_and_immunity() {
    for (immune, res, hit) in [(0., -22., 110.), (1., 0., 100.)] {
        let b = weapon_build(
            100.,
            &[
                ("you_are_cursed_with_despair", 1.),
                ("curse_effect_on_self_+%", -25.),
                ("damage_+%_per_active_curse_on_self", 10.),
                ("immune_to_curses", immune),
            ],
        );
        common::assert_values(b, [(ChaosRes, res, 1e-6), (MainHandAvgHit, hit, 1e-6)]);
    }
}

#[test]
fn curse_time_only_changes_slowed_recipients() {
    use common::{eval_pack, level_20, load_pack};
    let Some(pack) = load_pack() else { return };
    let chains = "TemporalChainsPlayer";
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
        let mut b = weapon_build(
            100.,
            &[
                ("base_chance_to_poison_on_hit_%", 100.),
                ("poison_reflected_to_self", 1.),
                ("base_elemental_status_ailment_duration_+%", 25.),
                ("enemies_chaos_resistance_%_while_cursed", -3.),
            ],
        );
        b.active_buffs = [level_20("ElementalWeaknessPlayer"), level_20(chains)].into();
        if !stats.is_empty() {
            b.packets.push(item_packet("curse", stats));
        }
        let r = eval_pack(
            &pack,
            b,
            &[CurseDelayMult, BleedDuration, ShockDuration, PoisonDps],
        );
        assert_complete(&r);
        approx(r.metrics[&PoisonDps], 20.6);
        approx(r.metrics[&CurseDelayMult], 100. * delay);
        approx(r.buff_stats[chains]["curse_delay_seconds"], 1.5 * delay);
        approx(r.buff_stats[chains]["duration_seconds"], 9.);
        approx(r.skill_use["curse_limit"], cap);
        approx(r.metrics[&ShockDuration], 10. / speed);
        approx(r.metrics[&BleedDuration], 8. / speed);
        approx(r.skill_use["poison_duration_seconds"], 4. / speed);
        approx(r.self_effects["poison"]["reflected_duration_seconds"], 4.);
    }
}

#[test]
fn all_damage_can_poison_and_stack_limit_and_faster_poison() {
    // Elemental hit with all_damage_can_poison + +2 additional poison stacks (cap=3) + 100% chance:
    // 1000 fire spell hit at 1.0 cast/s, 4s poison dur -> min(1.0*1.0*4.0, 3.0) = 3 stacks.
    // Per stack = 1000 * 0.20 = 200 -> 3 stacks = 600 DPS.
    let mut mods = vec![
        ("base_chance_to_poison_on_hit_%", 100.),
        ("all_damage_can_poison", 1.),
        ("number_of_additional_poison_stacks", 2.),
    ];
    let fire = |mods: &[(&str, f64)]| eval_all(spell_build(1000., 0., 0., 0., mods));
    let psn = fire(&mods);
    approx(psn[&PoisonChance], 1.0);
    approx(psn[&PoisonDps], 600.0);

    // +100% faster_poison_% doubles per-stack DPS (400) and halves duration (2s -> 2 stacks at 1 APS)
    // => 400 * 2 = 800 DPS.
    mods.push(("faster_poison_%", 100.));
    let fast = fire(&mods);
    approx(fast[&PoisonDps], 800.0);

    // Four overlapping uniform rolls from 100 to 200. The best roll averages 180,
    // the best two 180 + 160. Each has 20% per second as its base magnitude.
    let mut rolled = weapon_build(100., &mods[..1]);
    rolled.weapons[0].base_phys_max = 200.;
    rolled.scenario.apply_crit_average = true;
    approx(eval_all(rolled.clone())[&PoisonDps], 36.);
    rolled.packets.push(item_packet(
        "second",
        &[("number_of_additional_poison_stacks", 1.)],
    ));
    approx(eval_all(rolled)[&PoisonDps], 68.);
}
