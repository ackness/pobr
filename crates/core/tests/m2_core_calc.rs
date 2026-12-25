use std::env;
use std::fs;
use std::sync::Arc;

use pobr_core::{
    BuildSpec, GamePack, MetricId, Provenance, ScenarioInput, Session, SlotKind, SourceDomain,
    SourceInstanceId, SourcePacket, StatSlot,
};

fn load_pack() -> Arc<GamePack> {
    let path = env::var("POBR_NEXT_PACK")
        .expect("POBR_NEXT_PACK must point to compiled game-pack-1.0.0.5.3.json");
    let bytes = fs::read(&path).expect("read compiled game-pack");
    Arc::new(GamePack::from_json_slice(&bytes).expect("parse GamePack v2"))
}

#[test]
fn m2_monster_level_armour_reduces_physical_dps() {
    let pack = load_pack();

    let b_lvl1 = BuildSpec {
        scenario: ScenarioInput {
            enemy_level: Some(1),
            ..Default::default()
        },
        ..Default::default()
    };
    let r1 = Session::open_with_pack(b_lvl1, Arc::clone(&pack))
        .expect("open lvl1")
        .eval(&[MetricId::CombinedDps]);

    let b_lvl80 = BuildSpec {
        scenario: ScenarioInput {
            enemy_level: Some(80),
            ..Default::default()
        },
        ..Default::default()
    };
    let r80 = Session::open_with_pack(b_lvl80, Arc::clone(&pack))
        .expect("open lvl80")
        .eval(&[MetricId::CombinedDps]);

    assert!(r1.complete && r80.complete);
    let dps1 = r1.metrics[&MetricId::CombinedDps];
    let dps80 = r80.metrics[&MetricId::CombinedDps];
    assert!(
        dps80 < dps1,
        "level 80 monster armour must mitigate physical DPS: lvl80={dps80} >= lvl1={dps1}"
    );
}

#[test]
fn m2_skill_level_hit_and_aps_delta_multipliers() {
    let pack = load_pack();
    let weapon_base = pack
        .base_items
        .iter()
        .find(|b| {
            b.weapon
                .is_some_and(|w| w.damage_max > 20 && w.speed_ms > 0)
        })
        .expect("real weapon base");

    let base_only = BuildSpec {
        equipped_bases: vec![(SlotKind::WeaponMain, weapon_base.id.clone())],
        ..Default::default()
    };
    let rep_base = Session::open_with_pack(base_only, Arc::clone(&pack))
        .expect("open base only")
        .eval(&[MetricId::CombinedDps, MetricId::CombinedAps]);

    // CrushingFearPlayer L1: BaseMultiplier = 1000 (+10% => 1.10x), AttackSpeedMultiplier = -25 (=> 0.75x).
    // Combined DPS product = 1.10 * 0.75 = 0.825x.
    let build = BuildSpec {
        equipped_bases: vec![(SlotKind::WeaponMain, weapon_base.id.clone())],
        skill_level: Some(("CrushingFearPlayer".into(), 1)),
        ..Default::default()
    };
    let rep = Session::open_with_pack(build, Arc::clone(&pack))
        .expect("open base+skill")
        .eval(&[MetricId::CombinedDps, MetricId::CombinedAps]);

    let base_aps = rep_base.metrics[&MetricId::CombinedAps];
    let skill_aps = rep.metrics[&MetricId::CombinedAps];
    assert!(
        (skill_aps / base_aps - 0.75).abs() < 1e-6,
        "expected 0.75x APS ratio, got {}",
        skill_aps / base_aps
    );

    let base_dps = rep_base.metrics[&MetricId::CombinedDps];
    let skill_dps = rep.metrics[&MetricId::CombinedDps];
    assert!(
        (skill_dps / base_dps - 0.825).abs() < 1e-6,
        "expected 0.825x DPS ratio (1.10 * 0.75), got {}",
        skill_dps / base_dps
    );
}

#[test]
fn m2_armour_does_not_mitigate_gain_as_extra_elemental() {
    // Default weapon avg phys hit = 150.0. 12% gain as extra fire = 18.0 fire.
    // Enemy armour = 1500 => 50% PDR on 150 raw phys => 75.0 phys + 18.0 fire = 93.0 avg hit.
    // Default APS = 1.5 => 93.0 * 1.5 = 139.5 DPS.
    let build = BuildSpec {
        packets: vec![SourcePacket {
            instance_id: SourceInstanceId("extra_fire".into()),
            domain: SourceDomain::Passive,
            slots: vec![StatSlot {
                stat_id: "non_skill_base_physical_damage_%_to_gain_as_fire".into(),
                value: 12.0,
                is_local: false,
            }],
            provenance: Provenance::default(),
        }],
        scenario: ScenarioInput {
            enemy_armour: 1500.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let rep = Session::open(build)
        .expect("open")
        .eval(&[MetricId::CombinedDps]);
    assert!(rep.complete);
    let dps = rep.metrics[&MetricId::CombinedDps];
    assert!(
        (dps - 139.5).abs() < 1e-6,
        "expected 139.5 DPS (93.0 hit * 1.5 APS), got {dps}"
    );
}

#[test]
fn m2_unknown_packless_and_invalid_inputs_fail_closed() {
    let pack = load_pack();
    let build = BuildSpec {
        allocated_passives: vec![999_999_999],
        equipped_bases: vec![(SlotKind::WeaponMain, "Metadata/Items/DoesNotExist".into())],
        skill_level: Some(("NonExistentSkill".into(), 1)),
        scenario: ScenarioInput {
            enemy_level: Some(999),
            ..Default::default()
        },
        ..Default::default()
    };

    // With pack: all 4 unknown refs fail closed.
    let rep = Session::open_with_pack(build.clone(), pack)
        .expect("open")
        .eval(&[MetricId::CombinedDps]);
    assert!(!rep.complete);
    assert_eq!(rep.coverage_gate.unsupported.len(), 4);

    // Without pack: unresolved pack refs must also fail closed (missing_game_pack).
    let rep_no_pack = Session::open(build)
        .expect("open packless")
        .eval(&[MetricId::CombinedDps]);
    assert!(!rep_no_pack.complete);
    assert!(
        rep_no_pack
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "missing_game_pack")
    );

    // Negative / NaN multipliers fail closed.
    let bad = BuildSpec {
        skill_base_multiplier: Some(-1.0),
        skill_attack_speed_multiplier: Some(f64::NAN),
        ..Default::default()
    };
    let rep_bad = Session::open(bad)
        .expect("open bad")
        .eval(&[MetricId::CombinedDps]);
    assert!(!rep_bad.complete);
}
