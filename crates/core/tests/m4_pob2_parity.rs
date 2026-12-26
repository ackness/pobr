//! PoB2 golden formula parity suite + real PoB2 reference build decode/coverage check.
//! Expected values come from PoB2 TestAttacks / TestDefence mathematical formulas.

use std::env;
use std::fs;
use std::sync::Arc;

use pobr_core::{
    BuildSpec, GamePack, MetricId, Provenance, ScenarioInput, Session, SlotKind, SourceDomain,
    SourceInstanceId, SourcePacket, StatSlot, WeaponSpec, decode_build_code,
};

fn pkt(id: &str, stats: &[(&str, f64)]) -> SourcePacket {
    SourcePacket {
        instance_id: SourceInstanceId(id.into()),
        domain: SourceDomain::Passive,
        slots: stats
            .iter()
            .map(|(s, v)| StatSlot {
                stat_id: (*s).into(),
                value: *v,
                is_local: false,
            })
            .collect(),
        provenance: Provenance::default(),
    }
}

fn approx(actual: f64, expected: f64, eps: f64) {
    assert!(
        (actual - expected).abs() <= eps,
        "expected {expected} ± {eps}, got {actual}"
    );
}

#[test]
fn pob2_golden_crit_multiplier_and_static_average() {
    // Base hit = 1.0, crit = 10%, base PoE2 crit mult = 2.0 + 25% bonus = 2.25.
    let build = BuildSpec {
        weapons: vec![WeaponSpec {
            slot: SlotKind::WeaponMain,
            base_phys_min: 1.0,
            base_phys_max: 1.0,
            base_aps: 1.0,
            base_crit_pct: 10.0,
            ignore_poison_cap: false,
            base_poison_dps: 0.0,
        }],
        packets: vec![pkt("crit", &[("critical_strike_multiplier_+", 25.0)])],
        scenario: ScenarioInput {
            apply_crit_average: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let rep = Session::open(build).unwrap().eval(&[
        MetricId::CritChance,
        MetricId::CritMult,
        MetricId::MainHandAvgHit,
    ]);
    assert!(rep.complete);
    approx(rep.metrics[&MetricId::CritChance], 0.10, 1e-9);
    approx(rep.metrics[&MetricId::CritMult], 2.25, 1e-9);
    // (1 - 0.1) * 1 + 0.1 * 2.25 = 1.125
    approx(rep.metrics[&MetricId::MainHandAvgHit], 1.125, 1e-9);

    // Zero crit chance -> never forces crits, avg hit stays 1.0.
    let zero_crit = BuildSpec {
        weapons: vec![WeaponSpec {
            slot: SlotKind::WeaponMain,
            base_phys_min: 1.0,
            base_phys_max: 1.0,
            base_aps: 1.0,
            base_crit_pct: 0.0,
            ignore_poison_cap: false,
            base_poison_dps: 0.0,
        }],
        scenario: ScenarioInput {
            apply_crit_average: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let rep0 = Session::open(zero_crit)
        .unwrap()
        .eval(&[MetricId::CritChance, MetricId::MainHandAvgHit]);
    assert!(rep0.complete);
    approx(rep0.metrics[&MetricId::CritChance], 0.0, 1e-9);
    approx(rep0.metrics[&MetricId::MainHandAvgHit], 1.0, 1e-9);
}

#[test]
fn pob2_golden_defence_no_armour_and_capped_res_and_pdr() {
    // Baseline: Life 60, all res -60%, no armour -> phys 60, elem/chaos 60/1.6 = 37.5.
    let base = BuildSpec {
        base_life: 60.0,
        base_es: 0.0,
        scenario: ScenarioInput {
            base_resistance_penalty: -60.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let r = Session::open(base).unwrap().eval(&[
        MetricId::PhysMaxHit,
        MetricId::FireMaxHit,
        MetricId::ChaosMaxHit,
    ]);
    assert!(r.complete);
    approx(r.metrics[&MetricId::PhysMaxHit], 60.0, 1e-6);
    approx(r.metrics[&MetricId::FireMaxHit], 37.5, 1e-6);
    // PoE2 campaign resistance penalty applies to Elemental resistances only; Chaos starts at 0%.
    approx(r.metrics[&MetricId::ChaosMaxHit], 60.0, 1e-6);

    // +200% all elem res, +200% chaos res, +200% PDR -> res capped at 75% (240), PDR capped at 90% (600).
    let capped = BuildSpec {
        base_life: 60.0,
        base_es: 0.0,
        packets: vec![pkt(
            "cap",
            &[
                ("base_resist_all_elements_%", 200.0),
                ("base_chaos_damage_resistance_%", 200.0),
                ("base_physical_damage_reduction_%", 200.0),
            ],
        )],
        scenario: ScenarioInput {
            base_resistance_penalty: -60.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let rc = Session::open(capped).unwrap().eval(&[
        MetricId::FireRes,
        MetricId::ChaosRes,
        MetricId::PhysMaxHit,
        MetricId::FireMaxHit,
        MetricId::ChaosMaxHit,
    ]);
    assert!(rc.complete);
    approx(rc.metrics[&MetricId::FireRes], 75.0, 1e-9);
    approx(rc.metrics[&MetricId::ChaosRes], 75.0, 1e-9);
    approx(rc.metrics[&MetricId::PhysMaxHit], 600.0, 1e-6);
    approx(rc.metrics[&MetricId::FireMaxHit], 240.0, 1e-6);
    approx(rc.metrics[&MetricId::ChaosMaxHit], 240.0, 1e-6);
}

#[test]
fn pob2_golden_defence_armoured_self_consistent_and_overwhelm() {
    // Life 1000, Armour 10000, res -60 -> H^2 - 1000H - 1e6 = 0 -> H = 1618.0339887...
    let armoured = BuildSpec {
        base_life: 1000.0,
        base_armour: 10000.0,
        scenario: ScenarioInput {
            base_resistance_penalty: -60.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let r = Session::open(armoured)
        .unwrap()
        .eval(&[MetricId::PhysMaxHit, MetricId::FireMaxHit]);
    assert!(r.complete);
    approx(r.metrics[&MetricId::PhysMaxHit], 1618.0339887, 1e-3);
    approx(r.metrics[&MetricId::FireMaxHit], 625.0, 1e-6);

    // Armour applies to elements: phys = 1000, fire (res 0) = 1618.0339887.
    let elem_armour = BuildSpec {
        base_life: 1000.0,
        base_armour: 10000.0,
        scenario: ScenarioInput {
            base_resistance_penalty: 0.0,
            armour_applies_to_elem: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let re = Session::open(elem_armour)
        .unwrap()
        .eval(&[MetricId::PhysMaxHit, MetricId::FireMaxHit]);
    assert!(re.complete);
    approx(re.metrics[&MetricId::PhysMaxHit], 1000.0, 1e-6);
    approx(re.metrics[&MetricId::FireMaxHit], 1618.0339887, 1e-3);

    // Armour 1e9 (90% DR cap) + 15% enemy physical overwhelm -> 75% DR -> 1000 / 0.25 = 4000.
    let ovw = BuildSpec {
        base_life: 1000.0,
        base_armour: 1e9,
        scenario: ScenarioInput {
            enemy_phys_overwhelm: 15.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let ro = Session::open(ovw).unwrap().eval(&[MetricId::PhysMaxHit]);
    assert!(ro.complete);
    approx(ro.metrics[&MetricId::PhysMaxHit], 4000.0, 1e-6);
}

#[test]
fn pob2_golden_defence_es_pool_max_res_and_stacked_damage_taken() {
    // Life 60 + ES 60 (pool 120, chaos pool 90), max res hard cap 90,
    // 50% reduced + 50% less + 20% less -> dt = 0.5 * 0.5 * 0.8 = 0.2.
    // Elem = 120 / (0.1 * 0.2) = 6000; Phys = 120 / 0.2 = 600; Chaos = 90 / (0.1 * 0.2) = 4500.
    let build = BuildSpec {
        base_life: 60.0,
        base_es: 60.0,
        packets: vec![
            pkt(
                "res",
                &[
                    ("base_resist_all_elements_%", 200.0),
                    ("base_chaos_damage_resistance_%", 200.0),
                    ("additional_maximum_all_elemental_resistances_%", 200.0),
                    ("base_maximum_chaos_damage_resistance_%", 200.0),
                ],
            ),
            pkt("dt1", &[("damage_taken_+%", -50.0)]),
            pkt("dt2", &[("damage_taken_+%_final", -50.0)]),
            pkt("dt3", &[("damage_taken_+%_final", -20.0)]),
        ],
        scenario: ScenarioInput {
            base_resistance_penalty: -60.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let r = Session::open(build).unwrap().eval(&[
        MetricId::FireRes,
        MetricId::PhysMaxHit,
        MetricId::FireMaxHit,
        MetricId::ChaosMaxHit,
    ]);
    assert!(r.complete);
    approx(r.metrics[&MetricId::FireRes], 90.0, 1e-9);
    approx(r.metrics[&MetricId::PhysMaxHit], 600.0, 1e-6);
    approx(r.metrics[&MetricId::FireMaxHit], 6000.0, 1e-4);
    approx(r.metrics[&MetricId::ChaosMaxHit], 4500.0, 1e-4);
}

#[test]
fn pob2_real_reference_build_passive_coverage_and_attribute_scaling() {
    let pack_path = env::var("POBR_NEXT_PACK")
        .expect("POBR_NEXT_PACK must point to compiled game-pack-1.0.0.5.3.json");
    let pack = Arc::new(
        GamePack::from_json_slice(&fs::read(&pack_path).expect("read game-pack"))
            .expect("parse game-pack"),
    );

    // Optional real PoB2 code audit when POBR_POB2_SAMPLE_CODE is provided.
    if let Ok(code_path) = env::var("POBR_POB2_SAMPLE_CODE") {
        let code = fs::read_to_string(&code_path).expect("read sample PoB2 code");
        let decoded = decode_build_code(&code).expect("decode real PoB2 build code");
        assert!(decoded.level >= 1);
        assert!(!decoded.passive_nodes.is_empty());

        let build = BuildSpec {
            level: decoded.level,
            allocated_passives: decoded.passive_nodes,
            ..Default::default()
        };
        let rep = Session::open_with_pack(build, Arc::clone(&pack))
            .expect("open real build")
            .eval(&[MetricId::MaxLife, MetricId::MaxMana, MetricId::CombinedDps]);
        let handled = rep.coverage_gate.modeled_slots + rep.coverage_gate.no_combat_slots;
        let total = handled + rep.coverage_gate.unsupported.len();
        assert!(total > 0);
        let pct = (handled as f64) * 100.0 / (total as f64);
        assert!(
            pct >= 60.0,
            "real PoB2 passive coverage too low: {handled}/{total} ({pct:.1}%)"
        );
    }

    // Attribute scaling check: +50 Str -> +100 Life; +30 Int -> +60 Mana; +10% SkillSpeed -> +10% APS.
    let attr_build = BuildSpec {
        base_life: 500.0,
        base_mana: 200.0,
        packets: vec![pkt(
            "attrs",
            &[
                ("base_strength", 50.0),
                ("base_intelligence", 30.0),
                ("skill_speed_+%", 10.0),
            ],
        )],
        ..Default::default()
    };
    let ra = Session::open(attr_build).unwrap().eval(&[
        MetricId::MaxLife,
        MetricId::MaxMana,
        MetricId::CombinedAps,
    ]);
    assert!(ra.complete);
    approx(ra.metrics[&MetricId::MaxLife], 600.0, 1e-9);
    approx(ra.metrics[&MetricId::MaxMana], 260.0, 1e-9);
    approx(ra.metrics[&MetricId::CombinedAps], 1.65, 1e-9);
}

#[test]
fn spell_ignores_elem_attack_damage_and_unexecuted_flask_stays_unsupported() {
    let base_spell = pobr_core::SpellSpec {
        base_lightning: 100.0,
        base_cast_rate: 1.0,
        base_crit_pct: 0.0,
        ..Default::default()
    };

    // 1. Attack-only elemental damage must NOT scale a spell.
    let spell_with_attack_elem = BuildSpec {
        spell_base: Some(base_spell.clone()),
        packets: vec![pkt(
            "atk_elem",
            &[("elemental_damage_with_attack_skills_+%", 50.0)],
        )],
        ..Default::default()
    };
    let r_atk = Session::open(spell_with_attack_elem)
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
    assert!(r_atk.complete);
    approx(r_atk.metrics[&MetricId::CombinedDps], 100.0, 1e-9);

    // 2. Generic elemental_damage_+% DOES scale a spell.
    let spell_with_generic_elem = BuildSpec {
        spell_base: Some(base_spell),
        packets: vec![pkt("gen_elem", &[("elemental_damage_+%", 50.0)])],
        ..Default::default()
    };
    let r_gen = Session::open(spell_with_generic_elem)
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
    assert!(r_gen.complete);
    approx(r_gen.metrics[&MetricId::CombinedDps], 150.0, 1e-9);

    // 3. Unexecuted flask-local stats must stay honestly unsupported (never fake coverage).
    let flask_build = BuildSpec {
        packets: vec![pkt("flk", &[("local_max_charges_+%", 20.0)])],
        ..Default::default()
    };
    let r_flk = Session::open(flask_build)
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
    assert!(!r_flk.complete);
    assert_eq!(r_flk.coverage_gate.unsupported.len(), 1);
}

#[test]
fn pob2_golden_conversion_conservation_penetration_and_survival_regen() {
    // 1. 100% Physical -> Fire conversion bypasses enemy armour completely and stays conserved.
    let conv_build = BuildSpec {
        weapons: vec![WeaponSpec {
            slot: SlotKind::WeaponMain,
            base_phys_min: 100.0,
            base_phys_max: 100.0,
            base_aps: 1.0,
            base_crit_pct: 0.0,
            ignore_poison_cap: false,
            base_poison_dps: 0.0,
        }],
        packets: vec![pkt(
            "conv",
            &[(
                "active_skill_base_physical_damage_%_to_convert_to_fire",
                100.0,
            )],
        )],
        scenario: ScenarioInput {
            enemy_armour: 10_000.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let rc = Session::open(conv_build)
        .unwrap()
        .eval(&[MetricId::MainHandAvgHit]);
    assert!(rc.complete);
    approx(rc.metrics[&MetricId::MainHandAvgHit], 100.0, 1e-9);

    // 2. Enemy resistance (50% lightning) mitigated by 20% penetration -> 70% damage dealt.
    let pen_build = BuildSpec {
        spell_base: Some(pobr_core::SpellSpec {
            base_lightning: 100.0,
            base_cast_rate: 1.0,
            base_crit_pct: 0.0,
            ..Default::default()
        }),
        packets: vec![pkt(
            "pen",
            &[("base_reduce_enemy_lightning_resistance_%", 20.0)],
        )],
        scenario: ScenarioInput {
            enemy_resists: [0.0, 0.0, 0.0, 50.0, 0.0],
            ..Default::default()
        },
        ..Default::default()
    };
    let rp = Session::open(pen_build)
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
    assert!(rp.complete);
    approx(rp.metrics[&MetricId::CombinedDps], 70.0, 1e-9);

    // 3. Life regen: 1000 life * (120%/min = 2%/s) * (1 + 50% inc) = 30/s.
    //    Evade vs lvl 90 monster accuracy (2821): 95 * 5000 / (5000 + 4 * 2821) = 29.169737%.
    let regen_build = BuildSpec {
        base_life: 1000.0,
        base_evasion: 5000.0,
        packets: vec![pkt(
            "reg",
            &[
                ("life_regeneration_rate_per_minute_%", 120.0),
                ("life_regeneration_rate_+%", 50.0),
            ],
        )],
        scenario: ScenarioInput {
            enemy_accuracy: Some(2821.0),
            ..Default::default()
        },
        ..Default::default()
    };
    let rr = Session::open(regen_build)
        .unwrap()
        .eval(&[MetricId::LifeRegen, MetricId::EvadeChance]);
    assert!(rr.complete);
    approx(rr.metrics[&MetricId::LifeRegen], 30.0, 1e-6);
    approx(rr.metrics[&MetricId::EvadeChance], 29.1697371653, 1e-6);
}
