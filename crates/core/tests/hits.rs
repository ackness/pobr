//! Counterexample regression suite for hit settlement, PoE2 two-phase conversion,
//! non-recursive gain-as-extra, zero-floored penetration, and honest support gating.

use pobr_core::{
    BuildSpec, MetricId, Provenance, ScenarioInput, Session, SlotKind, SourceDomain,
    SourceInstanceId, SourcePacket, SpellSpec, StatSlot, WeaponSpec,
};

fn approx(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-6,
        "expected {expected}, got {actual}"
    );
}

fn weapon(slot: SlotKind, min: f64, max: f64) -> WeaponSpec {
    WeaponSpec {
        slot,
        base_phys_min: min,
        base_phys_max: max,
        base_aps: 1.0,
        base_crit_pct: 0.0,
        ignore_poison_cap: false,
        base_poison_dps: 0.0,
    }
}

fn item_pkt(id: &str, slot: SlotKind, stats: &[(&str, f64, bool)]) -> SourcePacket {
    SourcePacket {
        instance_id: SourceInstanceId(id.into()),
        domain: SourceDomain::Item {
            slot,
            is_local_section: false,
        },
        slots: stats
            .iter()
            .map(|&(s, v, l)| StatSlot {
                stat_id: s.into(),
                value: v,
                is_local: l,
            })
            .collect(),
        provenance: Provenance::default(),
    }
}

fn passive_pkt(id: &str, stats: &[(&str, f64)]) -> SourcePacket {
    SourcePacket {
        instance_id: SourceInstanceId(id.into()),
        domain: SourceDomain::Passive,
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

#[test]
fn skill_then_global_conversion_uses_phase_inputs_and_never_loops() {
    // 1. Skill 40% Phys->Fire leaves 60 Phys; global 50% Phys->Fire takes 30 of those 60 (total 70 Fire, 30 Phys).
    // With 100% Fire inc and 0% Phys inc: 30 * 1 + 70 * 2 = 170.
    let split = BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 100.0)],
        packets: vec![passive_pkt(
            "conv",
            &[
                (
                    "active_skill_base_physical_damage_%_to_convert_to_fire",
                    40.0,
                ),
                ("non_skill_base_physical_damage_%_to_convert_to_fire", 50.0),
                ("fire_damage_+%", 100.0),
            ],
        )],
        ..Default::default()
    };
    let r = Session::open(split)
        .unwrap()
        .eval(&[MetricId::MainHandAvgHit]);
    assert!(r.complete);
    approx(r.metrics[&MetricId::MainHandAvgHit], 170.0);

    // 2. Skill 50% Phys->Cold chains into global 50% Cold->Fire -> 50 Phys, 25 Cold, 25 Fire.
    // With 100% Fire inc: 50 + 25 + 25 * 2 = 125.
    let skill_to_global = BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 100.0)],
        packets: vec![passive_pkt(
            "chain",
            &[
                (
                    "active_skill_base_physical_damage_%_to_convert_to_cold",
                    50.0,
                ),
                ("non_skill_base_cold_damage_%_to_convert_to_fire", 50.0),
                ("fire_damage_+%", 100.0),
            ],
        )],
        ..Default::default()
    };
    let r = Session::open(skill_to_global)
        .unwrap()
        .eval(&[MetricId::MainHandAvgHit]);
    assert!(r.complete);
    approx(r.metrics[&MetricId::MainHandAvgHit], 125.0);

    // 3. Global-only Phys->Cold 50% + Cold->Fire 50% does NOT chain inside phase 2:
    // result stays 50 Phys, 50 Cold, 0 Fire -> with 100% Fire inc, hit stays 100.
    let global_no_chain = BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 100.0)],
        packets: vec![passive_pkt(
            "no_chain",
            &[
                ("non_skill_base_physical_damage_%_to_convert_to_cold", 50.0),
                ("non_skill_base_cold_damage_%_to_convert_to_fire", 50.0),
                ("fire_damage_+%", 100.0),
            ],
        )],
        ..Default::default()
    };
    let r = Session::open(global_no_chain)
        .unwrap()
        .eval(&[MetricId::MainHandAvgHit]);
    assert!(r.complete);
    approx(r.metrics[&MetricId::MainHandAvgHit], 100.0);

    // 4. Reverse direction (Fire->Cold 100% in skill phase) works and ignores Fire inc.
    let reverse = BuildSpec {
        spell_base: Some(SpellSpec {
            base_fire: 100.0,
            base_cast_rate: 1.0,
            ..Default::default()
        }),
        packets: vec![passive_pkt(
            "rev",
            &[
                ("active_skill_fire_damage_%_to_convert_to_cold", 100.0),
                ("fire_damage_+%", 100.0),
                ("cold_damage_+%", 50.0),
            ],
        )],
        ..Default::default()
    };
    let r = Session::open(reverse)
        .unwrap()
        .eval(&[MetricId::MainHandAvgHit]);
    assert!(r.complete);
    approx(r.metrics[&MetricId::MainHandAvgHit], 150.0);

    // 5. Over-100% skill conversion leaves 0 Phys for global conversion (not additive).
    let over_100 = BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 100.0)],
        packets: vec![passive_pkt(
            "over",
            &[
                (
                    "active_skill_base_physical_damage_%_to_convert_to_fire",
                    100.0,
                ),
                (
                    "active_skill_base_physical_damage_%_to_convert_to_cold",
                    50.0,
                ),
                ("base_physical_damage_%_to_convert_to_lightning", 100.0),
                ("lightning_damage_+%", 500.0),
            ],
        )],
        ..Default::default()
    };
    let r = Session::open(over_100)
        .unwrap()
        .eval(&[MetricId::MainHandAvgHit]);
    assert!(r.complete);
    approx(r.metrics[&MetricId::MainHandAvgHit], 100.0);
}

