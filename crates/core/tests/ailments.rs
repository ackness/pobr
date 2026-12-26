//! Tests for Stage 5 per-hit Ignite, Bleed, Poison, and Shock calculations.
//! Covers PoE2 threshold-derived Ignite/Shock chance, scoped `faster_burn_%`,
//! intrinsic Bleed/Poison chance gating, and enemy resistances.

pub mod common;
use common::eval_build;
use pobr_core::{
    BuildSpec, MetricId, ScenarioInput, SlotKind, SourceDomain, SourcePacket, SpellSpec, WeaponSpec,
};

const ALL_METRICS: &[MetricId] = &[
    MetricId::CombinedDps,
    MetricId::IgniteDps,
    MetricId::IgniteChance,
    MetricId::BleedDps,
    MetricId::BleedChance,
    MetricId::PoisonDps,
    MetricId::PoisonChance,
    MetricId::ShockEffect,
    MetricId::ShockChance,
];

#[track_caller]
fn approx(actual: f64, expected: f64) {
    common::approx_eps(actual, expected, 1e-6);
}

fn eval_all(build: BuildSpec) -> std::collections::BTreeMap<MetricId, f64> {
    let rep = eval_build(build, ALL_METRICS);
    assert!(
        rep.complete,
        "unexpected incomplete gate: {:?}",
        rep.coverage_gate
    );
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
        weapons: vec![WeaponSpec {
            slot: SlotKind::WeaponMain,
            base_phys_min: phys,
            base_phys_max: phys,
            base_aps: 1.0,
            base_crit_pct: 0.0,
            ..Default::default()
        }],
        ..BuildSpec::default()
    };
    if !stats.is_empty() {
        b.packets.push(item_packet("weapon-mods", stats));
    }
    b
}

#[test]
fn elemental_archon_clocks_give_one_spell_buff_after_resources_settle() {
    use pobr_core::{MetricId::*, ScenarioVar::*};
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
    assert!(off.complete, "{:?}", off.coverage_gate);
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
    use MetricId::*;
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
        assert!(r.complete, "{:?}", r.coverage_gate);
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
    approx(m[&MetricId::IgniteChance], 0.0);
    approx(m[&MetricId::BleedChance], 0.0);
    approx(m[&MetricId::PoisonChance], 0.0);
    approx(m[&MetricId::ShockChance], 0.0);
    approx(m[&MetricId::IgniteDps], 0.0);
    approx(m[&MetricId::BleedDps], 0.0);
    approx(m[&MetricId::PoisonDps], 0.0);
    approx(m[&MetricId::ShockEffect], 0.0);
}

#[test]
fn poe2_threshold_derived_ignite_and_shock_chance_without_explicit_base() {
    // PoE2 threshold formula:
    // Ignite: hit 1000 / threshold 1000 * 20 = 20%; with +50% ignite_chance_+% -> 30%.
    // Shock:  hit 1000 / threshold 1000 * 25 = 25%; with +100% shock_chance_+% -> 50%.
    let mut b = spell_build(1000.0, 0.0, 1000.0, 0.0, &[]);
    b.scenario.enemy_ailment_threshold = Some(1000.0);
    let base = eval_all(b);
    approx(base[&MetricId::IgniteChance], 0.20);
    approx(base[&MetricId::IgniteDps], 1000.0 * 0.20 * 0.20);
    approx(base[&MetricId::ShockChance], 0.25);
    approx(base[&MetricId::ShockEffect], 0.20);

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
    approx(m[&MetricId::IgniteChance], 0.30);
    approx(m[&MetricId::IgniteDps], 1000.0 * 0.20 * 1.50 * 0.30);
    approx(m[&MetricId::ShockChance], 0.50);
    approx(m[&MetricId::ShockEffect], 0.30);
}

#[test]
fn counterexample_faster_burn_accelerates_ignite_only_never_bleed_or_poison() {
    let base = eval_all(weapon_build(
        1000.0,
        &[
            ("bleed_on_hit_with_attacks_%", 100.0),
            ("base_chance_to_poison_on_hit_%", 100.0),
        ],
    ));
    approx(base[&MetricId::BleedDps], 150.0);
    approx(base[&MetricId::PoisonDps], 200.0);

    // Adding `faster_burn_%` MUST NOT change Bleed or Poison DPS.
    let with_burn = eval_all(weapon_build(
        1000.0,
        &[
            ("bleed_on_hit_with_attacks_%", 100.0),
            ("base_chance_to_poison_on_hit_%", 100.0),
            ("faster_burn_%", 100.0),
        ],
    ));
    approx(with_burn[&MetricId::BleedDps], 150.0);
    approx(with_burn[&MetricId::PoisonDps], 200.0);

    // Adding `damaging_ailments_deal_damage_+%_faster` accelerates BOTH Bleed and Poison.
    let with_all_faster = eval_all(weapon_build(
        1000.0,
        &[
            ("bleed_on_hit_with_attacks_%", 100.0),
            ("base_chance_to_poison_on_hit_%", 100.0),
            ("damaging_ailments_deal_damage_+%_faster", 50.0),
        ],
    ));
    approx(with_all_faster[&MetricId::BleedDps], 225.0);
    approx(with_all_faster[&MetricId::PoisonDps], 300.0);
}

