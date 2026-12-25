//! Tests for independent Minion / Companion actor evaluation (`TargetSel::Minion`).

use pobr_core::{
    BuildSpec, MetricId, MinionSpec, Provenance, ScenarioInput, Session, SourceDomain,
    SourceInstanceId, SourcePacket, StatSlot,
};

fn approx(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-6,
        "expected {expected}, got {actual}"
    );
}

fn passive_pkt(id: &str, stats: &[(&str, f64)]) -> SourcePacket {
    SourcePacket {
        instance_id: SourceInstanceId(id.into()),
        domain: SourceDomain::Passive,
        slots: stats
            .iter()
            .map(|&(stat_id, value)| StatSlot {
                stat_id: stat_id.into(),
                value,
                is_local: false,
            })
            .collect(),
        provenance: Provenance::default(),
    }
}

#[test]
fn minion_and_companion_stats_scale_minion_actor_without_polluting_player() {
    let base_build = BuildSpec {
        base_life: 1000.0,
        minion: Some(MinionSpec {
            base_damage: 100.0,
            base_aps: 1.5,
            base_life: 2000.0,
            base_crit_pct: 10.0,
            base_elem_resist: 20.0,
            damage_type: None,
            is_spell: false,
        }),
        scenario: ScenarioInput {
            apply_crit_average: true,
            ..ScenarioInput::default()
        },
        ..BuildSpec::default()
    };
    let base_rep = Session::open(base_build.clone()).unwrap().eval(&[
        MetricId::CombinedDps,
        MetricId::MaxLife,
        MetricId::MinionDps,
        MetricId::MinionMaxLife,
        MetricId::MinionAps,
        MetricId::MinionElemResist,
    ]);
    assert!(base_rep.complete);
    // Base minion: 100 * (1 + 0.10 * 1.0) * 1.5 = 165.0 DPS; Life = 2000; Res = 20.
    approx(base_rep.metrics[&MetricId::MinionDps], 165.0);
    approx(base_rep.metrics[&MetricId::MinionMaxLife], 2000.0);
    approx(base_rep.metrics[&MetricId::MinionAps], 1.5);
    approx(base_rep.metrics[&MetricId::MinionElemResist], 20.0);

    let mut scaled_build = base_build;
    scaled_build.packets.push(passive_pkt(
        "minion-companion",
        &[
            ("minion_damage_+%", 50.0),
            ("companion_damage_+%", 50.0),
            ("companion_maximum_life_+%", 40.0),
            ("minion_attack_and_cast_speed_+%", 20.0),
            ("minion_elemental_resistance_%", 80.0),
        ],
    ));
    let scaled_rep = Session::open(scaled_build).unwrap().eval(&[
        MetricId::CombinedDps,
        MetricId::MaxLife,
        MetricId::MinionDps,
        MetricId::MinionMaxLife,
        MetricId::MinionAps,
        MetricId::MinionElemResist,
    ]);
    assert!(scaled_rep.complete);
    // Player DPS and Life must remain completely unchanged.
    approx(
        scaled_rep.metrics[&MetricId::CombinedDps],
        base_rep.metrics[&MetricId::CombinedDps],
    );
    approx(scaled_rep.metrics[&MetricId::MaxLife], 1000.0);

    // Minion: dmg = 100 * (1 + 1.0) = 200; crit avg = 200 * 1.1 = 220; aps = 1.5 * 1.2 = 1.8 -> 396.0 DPS.
    // Life = 2000 * 1.4 = 2800; ElemResist capped at 75.
    approx(scaled_rep.metrics[&MetricId::MinionDps], 396.0);
    approx(scaled_rep.metrics[&MetricId::MinionMaxLife], 2800.0);
    approx(scaled_rep.metrics[&MetricId::MinionAps], 1.8);
    approx(scaled_rep.metrics[&MetricId::MinionElemResist], 75.0);
}

#[test]
fn pack_minion_resolution_scales_life_aps_and_supported_skill_mods() {
    let Ok(pack_path) = std::env::var("POBR_NEXT_PACK") else {
        return;
    };
    let pack = std::sync::Arc::new(
        pobr_core::GamePack::from_json_slice(&std::fs::read(pack_path).unwrap()).unwrap(),
    );
    let base = BuildSpec {
        skill_level: Some(("SummonBeastPlayer".into(), 12)),
        active_minion: Some(("Metadata/Monsters/GoreCharger/GoreCharger".into(), 12, 1)),
        scenario: ScenarioInput {
            enemy_level: Some(82),
            ..Default::default()
        },
        ..Default::default()
    };
    let r0 = Session::open_with_pack(base.clone(), std::sync::Arc::clone(&pack))
        .unwrap()
        .eval(&[
            MetricId::MinionMaxLife,
            MetricId::MinionDps,
            MetricId::MinionAps,
        ]);
    // Lv12 -> minion_lvl 24 -> ally_life 1135 * 1.70 = 1929.5
    approx(r0.metrics[&MetricId::MinionMaxLife], 1929.5);
    assert!(r0.metrics[&MetricId::MinionDps] > 0.0);
    assert!(r0.metrics[&MetricId::MinionAps] > 0.9);

    // Allies-in-presence attack speed must boost the resolved minion actor.
    let mut boosted = base;
    boosted.packets.push(passive_pkt(
        "sceptre",
        &[("allies_in_presence_attack_speed_+%", 50.0)],
    ));
    let r1 = Session::open_with_pack(boosted, pack)
        .unwrap()
        .eval(&[MetricId::MinionDps, MetricId::MinionAps]);
    approx(
        r1.metrics[&MetricId::MinionAps],
        r0.metrics[&MetricId::MinionAps] * 1.5,
    );
    assert!(r1.metrics[&MetricId::MinionDps] > r0.metrics[&MetricId::MinionDps] * 1.4);
}