#[test]
fn gain_as_extra_has_no_double_application_or_recursion() {
    // 1. 100% Phys->Lightning + 10% All gain as Fire must grant 10 Fire (not 20).
    let no_double = BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 100.0)],
        packets: vec![passive_pkt(
            "nd",
            &[
                (
                    "active_skill_base_physical_damage_%_to_convert_to_lightning",
                    100.0,
                ),
                ("non_skill_base_all_damage_%_to_gain_as_fire", 10.0),
            ],
        )],
        ..Default::default()
    };
    let r = Session::open(no_double)
        .unwrap()
        .eval(&[MetricId::MainHandAvgHit]);
    assert!(r.complete);
    approx(r.metrics[&MetricId::MainHandAvgHit], 110.0);

    // 2. 100% Phys->Fire + 25% Phys gain as Cold must grant 0 Cold (Phys is already 0 post-conversion).
    let no_pre_conv_gain = BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 100.0)],
        packets: vec![passive_pkt(
            "npcg",
            &[
                (
                    "active_skill_base_physical_damage_%_to_convert_to_fire",
                    100.0,
                ),
                ("non_skill_base_physical_damage_%_to_gain_as_cold", 25.0),
            ],
        )],
        ..Default::default()
    };
    let r = Session::open(no_pre_conv_gain)
        .unwrap()
        .eval(&[MetricId::MainHandAvgHit]);
    assert!(r.complete);
    approx(r.metrics[&MetricId::MainHandAvgHit], 100.0);

    // 3. 20% Phys gain as Fire + 50% All gain as Cold: Cold gains from original 100 Phys (50), not from gained 20 Fire.
    let no_recursive = BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 100.0)],
        packets: vec![passive_pkt(
            "nr",
            &[
                ("non_skill_base_physical_damage_%_to_gain_as_fire", 20.0),
                ("non_skill_base_all_damage_%_to_gain_as_cold", 50.0),
            ],
        )],
        ..Default::default()
    };
    let r = Session::open(no_recursive)
        .unwrap()
        .eval(&[MetricId::MainHandAvgHit]);
    assert!(r.complete);
    approx(r.metrics[&MetricId::MainHandAvgHit], 170.0);
}

#[test]
fn penetration_floors_at_zero_and_skips_non_positive_resist() {
    for (enemy_res, pen, expected) in [
        (50.0, 20.0, 70.0),
        (50.0, 80.0, 100.0),
        (0.0, 30.0, 100.0),
        (-25.0, 30.0, 125.0),
        (120.0, 20.0, 30.0),
    ] {
        let build = BuildSpec {
            spell_base: Some(SpellSpec {
                base_lightning: 100.0,
                base_cast_rate: 1.0,
                ..Default::default()
            }),
            packets: vec![passive_pkt(
                "pen",
                &[("base_reduce_enemy_lightning_resistance_%", pen)],
            )],
            scenario: ScenarioInput {
                enemy_resists: [0.0, 0.0, 0.0, enemy_res, 0.0],
                ..Default::default()
            },
            ..Default::default()
        };
        let r = Session::open(build)
            .unwrap()
            .eval(&[MetricId::MainHandAvgHit]);
        assert!(r.complete);
        approx(r.metrics[&MetricId::MainHandAvgHit], expected);
    }
}

