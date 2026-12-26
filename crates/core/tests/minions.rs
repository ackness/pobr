//! Tests for independent Minion / Companion actor evaluation (`TargetSel::Minion`).

pub mod common;
use common::{eval_build, eval_pack, load_pack, nonlocal_pkt, passive_pkt};
use pobr_core::{BuildSpec, MetricId, MinionSpec, ScenarioInput, SourceDomain, SupportSpec};

#[track_caller]
fn approx(actual: f64, expected: f64) {
    common::approx_eps(actual, expected, 1e-6);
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
    let metrics = &[
        MetricId::CombinedDps,
        MetricId::MaxLife,
        MetricId::MinionDps,
        MetricId::MinionMaxLife,
        MetricId::MinionAps,
        MetricId::MinionElemResist,
    ];
    let base_rep = eval_build(base_build.clone(), metrics);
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
    let scaled_rep = eval_build(scaled_build.clone(), metrics);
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

    use pobr_core::ConditionKey::{CompanionInPresence, HasAllyInPresence};
    scaled_build.minion.as_mut().unwrap().skill_types = vec!["Attack".into()];
    scaled_build.weapons = vec![pobr_core::WeaponSpec {
        slot: pobr_core::SlotKind::WeaponMain,
        base_phys_min: 100.,
        base_phys_max: 100.,
        base_aps: 1.,
        ..Default::default()
    }];
    scaled_build.packets.push(passive_pkt(
        "presence",
        &[
            ("damage_+%_while_in_presence_of_companion", 10.),
            ("attack_damage_+%_while_ally_in_presence", 20.),
            (
                "companion_damage_increases_and_reductions_also_affects_you",
                1.,
            ),
            ("allies_in_presence_life_regeneration_rate_per_minute", 600.),
            (
                "allies_in_presence_life_regeneration_rate_per_minute_equal_to_your_maximum_life_%",
                60.,
            ),
        ],
    ));
    for (cond, hit, regen) in [
        (None, 150., 0.),
        (Some(HasAllyInPresence), 170., 20.),
        (Some(CompanionInPresence), 180., 20.),
    ] {
        scaled_build.scenario.conditions = cond.into_iter().collect();
        let r = eval_build(
            scaled_build.clone(),
            &[
                MetricId::MainHandAvgHit,
                MetricId::MinionDps,
                MetricId::MinionLifeRegen,
            ],
        );
        approx(r.metrics[&MetricId::MainHandAvgHit], hit);
        approx(r.metrics[&MetricId::MinionDps], 297.);
        approx(r.metrics[&MetricId::MinionLifeRegen], regen);
    }
}

#[test]
fn pack_minion_resolution_scales_life_aps_and_supported_skill_mods() {
    let Some(pack) = load_pack() else { return };
    let base = BuildSpec {
        skill_level: Some(("SummonBeastPlayer".into(), 12)),
        active_minion: Some(("Metadata/Monsters/GoreCharger/GoreCharger".into(), 12, 1)),
        scenario: ScenarioInput {
            enemy_level: Some(82),
            ..Default::default()
        },
        ..Default::default()
    };
    let r0 = eval_pack(
        &pack,
        base.clone(),
        &[
            MetricId::MinionMaxLife,
            MetricId::MinionDps,
            MetricId::MinionAps,
        ],
    );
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
    let r1 = eval_pack(&pack, boosted, &[MetricId::MinionDps, MetricId::MinionAps]);
    approx(
        r1.metrics[&MetricId::MinionAps],
        r0.metrics[&MetricId::MinionAps] * 1.5,
    );
    assert!(r1.metrics[&MetricId::MinionDps] > r0.metrics[&MetricId::MinionDps] * 1.4);
}

