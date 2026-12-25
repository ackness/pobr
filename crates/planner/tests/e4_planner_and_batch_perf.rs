//! E4 verification: core-driven support ranking, incomplete-candidate segregation,
//! CoW what-if / verify / ablate, and 500-variant `eval_batch` performance.

use std::time::Instant;

use pobr_core::{
    BuildPatch, BuildSpec, MetricId, Provenance, Session, SlotKind, SourceDomain, SourceInstanceId,
    SourcePacket, StatSlot, SupportSpec,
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
            pack,
        )
        .unwrap();
        let rep_dup = rank_supports(&lb_cd, &cd_cand, MetricId::CombinedDps, 5);
        assert!(rep_dup.baseline_complete);
        assert!((rep_dup.baseline - 455.0).abs() < 1e-6);
        assert!(rep_dup.ranked.is_empty());
        assert_eq!(rep_dup.incomplete.len(), 1);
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