#[test]
fn local_weapon_flat_ordering_and_no_physical_flag() {
    // Base 100 + local flat 20 = 120; * 1.5 local inc = 180; + global flat 10 = 190.
    // Rally snapshot reads settled local weapon phys (180), excluding global flat (10).
    let ordering = BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 100.0)],
        packets: vec![
            item_pkt(
                "mh",
                SlotKind::WeaponMain,
                &[
                    ("local_minimum_added_physical_damage", 20.0, true),
                    ("local_maximum_added_physical_damage", 20.0, true),
                    ("local_physical_damage_+%", 50.0, true),
                ],
            ),
            item_pkt(
                "ring",
                SlotKind::Jewellery,
                &[
                    ("attack_minimum_added_physical_damage", 10.0, false),
                    ("attack_maximum_added_physical_damage", 10.0, false),
                ],
            ),
            passive_pkt(
                "rally",
                &[(
                    "rally_allies_in_presence_gain_%_of_main_hand_weapon_damage",
                    10.0,
                )],
            ),
        ],
        ..Default::default()
    };
    let r = Session::open(ordering).unwrap().eval(&[
        MetricId::MainHandAvgHit,
        MetricId::AllyInPresenceBonusDamage,
    ]);
    assert!(r.complete);
    approx(r.metrics[&MetricId::MainHandAvgHit], 190.0);
    approx(r.metrics[&MetricId::AllyInPresenceBonusDamage], 18.0);

    // local_weapon_no_physical_damage zeroes base phys AND local added phys,
    // while preserving local fire flat and global attack phys flat.
    let no_phys = BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 100.0)],
        packets: vec![
            item_pkt(
                "mh",
                SlotKind::WeaponMain,
                &[
                    ("local_weapon_no_physical_damage", 1.0, true),
                    ("local_minimum_added_physical_damage", 20.0, true),
                    ("local_maximum_added_physical_damage", 20.0, true),
                    ("local_physical_damage_+%", 50.0, true),
                    ("local_minimum_added_fire_damage", 30.0, true),
                    ("local_maximum_added_fire_damage", 30.0, true),
                ],
            ),
            item_pkt(
                "ring",
                SlotKind::Jewellery,
                &[
                    ("attack_minimum_added_physical_damage", 10.0, false),
                    ("attack_maximum_added_physical_damage", 10.0, false),
                ],
            ),
            passive_pkt(
                "rally",
                &[(
                    "rally_allies_in_presence_gain_%_of_main_hand_weapon_damage",
                    10.0,
                )],
            ),
        ],
        ..Default::default()
    };
    let r = Session::open(no_phys).unwrap().eval(&[
        MetricId::MainHandAvgHit,
        MetricId::AllyInPresenceBonusDamage,
    ]);
    assert!(r.complete);
    approx(r.metrics[&MetricId::MainHandAvgHit], 40.0);
    approx(r.metrics[&MetricId::AllyInPresenceBonusDamage], 0.0);
}

#[test]
fn close_combat_and_heft_stay_unsupported_without_unconditional_more() {
    for stat_id in [
        "support_close_combat_attack_damage_+%_final_from_distance",
        "support_heft_maximum_physical_damage_+%_final",
    ] {
        let build = BuildSpec {
            weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 100.0)],
            packets: vec![passive_pkt("sup", &[(stat_id, 30.0)])],
            ..Default::default()
        };
        let r = Session::open(build)
            .unwrap()
            .eval(&[MetricId::MainHandAvgHit]);
        assert!(!r.complete, "{stat_id} must remain incomplete/unsupported");
        assert_eq!(r.coverage_gate.unsupported.len(), 1);
        assert_eq!(r.coverage_gate.unsupported[0].stat_id, stat_id);
        approx(r.metrics[&MetricId::MainHandAvgHit], 100.0);
    }
}
