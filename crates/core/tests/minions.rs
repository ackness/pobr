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
            ..Default::default()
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

#[test]
fn codex_minion_and_pack_validation_regressions() {
    use pobr_core::pack::{
        GamePack, MonsterLevelRecord, MonsterVarietyRecord, PACK_SCHEMA_VERSION, PackMeta,
    };

    // #9 minion_attack_speed_+% requires ATTACK and must NOT boost a spell minion.
    let spell_minion = BuildSpec {
        minion: Some(MinionSpec {
            base_damage: 100.0,
            base_aps: 1.0,
            base_life: 1000.0,
            base_crit_pct: 0.0,
            damage_type: Some(pobr_core::DamageType::Fire),
            is_spell: true,
            ..Default::default()
        }),
        packets: vec![passive_pkt("mas", &[("minion_attack_speed_+%", 50.0)])],
        ..Default::default()
    };
    let r_sm = Session::open(spell_minion)
        .unwrap()
        .eval(&[MetricId::MinionAps]);
    assert!(r_sm.complete);
    approx(r_sm.metrics[&MetricId::MinionAps], 1.0);

    // #13 Packless active_minion fails closed.
    let packless = BuildSpec {
        active_minion: Some(("NonExistentMinion".into(), 20, 1)),
        ..Default::default()
    };
    let r_pl = Session::open(packless)
        .unwrap()
        .eval(&[MetricId::MinionDps]);
    assert!(!r_pl.complete);
    assert!(
        r_pl.coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "missing_game_pack")
    );

    // #13 Unknown variety & out-of-bounds skill_idx fail closed;
    // #17 Overflowing resists [i32::MAX, 1, 1, 0] rejected on JSON load AND never panics in-memory.
    let bad_pack = GamePack {
        meta: PackMeta {
            schema_version: PACK_SCHEMA_VERSION,
            game_patch: "1.0.1.2.2".into(),
            realm: "international".into(),
            facts_sha256: "0".repeat(64),
        },
        stats: vec![],
        mods: vec![],
        csd: vec![],
        skill_sets: vec![],
        passives: vec![],
        base_items: vec![],
        skill_levels: vec![],
        monster_levels: vec![MonsterLevelRecord {
            level: 20,
            life: 1000,
            armour: 100,
            accuracy: 100,
            evasion: 100,
            damage: 10.0,
            ailment_threshold: 100,
            ally_life: 1000,
            minion_damage: 50.0,
        }],
        monster_varieties: vec![MonsterVarietyRecord {
            id: "Metadata/Monsters/TestOverflow".into(),
            name: "Test".into(),
            life_mult: 100,
            damage_mult: 100,
            attack_speed_ms: 1000,
            attack_crit_bp: 500,
            resists: [i32::MAX, 1, 1, 0],
            granted_effects: vec![],
        }],
        minion_level_scaling: vec![(20, 20)],
        named_grants: vec![],
        jewel_slots: vec![],
        gem_effects: vec![],
    };
    let bad_json = serde_json::to_vec(&bad_pack).unwrap();
    assert!(
        GamePack::from_json_slice(&bad_json).is_err(),
        "corrupt resists must be rejected at pack load time"
    );

    let arc_bad = std::sync::Arc::new(bad_pack);
    let r_ov = Session::open_with_pack(
        BuildSpec {
            active_minion: Some(("Metadata/Monsters/TestOverflow".into(), 20, 1)),
            ..Default::default()
        },
        std::sync::Arc::clone(&arc_bad),
    )
    .unwrap()
    .eval(&[MetricId::MinionElemResist, MetricId::MinionDps]);
    assert!(r_ov.complete);
    assert!(r_ov.metrics[&MetricId::MinionElemResist].is_finite());

    for (m_id, sk_idx, want_reason) in [
        ("UnknownMonsterXYZ", 1, "unknown_minion_variety"),
        (
            "Metadata/Monsters/TestOverflow",
            0,
            "unknown_minion_skill_index",
        ),
        (
            "Metadata/Monsters/TestOverflow",
            2,
            "unknown_minion_skill_index",
        ),
    ] {
        let r = Session::open_with_pack(
            BuildSpec {
                active_minion: Some((m_id.into(), 20, sk_idx)),
                ..Default::default()
            },
            std::sync::Arc::clone(&arc_bad),
        )
        .unwrap()
        .eval(&[MetricId::MinionDps]);
        assert!(!r.complete, "expected incomplete for {m_id} idx={sk_idx}");
        assert!(
            r.coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == want_reason),
            "expected {want_reason}, got {:?}",
            r.coverage_gate.unsupported
        );
    }

    // #9 Real pack: RaiseZombiePlayer accepts SupportMeleePhysicalDamagePlayer & SupportBrutalityPlayerThree
    //    via MinionActiveSkillTypes (`Melee`, `Hit`).
    let Ok(pack_path) = std::env::var("POBR_NEXT_PACK") else {
        return;
    };
    let pack =
        std::sync::Arc::new(GamePack::from_json_slice(&std::fs::read(pack_path).unwrap()).unwrap());
    let z_id = pack
        .monster_varieties
        .iter()
        .find(|v| v.id.contains("RaisedZombie"))
        .map(|v| v.id.clone())
        .unwrap_or_else(|| "Metadata/Monsters/GoreCharger/GoreCharger".into());
    let z_base = BuildSpec {
        skill_level: Some(("RaiseZombiePlayer".into(), 20)),
        active_minion: Some((z_id, 20, 1)),
        ..Default::default()
    };
    let rz0 = Session::open_with_pack(z_base.clone(), std::sync::Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::MinionDps, MetricId::MinionAps]);
    let mut z_mpd = z_base.clone();
    z_mpd
        .linked_supports
        .push("SupportMeleePhysicalDamagePlayer".into());
    let rz1 = Session::open_with_pack(z_mpd, std::sync::Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::MinionDps, MetricId::MinionAps]);
    approx(
        rz1.metrics[&MetricId::MinionAps],
        rz0.metrics[&MetricId::MinionAps] * 0.90,
    );
    assert!(rz1.metrics[&MetricId::MinionDps] > rz0.metrics[&MetricId::MinionDps] * 1.15);

    let mut z_brut = z_base;
    z_brut
        .linked_supports
        .push("SupportBrutalityPlayerThree".into());
    let rz2 = Session::open_with_pack(z_brut, std::sync::Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::MinionDps]);
    approx(
        rz2.metrics[&MetricId::MinionDps],
        rz0.metrics[&MetricId::MinionDps] * 1.30,
    );

    // Codex re-check #3 & #9 regressions on real 1.0.1.2.2 pack.
    // #9 Empty minion ID -> unknown_minion_variety; ambiguous prefix "Raised" -> ambiguous_minion_variety.
    for (mid, want) in [
        ("", "unknown_minion_variety"),
        ("Raised", "ambiguous_minion_variety"),
    ] {
        let r = Session::open_with_pack(
            BuildSpec {
                skill_level: Some(("SummonSpectrePlayer".into(), 20)),
                active_minion: Some((mid.into(), 20, 1)),
                ..Default::default()
            },
            std::sync::Arc::clone(&pack),
        )
        .unwrap()
        .eval(&[MetricId::MinionDps]);
        assert!(!r.complete, "minion `{mid}` must fail closed");
        assert!(
            r.coverage_gate.unsupported.iter().any(|u| u.reason == want),
            "expected {want} for `{mid}`, got {:?}",
            r.coverage_gate.unsupported
        );
    }

    // #3a ForsakenSon skill 5 (MPWForsakenSonRubbleToss) has base_deal_no_damage -> 0 MinionDps.
    let r_rubble = Session::open_with_pack(
        BuildSpec {
            skill_level: Some(("SummonSpectrePlayer".into(), 20)),
            active_minion: Some(("Metadata/Monsters/Act2/ForsakenSon".into(), 20, 5)),
            ..Default::default()
        },
        std::sync::Arc::clone(&pack),
    )
    .unwrap()
    .eval(&[MetricId::MinionDps]);
    approx(r_rubble.metrics[&MetricId::MinionDps], 0.0);

    // #3b ForsakenSon skill 1 (MeleeAtAnimationSpeedFire, 40% phys->fire) fails closed with exact
    //     unexecuted conversion stat AND never pollutes player DPS (Codex 373c3d0a #1).
    let r_fs1 = Session::open_with_pack(
        BuildSpec {
            skill_level: Some(("SummonSpectrePlayer".into(), 20)),
            active_minion: Some(("Metadata/Monsters/Act2/ForsakenSon".into(), 20, 1)),
            ..Default::default()
        },
        std::sync::Arc::clone(&pack),
    )
    .unwrap()
    .eval(&[MetricId::MinionDps]);
    assert!(!r_fs1.complete);
    assert!(
        r_fs1.coverage_gate.unsupported.iter().any(|u| {
            u.stat_id == "active_skill_base_physical_damage_%_to_convert_to_fire"
                && u.reason == "unexecuted_mod_key"
        }),
        "expected exact unexecuted conversion stat, got {:?}",
        r_fs1.coverage_gate.unsupported
    );

    let r_fs1_player = Session::open_with_pack(
        BuildSpec {
            weapons: vec![pobr_core::WeaponSpec {
                slot: pobr_core::SlotKind::WeaponMain,
                base_phys_min: 1000.0,
                base_phys_max: 1000.0,
                base_aps: 1.0,
                base_crit_pct: 0.0,
                ..Default::default()
            }],
            active_minion: Some(("Metadata/Monsters/Act2/ForsakenSon".into(), 20, 1)),
            scenario: ScenarioInput {
                enemy_resists: [0.0, 75.0, 0.0, 0.0, 0.0],
                ..Default::default()
            },
            ..Default::default()
        },
        std::sync::Arc::clone(&pack),
    )
    .unwrap()
    .eval(&[MetricId::CombinedDps, MetricId::MinionDps]);
    assert!(!r_fs1_player.complete);
    approx(r_fs1_player.metrics[&MetricId::CombinedDps], 1000.0);
    assert!(r_fs1_player.metrics[&MetricId::MinionDps] > 0.0);
    assert!(r_fs1_player.coverage_gate.unsupported.iter().any(|u| {
        u.stat_id == "active_skill_base_physical_damage_%_to_convert_to_fire"
            && u.reason == "unexecuted_mod_key"
    }));

    // Codex 373c3d0a #7: Explicit `minion` + `active_minion` conflict fails closed even for bad IDs.
    for mid in ["Missing", "", "Raised"] {
        let r_conf = Session::open_with_pack(
            BuildSpec {
                minion: Some(MinionSpec {
                    base_damage: 100.0,
                    base_aps: 2.0,
                    ..Default::default()
                }),
                active_minion: Some((mid.into(), 20, 1)),
                ..Default::default()
            },
            std::sync::Arc::clone(&pack),
        )
        .unwrap()
        .eval(&[MetricId::MinionDps]);
        assert!(
            !r_conf.complete,
            "conflicting minion + active_minion `{mid}` must fail closed"
        );
        assert!(
            r_conf
                .coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == "conflicting_minion_spec")
        );
    }

    // Codex 373c3d0a #2: Unexecuted AlliesInPresence stats fail closed on minion builds.
    for stat in [
        "allies_in_presence_accuracy_rating",
        "allies_in_presence_life_regeneration_rate_per_minute",
    ] {
        let r_ally = Session::open_with_pack(
            BuildSpec {
                active_minion: Some((
                    "Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonArcherPlayerSummoned"
                        .into(),
                    20,
                    1,
                )),
                packets: vec![passive_pkt("ally_unexec", &[(stat, 600.0)])],
                ..Default::default()
            },
            std::sync::Arc::clone(&pack),
        )
        .unwrap()
        .eval(&[MetricId::MinionDps]);
        assert!(!r_ally.complete, "{stat} must fail closed");
        assert!(
            r_ally
                .coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == "unexecuted_mod_key" && u.stat_id == stat)
        );
    }

    // #3c AnchoriteMother skill 4 + SupportControlledDestructionPlayer honors global_cannot_crit.
    let anchorite = |crit_avg: bool| BuildSpec {
        skill_level: Some(("SummonSpectrePlayer".into(), 20)),
        active_minion: Some(("Metadata/Monsters/Anchorite/AnchoriteMother".into(), 20, 4)),
        linked_supports: vec!["SupportControlledDestructionPlayer".into()],
        scenario: ScenarioInput {
            apply_crit_average: crit_avg,
            ..Default::default()
        },
        ..Default::default()
    };
    let r_anc_no = Session::open_with_pack(anchorite(false), std::sync::Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::MinionDps]);
    let r_anc_yes = Session::open_with_pack(anchorite(true), std::sync::Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::MinionDps]);
    assert!(r_anc_no.metrics[&MetricId::MinionDps] > 0.0);
    approx(
        r_anc_yes.metrics[&MetricId::MinionDps],
        r_anc_no.metrics[&MetricId::MinionDps],
    );

    // #3d SkeletonArcherPlayerSummoned skill 1 + SupportProjectileDecelerationPlayer applies +10% projectile More
    //     while honestly flagging unexecuted projectile speed More.
    let archer = BuildSpec {
        skill_level: Some(("SummonSpectrePlayer".into(), 20)),
        active_minion: Some((
            "Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonArcherPlayerSummoned".into(),
            20,
            1,
        )),
        ..Default::default()
    };
    let r_ar0 = Session::open_with_pack(archer.clone(), std::sync::Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::MinionDps]);
    let mut archer_sp = archer;
    archer_sp
        .linked_supports
        .push("SupportProjectileDecelerationPlayer".into());
    let r_ar1 = Session::open_with_pack(archer_sp, std::sync::Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::MinionDps]);
    approx(
        r_ar1.metrics[&MetricId::MinionDps],
        r_ar0.metrics[&MetricId::MinionDps] * 1.10,
    );
    assert!(!r_ar1.complete);
    assert!(
        r_ar1
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.reason == "unexecuted_mod_key")
    );

    // Codex 15200e9c #1: deals_no_damage skill + minion + SupportAddedChaosDamagePlayer
    //                    must fail closed with unexecuted_mod_key (both Verisium & Spectre).
    for sk in ["VerisiumManifestationPlayer", "SummonSpectrePlayer"] {
        let r_no_dmg_sup = Session::open_with_pack(
            BuildSpec {
                skill_level: Some((sk.into(), 20)),
                active_minion: Some((
                    "Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonArcherPlayerSummoned"
                        .into(),
                    20,
                    1,
                )),
                linked_supports: vec!["SupportAddedChaosDamagePlayer".into()],
                ..Default::default()
            },
            std::sync::Arc::clone(&pack),
        )
        .unwrap()
        .eval(&[MetricId::MinionDps]);
        assert!(!r_no_dmg_sup.complete, "{sk} + AddedChaos must fail closed");
        assert!(
            r_no_dmg_sup.coverage_gate.unsupported.iter().any(|u| {
                u.reason == "unexecuted_mod_key"
                    && u.stat_id == "non_skill_base_all_damage_%_to_gain_as_chaos"
            }),
            "expected unexecuted_mod_key for {sk}, got {:?}",
            r_no_dmg_sup.coverage_gate.unsupported
        );
    }

    // Codex 15200e9c #2: Support matching ONLY minion (AnchoriteMother Spell) must NOT leak
    //                    global_cannot_crit onto non-Spell player skill (MeleePlayer).
    let r_iso = Session::open_with_pack(
        BuildSpec {
            weapons: vec![pobr_core::WeaponSpec {
                slot: pobr_core::SlotKind::WeaponMain,
                base_phys_min: 1000.0,
                base_phys_max: 1000.0,
                base_aps: 1.0,
                base_crit_pct: 100.0,
                ..Default::default()
            }],
            skill_level: Some(("MeleePlayer".into(), 20)),
            active_minion: Some(("Metadata/Monsters/Anchorite/AnchoriteMother".into(), 20, 4)),
            linked_supports: vec!["SupportControlledDestructionPlayer".into()],
            scenario: ScenarioInput {
                apply_crit_average: true,
                ..Default::default()
            },
            ..Default::default()
        },
        std::sync::Arc::clone(&pack),
    )
    .unwrap()
    .eval(&[
        MetricId::CritChance,
        MetricId::CombinedDps,
        MetricId::MinionDps,
    ]);
    assert!(r_iso.complete);
    approx(r_iso.metrics[&MetricId::CritChance], 1.0);
    approx(r_iso.metrics[&MetricId::CombinedDps], 6240.0);

    // Codex 15200e9c #3: Multi-element minion spell (GoblinGiantBoss skill 8: Phys + Lightning,
    //                    12500ms cooldown) responds to BOTH resists AND honors cooldown APS.
    let goblin = |res: [f64; 5]| {
        Session::open_with_pack(
            BuildSpec {
                active_minion: Some((
                    "Metadata/Monsters/Goblins/GoblinGiantBoss/GoblinGiantBoss".into(),
                    20,
                    8,
                )),
                scenario: ScenarioInput {
                    enemy_resists: res,
                    ..Default::default()
                },
                ..Default::default()
            },
            std::sync::Arc::clone(&pack),
        )
        .unwrap()
        .eval(&[MetricId::MinionDps, MetricId::MinionAps])
    };
    let g0 = goblin([0.0; 5]);
    let g_lit90 = goblin([0.0, 0.0, 0.0, 90.0, 0.0]);
    let g_phys90 = goblin([90.0, 0.0, 0.0, 0.0, 0.0]);
    assert!(g0.complete && g_lit90.complete && g_phys90.complete);
    // 12500ms cooldown -> tick-quantized to ceil(12.5/0.033)*0.033 = 12.507s -> ~0.079955 APS.
    approx(g0.metrics[&MetricId::MinionAps], 1.0 / 12.507);
    assert!(
        g_lit90.metrics[&MetricId::MinionDps] < g0.metrics[&MetricId::MinionDps] * 0.65,
        "lightning resist 90% must reduce GoblinGiantBoss DPS: base={}, lit90={}",
        g0.metrics[&MetricId::MinionDps],
        g_lit90.metrics[&MetricId::MinionDps]
    );
    assert!(
        g_phys90.metrics[&MetricId::MinionDps] < g0.metrics[&MetricId::MinionDps] * 0.65,
        "phys resist 90% must reduce GoblinGiantBoss DPS: base={}, phys90={}",
        g0.metrics[&MetricId::MinionDps],
        g_phys90.metrics[&MetricId::MinionDps]
    );

    // Codex 15200e9c #7: Out-of-range raw minion levels (0 and 999) must fail closed, never clamp.
    for bad_lvl in [0u16, 999] {
        let r_bad = Session::open_with_pack(
            BuildSpec {
                active_minion: Some((
                    "Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonArcherPlayerSummoned"
                        .into(),
                    bad_lvl,
                    1,
                )),
                ..Default::default()
            },
            std::sync::Arc::clone(&pack),
        )
        .unwrap()
        .eval(&[MetricId::MinionDps]);
        assert!(
            !r_bad.complete,
            "raw minion level {bad_lvl} must fail closed"
        );
        assert!(
            r_bad
                .coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == "unknown_minion_level_scaling")
        );
    }

    // Codex 616a0603 #2a: Dual-matching support (MeleePlayer + SkeletonArcher both have Hit)
    //                     must fail closed when minion side does not execute ConvertOrGain / DamageMax.
    for (sup_id, want_stat) in [
        (
            "SupportAddedChaosDamagePlayer",
            "non_skill_base_all_damage_%_to_gain_as_chaos",
        ),
        (
            "SupportHeftPlayer",
            "support_heft_maximum_physical_damage_+%_final",
        ),
    ] {
        let r_dual = Session::open_with_pack(
            BuildSpec {
                skill_level: Some(("MeleePlayer".into(), 20)),
                active_minion: Some((
                    "Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonArcherPlayerSummoned"
                        .into(),
                    20,
                    1,
                )),
                linked_supports: vec![sup_id.into()],
                ..Default::default()
            },
            std::sync::Arc::clone(&pack),
        )
        .unwrap()
        .eval(&[MetricId::CombinedDps, MetricId::MinionDps]);
        assert!(!r_dual.complete, "{sup_id} dual-match must fail closed");
        assert!(
            r_dual
                .coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == "unexecuted_mod_key" && u.stat_id == want_stat),
            "expected unexecuted_mod_key for {want_stat}, got {:?}",
            r_dual.coverage_gate.unsupported
        );
    }

    // Codex 616a0603 #4: Minion elemental damage respects enemy_exposures identically to enemy_resists.
    let eval_exp = |res: [f64; 5], exp: [f64; 5]| {
        Session::open_with_pack(
            BuildSpec {
                skill_level: Some(("LightningBoltPlayer".into(), 20)),
                active_minion: Some((
                    "Metadata/Monsters/Goblins/GoblinGiantBoss/GoblinGiantBoss".into(),
                    20,
                    8,
                )),
                scenario: ScenarioInput {
                    enemy_resists: res,
                    enemy_exposures: exp,
                    ..Default::default()
                },
                ..Default::default()
            },
            std::sync::Arc::clone(&pack),
        )
        .unwrap()
        .eval(&[MetricId::CombinedDps, MetricId::MinionDps])
    };
    let e_base = eval_exp([0.0; 5], [0.0; 5]);
    let e_res = eval_exp([0.0, 0.0, 0.0, -20.0, 0.0], [0.0; 5]);
    let e_exp = eval_exp([0.0; 5], [0.0, 0.0, 0.0, -20.0, 0.0]);
    assert!(e_base.complete && e_res.complete && e_exp.complete);
    approx(
        e_exp.metrics[&MetricId::CombinedDps],
        e_res.metrics[&MetricId::CombinedDps],
    );
    approx(
        e_exp.metrics[&MetricId::MinionDps],
        e_res.metrics[&MetricId::MinionDps],
    );
    assert!(e_exp.metrics[&MetricId::MinionDps] > e_base.metrics[&MetricId::MinionDps] * 1.05);

    // Codex f150f322 #2: Player-only `SupportLightningMasteryPlayer` must boost `LightningBoltPlayer`
    //                    WITHOUT leaking +1 level to non-Lightning `SkeletonArcher`, identically
    //                    across both `linked_supports` and `supports`.
    let base_lm = BuildSpec {
        skill_level: Some(("LightningBoltPlayer".into(), 20)),
        active_minion: Some((
            "Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonArcherPlayerSummoned".into(),
            20,
            1,
        )),
        ..Default::default()
    };
    let r_linked = Session::open_with_pack(
        BuildSpec {
            linked_supports: vec!["SupportLightningMasteryPlayer".into()],
            ..base_lm.clone()
        },
        std::sync::Arc::clone(&pack),
    )
    .unwrap()
    .eval(&[MetricId::CombinedDps, MetricId::MinionDps]);
    let r_sup = Session::open_with_pack(
        BuildSpec {
            supports: vec![pobr_core::SupportSpec {
                id: "SupportLightningMasteryPlayer".into(),
                packet: SourcePacket {
                    instance_id: SourceInstanceId("sup:lm".into()),
                    domain: SourceDomain::Skill {
                        effect_id: "SupportLightningMasteryPlayer".into(),
                        set_id: "SupportLightningMasteryPlayer".into(),
                    },
                    slots: vec![StatSlot {
                        stat_id: "supported_lightning_skill_gem_level_+".into(),
                        value: 1.0,
                        is_local: false,
                    }],
                    provenance: Provenance::default(),
                },
            }],
            ..base_lm
        },
        std::sync::Arc::clone(&pack),
    )
    .unwrap()
    .eval(&[MetricId::CombinedDps, MetricId::MinionDps]);
    assert!(r_linked.complete && r_sup.complete);
    approx(
        r_linked.metrics[&MetricId::CombinedDps],
        r_sup.metrics[&MetricId::CombinedDps],
    );
    assert!((r_linked.metrics[&MetricId::CombinedDps] - 397.647_058_8).abs() < 1e-4);
    approx(r_linked.metrics[&MetricId::MinionDps], 234.6);
    approx(r_sup.metrics[&MetricId::MinionDps], 234.6);

    // Codex a77816b8 #2: `SupportMinionMasteryPlayer` (+1 minion gem level) on summoning gem
    //                    `VerisiumManifestationPlayer Lv20` propagates +1 to summoned minion
    //                    across BOTH `linked_supports` and `supports` (matching Lv21 direct).
    let base_mm = BuildSpec {
        level: 50,
        class_name: "Witch".into(),
        skill_level: Some(("VerisiumManifestationPlayer".into(), 20)),
        active_minion: Some((
            "Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonArcherPlayerSummoned".into(),
            20,
            1,
        )),
        scenario: ScenarioInput {
            apply_crit_average: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let r_mm_linked = Session::open_with_pack(
        BuildSpec {
            linked_supports: vec!["SupportMinionMasteryPlayer".into()],
            ..base_mm.clone()
        },
        std::sync::Arc::clone(&pack),
    )
    .unwrap()
    .eval(&[MetricId::MinionDps, MetricId::MinionMaxLife]);
    let r_mm_sup = Session::open_with_pack(
        BuildSpec {
            supports: vec![pobr_core::SupportSpec {
                id: "SupportMinionMasteryPlayer".into(),
                packet: SourcePacket {
                    instance_id: SourceInstanceId("sup:mm".into()),
                    domain: SourceDomain::Skill {
                        effect_id: "SupportMinionMasteryPlayer".into(),
                        set_id: "SupportMinionMasteryPlayer".into(),
                    },
                    slots: vec![StatSlot {
                        stat_id: "supported_minion_skill_gem_level_+".into(),
                        value: 1.0,
                        is_local: false,
                    }],
                    provenance: Provenance::default(),
                },
            }],
            ..base_mm
        },
        pack,
    )
    .unwrap()
    .eval(&[MetricId::MinionDps, MetricId::MinionMaxLife]);
    assert!(r_mm_linked.complete && r_mm_sup.complete);
    approx(r_mm_linked.metrics[&MetricId::MinionDps], 277.725);
    approx(r_mm_linked.metrics[&MetricId::MinionMaxLife], 1489.4);
    approx(r_mm_sup.metrics[&MetricId::MinionDps], 277.725);
    approx(r_mm_sup.metrics[&MetricId::MinionMaxLife], 1489.4);
}

#[test]
fn squire_companion_xml_import_and_equipment_calculation() {
    let Some(pack_path) = std::env::var_os("POBR_NEXT_PACK") else {
        return;
    };
    let pack = std::sync::Arc::new(
        pobr_core::GamePack::from_json_slice(&std::fs::read(pack_path).unwrap()).unwrap(),
    );
    let decoder = pobr_core::ClipboardDecoder::from_pack(&pack);

    // 1. Real PoB2-style XML with Knight `SquireCompanionPlayer`, `Squire Weapon 1` (Holy Longsword),
    //    and `Squire Body Armour` (+100 Life, +40 Strength, +30% Fire Res) must calculate Squire DPS/Life/Res
    //    without polluting Player DPS!
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<PathOfBuilding2>
  <Build level="90" className="Duelist" ascendClassName="Knight" mainSocketGroup="1"/>
  <Skills activeSkillSet="1">
    <SkillSet id="1">
      <Skill enabled="true" mainActiveSkill="1">
        <Gem skillId="MeleePlayer" level="20" enabled="true"/>
      </Skill>
      <Skill enabled="true" mainActiveSkill="1">
        <Gem skillId="SquireCompanionPlayer" level="20" enabled="true"/>
      </Skill>
    </SkillSet>
  </Skills>
  <Items activeItemSet="1">
    <Item id="1">
Rarity: RARE
Player Blade
Holy Longsword
Quality: 20
Implicits: 0
100% increased Physical Damage
    </Item>
    <Item id="2">
Rarity: RARE
Squire Greatsword
Holy Longsword
Quality: 20
Implicits: 0
150% increased Physical Damage
20% increased Attack Speed
Adds 20 to 40 Physical Damage
    </Item>
    <Item id="3">
Rarity: RARE
Squire Plate
Vaal Cuirass
Armour: 800
Implicits: 0
+100 to maximum Life
+40 to Strength
+30% to all Elemental Resistances
    </Item>
    <ItemSet id="1" weaponSet="1">
      <Slot name="Weapon 1" itemId="1"/>
      <Slot name="Squire Weapon 1" itemId="2"/>
      <Slot name="Squire Body Armour" itemId="3"/>
    </ItemSet>
  </Items>
</PathOfBuilding2>"#;

    use flate2::{Compression, write::ZlibEncoder};
    use std::io::Write;
    let encode = |x: &str| {
        let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
        z.write_all(x.as_bytes()).unwrap();
        let bytes = z.finish().unwrap();
        const B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut out = String::new();
        for ch in bytes.chunks(3) {
            let b0 = ch[0] as u32;
            let b1 = ch.get(1).copied().unwrap_or(0) as u32;
            let b2 = ch.get(2).copied().unwrap_or(0) as u32;
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(B64[((n >> 18) & 63) as usize] as char);
            out.push(B64[((n >> 12) & 63) as usize] as char);
            if ch.len() > 1 {
                out.push(B64[((n >> 6) & 63) as usize] as char);
            }
            if ch.len() > 2 {
                out.push(B64[(n & 63) as usize] as char);
            }
        }
        out
    };

    let imp = pobr_core::import_build_code(&encode(xml), Some(&pack), Some(&decoder)).unwrap();
    assert!(
        imp.build.has_squire,
        "SquireCompanionPlayer + Squire slots must set has_squire"
    );
    assert_eq!(
        imp.build.squire_weapons.len(),
        1,
        "Squire Weapon 1 must populate squire_weapons"
    );

    let metrics = [
        MetricId::CombinedDps,
        MetricId::MinionDps,
        MetricId::MinionMaxLife,
        MetricId::MinionAps,
        MetricId::MinionElemResist,
    ];
    let r_full = Session::open_with_pack(imp.build.clone(), std::sync::Arc::clone(&pack))
        .unwrap()
        .eval(&metrics);

    // Baseline without Squire gear: player DPS MUST stay identical; Squire DPS, Life, APS, Resist MUST all increase with gear!
    let mut no_gear = imp.build.clone();
    no_gear.squire_weapons.clear();
    no_gear
        .packets
        .retain(|p| !p.instance_id.0.starts_with("import_squire_"));
    let r_bare = Session::open_with_pack(no_gear, std::sync::Arc::clone(&pack))
        .unwrap()
        .eval(&metrics);

    approx(
        r_full.metrics[&MetricId::CombinedDps],
        r_bare.metrics[&MetricId::CombinedDps],
    );
    assert!(
        r_full.metrics[&MetricId::MinionDps] > r_bare.metrics[&MetricId::MinionDps] * 3.0,
        "Squire rare weapon must strongly boost Squire DPS: bare={} full={}",
        r_bare.metrics[&MetricId::MinionDps],
        r_full.metrics[&MetricId::MinionDps]
    );
    approx(r_bare.metrics[&MetricId::MinionAps], 1.2);
    approx(r_full.metrics[&MetricId::MinionAps], 1.5);
    // +100 Life + 40*2 Str = +180 flat Life on Squire!
    approx(
        r_full.metrics[&MetricId::MinionMaxLife] - r_bare.metrics[&MetricId::MinionMaxLife],
        180.0,
    );
    // Base 30% + 30% all elem res = 60% Squire elemental resist!
    approx(r_bare.metrics[&MetricId::MinionElemResist], 30.0);
    approx(r_full.metrics[&MetricId::MinionElemResist], 60.0);

    // Selecting `SquireCompanionPlayer` as main active skill must NOT leak its
    // `additional_all_attributes` (120 Str/Dex/Int for Squire gear reqs) into Player Life/Mana!
    let r_p_before = Session::open_with_pack(imp.build.clone(), std::sync::Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::MaxLife, MetricId::MaxMana]);
    let mut sq_main = imp.build.clone();
    sq_main.skill_level = Some(("SquireCompanionPlayer".into(), 20));
    let r_p_after = Session::open_with_pack(sq_main, std::sync::Arc::clone(&pack))
        .unwrap()
        .eval(&[MetricId::MaxLife, MetricId::MaxMana]);
    approx(
        r_p_before.metrics[&MetricId::MaxLife],
        r_p_after.metrics[&MetricId::MaxLife],
    );
    approx(
        r_p_before.metrics[&MetricId::MaxMana],
        r_p_after.metrics[&MetricId::MaxMana],
    );
}