#[test]
fn companion_groups_keep_links_and_melee_windows_separate() {
    use pobr_core::{ConditionKey::PackCommanded, ScenarioVar as V, SlotKind};
    let Some(pack) = load_pack() else { return };
    let wolf = "WerewolfPackPlayer";
    let mut b = BuildSpec {
        active_buffs: vec![(wolf.into(), 20), ("WolfPackPlayer".into(), 20)],
        active_buff_qualities: vec![(wolf.into(), 20)],
        active_buff_supports: vec![(wolf.into(), "SupportElementalArmyPlayer".into())],
        packets: vec![
            common::item_pkt(
                "helm",
                SlotKind::Armour,
                &[("you_have_packleader_buff", 1., false)],
            ),
            passive_pkt(
                "res",
                &[
                    ("minion_elemental_resistance_%", 30.),
                    ("minion_resummon_speed_+%", 25.),
                ],
            ),
        ],
        ..Default::default()
    };
    for (recent, prior, command, n, mult) in [
        (0., 0., false, 0., 100.),
        (0., 1., false, 0., 106.),
        (0., 1., true, 5., 106.),
        (1., 4., false, 5., 130.),
        (6., 0., false, 5., 130.),
    ] {
        b.scenario.conditions = command.then_some(PackCommanded).into_iter().collect();
        b.scenario.vars = [
            (V::MeleeAttacksUsedRecently, recent),
            (V::PriorMeleeAttacks, prior),
        ]
        .into();
        let r = eval_pack(&pack, b.clone(), &[MetricId::MinionDps]);
        assert!(r.complete, "{:?}", r.coverage_gate.unsupported);
        let row = &r.buff_stats[wolf];
        approx(row["pack_attackers"], n);
        approx(row["pack_damage_mult"], mult);
        approx(row["pack_summon_span"], 0.4);
        approx(row["pack_first_revive"], 6.4);
        // Two resistance rows. Cap each element before averaging.
        approx(row["minion_elem_resist"], (30. + 75. + 60.) / 3.);
        approx(r.buff_stats["WolfPackPlayer"]["minion_elem_resist"], 30.);
    }
    b.skill_level = Some((wolf.into(), 20));
    b.linked_supports = vec!["SupportRomirasRequitalPlayer".into()];
    b.scenario.enemy_hit_damage = Some([1000., 0., 0., 0., 0.]);
    use MetricId::{LifeRegen, PhysMaxHit};
    let share = |b: &BuildSpec| eval_pack(&pack, b.clone(), &[PhysMaxHit, LifeRegen]);
    let protected = share(&b);
    assert!(
        protected.complete,
        "{:?}",
        protected.coverage_gate.unsupported
    );
    let row = &protected.buff_stats[wolf];
    approx(row["companion_hit_taken"], 100.);
    approx(row["companion_life_recoup"], 200.);
    for missing in [99.99, 100.] {
        b.scenario.vars.insert(V::MissingCompanionLifePct, missing);
        let hurt = share(&b);
        let cap = row["minion_max_life"] * row["pack_size"] * (1. - missing / 100.);
        approx(hurt.buff_stats[wolf]["companion_hit_taken"], cap);
        approx(
            hurt.metrics[&PhysMaxHit],
            protected.metrics[&PhysMaxHit] * 0.9 + cap,
        );
        approx(hurt.metrics[&LifeRegen], protected.metrics[&LifeRegen]);
    }
    b.active_buff_supports
        .push(("WolfPackPlayer".into(), "SupportLoyaltyPlayer".into()));
    assert!(!share(&b).complete);
    b.active_buff_supports.pop();
    b.active_minion = Some(("SkeletonArcherPlayerSummoned".into(), 20, 1));
    let r = eval_pack(&pack, b, &[MetricId::MinionDps]);
    assert!(!r.complete);
    approx(r.metrics[&MetricId::MinionDps], 0.);
}

