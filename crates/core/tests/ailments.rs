//! Tests for Stage 5 per-hit Ignite, Bleed, Poison, and Shock calculations.

use pobr_core::{
    BuildSpec, MetricId, Provenance, ScenarioInput, Session, SlotKind, SourceDomain,
    SourceInstanceId, SourcePacket, SpellSpec, StatSlot, WeaponSpec,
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

fn approx(actual: f64, expected: f64) {
    let diff = (actual - expected).abs();
    assert!(
        diff <= 1e-4 * expected.abs().max(1.0),
        "expected {expected}, got {actual} (diff={diff})"
    );
}

fn eval_all(build: BuildSpec) -> std::collections::BTreeMap<MetricId, f64> {
    Session::open(build).unwrap().eval(ALL_METRICS).metrics
}

fn item_packet(id: &str, stats: &[(&str, f64)]) -> SourcePacket {
    SourcePacket {
        instance_id: SourceInstanceId(id.into()),
        domain: SourceDomain::Item {
            slot: SlotKind::WeaponMain,
            is_local_section: false,
        },
        slots: stats
            .iter()
            .map(|&(s, v)| StatSlot {
                stat_id: s.into(),
                value: v,
                is_local: false,
            })
            .collect(),
        provenance: Provenance::default(),
    }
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
            ignore_poison_cap: false,
            base_poison_dps: 0.0,
        }],
        ..BuildSpec::default()
    };
    if !stats.is_empty() {
        b.packets.push(item_packet("weapon-mods", stats));
    }
    b
}

#[test]
fn counterexample_zero_chance_never_assumes_guaranteed_procs() {
    let m = eval_all(spell_build(1000.0, 1000.0, 1000.0, 1000.0, &[]));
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
fn ignite_scales_with_chance_effect_faster_burn_and_enemy_res() {
    let base = eval_all(spell_build(
        1000.0,
        0.0,
        0.0,
        0.0,
        &[("ignite_chance_+%", 50.0)],
    ));
    approx(base[&MetricId::IgniteChance], 0.50);
    approx(base[&MetricId::IgniteDps], 100.0);

    let boosted = eval_all(spell_build(
        1000.0,
        0.0,
        0.0,
        0.0,
        &[
            ("ignite_chance_+%", 50.0),
            ("base_ignite_effect_+%", 100.0),
            ("faster_burn_%", 50.0),
        ],
    ));
    approx(boosted[&MetricId::IgniteDps], 300.0);

    let mut resisted_build = spell_build(
        1000.0,
        0.0,
        0.0,
        0.0,
        &[
            ("ignite_chance_+%", 50.0),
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
fn lightning_can_ignite_enables_ignite_from_lightning_hits() {
    let without = eval_all(spell_build(
        0.0,
        0.0,
        1000.0,
        0.0,
        &[("ignite_chance_+%", 100.0)],
    ));
    approx(without[&MetricId::IgniteDps], 0.0);

    let with_flag = eval_all(spell_build(
        0.0,
        0.0,
        1000.0,
        0.0,
        &[
            ("ignite_chance_+%", 100.0),
            ("lightning_damage_can_ignite", 1.0),
        ],
    ));
    approx(with_flag[&MetricId::IgniteDps], 200.0);
}

#[test]
fn bleed_aggravate_and_bleed_becomes_poison() {
    let base = eval_all(weapon_build(
        1000.0,
        &[("bleed_on_hit_with_attacks_%", 100.0)],
    ));
    approx(base[&MetricId::BleedDps], 150.0);

    let agg = eval_all(weapon_build(
        1000.0,
        &[
            ("bleed_on_hit_with_attacks_%", 100.0),
            ("base_aggravate_bleeding_on_attack_hit_chance_%", 100.0),
        ],
    ));
    approx(agg[&MetricId::BleedDps], 300.0);

    let swapped = eval_all(weapon_build(
        1000.0,
        &[
            ("bleed_on_hit_with_attacks_%", 100.0),
            ("base_bleed_chance_is_poison_chance_instead", 1.0),
        ],
    ));
    approx(swapped[&MetricId::BleedChance], 0.0);
    approx(swapped[&MetricId::BleedDps], 0.0);
    approx(swapped[&MetricId::PoisonChance], 1.0);
    approx(swapped[&MetricId::PoisonDps], 200.0);
}

#[test]
fn shock_effect_requires_chance_and_lightning_hit() {
    let no_lightning = eval_all(spell_build(
        1000.0,
        0.0,
        0.0,
        0.0,
        &[("base_chance_to_shock_%", 100.0)],
    ));
    approx(no_lightning[&MetricId::ShockEffect], 0.0);

    let shocked = eval_all(spell_build(
        0.0,
        0.0,
        1000.0,
        0.0,
        &[
            ("base_chance_to_shock_%", 50.0),
            ("ailment_effect_+%", 50.0),
        ],
    ));
    approx(shocked[&MetricId::ShockChance], 0.50);
    approx(shocked[&MetricId::ShockEffect], 0.30);
}

#[test]
fn combined_dps_includes_bleed_and_ignite_and_poison() {
    let m = eval_all(spell_build(
        1000.0,
        1000.0,
        0.0,
        0.0,
        &[
            ("ignite_chance_+%", 100.0),
            ("bleed_on_hit_with_attacks_%", 100.0),
        ],
    ));
    approx(m[&MetricId::IgniteDps], 200.0);
    approx(m[&MetricId::BleedDps], 150.0);
    approx(m[&MetricId::CombinedDps], 2350.0);
}
