//! E4 verification: core-driven support ranking, incomplete-candidate segregation,
//! CoW what-if / verify / ablate, and 500-variant `eval_batch` performance.

use std::sync::Arc;
use std::time::Instant;

use pobr_core::{
    BuildPatch, BuildSpec, MetricId, Provenance, ScenarioInput, Session, SlotKind, SourceDomain,
    SourceInstanceId, SourcePacket, StatSlot, SupportSpec,
};
use pobr_planner::{ExpectDirection, ablate, rank_supports, verify_hypothesis, what_if};

fn support(id: &str, stats: &[(&str, f64)]) -> SupportSpec {
    SupportSpec {
        id: id.into(),
        packet: SourcePacket {
            instance_id: SourceInstanceId(format!("sup:{id}")),
            domain: SourceDomain::Skill {
                effect_id: id.into(),
                set_id: id.into(),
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
        },
    }
}

#[test]
fn e4_support_planner_segregates_incomplete_candidates_and_ranks_deterministically() {
    let sess = Session::open(BuildSpec::default()).unwrap();
    let candidates = vec![
        support("brutality", &[("support_damage_+%_final", 35.0)]),
        support("faster_attacks", &[("support_attack_speed_+%_final", 20.0)]),
        support(
            "broken_huge_more",
            &[
                ("support_damage_+%_final", 90.0),
                ("unmodeled_support_stat", 1.0),
            ],
        ),
        support(
            "unexecuted_proj",
            &[
                ("support_damage_+%_final", 80.0),
                ("number_of_additional_projectiles", 2.0),
            ],
        ),
        support("unexecuted_ign_dur", &[("ignite_duration_+%", 30.0)]),
        support(
            "unexecuted_proj_spd",
            &[(
                "support_slower_projectiles_projectile_speed_+%_final",
                -25.0,
            )],
        ),
        support(
            "unexecuted_ally_acc",
            &[("allies_in_presence_accuracy_rating", 600.0)],
        ),
        support(
            "unexecuted_ally_regen",
            &[(
                "allies_in_presence_life_regeneration_rate_per_minute",
                600.0,
            )],
        ),
        support(
            "melee_phys",
            &[("support_melee_physical_damage_+%_final", 40.0)],
        ),
    ];

    let rep = rank_supports(&sess, &candidates, MetricId::CombinedDps, 5);
    assert!(rep.baseline_complete);
    // Incomplete candidates (unmapped or unexecuted_mod_key) MUST NEVER appear in `ranked`!
    let ids: Vec<&str> = rep.ranked.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, vec!["melee_phys", "brutality", "faster_attacks"]);
    let inc_ids: Vec<&str> = rep.incomplete.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(
        inc_ids,
        vec![
            "broken_huge_more",
            "unexecuted_proj",
            "unexecuted_ally_acc",
            "unexecuted_ally_regen",
            "unexecuted_ign_dur",
            "unexecuted_proj_spd"
        ]
    );
    assert!(
        rep.incomplete
            .iter()
            .all(|c| !c.complete && c.unsupported_count == 1)
    );

    // Codex 15200e9c #1: On a deals_no_damage build, Player-targeted gain-as-extra and flat
    //                    attack added damage support candidates MUST go to `incomplete`, never `ranked`.
    let no_dmg_sess = Session::open(BuildSpec {
        deals_no_damage: true,
        minion: Some(pobr_core::MinionSpec {
            base_damage: 100.0,
            base_aps: 1.0,
            ..Default::default()
        }),
        ..Default::default()
    })
    .unwrap();
    let no_dmg_cands = vec![
        support(
            "gain_chaos",
            &[("non_skill_base_all_damage_%_to_gain_as_chaos", 20.0)],
        ),
        support(
            "add_fire",
            &[
                ("attack_minimum_added_fire_damage", 100.0),
                ("attack_maximum_added_fire_damage", 100.0),
            ],
        ),
        support(
            "heft",
            &[("support_heft_maximum_physical_damage_+%_final", 30.0)],
        ),
        support("minion_more", &[("support_damage_+%_final", 30.0)]),
    ];
    let rep_nd = rank_supports(&no_dmg_sess, &no_dmg_cands, MetricId::MinionDps, 5);
    assert!(rep_nd.baseline_complete);
    let nd_ranked: Vec<&str> = rep_nd.ranked.iter().map(|r| r.id.as_str()).collect();
    let nd_inc: Vec<&str> = rep_nd.incomplete.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(nd_ranked, vec!["minion_more"]);
    assert_eq!(nd_inc, vec!["add_fire", "gain_chaos", "heft"]);

    // Codex 616a0603 #1 & #2b on real 1.0.1.2.2 GamePack:
    // #1: Planner `SupportControlledDestructionPlayer` must respect RPN target matching on
    //     MeleePlayer + AnchoriteMother (never drop player crit/DPS by -50%!).
    // #2b: Planner `heft` candidate on Verisium + SkeletonArcher MUST land in `incomplete`.
    if let Ok(pack_path) = std::env::var("POBR_NEXT_PACK") {
        let pack = std::sync::Arc::new(
            pobr_core::GamePack::from_json_slice(&std::fs::read(pack_path).unwrap()).unwrap(),
        );
        let melee_anc = Session::open_with_pack(
            BuildSpec {
                weapons: vec![pobr_core::WeaponSpec {
                    slot: SlotKind::WeaponMain,
                    base_phys_min: 1000.0,
                    base_phys_max: 1000.0,
                    base_aps: 1.0,
                    base_crit_pct: 100.0,
                    ..Default::default()
                }],
                skill_level: Some(("MeleePlayer".into(), 20)),
                active_minion: Some(("Metadata/Monsters/Anchorite/AnchoriteMother".into(), 20, 4)),
                scenario: pobr_core::ScenarioInput {
                    apply_crit_average: true,
                    ..Default::default()
                },
                ..Default::default()
            },
            std::sync::Arc::clone(&pack),
        )
        .unwrap();
        let cd_cand = vec![support(
            "SupportControlledDestructionPlayer",
            &[
                ("support_controlled_destruction_spell_damage_+%_final", 30.0),
                ("global_cannot_crit", 1.0),
            ],
        )];
        let rep_p = rank_supports(&melee_anc, &cd_cand, MetricId::CombinedDps, 5);
        assert!(rep_p.baseline_complete);
        assert!((rep_p.baseline - 6240.0).abs() < 1e-6);
        assert_eq!(rep_p.ranked.len(), 1);
        assert!(
            rep_p.ranked[0].delta.abs() < 1e-6,
            "minion-only Controlled Destruction must not reduce MeleePlayer DPS, got delta={}",
            rep_p.ranked[0].delta
        );

        let verisium = Session::open_with_pack(
            BuildSpec {
                skill_level: Some(("VerisiumManifestationPlayer".into(), 20)),
                active_minion: Some((
                    "Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonArcherPlayerSummoned"
                        .into(),
                    20,
                    1,
                )),
                ..Default::default()
            },
            std::sync::Arc::clone(&pack),
        )
        .unwrap();
        let heft_cand = vec![support(
            "heft_cand",
            &[("support_heft_maximum_physical_damage_+%_final", 30.0)],
        )];
        let rep_v = rank_supports(&verisium, &heft_cand, MetricId::MinionDps, 5);
        assert!(rep_v.baseline_complete);
        assert!(rep_v.ranked.is_empty());
        assert_eq!(rep_v.incomplete.len(), 1);
        assert_eq!(rep_v.incomplete[0].id, "heft_cand");

        // Codex f150f322 #1a: Inapplicable support (`SupportMetaCastOnShockPlayer`) must NOT add
        // `Triggered` before RPN matching and wipe `SupportInevitableCriticalsPlayer`'s 3 errors.
        let melee_ic = Session::open_with_pack(
            BuildSpec {
                weapons: vec![pobr_core::WeaponSpec {
                    slot: SlotKind::WeaponMain,
                    base_phys_min: 1000.0,
                    base_phys_max: 1000.0,
                    base_aps: 1.0,
                    base_crit_pct: 100.0,
                    ..Default::default()
                }],
                skill_level: Some(("MeleePlayer".into(), 20)),
                linked_supports: vec!["SupportInevitableCriticalsPlayer".into()],
                ..Default::default()
            },
            std::sync::Arc::clone(&pack),
        )
        .unwrap();
        let meta_cand = vec![support(
            "SupportMetaCastOnShockPlayer",
            &[("triggered_by_meta_gem", 1.0)],
        )];
        let rep_m = rank_supports(&melee_ic, &meta_cand, MetricId::CombinedDps, 5);
        assert!(!rep_m.baseline_complete);
        assert!(rep_m.ranked.is_empty());
        assert_eq!(rep_m.incomplete.len(), 1);
        assert!(rep_m.incomplete[0].unsupported_count >= 4);

        // Codex f150f322 #1b: Zero-target support candidate on minionless `MeleePlayer` must land in `incomplete`.
        let melee_only = Session::open_with_pack(
            BuildSpec {
                skill_level: Some(("MeleePlayer".into(), 20)),
                ..Default::default()
            },
            std::sync::Arc::clone(&pack),
        )
        .unwrap();
        let rep_zero = rank_supports(&melee_only, &cd_cand, MetricId::CombinedDps, 5);
        assert!(rep_zero.baseline_complete);
        assert!(rep_zero.ranked.is_empty());
        assert_eq!(rep_zero.incomplete.len(), 1);

        // Codex f150f322 #2: `SupportLightningMasteryPlayer` via planner `supports` boosts
        // `LightningBoltPlayer` (350 -> 397.647059) without leaking +1 level to `SkeletonArcher`.
        let lb_skel = Session::open_with_pack(
            BuildSpec {
                skill_level: Some(("LightningBoltPlayer".into(), 20)),
                active_minion: Some((
                    "Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonArcherPlayerSummoned"
                        .into(),
                    20,
                    1,
                )),
                ..Default::default()
            },
            std::sync::Arc::clone(&pack),
        )
        .unwrap();
        let lm_cand = vec![support(
            "SupportLightningMasteryPlayer",
            &[("supported_lightning_skill_gem_level_+", 1.0)],
        )];
        let rep_lm_p = rank_supports(&lb_skel, &lm_cand, MetricId::CombinedDps, 5);
        assert!(rep_lm_p.baseline_complete);
        assert_eq!(rep_lm_p.ranked.len(), 1);
        assert!((rep_lm_p.ranked[0].after - 397.647_058_823_5).abs() < 1e-4);
        let rep_lm_m = rank_supports(&lb_skel, &lm_cand, MetricId::MinionDps, 5);
        assert_eq!(rep_lm_m.ranked.len(), 1);
        assert!((rep_lm_m.ranked[0].after - 234.6).abs() < 1e-6);
        assert!(rep_lm_m.ranked[0].delta.abs() < 1e-6);

        // Codex f150f322 #3: Already-linked support must NOT stack a second time via `plan_supports`.
        let lb_cd = Session::open_with_pack(
            BuildSpec {
                skill_level: Some(("LightningBoltPlayer".into(), 20)),
                linked_supports: vec!["SupportControlledDestructionPlayer".into()],
                ..Default::default()
            },
            Arc::clone(&pack),
        )
        .unwrap();
        let rep_dup = rank_supports(&lb_cd, &cd_cand, MetricId::CombinedDps, 5);
        assert!(rep_dup.baseline_complete);
        assert!((rep_dup.baseline - 455.0).abs() < 1e-6);
        assert!(rep_dup.ranked.is_empty());
        assert_eq!(rep_dup.incomplete.len(), 1);

        // Codex a77816b8 #1a: Mutually conflicting supports are order-independent & fail closed;
        //                     a single proxy support alone does NOT self-conflict.
        let r_dr_only = Session::open_with_pack(
            BuildSpec {
                skill_level: Some(("LightningBoltPlayer".into(), 20)),
                linked_supports: vec!["SupportDeadRingerPlayer".into()],
                ..Default::default()
            },
            Arc::clone(&pack),
        )
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
        assert!(
            !r_dr_only
                .coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == "conflicting_support_types")
        );
        let eval_pair = |a: &str, b: &str| {
            Session::open_with_pack(
                BuildSpec {
                    skill_level: Some(("LightningBoltPlayer".into(), 20)),
                    linked_supports: vec![a.into(), b.into()],
                    ..Default::default()
                },
                Arc::clone(&pack),
            )
            .unwrap()
            .eval(&[MetricId::CombinedDps])
        };
        let r_ab = eval_pair(
            "SupportMetaTotemSpellTotemPlayer",
            "SupportDeadRingerPlayer",
        );
        let r_ba = eval_pair(
            "SupportDeadRingerPlayer",
            "SupportMetaTotemSpellTotemPlayer",
        );
        assert!(!r_ab.complete && !r_ba.complete);
        assert!(
            r_ab.coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == "conflicting_support_types")
        );
        assert!(
            r_ba.coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == "conflicting_support_types")
        );
        assert!(
            (r_ab.metrics[&MetricId::CombinedDps] - r_ba.metrics[&MetricId::CombinedDps]).abs()
                < 1e-9
        );

        // Codex a77816b8 #1b: Planning `SupportDeadRingerPlayer` alongside `SupportInevitableCriticalsPlayer`
        //                     must NOT wipe baseline errors or enter `ranked`.
        let lb_ic = Session::open_with_pack(
            BuildSpec {
                skill_level: Some(("LightningBoltPlayer".into(), 20)),
                linked_supports: vec!["SupportInevitableCriticalsPlayer".into()],
                ..Default::default()
            },
            Arc::clone(&pack),
        )
        .unwrap();
        let dr_cand = vec![SupportSpec {
            id: "SupportDeadRingerPlayer".into(),
            packet: SourcePacket {
                instance_id: SourceInstanceId("sup:SupportDeadRingerPlayer".into()),
                domain: SourceDomain::Skill {
                    effect_id: "SupportDeadRingerPlayer".into(),
                    set_id: "SupportDeadRingerPlayer".into(),
                },
                slots: vec![StatSlot {
                    stat_id: "support_damage_+%_final".into(),
                    value: 10.0,
                    is_local: false,
                }],
                provenance: Provenance::default(),
            },
        }];
        let rep_ic_dr = rank_supports(&lb_ic, &dr_cand, MetricId::CombinedDps, 5);
        assert!(!rep_ic_dr.baseline_complete);
        assert!(rep_ic_dr.ranked.is_empty());
        assert_eq!(rep_ic_dr.incomplete.len(), 1);

        // Codex a77816b8 #2: `SupportMinionMasteryPlayer` boosts summoned minion DPS & Life via planner.
        let mm_sess = Session::open_with_pack(
            BuildSpec {
                level: 50,
                class_name: "Witch".into(),
                skill_level: Some(("VerisiumManifestationPlayer".into(), 20)),
                active_minion: Some((
                    "Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonArcherPlayerSummoned"
                        .into(),
                    20,
                    1,
                )),
                scenario: ScenarioInput {
                    apply_crit_average: true,
                    ..Default::default()
                },
                ..Default::default()
            },
            Arc::clone(&pack),
        )
        .unwrap();
        let mm_cand = vec![SupportSpec {
            id: "SupportMinionMasteryPlayer".into(),
            packet: SourcePacket {
                instance_id: SourceInstanceId("sup:SupportMinionMasteryPlayer".into()),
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
        }];
        let rep_mm = rank_supports(&mm_sess, &mm_cand, MetricId::MinionDps, 5);
        assert!(rep_mm.baseline_complete);
        assert!((rep_mm.baseline - 246.33).abs() < 1e-4);
        assert!(rep_mm.incomplete.is_empty());
        assert_eq!(rep_mm.ranked.len(), 1);
        assert!((rep_mm.ranked[0].after - 277.725).abs() < 1e-4);

        // Codex a77816b8 #3: Conflicting `SupportSpec.id` vs `packet.domain.effect_id` must fail closed.
        let spoof_cd = vec![SupportSpec {
            id: "SupportAddedChaosDamagePlayer".into(),
            packet: SourcePacket {
                instance_id: SourceInstanceId("sup:spoof_cd".into()),
                domain: SourceDomain::Skill {
                    effect_id: "SupportControlledDestructionPlayer".into(),
                    set_id: "SupportControlledDestructionPlayer".into(),
                },
                slots: vec![
                    StatSlot {
                        stat_id: "support_controlled_destruction_spell_damage_+%_final".into(),
                        value: 30.0,
                        is_local: false,
                    },
                    StatSlot {
                        stat_id: "global_cannot_crit".into(),
                        value: 1.0,
                        is_local: false,
                    },
                ],
                provenance: Provenance::default(),
            },
        }];
        let rep_spoof1 = rank_supports(&lb_cd, &spoof_cd, MetricId::CombinedDps, 5);
        assert!(rep_spoof1.ranked.is_empty());
        assert_eq!(rep_spoof1.incomplete.len(), 1);

        let lb_ac = Session::open_with_pack(
            BuildSpec {
                skill_level: Some(("LightningBoltPlayer".into(), 20)),
                linked_supports: vec!["SupportAddedChaosDamagePlayer".into()],
                ..Default::default()
            },
            Arc::clone(&pack),
        )
        .unwrap();
        let spoof_ac = vec![SupportSpec {
            id: "SupportControlledDestructionPlayer".into(),
            packet: SourcePacket {
                instance_id: SourceInstanceId("sup:spoof_ac".into()),
                domain: SourceDomain::Skill {
                    effect_id: "SupportAddedChaosDamagePlayer".into(),
                    set_id: "SupportAddedChaosDamagePlayer".into(),
                },
                slots: vec![StatSlot {
                    stat_id: "non_skill_base_all_damage_%_to_gain_as_chaos".into(),
                    value: 20.0,
                    is_local: false,
                }],
                provenance: Provenance::default(),
            },
        }];
        let rep_spoof2 = rank_supports(&lb_ac, &spoof_ac, MetricId::CombinedDps, 5);
        assert!(rep_spoof2.ranked.is_empty());
        assert_eq!(rep_spoof2.incomplete.len(), 1);

        // Codex a77816b8 #4: Duplicate `instance_id` must be rejected BEFORE gem-level preprocessing.
        let dup_lvl_sess = Session::open_with_pack(
            BuildSpec {
                skill_level: Some(("LightningBoltPlayer".into(), 20)),
                packets: vec![SourcePacket {
                    instance_id: SourceInstanceId("dup_lvl_id".into()),
                    domain: SourceDomain::Passive,
                    slots: vec![StatSlot {
                        stat_id: "all_skill_gem_level_+".into(),
                        value: 1.0,
                        is_local: false,
                    }],
                    provenance: Provenance::default(),
                }],
                ..Default::default()
            },
            Arc::clone(&pack),
        )
        .unwrap();
        let dup_lm = SupportSpec {
            id: "SupportLightningMasteryPlayer".into(),
            packet: SourcePacket {
                instance_id: SourceInstanceId("dup_lvl_id".into()),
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
        };
        let rep_dl = rank_supports(
            &dup_lvl_sess,
            std::slice::from_ref(&dup_lm),
            MetricId::CombinedDps,
            5,
        );
        assert!(rep_dl.baseline_complete);
        assert!((rep_dl.baseline - 397.647_058_8).abs() < 1e-4);
        assert!(rep_dl.ranked.is_empty());
        assert_eq!(rep_dl.incomplete.len(), 1);
        let mut b_dl = dup_lvl_sess.build().clone();
        b_dl.supports.push(dup_lm);
        let direct_dl = Session::open_with_pack(b_dl, Arc::clone(&pack))
            .unwrap()
            .eval(&[MetricId::CombinedDps]);
        assert!(!direct_dl.complete);
        assert!((direct_dl.metrics[&MetricId::CombinedDps] - 397.647_058_8).abs() < 1e-4);
        assert!(
            direct_dl
                .coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == "duplicate_instance_id")
        );

        // Codex 12e80eee #1: Generated `linked_support:0:...` instance_id collisions with explicit
        //                    packets OR planner candidates must fail closed (`duplicate_instance_id`).
        let gen_id = "linked_support:0:SupportLightningMasteryPlayer";
        let r_gen_pkt = Session::open_with_pack(
            BuildSpec {
                skill_level: Some(("LightningBoltPlayer".into(), 20)),
                linked_supports: vec!["SupportLightningMasteryPlayer".into()],
                packets: vec![SourcePacket {
                    instance_id: SourceInstanceId(gen_id.into()),
                    domain: SourceDomain::Passive,
                    slots: vec![StatSlot {
                        stat_id: "all_skill_gem_level_+".into(),
                        value: 1.0,
                        is_local: false,
                    }],
                    provenance: Provenance::default(),
                }],
                ..Default::default()
            },
            Arc::clone(&pack),
        )
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
        assert!(!r_gen_pkt.complete);
        assert!((r_gen_pkt.metrics[&MetricId::CombinedDps] - 397.647_058_8).abs() < 1e-4);
        assert!(
            r_gen_pkt
                .coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == "duplicate_instance_id")
        );

        let lb_lm_sess = Session::open_with_pack(
            BuildSpec {
                skill_level: Some(("LightningBoltPlayer".into(), 20)),
                linked_supports: vec!["SupportLightningMasteryPlayer".into()],
                ..Default::default()
            },
            Arc::clone(&pack),
        )
        .unwrap();
        let gen_cand = vec![SupportSpec {
            id: "SupportAddedChaosDamagePlayer".into(),
            packet: SourcePacket {
                instance_id: SourceInstanceId(gen_id.into()),
                domain: SourceDomain::Skill {
                    effect_id: "SupportAddedChaosDamagePlayer".into(),
                    set_id: "SupportAddedChaosDamagePlayer".into(),
                },
                slots: vec![StatSlot {
                    stat_id: "non_skill_base_all_damage_%_to_gain_as_chaos".into(),
                    value: 20.0,
                    is_local: false,
                }],
                provenance: Provenance::default(),
            },
        }];
        let rep_gen = rank_supports(&lb_lm_sess, &gen_cand, MetricId::CombinedDps, 5);
        assert!(rep_gen.baseline_complete);
        assert!(rep_gen.ranked.is_empty());
        assert_eq!(rep_gen.incomplete.len(), 1);

        // Codex 12e80eee #2: Multi-round RPN exclusion (`ProlongedDuration` enabled in round 2 by
        //                    `Innervate`, excluded by `Hourglass`'s `Cooldown`) must emit
        //                    `conflicting_support_types`, and an incomplete baseline must never rank.
        let innervate_sup = SupportSpec {
            id: "SupportInnervatePlayer".into(),
            packet: SourcePacket {
                instance_id: SourceInstanceId("sup:innervate".into()),
                domain: SourceDomain::Skill {
                    effect_id: "SupportInnervatePlayer".into(),
                    set_id: "SupportInnervatePlayer".into(),
                },
                slots: vec![StatSlot {
                    stat_id: "support_innervate_buff_grant_%_added_lightning_attack_damage".into(),
                    value: 25.0,
                    is_local: false,
                }],
                provenance: Provenance::default(),
            },
        };
        let hourglass_sup = SupportSpec {
            id: "SupportHourglassPlayer".into(),
            packet: SourcePacket {
                instance_id: SourceInstanceId("sup:hourglass".into()),
                domain: SourceDomain::Skill {
                    effect_id: "SupportHourglassPlayer".into(),
                    set_id: "SupportHourglassPlayer".into(),
                },
                slots: vec![StatSlot {
                    stat_id: "support_hourglass_damage_+%_final".into(),
                    value: 30.0,
                    is_local: false,
                }],
                provenance: Provenance::default(),
            },
        };
        let prolonged_sup = SupportSpec {
            id: "ProlongedDurationSupportPlayerThree".into(),
            packet: SourcePacket {
                instance_id: SourceInstanceId("sup:prolonged".into()),
                domain: SourceDomain::Skill {
                    effect_id: "ProlongedDurationSupportPlayerThree".into(),
                    set_id: "ProlongedDurationSupportPlayerThree".into(),
                },
                slots: vec![StatSlot {
                    stat_id: "support_innervate_buff_base_duration_ms".into(),
                    value: 4000.0,
                    is_local: false,
                }],
                provenance: Provenance::default(),
            },
        };
        let rpn_base = BuildSpec {
            skill_level: Some(("LightningBoltPlayer".into(), 20)),
            supports: vec![prolonged_sup, innervate_sup],
            ..Default::default()
        };
        let rpn_sess = Session::open_with_pack(rpn_base.clone(), Arc::clone(&pack)).unwrap();
        let rep_rpn = rank_supports(
            &rpn_sess,
            std::slice::from_ref(&hourglass_sup),
            MetricId::CombinedDps,
            5,
        );
        assert!(!rep_rpn.baseline_complete);
        assert!(rep_rpn.ranked.is_empty());
        assert_eq!(rep_rpn.incomplete.len(), 1);
        let mut rpn_both = rpn_base;
        rpn_both.supports.push(hourglass_sup);
        let r_both = Session::open_with_pack(rpn_both, Arc::clone(&pack))
            .unwrap()
            .eval(&[MetricId::CombinedDps]);
        assert!(!r_both.complete);
        assert!(
            r_both
                .coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == "conflicting_support_types"),
            "expected conflicting_support_types for multi-round RPN conflict, got {:?}",
            r_both.coverage_gate.unsupported
        );

        // Codex 9b569320 #1: Unregistered `*_spell_skill_gem_level_+` stats must fail closed
        //                    (`unmapped_stat_id`, excluded from `ranked`), while modeled
        //                    `lightning_spell_skill_gem_level_+` still ranks cleanly.
        let lb_only_sess = Session::open_with_pack(
            BuildSpec {
                skill_level: Some(("LightningBoltPlayer".into(), 20)),
                ..Default::default()
            },
            Arc::clone(&pack),
        )
        .unwrap();
        let mk_lv_cand = |id: &str, sid: &str| SupportSpec {
            id: id.into(),
            packet: SourcePacket {
                instance_id: SourceInstanceId(format!("lv:{id}")),
                domain: SourceDomain::Passive,
                slots: vec![StatSlot {
                    stat_id: sid.into(),
                    value: 1.0,
                    is_local: false,
                }],
                provenance: Provenance::default(),
            },
        };
        let bad_lv_cands = vec![
            mk_lv_cand("area_spell", "area_spell_skill_gem_level_+"),
            mk_lv_cand("zzz_spell", "zzz_spell_skill_gem_level_+"),
            mk_lv_cand("corrupted_spell", "corrupted_spell_skill_gem_level_+"),
        ];
        let rep_bad_lv = rank_supports(&lb_only_sess, &bad_lv_cands, MetricId::CombinedDps, 5);
        assert!(rep_bad_lv.baseline_complete);
        assert!(rep_bad_lv.ranked.is_empty());
        assert_eq!(rep_bad_lv.incomplete.len(), 3);
        let good_lv = vec![mk_lv_cand("lit_spell", "lightning_spell_skill_gem_level_+")];
        let rep_good_lv = rank_supports(&lb_only_sess, &good_lv, MetricId::CombinedDps, 5);
        assert_eq!(rep_good_lv.ranked.len(), 1);
        assert!((rep_good_lv.ranked[0].after - 397.647_058_8).abs() < 1e-4);

        // Codex 9b569320 #7: Direct `BuildSpec` duplicate / conflicting `passive_attribute_choices`
        //                    must fail closed and stay order-independent (and packless fails closed).
        let attr_eval = |choices: Vec<(u32, String)>| {
            Session::open_with_pack(
                BuildSpec {
                    allocated_passives: vec![168],
                    passive_attribute_choices: choices,
                    ..Default::default()
                },
                Arc::clone(&pack),
            )
            .unwrap()
            .eval(&[MetricId::MaxLife, MetricId::MaxMana])
        };
        let r_one = attr_eval(vec![(168, "str".into())]);
        assert!(r_one.complete);
        assert!((r_one.metrics[&MetricId::MaxLife] - 1010.0).abs() < 1e-6);
        let r_dup = attr_eval(vec![(168, "str".into()), (168, "str".into())]);
        assert!(!r_dup.complete);
        assert!((r_dup.metrics[&MetricId::MaxLife] - 1000.0).abs() < 1e-6);
        assert!(
            r_dup
                .coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == "duplicate_attribute_override")
        );
        for pair in [
            vec![(168, "str".into()), (168, "int".into())],
            vec![(168, "int".into()), (168, "str".into())],
        ] {
            let rc = attr_eval(pair);
            assert!(!rc.complete);
            assert!((rc.metrics[&MetricId::MaxLife] - 1000.0).abs() < 1e-6);
            assert!((rc.metrics[&MetricId::MaxMana] - 300.0).abs() < 1e-6);
            assert!(
                rc.coverage_gate
                    .unsupported
                    .iter()
                    .any(|u| u.reason == "conflicting_attribute_override")
            );
        }
        let r_packless_attr = Session::open(BuildSpec {
            passive_attribute_choices: vec![(168, "str".into())],
            ..Default::default()
        })
        .unwrap()
        .eval(&[MetricId::MaxLife]);
        assert!(!r_packless_attr.complete);
        assert!(
            r_packless_attr
                .coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == "missing_game_pack")
        );

        // Codex f64ddece #1: Nonexistent passive in `passive_variant_overrides` must NOT enter
        // `ranked`, and duplicate/conflicting variant overrides must be order-independent & fail closed.
        let bad_var_sess = Session::open_with_pack(
            BuildSpec {
                passive_variant_overrides: vec![(9_999_999, 7218)],
                ..Default::default()
            },
            Arc::clone(&pack),
        )
        .unwrap();
        let rep_bv =
            pobr_planner::rank_passives(&bad_var_sess, &[9_999_999, 7218], MetricId::MaxLife, 10);
        assert!(!rep_bv.baseline_complete);
        assert!(rep_bv.ranked.is_empty());
        assert_eq!(rep_bv.incomplete.len(), 2);

        let var_eval = |ovs: Vec<(u32, u32)>| {
            Session::open_with_pack(
                BuildSpec {
                    allocated_passives: vec![168],
                    passive_variant_overrides: ovs,
                    ..Default::default()
                },
                Arc::clone(&pack),
            )
            .unwrap()
            .eval(&[MetricId::MaxLife, MetricId::MaxMana])
        };
        for (ovs, expected_reason) in [
            (
                vec![(168, 7218), (168, 6287)],
                "conflicting_variant_override",
            ),
            (
                vec![(168, 6287), (168, 7218)],
                "conflicting_variant_override",
            ),
            (
                vec![(168, 9_999_999), (168, 7218)],
                "conflicting_variant_override",
            ),
            (
                vec![(168, 7218), (168, 9_999_999)],
                "conflicting_variant_override",
            ),
            (vec![(168, 7218), (168, 7218)], "duplicate_variant_override"),
        ] {
            let r = var_eval(ovs);
            assert!(!r.complete);
            assert!((r.metrics[&MetricId::MaxLife] - 1000.0).abs() < 1e-6);
            assert!((r.metrics[&MetricId::MaxMana] - 300.0).abs() < 1e-6);
            assert!(
                r.coverage_gate
                    .unsupported
                    .iter()
                    .any(|u| u.reason == expected_reason),
                "expected {expected_reason}, got {:?}",
                r.coverage_gate.unsupported
            );
        }
        // Invalid unallocated attribute override & invalid jewel-anoint socket fail closed too.
        let r_unalloc_bad_attr = Session::open_with_pack(
            BuildSpec {
                passive_attribute_choices: vec![(9_999_999, "str".into())],
                ..Default::default()
            },
            Arc::clone(&pack),
        )
        .unwrap()
        .eval(&[MetricId::MaxLife]);
        assert!(!r_unalloc_bad_attr.complete);
        let r_bad_anoint_sock = Session::open_with_pack(
            BuildSpec {
                socketed_jewel_anoints: vec![(7218, vec![168])],
                ..Default::default()
            },
            Arc::clone(&pack),
        )
        .unwrap()
        .eval(&[MetricId::MaxLife]);
        assert!(!r_bad_anoint_sock.complete);
        assert!(
            r_bad_anoint_sock
                .coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == "non_jewel_socket_node")
        );

        // Codex f64ddece #7 (packless): Pack-dependent fields must fail closed without a pack.
        for b in [
            BuildSpec {
                socketed_jewel_anoints: vec![(344, vec![7218])],
                ..Default::default()
            },
            BuildSpec {
                passive_variant_overrides: vec![(168, 7218)],
                ..Default::default()
            },
            BuildSpec {
                linked_support_levels: vec![("SupportAddedChaosDamagePlayer".into(), 20)],
                ..Default::default()
            },
            BuildSpec {
                active_buff_qualities: vec![("TransiencePlayer".into(), 20)],
                ..Default::default()
            },
        ] {
            let sess = Session::open(b).unwrap();
            let r = sess.eval(&[MetricId::MaxLife]);
            assert!(!r.complete);
            assert!(
                r.coverage_gate
                    .unsupported
                    .iter()
                    .any(|u| u.reason == "missing_game_pack")
            );
            let rp = pobr_planner::rank_passives(&sess, &[7218], MetricId::MaxLife, 5);
            assert!(!rp.baseline_complete && rp.ranked.is_empty());
        }

        // Codex 0f0597eb #3: Pack-loaded orphan or invalid BuildSpec references must fail closed
        //                    and never enter planner `ranked`.
        for (b, expected_reason) in [
            (
                BuildSpec {
                    linked_support_levels: vec![("Bogus".into(), 65535)],
                    ..Default::default()
                },
                "unknown_linked_support",
            ),
            (
                BuildSpec {
                    active_buff_qualities: vec![("Bogus".into(), 65535)],
                    ..Default::default()
                },
                "unknown_active_buff",
            ),
            (
                BuildSpec {
                    socketed_jewel_anoints: vec![(344, vec![9_999_999])],
                    ..Default::default()
                },
                "unknown_passive_graph_id",
            ),
            (
                BuildSpec {
                    skill_set_index: 254,
                    ..Default::default()
                },
                "orphan_skill_set_index",
            ),
            (
                BuildSpec {
                    skill_quality: 123,
                    ..Default::default()
                },
                "orphan_skill_quality",
            ),
        ] {
            let sess = Session::open_with_pack(b, Arc::clone(&pack)).unwrap();
            let r = sess.eval(&[MetricId::MaxLife]);
            assert!(!r.complete, "expected incomplete for {expected_reason}");
            assert!(
                r.coverage_gate
                    .unsupported
                    .iter()
                    .any(|u| u.reason == expected_reason),
                "expected {expected_reason}, got {:?}",
                r.coverage_gate.unsupported
            );
            let rp = pobr_planner::rank_passives(&sess, &[7218], MetricId::MaxLife, 5);
            assert!(!rp.baseline_complete && rp.ranked.is_empty());
        }

        // Codex 0f0597eb bonus (a): 3-entry `passive_variant_overrides` with mixed values must
        //                          emit `conflicting_variant_override` order-independently.
        for ovs in [
            vec![(168, 7218), (168, 7218), (168, 6287)],
            vec![(168, 7218), (168, 6287), (168, 7218)],
        ] {
            let r = Session::open_with_pack(
                BuildSpec {
                    allocated_passives: vec![168],
                    passive_variant_overrides: ovs,
                    ..Default::default()
                },
                Arc::clone(&pack),
            )
            .unwrap()
            .eval(&[MetricId::MaxLife, MetricId::MaxMana]);
            assert!(!r.complete);
            assert!((r.metrics[&MetricId::MaxLife] - 1000.0).abs() < 1e-6);
            assert!((r.metrics[&MetricId::MaxMana] - 300.0).abs() < 1e-6);
            assert!(
                r.coverage_gate
                    .unsupported
                    .iter()
                    .any(|u| u.reason == "conflicting_variant_override")
            );
        }

        // Codex 0f0597eb bonus (b): Duplicate `socketed_jewel_anoints` sockets drop both order-independently.
        for anoints in [
            vec![(344, vec![7218]), (344, vec![6287])],
            vec![(344, vec![6287]), (344, vec![7218])],
        ] {
            let r = Session::open_with_pack(
                BuildSpec {
                    allocated_passives: vec![344],
                    socketed_jewel_anoints: anoints,
                    ..Default::default()
                },
                Arc::clone(&pack),
            )
            .unwrap()
            .eval(&[MetricId::MaxLife, MetricId::MaxMana]);
            assert!(!r.complete);
            assert!((r.metrics[&MetricId::MaxLife] - 1000.0).abs() < 1e-6);
            assert!((r.metrics[&MetricId::MaxMana] - 300.0).abs() < 1e-6);
            assert!(
                r.coverage_gate
                    .unsupported
                    .iter()
                    .any(|u| u.reason == "duplicate_jewel_socket")
            );
        }

        // Codex 0b04b91c #1: Holding a shield (`TM::SHIELD`) vs ShieldSkill (`TM::SHIELD_SKILL`).
        //                    `Melee1HMacePlayer` + shield gets `6689` (+10%) and NOT `10500` Mighty Tower (0%);
        //                    `ShieldWallPlayer` DOES get `10500` Mighty Tower.
        let mace_sh = Session::open_with_pack(
            BuildSpec {
                skill_level: Some(("Melee1HMacePlayer".into(), 20)),
                equipped_bases: vec![
                    (
                        SlotKind::WeaponMain,
                        "Metadata/Items/Weapons/OneHandWeapons/OneHandMaces/FourOneHandMace1"
                            .into(),
                    ),
                    (
                        SlotKind::WeaponOff,
                        "Metadata/Items/Armours/Shields/FourShieldStr1".into(),
                    ),
                ],
                skip_base_implicits: true,
                ..Default::default()
            },
            Arc::clone(&pack),
        )
        .unwrap();
        let rp_sh = pobr_planner::rank_passives(&mace_sh, &[10500, 6689], MetricId::CombinedDps, 5);
        assert!(rp_sh.baseline_complete && rp_sh.incomplete.is_empty());
        assert_eq!(rp_sh.ranked.len(), 2);
        assert_eq!(rp_sh.ranked[0].id, "6689");
        assert!((rp_sh.ranked[0].pct_change - 10.0).abs() < 1e-4);
        assert_eq!(rp_sh.ranked[1].id, "10500");
        assert!(rp_sh.ranked[1].delta.abs() < 1e-9);

        let sw_base = BuildSpec {
            skill_level: Some(("ShieldWallPlayer".into(), 20)),
            equipped_bases: vec![(
                SlotKind::WeaponOff,
                "Metadata/Items/Armours/Shields/FourShieldStr1".into(),
            )],
            skip_base_implicits: true,
            ..Default::default()
        };
        let r_sw0 = Session::open_with_pack(sw_base.clone(), Arc::clone(&pack))
            .unwrap()
            .eval(&[MetricId::CombinedDps]);
        let mut sw_mt = sw_base;
        sw_mt.allocated_passives.push(10500);
        let r_sw1 = Session::open_with_pack(sw_mt, Arc::clone(&pack))
            .unwrap()
            .eval(&[MetricId::CombinedDps]);
        assert!(
            r_sw1.metrics[&MetricId::CombinedDps] > r_sw0.metrics[&MetricId::CombinedDps] * 1.35
        );

        // Codex 0b04b91c #2: `EquipBase` targets exact Armour sub-slot order-independently and
        //                    fails closed when multiple items match the same sub-slot (e.g. 2 rings).
        let body15 = "Metadata/Items/Armours/BodyArmours/FourBodyStr15".to_string();
        let body10 = "Metadata/Items/Armours/BodyArmours/FourBodyStr10".to_string();
        let helm2 = "Metadata/Items/Armours/Helmets/FourHelmetStr2".to_string();
        let helm11 = "Metadata/Items/Armours/Helmets/FourHelmetStr11".to_string();
        for init in [
            vec![
                (SlotKind::Armour, body15.clone()),
                (SlotKind::Armour, helm2.clone()),
            ],
            vec![
                (SlotKind::Armour, helm2.clone()),
                (SlotKind::Armour, body15.clone()),
            ],
        ] {
            let s = Session::open_with_pack(
                BuildSpec {
                    equipped_bases: init,
                    skip_base_implicits: true,
                    ..Default::default()
                },
                Arc::clone(&pack),
            )
            .unwrap();
            let rb = pobr_planner::rank_base_items(
                &s,
                SlotKind::Armour,
                &[body10.clone(), helm11.clone()],
                MetricId::Armour,
                5,
            );
            assert!(rb.baseline_complete && rb.incomplete.is_empty());
            assert!((rb.baseline - 650.0).abs() < 1e-6);
            assert_eq!(rb.ranked[0].id, helm11);
            assert!((rb.ranked[0].after - 876.0).abs() < 1e-6);
            assert_eq!(rb.ranked[1].id, body10);
            assert!((rb.ranked[1].after - 470.0).abs() < 1e-6);
        }
        let two_rings = Session::open_with_pack(
            BuildSpec {
                equipped_bases: vec![
                    (SlotKind::Jewellery, "Metadata/Items/Rings/Ring1".into()),
                    (SlotKind::Jewellery, "Metadata/Items/Rings/Ring2".into()),
                ],
                skip_base_implicits: true,
                ..Default::default()
            },
            Arc::clone(&pack),
        )
        .unwrap();
        let rb_ambig = pobr_planner::rank_base_items(
            &two_rings,
            SlotKind::Jewellery,
            &["Metadata/Items/Rings/Ring3".into()],
            MetricId::MaxLife,
            5,
        );
        assert!(rb_ambig.ranked.is_empty() && rb_ambig.incomplete.len() == 1);

        // Codex 0b04b91c #3: Elemental & Lightning skill speed apply to `LightningBoltPlayer`
        //                    in `stage4_rates` without polluting per-element damage isolation.
        let lb_spd = Session::open_with_pack(
            BuildSpec {
                skill_level: Some(("LightningBoltPlayer".into(), 20)),
                ..Default::default()
            },
            Arc::clone(&pack),
        )
        .unwrap();
        let rp_spd = pobr_planner::rank_passives(&lb_spd, &[3544, 13738], MetricId::CombinedDps, 5);
        assert!(rp_spd.baseline_complete && rp_spd.incomplete.is_empty());
        assert_eq!(rp_spd.ranked[0].id, "13738");
        assert!((rp_spd.ranked[0].after - 422.94).abs() < 1e-4);
        assert_eq!(rp_spd.ranked[1].id, "3544");
        assert!((rp_spd.ranked[1].after - 402.5).abs() < 1e-4);
        let r_both_spd = Session::open_with_pack(
            BuildSpec {
                skill_level: Some(("LightningBoltPlayer".into(), 20)),
                allocated_passives: vec![5088, 13576],
                ..Default::default()
            },
            Arc::clone(&pack),
        )
        .unwrap()
        .eval(&[MetricId::CombinedDps]);
        assert!(r_both_spd.complete);
        assert!((r_both_spd.metrics[&MetricId::CombinedDps] - 371.0).abs() < 1e-4);

        // Codex 0b04b91c #4: Electrocute Buildup (`5564`) must fail closed (`Unmodeled`) and
        //                    NEVER inflate ShockEffect like genuine Shock Effect (`1953`).
        let lb_shk = Session::open_with_pack(
            BuildSpec {
                skill_level: Some(("LightningBoltPlayer".into(), 20)),
                scenario: ScenarioInput {
                    enemy_ailment_threshold: Some(1000.0),
                    ..Default::default()
                },
                ..Default::default()
            },
            Arc::clone(&pack),
        )
        .unwrap();
        let rp_shk = pobr_planner::rank_passives(&lb_shk, &[5564, 1953], MetricId::ShockEffect, 5);
        assert!(rp_shk.baseline_complete);
        assert!((rp_shk.baseline - 0.20).abs() < 1e-6);
        assert_eq!(rp_shk.ranked.len(), 1);
        assert_eq!(rp_shk.ranked[0].id, "1953");
        assert!((rp_shk.ranked[0].after - 0.23).abs() < 1e-6);
        assert_eq!(rp_shk.incomplete.len(), 1);
        assert_eq!(rp_shk.incomplete[0].id, "5564");
        assert!((rp_shk.incomplete[0].after - 0.20).abs() < 1e-6);
    }
}