#[test]
fn ignite_scales_with_base_chance_effect_faster_burn_and_enemy_res() {
    let boosted = eval_all(spell_build(
        1000.0,
        0.0,
        0.0,
        0.0,
        &[
            ("base_chance_to_ignite_%", 50.0),
            ("base_ignite_effect_+%", 100.0),
            ("faster_burn_%", 50.0),
        ],
    ));
    // 1000 * 0.20 * 2.0 (effect) * 1.5 (faster burn) * 0.5 (chance) = 300.0
    approx(boosted[&MetricId::IgniteChance], 0.50);
    approx(boosted[&MetricId::IgniteDps], 300.0);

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
    resisted_build.scenario = ScenarioInput {
        enemy_resists: [0.0, 50.0, 0.0, 0.0, 0.0],
        ..ScenarioInput::default()
    };
    let resisted = eval_all(resisted_build);
    approx(resisted[&MetricId::IgniteDps], 150.0);
}

#[test]
fn lightning_can_ignite_and_bleed_aggravate_and_conversion_flags() {
    let mut b_lit = spell_build(0.0, 0.0, 1000.0, 0.0, &[("base_chance_to_ignite_%", 100.0)]);
    approx(eval_all(b_lit.clone())[&MetricId::IgniteDps], 0.0);

    b_lit
        .packets
        .push(item_packet("lci", &[("lightning_damage_can_ignite", 1.0)]));
    approx(eval_all(b_lit)[&MetricId::IgniteDps], 200.0);

    // Aggravate bleed doubles DPS; BleedBecomesPoison moves bleed chance into poison.
    let agg = eval_all(weapon_build(
        1000.0,
        &[
            ("bleed_on_hit_with_attacks_%", 100.0),
            ("base_aggravate_bleeding_on_attack_hit_chance_%", 100.0),
        ],
    ));
    approx(agg[&MetricId::BleedDps], 300.0);

    let mut b2p_slow = weapon_build(
        1000.0,
        &[
            ("bleed_on_hit_with_attacks_%", 60.0),
            ("base_bleed_chance_is_poison_chance_instead", 1.0),
        ],
    );
    // At 1.0 APS over 4s duration, 60% chance sustains min(2.4, 1.0) = 1.0 stack (200 DPS).
    let b2p_fast = eval_all(b2p_slow.clone());
    approx(b2p_fast[&MetricId::BleedChance], 0.0);
    approx(b2p_fast[&MetricId::BleedDps], 0.0);
    approx(b2p_fast[&MetricId::PoisonChance], 0.60);
    approx(b2p_fast[&MetricId::PoisonDps], 200.0);
    // At 0.25 APS (1 hit per 4s poison duration), 60% chance sustains 0.60 stacks (120 DPS).
    b2p_slow.weapons[0].base_aps = 0.25;
    approx(eval_all(b2p_slow)[&MetricId::PoisonDps], 120.0);
}

#[test]
fn all_damage_can_poison_and_stack_limit_and_faster_poison() {
    // Elemental hit with all_damage_can_poison + +2 additional poison stacks (cap=3) + 100% chance:
    // 1000 fire spell hit at 1.0 cast/s, 4s poison dur -> min(1.0*1.0*4.0, 3.0) = 3 stacks.
    // Per stack = 1000 * 0.20 = 200 -> 3 stacks = 600 DPS.
    let psn = eval_all(spell_build(
        1000.0,
        0.0,
        0.0,
        0.0,
        &[
            ("base_chance_to_poison_on_hit_%", 100.0),
            ("all_damage_can_poison", 1.0),
            ("number_of_additional_poison_stacks", 2.0),
        ],
    ));
    approx(psn[&MetricId::PoisonChance], 1.0);
    approx(psn[&MetricId::PoisonDps], 600.0);

    // +100% faster_poison_% doubles per-stack DPS (400) and halves duration (2s -> 2 stacks at 1 APS)
    // => 400 * 2 = 800 DPS.
    let fast = eval_all(spell_build(
        1000.0,
        0.0,
        0.0,
        0.0,
        &[
            ("base_chance_to_poison_on_hit_%", 100.0),
            ("all_damage_can_poison", 1.0),
            ("number_of_additional_poison_stacks", 2.0),
            ("faster_poison_%", 100.0),
        ],
    ));
    approx(fast[&MetricId::PoisonDps], 800.0);
}