#[test]
fn codex_minion_and_pack_validation_regressions() {
    use pobr_core::pack::{
        GamePack, MonsterLevelRecord, MonsterVarietyRecord, PACK_SCHEMA_VERSION, PackMeta,
    };

    const SKELETON_ARCHER: &str =
        "Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonArcherPlayerSummoned";
    const GOBLIN_GIANT: &str = "Metadata/Monsters/Goblins/GoblinGiantBoss/GoblinGiantBoss";
    const FORSAKEN_SON: &str = "Metadata/Monsters/Act2/ForsakenSon";
    const ANCHORITE_MOTHER: &str = "Metadata/Monsters/Anchorite/AnchoriteMother";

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
    let r_sm = eval_build(spell_minion, &[MetricId::MinionAps]);
    assert!(r_sm.complete);
    approx(r_sm.metrics[&MetricId::MinionAps], 1.0);

    // #13 Packless active_minion fails closed.
    let packless = BuildSpec {
        active_minion: Some(("NonExistentMinion".into(), 20, 1)),
        ..Default::default()
    };
    let r_pl = eval_build(packless, &[MetricId::MinionDps]);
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
        socket_grants: Default::default(),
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
    let r_ov = eval_pack(
        &arc_bad,
        BuildSpec {
            active_minion: Some(("Metadata/Monsters/TestOverflow".into(), 20, 1)),
            ..Default::default()
        },
        &[MetricId::MinionElemResist, MetricId::MinionDps],
    );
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
        let r = eval_pack(
            &arc_bad,
            BuildSpec {
                active_minion: Some((m_id.into(), 20, sk_idx)),
                ..Default::default()
            },
            &[MetricId::MinionDps],
        );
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
    let Some(pack) = load_pack() else { return };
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
    let rz0 = eval_pack(
        &pack,
        z_base.clone(),
        &[MetricId::MinionDps, MetricId::MinionAps],
    );
    let mut z_mpd = z_base.clone();
    z_mpd
        .linked_supports
        .push("SupportMeleePhysicalDamagePlayer".into());
    let rz1 = eval_pack(&pack, z_mpd, &[MetricId::MinionDps, MetricId::MinionAps]);
    approx(
        rz1.metrics[&MetricId::MinionAps],
        rz0.metrics[&MetricId::MinionAps] * 0.90,
    );
    assert!(rz1.metrics[&MetricId::MinionDps] > rz0.metrics[&MetricId::MinionDps] * 1.15);

    let mut z_brut = z_base;
    z_brut
        .linked_supports
        .push("SupportBrutalityPlayerThree".into());
    let rz2 = eval_pack(&pack, z_brut, &[MetricId::MinionDps]);
    approx(
        rz2.metrics[&MetricId::MinionDps],
        rz0.metrics[&MetricId::MinionDps] * 1.30,
    );

    let spectre = |id: &str, skill| BuildSpec {
        skill_level: Some(("SummonSpectrePlayer".into(), 20)),
        active_minion: Some((id.into(), 20, skill)),
        ..Default::default()
    };

    // Codex re-check #3 & #9 regressions on real 1.0.1.2.2 pack.
    // #9 Empty minion ID -> unknown_minion_variety; ambiguous prefix "Raised" -> ambiguous_minion_variety.
    for (mid, want) in [
        ("", "unknown_minion_variety"),
        ("Raised", "ambiguous_minion_variety"),
    ] {
        let r = eval_pack(&pack, spectre(mid, 1), &[MetricId::MinionDps]);
        assert!(!r.complete, "minion `{mid}` must fail closed");
        assert!(
            r.coverage_gate.unsupported.iter().any(|u| u.reason == want),
            "expected {want} for `{mid}`, got {:?}",
            r.coverage_gate.unsupported
        );
    }

    // #3a ForsakenSon skill 5 (MPWForsakenSonRubbleToss) has base_deal_no_damage -> 0 MinionDps.
    let r_rubble = eval_pack(&pack, spectre(FORSAKEN_SON, 5), &[MetricId::MinionDps]);
    approx(r_rubble.metrics[&MetricId::MinionDps], 0.0);

    // #3b ForsakenSon skill 1 (MeleeAtAnimationSpeedFire, 40% phys->fire) fails closed with exact
    //     unexecuted conversion stat AND never pollutes player DPS (Codex 373c3d0a #1).
    let r_fs1 = eval_pack(&pack, spectre(FORSAKEN_SON, 1), &[MetricId::MinionDps]);
    assert!(!r_fs1.complete);
    assert!(
        r_fs1.coverage_gate.unsupported.iter().any(|u| {
            u.stat_id == "active_skill_base_physical_damage_%_to_convert_to_fire"
                && u.reason == "unexecuted_mod_key"
        }),
        "expected exact unexecuted conversion stat, got {:?}",
        r_fs1.coverage_gate.unsupported
    );

    let main_hand = |crit| pobr_core::WeaponSpec {
        slot: pobr_core::SlotKind::WeaponMain,
        base_phys_min: 1000.0,
        base_phys_max: 1000.0,
        base_aps: 1.0,
        base_crit_pct: crit,
        ..Default::default()
    };
    let r_fs1_player = eval_pack(
        &pack,
        BuildSpec {
            weapons: vec![main_hand(0.0)],
            active_minion: Some((FORSAKEN_SON.into(), 20, 1)),
            scenario: ScenarioInput {
                enemy_resists: [0.0, 75.0, 0.0, 0.0, 0.0],
                ..Default::default()
            },
            ..Default::default()
        },
        &[MetricId::CombinedDps, MetricId::MinionDps],
    );
    assert!(!r_fs1_player.complete);
    approx(r_fs1_player.metrics[&MetricId::CombinedDps], 1000.0);
    assert!(r_fs1_player.metrics[&MetricId::MinionDps] > 0.0);
    assert!(r_fs1_player.coverage_gate.unsupported.iter().any(|u| {
        u.stat_id == "active_skill_base_physical_damage_%_to_convert_to_fire"
            && u.reason == "unexecuted_mod_key"
    }));

    // Codex 373c3d0a #7: Explicit `minion` + `active_minion` conflict fails closed even for bad IDs.
    for mid in ["Missing", "", "Raised"] {
        let r_conf = eval_pack(
            &pack,
            BuildSpec {
                minion: Some(MinionSpec {
                    base_damage: 100.0,
                    base_aps: 2.0,
                    ..Default::default()
                }),
                active_minion: Some((mid.into(), 20, 1)),
                ..Default::default()
            },
            &[MetricId::MinionDps],
        );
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
        let r_ally = eval_pack(
            &pack,
            BuildSpec {
                active_minion: Some((SKELETON_ARCHER.into(), 20, 1)),
                packets: vec![passive_pkt("ally_unexec", &[(stat, 600.0)])],
                ..Default::default()
            },
            &[MetricId::MinionDps],
        );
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
        linked_supports: vec!["SupportControlledDestructionPlayer".into()],
        scenario: ScenarioInput {
            apply_crit_average: crit_avg,
            ..Default::default()
        },
        ..spectre(ANCHORITE_MOTHER, 4)
    };
    let r_anc_no = eval_pack(&pack, anchorite(false), &[MetricId::MinionDps]);
    let r_anc_yes = eval_pack(&pack, anchorite(true), &[MetricId::MinionDps]);
    assert!(r_anc_no.metrics[&MetricId::MinionDps] > 0.0);
    approx(
        r_anc_yes.metrics[&MetricId::MinionDps],
        r_anc_no.metrics[&MetricId::MinionDps],
    );

    // #3d SkeletonArcherPlayerSummoned skill 1 + SupportProjectileDecelerationPlayer applies +10% projectile More
    //     while honestly flagging unexecuted projectile speed More.
    let archer = spectre(SKELETON_ARCHER, 1);
    let r_ar0 = eval_pack(&pack, archer.clone(), &[MetricId::MinionDps]);
    let mut archer_sp = archer;
    archer_sp
        .linked_supports
        .push("SupportProjectileDecelerationPlayer".into());
    let r_ar1 = eval_pack(&pack, archer_sp, &[MetricId::MinionDps]);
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
        let r_no_dmg_sup = eval_pack(
            &pack,
            BuildSpec {
                skill_level: Some((sk.into(), 20)),
                active_minion: Some((SKELETON_ARCHER.into(), 20, 1)),
                linked_supports: vec!["SupportAddedChaosDamagePlayer".into()],
                ..Default::default()
            },
            &[MetricId::MinionDps],
        );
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
    let r_iso = eval_pack(
        &pack,
        BuildSpec {
            weapons: vec![main_hand(100.0)],
            skill_level: Some(("MeleePlayer".into(), 20)),
            active_minion: Some((ANCHORITE_MOTHER.into(), 20, 4)),
            linked_supports: vec!["SupportControlledDestructionPlayer".into()],
            scenario: ScenarioInput {
                apply_crit_average: true,
                ..Default::default()
            },
            ..Default::default()
        },
        &[
            MetricId::CritChance,
            MetricId::CombinedDps,
            MetricId::MinionDps,
        ],
    );
    assert!(r_iso.complete, "{:?}", r_iso.coverage_gate.unsupported);
    approx(r_iso.metrics[&MetricId::CritChance], 1.0);
    approx(r_iso.metrics[&MetricId::CombinedDps], 6240.0);

    // Codex 15200e9c #3: Multi-element minion spell (GoblinGiantBoss skill 8: Phys + Lightning,
    //                    12500ms cooldown) responds to BOTH resists AND honors cooldown APS.
    let goblin = |res: [f64; 5]| {
        eval_pack(
            &pack,
            BuildSpec {
                active_minion: Some((GOBLIN_GIANT.into(), 20, 8)),
                scenario: ScenarioInput {
                    enemy_resists: res,
                    ..Default::default()
                },
                ..Default::default()
            },
            &[MetricId::MinionDps, MetricId::MinionAps],
        )
    };
    let g0 = goblin([0.0; 5]);
    let g_lit90 = goblin([0.0, 0.0, 0.0, 90.0, 0.0]);
    let g_phys90 = goblin([90.0, 0.0, 0.0, 0.0, 0.0]);
    assert!(
        g0.complete && g_lit90.complete && g_phys90.complete,
        "{:?}",
        g0.coverage_gate.unsupported
    );
    approx(
        g0.active_skill_stats["minion:spell_maximum_action_distance_+%"].0,
        -50.0,
    );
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
        let r_bad = eval_pack(
            &pack,
            BuildSpec {
                active_minion: Some((SKELETON_ARCHER.into(), bad_lvl, 1)),
                ..Default::default()
            },
            &[MetricId::MinionDps],
        );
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
        let r_dual = eval_pack(
            &pack,
            BuildSpec {
                skill_level: Some(("MeleePlayer".into(), 20)),
                active_minion: Some((SKELETON_ARCHER.into(), 20, 1)),
                linked_supports: vec![sup_id.into()],
                ..Default::default()
            },
            &[MetricId::CombinedDps, MetricId::MinionDps],
        );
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
        eval_pack(
            &pack,
            BuildSpec {
                skill_level: Some(("LightningBoltPlayer".into(), 20)),
                active_minion: Some((GOBLIN_GIANT.into(), 20, 8)),
                scenario: ScenarioInput {
                    enemy_resists: res,
                    enemy_exposures: exp,
                    ..Default::default()
                },
                ..Default::default()
            },
            &[MetricId::CombinedDps, MetricId::MinionDps],
        )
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

    let eval_mastery =
        |base: BuildSpec, id: &str, instance: &str, stat: &str, metrics: &[MetricId]| {
            let linked = BuildSpec {
                linked_supports: vec![id.into()],
                ..base.clone()
            };
            let explicit = BuildSpec {
                supports: vec![SupportSpec {
                    id: id.into(),
                    packet: nonlocal_pkt(
                        instance,
                        SourceDomain::Skill {
                            effect_id: id.into(),
                            set_id: id.into(),
                        },
                        &[(stat, 1.0)],
                    ),
                }],
                ..base
            };
            (
                eval_pack(&pack, linked, metrics),
                eval_pack(&pack, explicit, metrics),
            )
        };

    // Codex f150f322 #2: Player-only `SupportLightningMasteryPlayer` must boost `LightningBoltPlayer`
    //                    WITHOUT leaking +1 level to non-Lightning `SkeletonArcher`, identically
    //                    across both `linked_supports` and `supports`.
    let base_lm = BuildSpec {
        skill_level: Some(("LightningBoltPlayer".into(), 20)),
        active_minion: Some((SKELETON_ARCHER.into(), 20, 1)),
        ..Default::default()
    };
    let (r_linked, r_sup) = eval_mastery(
        base_lm,
        "SupportLightningMasteryPlayer",
        "sup:lm",
        "supported_lightning_skill_gem_level_+",
        &[MetricId::CombinedDps, MetricId::MinionDps],
    );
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
        active_minion: Some((SKELETON_ARCHER.into(), 20, 1)),
        scenario: ScenarioInput {
            apply_crit_average: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let (r_mm_linked, r_mm_sup) = eval_mastery(
        base_mm,
        "SupportMinionMasteryPlayer",
        "sup:mm",
        "supported_minion_skill_gem_level_+",
        &[MetricId::MinionDps, MetricId::MinionMaxLife],
    );
    assert!(r_mm_linked.complete && r_mm_sup.complete);
    approx(r_mm_linked.metrics[&MetricId::MinionDps], 277.725);
    approx(r_mm_linked.metrics[&MetricId::MinionMaxLife], 1489.4);
    approx(r_mm_sup.metrics[&MetricId::MinionDps], 277.725);
    approx(r_mm_sup.metrics[&MetricId::MinionMaxLife], 1489.4);
}

#[test]
fn squire_companion_xml_import_and_equipment_calculation() {
    let Some(pack) = load_pack() else { return };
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

    let code = pobr_core::build_export::encode_pob_xml(xml).unwrap();
    let imp = pobr_core::import_build_code(&code, Some(&pack), Some(&decoder)).unwrap();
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
    let r_full = eval_pack(&pack, imp.build.clone(), &metrics);

    // Baseline without Squire gear: player DPS MUST stay identical; Squire DPS, Life, APS, Resist MUST all increase with gear!
    let mut no_gear = imp.build.clone();
    no_gear.squire_weapons.clear();
    no_gear
        .packets
        .retain(|p| !p.instance_id.0.starts_with("import_squire_"));
    let r_bare = eval_pack(&pack, no_gear, &metrics);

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
    let r_p_before = eval_pack(
        &pack,
        imp.build.clone(),
        &[MetricId::MaxLife, MetricId::MaxMana],
    );
    let mut sq_main = imp.build.clone();
    sq_main.skill_level = Some(("SquireCompanionPlayer".into(), 20));
    let r_p_after = eval_pack(&pack, sq_main, &[MetricId::MaxLife, MetricId::MaxMana]);
    approx(
        r_p_before.metrics[&MetricId::MaxLife],
        r_p_after.metrics[&MetricId::MaxLife],
    );
    approx(
        r_p_before.metrics[&MetricId::MaxMana],
        r_p_after.metrics[&MetricId::MaxMana],
    );
}