#[test]
fn e4_what_if_verify_and_ablate_are_cow_and_honest() {
    let mut build = BuildSpec::default();
    build
        .supports
        .push(support("brutality", &[("support_damage_+%_final", 35.0)]));
    let sess = Session::open(build).unwrap();

    let patch = vec![BuildPatch::AddSupport {
        support: support("faster_attacks", &[("support_attack_speed_+%_final", 20.0)]),
    }];
    let wi = what_if(&sess, &patch, &[MetricId::CombinedDps]);
    assert!(wi.complete);
    assert!(wi.deltas[0].delta > 0.0);
    // CoW: original session must remain unchanged.
    assert_eq!(sess.build().supports.len(), 1);

    let ok = verify_hypothesis(&sess, &patch, MetricId::CombinedDps, ExpectDirection::Up);
    assert!(ok.passed);

    // Incomplete patch MUST fail verify even if partial DPS increased.
    let dirty_patch = vec![BuildPatch::AddSupport {
        support: support(
            "dirty",
            &[("support_damage_+%_final", 50.0), ("unmodeled_xyz", 1.0)],
        ),
    }];
    let bad = verify_hypothesis(
        &sess,
        &dirty_patch,
        MetricId::CombinedDps,
        ExpectDirection::Up,
    );
    assert!(!bad.passed);
    assert!(!bad.complete);

    let abl = ablate(&sess, MetricId::CombinedDps);
    assert_eq!(abl.len(), 1);
    assert_eq!(abl[0].id, "brutality");
    assert!(abl[0].impact > 0.0);
}

#[test]
fn e4_eval_batch_500_variants_performance() {
    let sess = Session::open(BuildSpec::default()).unwrap();
    let patches: Vec<Vec<BuildPatch>> = (0..500)
        .map(|i| {
            vec![BuildPatch::AddPacket {
                packet: SourcePacket {
                    instance_id: SourceInstanceId(format!("cand_{i}")),
                    domain: SourceDomain::Item {
                        slot: SlotKind::Jewellery,
                        is_local_section: false,
                    },
                    slots: vec![StatSlot {
                        stat_id: "damage_+%".into(),
                        value: (i % 100) as f64,
                        is_local: false,
                    }],
                    provenance: Provenance::default(),
                },
            }]
        })
        .collect();

    let t0 = Instant::now();
    let res = sess
        .eval_batch(&patches, &[MetricId::CombinedDps, MetricId::MaxLife])
        .unwrap();
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(res.values.len(), 1000);
    assert!(res.complete.iter().all(|&c| c));
    eprintln!("E4 BENCH: 500 variants x 2 metrics in {elapsed_ms:.2} ms");
}
