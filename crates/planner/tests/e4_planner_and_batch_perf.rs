//! Core-driven support ranking, incomplete-candidate segregation,
//! CoW what-if / verify / ablate, and 500-variant `eval_batch` performance.

use std::fmt::Debug;
use std::sync::{Arc, LazyLock};
use std::time::Instant;

use pobr_core::MetricId::{
    Armour, CombinedDps, LifeRegen, MaxLife, MaxMana, MinionAps, MinionAvgHit, MinionDps,
    MinionMaxLife, ShockEffect,
};
use pobr_core::{
    BuildPatch, BuildSpec, EvalReport, GamePack, MetricId, Provenance, Session, SlotKind,
    SourceDomain, SourceInstanceId, SourcePacket, StatSlot, SupportSpec, WeaponSpec,
};
use pobr_planner::{
    CandidatePlanReport, ExpectDirection, RankedCandidate, ablate, rank_base_items, rank_passives,
    rank_supports, verify_hypothesis, what_if,
};

const BOLT: &str = "LightningBoltPlayer";
const INEVITABLE: &str = "SupportInevitableCriticalsPlayer";
const WOLF: &str = "Metadata/Monsters/Wolves/WolfCompanionPlayerSummoned";

fn load_pack() -> &'static Arc<GamePack> {
    static PACK: LazyLock<Arc<GamePack>> = LazyLock::new(|| {
        let path = std::env::var_os("POBR_NEXT_PACK")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../web/public/data/game-pack.json")
            });
        assert!(
            path.is_file(),
            "missing runtime test data: set POBR_NEXT_PACK or run `python3 -I scripts/prepare-data.py` ({})",
            path.display()
        );
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
        Arc::new(
            GamePack::from_json_slice(&bytes).unwrap_or_else(|e| panic!("parse {path:?}: {e}")),
        )
    });
    &PACK
}

fn wolf_pack_build(links: &[&str]) -> BuildSpec {
    BuildSpec {
        skill_level: Some(("WolfPackPlayer".into(), 20)),
        active_minion: Some((WOLF.into(), 20, 1)),
        linked_supports: links.iter().map(|&id| id.into()).collect(),
        active_buffs: vec![
            ("WolfPackPlayer".into(), 20),
            ("WerewolfPackPlayer".into(), 20),
        ],
        active_buff_supports: links
            .iter()
            .map(|&s| ("WolfPackPlayer".into(), s.into()))
            .chain(std::iter::once((
                "WerewolfPackPlayer".into(),
                "SupportMinionMasteryPlayer".into(),
            )))
            .collect(),
        ..Default::default()
    }
}

fn packet(id: impl Into<String>, domain: SourceDomain, stats: &[(&str, f64)]) -> SourcePacket {
    SourcePacket {
        instance_id: SourceInstanceId(id.into()),
        domain,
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

fn support_instance(id: &str, instance: impl Into<String>, stats: &[(&str, f64)]) -> SupportSpec {
    let domain = SourceDomain::Skill {
        effect_id: id.into(),
        set_id: id.into(),
    };
    SupportSpec {
        id: id.into(),
        packet: packet(instance, domain, stats),
    }
}

fn support(id: &str, stats: &[(&str, f64)]) -> SupportSpec {
    support_instance(id, format!("sup:{id}"), stats)
}

fn skill(id: &str, links: &[&str]) -> BuildSpec {
    BuildSpec {
        skill_level: Some((id.into(), 20)),
        linked_supports: links.iter().map(|&id| id.into()).collect(),
        ..Default::default()
    }
}

#[track_caller]
fn open(pack: &Arc<GamePack>, build: BuildSpec) -> Session {
    Session::open_with_pack(build, pack.clone()).unwrap()
}

fn rank_one(session: &Session, candidate: &SupportSpec, metric: MetricId) -> CandidatePlanReport {
    rank_supports(session, std::slice::from_ref(candidate), metric, 5)
}

fn ids(rows: &[RankedCandidate]) -> Vec<&str> {
    rows.iter().map(|row| row.id.as_str()).collect()
}

#[track_caller]
fn assert_rejected(report: &CandidatePlanReport, count: usize) {
    assert!(report.ranked.is_empty(), "{report:?}");
    assert_eq!(report.incomplete.len(), count, "{report:?}");
}

#[track_caller]
fn only_ranked(report: &CandidatePlanReport) -> &RankedCandidate {
    assert_eq!(report.ranked.len(), 1, "{report:?}");
    &report.ranked[0]
}

#[track_caller]
fn assert_close(actual: f64, expected: f64, epsilon: f64) {
    assert!(
        (actual - expected).abs() < epsilon,
        "expected {expected} within {epsilon}, got {actual}"
    );
}

#[track_caller]
fn assert_after(row: &RankedCandidate, id: &str, expected: f64, epsilon: f64) {
    assert_eq!(row.id, id);
    assert_close(row.after, expected, epsilon);
}

fn has_reason(report: &EvalReport, reason: &str) -> bool {
    report
        .coverage_gate
        .unsupported
        .iter()
        .any(|u| u.reason == reason)
}

#[track_caller]
fn assert_unsupported(report: &EvalReport, reason: &str, input: impl Debug) {
    assert!(!report.complete, "{input:?} should fail with {reason}");
    assert!(
        has_reason(report, reason),
        "{input:?}: expected {reason}, got {:?}",
        report.coverage_gate.unsupported
    );
}

#[test]
fn a_support_that_blocks_the_selected_chain_cannot_be_ranked() {
    let mut build = BuildSpec {
        active_skill_types: vec!["Projectile".into(), "Attack".into()],
        ..Default::default()
    };
    build.scenario.projectile = Some(pobr_core::ProjectilePath {
        chained: 1,
        ..Default::default()
    });
    build
        .supports
        .push(support("chain", &[("number_of_chains", 1.)]));
    let session = Session::open(build).unwrap();
    let fork = support(
        "fork",
        &[("projectiles_fork", 1.), ("support_damage_+%_final", 100.)],
    );
    let invalid = session.eval_patched(
        &[BuildPatch::AddSupport {
            support: fork.clone(),
        }],
        &[CombinedDps],
    );
    assert_unsupported(&invalid, "impossible_projectile_path", &fork);
    let report = rank_one(&session, &fork, CombinedDps);
    assert!(report.baseline_complete);
    assert_rejected(&report, 1);

    let mut partial = session.build().clone();
    partial
        .supports
        .push(support("unknown", &[("unmodeled_support_stat", 1.)]));
    let report = rank_supports(
        &Session::open(partial).unwrap(),
        &[fork, support("safe", &[("support_damage_+%_final", 10.)])],
        CombinedDps,
        2,
    );
    assert!(!report.baseline_complete);
    assert_rejected(&report, 2);
    assert_eq!(ids(&report.incomplete), ["safe", "fork"]);
}

#[test]
fn e4_support_planner_segregates_incomplete_candidates_and_ranks_deterministically() {
    let sess = Session::open(BuildSpec::default()).unwrap();
    let candidates = [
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

    let rep = rank_supports(&sess, &candidates, CombinedDps, 5);
    assert!(rep.baseline_complete);
    assert_eq!(
        ids(&rep.ranked),
        ["melee_phys", "brutality", "faster_attacks"]
    );
    assert_eq!(
        ids(&rep.incomplete),
        [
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

    // Player-only damage bonuses cannot improve a minion-only build.
    let no_damage = Session::open(BuildSpec {
        deals_no_damage: true,
        minion: Some(pobr_core::MinionSpec {
            base_damage: 100.0,
            base_aps: 1.0,
            ..Default::default()
        }),
        ..Default::default()
    })
    .unwrap();
    let minion_candidates = [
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
    let report = rank_supports(&no_damage, &minion_candidates, MinionDps, 5);
    assert!(report.baseline_complete);
    assert_eq!(ids(&report.ranked), ["minion_more"]);
    assert_eq!(ids(&report.incomplete), ["add_fire", "gain_chaos", "heft"]);

    let pack = load_pack();
    let destruction = support(
        "SupportControlledDestructionPlayer",
        &[
            ("support_controlled_destruction_spell_damage_+%_final", 30.0),
            ("global_cannot_crit", 1.0),
        ],
    );
    let lightning_mastery = support(
        "SupportLightningMasteryPlayer",
        &[("supported_lightning_skill_gem_level_+", 1.0)],
    );
    check_support_targets(pack, &destruction, &lightning_mastery);
    check_support_conflicts(pack);
    check_support_identity(pack, &destruction, &lightning_mastery);
    check_spell_levels(pack);
    check_passive_overrides(pack);
    check_invalid_references(pack);
    check_equipment(pack);
    check_lightning_passives(pack);
}

fn check_support_targets(pack: &Arc<GamePack>, destruction: &SupportSpec, mastery: &SupportSpec) {
    let melee = BuildSpec {
        weapons: vec![WeaponSpec {
            slot: SlotKind::WeaponMain,
            base_phys_min: 1000.0,
            base_phys_max: 1000.0,
            base_aps: 1.0,
            base_crit_pct: 100.0,
            ..Default::default()
        }],
        ..skill("MeleePlayer", &[])
    };
    let mut anchorite = melee.clone();
    anchorite.active_minion = Some(("Metadata/Monsters/Anchorite/AnchoriteMother".into(), 20, 4));
    anchorite.scenario.apply_crit_average = true;
    let player = rank_one(&open(pack, anchorite), destruction, CombinedDps);
    assert!(player.baseline_complete);
    assert_close(player.baseline, 6240.0, 1e-6);
    let delta = only_ranked(&player).delta;
    assert!(
        delta.abs() < 1e-6,
        "minion-only Controlled Destruction must not reduce MeleePlayer DPS, got delta={delta}"
    );

    // Without a minion, Controlled Destruction has no matching target.
    let alone = open(pack, skill("MeleePlayer", &[]));
    let zero_targets = rank_one(&alone, destruction, CombinedDps);
    assert!(zero_targets.baseline_complete);
    assert_rejected(&zero_targets, 1);

    // Inapplicable meta gems cannot add Triggered and erase the three existing errors.
    let mut criticals = melee;
    criticals.linked_supports.push(INEVITABLE.into());
    let meta = support(
        "SupportMetaCastOnShockPlayer",
        &[("triggered_by_meta_gem", 1.0)],
    );
    let report = rank_one(&open(pack, criticals), &meta, CombinedDps);
    assert!(!report.baseline_complete);
    assert_rejected(&report, 1);
    assert!(report.incomplete[0].unsupported_count >= 4);

    let archer = |skill_id| BuildSpec {
        active_minion: Some((
            "Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonArcherPlayerSummoned".into(),
            20,
            1,
        )),
        ..skill(skill_id, &[])
    };
    let mut summoner = archer("VerisiumManifestationPlayer");
    let heft = support(
        "heft_cand",
        &[("support_heft_maximum_physical_damage_+%_final", 30.0)],
    );
    let report = rank_one(&open(pack, summoner.clone()), &heft, MinionDps);
    assert!(report.baseline_complete);
    assert_rejected(&report, 1);
    assert_eq!(report.incomplete[0].id, "heft_cand");

    // Lightning Mastery raises Lightning Bolt's level without changing the archer.
    let bolt = open(pack, archer(BOLT));
    let player = rank_one(&bolt, mastery, CombinedDps);
    assert!(player.baseline_complete);
    assert_close(only_ranked(&player).after, 397.647_058_823_5, 1e-4);
    let check_archer = |session: &Session, candidate: &SupportSpec, before, after, eps| {
        let rank = |metric| rank_one(session, candidate, metric);
        for (metric, base, expected) in [
            (MinionAvgHit, before, after),
            (MinionAps, 1. / 1.5, 1. / 1.5),
            (MinionDps, before / 1.5, after / 1.5),
        ] {
            let report = rank(metric);
            assert!(report.baseline_complete && report.incomplete.is_empty());
            assert_close(report.baseline, base, eps);
            let row = only_ranked(&report);
            assert_close(row.after, expected, eps);
            assert_close(row.delta, expected - base, eps);
        }
    };
    check_archer(&bolt, mastery, 234.6, 234.6, 1e-6);
    let chaos = support(
        "SupportAddedChaosDamagePlayer",
        &[("non_skill_base_all_damage_%_to_gain_as_chaos", 20.)],
    );
    check_archer(&bolt, &chaos, 234.6, 234.6 * 1.2, 1e-6);

    // Minion Mastery on the summoning gem does propagate to the archer.
    summoner.level = 50;
    summoner.class_name = "Witch".into();
    summoner.scenario.apply_crit_average = true;
    let minion_mastery = support(
        "SupportMinionMasteryPlayer",
        &[("supported_minion_skill_gem_level_+", 1.0)],
    );
    check_archer(
        &open(pack, summoner),
        &minion_mastery,
        246.33,
        277.725,
        1e-4,
    );
}

fn check_support_conflicts(pack: &Arc<GamePack>) {
    let ringer = "SupportDeadRingerPlayer";
    let totem = "SupportMetaTotemSpellTotemPlayer";
    let conflict = "conflicting_support_types";
    let eval = |links: &[&str]| open(pack, skill(BOLT, links)).eval(&[CombinedDps]);
    assert!(!has_reason(&eval(&[ringer]), conflict));
    let [forward, reverse] = [[totem, ringer], [ringer, totem]].map(|links| {
        let report = eval(&links);
        assert_unsupported(&report, conflict, links);
        report.metrics[&CombinedDps]
    });
    assert_close(forward, reverse, 1e-9);

    let criticals = open(pack, skill(BOLT, &[INEVITABLE]));
    let candidate = support(ringer, &[("support_damage_+%_final", 10.0)]);
    let report = rank_one(&criticals, &candidate, CombinedDps);
    assert!(!report.baseline_complete);
    assert_rejected(&report, 1);

    // Innervate enables Prolonged Duration in round two of RPN matching.
    // Hourglass then excludes it via Cooldown.
    let prolonged = support_instance(
        "ProlongedDurationSupportPlayerThree",
        "sup:prolonged",
        &[("support_innervate_buff_base_duration_ms", 4000.0)],
    );
    let innervate = support_instance(
        "SupportInnervatePlayer",
        "sup:innervate",
        &[(
            "support_innervate_buff_grant_%_added_lightning_attack_damage",
            25.0,
        )],
    );
    let hourglass = support_instance(
        "SupportHourglassPlayer",
        "sup:hourglass",
        &[("support_hourglass_damage_+%_final", 30.0)],
    );
    let mut build = BuildSpec {
        supports: vec![prolonged, innervate],
        ..skill(BOLT, &[])
    };
    let session = open(pack, build.clone());
    let report = rank_one(&session, &hourglass, CombinedDps);
    assert!(!report.baseline_complete);
    assert_rejected(&report, 1);
    build.supports.push(hourglass);
    let combined = open(pack, build).eval(&[CombinedDps]);
    assert_unsupported(&combined, conflict, "Hourglass after Innervate");
}

fn check_support_identity(pack: &Arc<GamePack>, destruction: &SupportSpec, mastery: &SupportSpec) {
    // Already linked supports must not stack a second time via the planner.
    let with_destruction = open(pack, skill(BOLT, &[&destruction.id]));
    let duplicate = rank_one(&with_destruction, destruction, CombinedDps);
    assert!(duplicate.baseline_complete);
    assert_close(duplicate.baseline, 455.0, 1e-6);
    assert_rejected(&duplicate, 1);

    // Keep the packet's skill domain intact while forging the advertised support ID.
    let mut chaos = support(
        "SupportAddedChaosDamagePlayer",
        &[("non_skill_base_all_damage_%_to_gain_as_chaos", 20.0)],
    );
    let with_chaos = open(pack, skill(BOLT, &[&chaos.id]));
    for (session, mut forged, claimed, instance) in [
        (
            &with_destruction,
            destruction.clone(),
            &chaos.id,
            "sup:spoof_cd",
        ),
        (&with_chaos, chaos.clone(), &destruction.id, "sup:spoof_ac"),
    ] {
        forged.id.clone_from(claimed);
        forged.packet.instance_id = SourceInstanceId(instance.into());
        assert_rejected(&rank_one(session, &forged, CombinedDps), 1);
    }

    // Reject duplicate instances before applying a second gem level bonus.
    let duplicate_id = "dup_lvl_id";
    let level_packet =
        |id: &str| packet(id, SourceDomain::Passive, &[("all_skill_gem_level_+", 1.0)]);
    let session = open(
        pack,
        BuildSpec {
            packets: vec![level_packet(duplicate_id)],
            ..skill(BOLT, &[])
        },
    );
    let mut candidate = mastery.clone();
    candidate.packet.instance_id = SourceInstanceId(duplicate_id.into());
    let report = rank_one(&session, &candidate, CombinedDps);
    assert!(report.baseline_complete);
    assert_close(report.baseline, 397.647_058_8, 1e-4);
    assert_rejected(&report, 1);

    // Explicit and generated IDs must collide in direct evaluation and planning alike.
    let generated_id = "linked_support:0:SupportLightningMasteryPlayer";
    let mut direct = session.build().clone();
    direct.supports.push(candidate);
    let linked = BuildSpec {
        packets: vec![level_packet(generated_id)],
        ..skill(BOLT, &[&mastery.id])
    };
    for (id, build) in [(duplicate_id, direct), (generated_id, linked)] {
        let report = open(pack, build).eval(&[CombinedDps]);
        assert_unsupported(&report, "duplicate_instance_id", id);
        assert_close(report.metrics[&CombinedDps], 397.647_058_8, 1e-4);
    }

    let session = open(pack, skill(BOLT, &[&mastery.id]));
    chaos.packet.instance_id = SourceInstanceId(generated_id.into());
    let report = rank_one(&session, &chaos, CombinedDps);
    assert!(report.baseline_complete);
    assert_rejected(&report, 1);
}

fn check_spell_levels(pack: &Arc<GamePack>) {
    let bolt = open(pack, skill(BOLT, &[]));
    let level = |id: &str, stat: &str| SupportSpec {
        id: id.into(),
        packet: packet(format!("lv:{id}"), SourceDomain::Passive, &[(stat, 1.0)]),
    };
    let unregistered = [
        level("area_spell", "area_spell_skill_gem_level_+"),
        level("zzz_spell", "zzz_spell_skill_gem_level_+"),
        level("corrupted_spell", "corrupted_spell_skill_gem_level_+"),
    ];
    let report = rank_supports(&bolt, &unregistered, CombinedDps, 5);
    assert!(report.baseline_complete);
    assert_rejected(&report, 3);

    let lightning = level("lit_spell", "lightning_spell_skill_gem_level_+");
    let report = rank_one(&bolt, &lightning, CombinedDps);
    assert_close(only_ranked(&report).after, 397.647_058_8, 1e-4);
}

#[track_caller]
fn assert_ignored_override(report: &EvalReport, reason: &str, input: impl Debug) {
    assert_unsupported(report, reason, &input);
    for (metric, expected) in [(MaxLife, 1000.0), (MaxMana, 300.0)] {
        let actual = report.metrics[&metric];
        assert!(
            (actual - expected).abs() < 1e-6,
            "{input:?}: expected {metric:?} to stay at {expected}, got {actual}"
        );
    }
}

fn check_passive_overrides(pack: &Arc<GamePack>) {
    let eval = |build| open(pack, build).eval(&[MaxLife, MaxMana]);
    let attributes = |choices: &[&str]| {
        eval(BuildSpec {
            allocated_passives: vec![168],
            passive_attribute_choices: choices.iter().map(|&attr| (168, attr.into())).collect(),
            ..Default::default()
        })
    };
    let single = attributes(&["str"]);
    assert!(single.complete);
    assert_close(single.metrics[&MaxLife], 1010.0, 1e-6);

    let repeated = ["str", "str"];
    let duplicate = attributes(&repeated);
    assert_unsupported(&duplicate, "duplicate_attribute_override", repeated);
    assert_close(duplicate.metrics[&MaxLife], 1000.0, 1e-6);
    for pair in [["str", "int"], ["int", "str"]] {
        assert_ignored_override(&attributes(&pair), "conflicting_attribute_override", pair);
    }

    let missing = open(
        pack,
        BuildSpec {
            passive_variant_overrides: vec![(9_999_999, 7218)],
            ..Default::default()
        },
    );
    let report = rank_passives(&missing, &[9_999_999, 7218], MaxLife, 10);
    assert!(!report.baseline_complete);
    assert_rejected(&report, 2);

    // A conflict wins over a duplicate in either order, even with an unknown variant.
    let conflict = "conflicting_variant_override";
    let cases: &[(&[u32], &str)] = &[
        (&[7218, 6287], conflict),
        (&[6287, 7218], conflict),
        (&[9_999_999, 7218], conflict),
        (&[7218, 9_999_999], conflict),
        (&[7218, 7218], "duplicate_variant_override"),
        (&[7218, 7218, 6287], conflict),
        (&[7218, 6287, 7218], conflict),
    ];
    for &(variants, reason) in cases {
        let report = eval(BuildSpec {
            allocated_passives: vec![168],
            passive_variant_overrides: variants.iter().map(|&id| (168, id)).collect(),
            ..Default::default()
        });
        assert_ignored_override(&report, reason, variants);
    }

    for anoints in [[7218, 6287], [6287, 7218]] {
        let report = eval(BuildSpec {
            allocated_passives: vec![344],
            socketed_jewel_anoints: anoints.map(|id| (344, vec![id])).into(),
            ..Default::default()
        });
        assert_ignored_override(&report, "duplicate_jewel_socket", anoints);
    }
}

#[track_caller]
fn assert_invalid_reference(session: Session, reason: &str) {
    assert_unsupported(&session.eval(&[MaxLife]), reason, session.build());
    let report = rank_passives(&session, &[7218], MaxLife, 5);
    assert!(!report.baseline_complete, "{reason}");
    assert!(report.ranked.is_empty(), "{reason}: {report:?}");
}

fn check_invalid_references(pack: &Arc<GamePack>) {
    let anoint = |socket, passive| BuildSpec {
        socketed_jewel_anoints: vec![(socket, vec![passive])],
        ..Default::default()
    };
    let support_level = |id: &str, level| BuildSpec {
        linked_support_levels: vec![(id.into(), level)],
        ..Default::default()
    };
    let buff_quality = |id: &str, quality| BuildSpec {
        active_buff_qualities: vec![(id.into(), quality)],
        ..Default::default()
    };

    let unallocated = open(
        pack,
        BuildSpec {
            passive_attribute_choices: vec![(9_999_999, "str".into())],
            ..Default::default()
        },
    );
    assert!(!unallocated.eval(&[MaxLife]).complete);
    let bad_socket = open(pack, anoint(7218, 168));
    assert_unsupported(&bad_socket.eval(&[MaxLife]), "non_jewel_socket_node", 7218);

    let packless = Session::open(BuildSpec {
        passive_attribute_choices: vec![(168, "str".into())],
        ..Default::default()
    })
    .unwrap();
    assert_unsupported(&packless.eval(&[MaxLife]), "missing_game_pack", 168);
    for build in [
        anoint(344, 7218),
        BuildSpec {
            passive_variant_overrides: vec![(168, 7218)],
            ..Default::default()
        },
        support_level("SupportAddedChaosDamagePlayer", 20),
        buff_quality("TransiencePlayer", 20),
    ] {
        assert_invalid_reference(Session::open(build).unwrap(), "missing_game_pack");
    }

    for (build, reason) in [
        (support_level("Bogus", 65535), "unknown_linked_support"),
        (buff_quality("Bogus", 65535), "unknown_active_buff"),
        (anoint(344, 9_999_999), "unknown_passive_graph_id"),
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
        assert_invalid_reference(open(pack, build), reason);
    }
}

fn check_equipment(pack: &Arc<GamePack>) {
    // Holding a shield grants 6689, but Mighty Tower (10500) requires a shield skill.
    let shield = (
        SlotKind::WeaponOff,
        "Metadata/Items/Armours/Shields/FourShieldStr1".into(),
    );
    let mace = (
        SlotKind::WeaponMain,
        "Metadata/Items/Weapons/OneHandWeapons/OneHandMaces/FourOneHandMace1".into(),
    );
    let melee = open(
        pack,
        BuildSpec {
            equipped_bases: vec![mace, shield.clone()],
            skip_base_implicits: true,
            ..skill("Melee1HMacePlayer", &[])
        },
    );
    let report = rank_passives(&melee, &[10500, 6689], CombinedDps, 5);
    assert!(report.baseline_complete && report.incomplete.is_empty());
    assert_eq!(report.ranked.len(), 2);
    assert_eq!(report.ranked[0].id, "6689");
    assert_close(report.ranked[0].pct_change, 10.0, 1e-4);
    assert_eq!(report.ranked[1].id, "10500");
    assert_close(report.ranked[1].delta, 0.0, 1e-9);

    let mut wall = BuildSpec {
        equipped_bases: vec![shield],
        skip_base_implicits: true,
        ..skill("ShieldWallPlayer", &[])
    };
    let before = open(pack, wall.clone()).eval(&[CombinedDps]);
    wall.allocated_passives.push(10500);
    let after = open(pack, wall).eval(&[CombinedDps]);
    assert!(after.metrics[&CombinedDps] > before.metrics[&CombinedDps] * 1.35);

    // EquipBase must replace the exact sub-slot regardless of equipment order.
    let body15 = "Metadata/Items/Armours/BodyArmours/FourBodyStr15";
    let body10 = "Metadata/Items/Armours/BodyArmours/FourBodyStr10";
    let helm2 = "Metadata/Items/Armours/Helmets/FourHelmetStr2";
    let helm11 = "Metadata/Items/Armours/Helmets/FourHelmetStr11";
    let replacements = [body10.into(), helm11.into()];
    for order in [[body15, helm2], [helm2, body15]] {
        let session = open(
            pack,
            BuildSpec {
                equipped_bases: order.map(|id| (SlotKind::Armour, id.into())).into(),
                skip_base_implicits: true,
                ..Default::default()
            },
        );
        let report = rank_base_items(&session, SlotKind::Armour, &replacements, Armour, 5);
        assert!(
            report.baseline_complete && report.incomplete.is_empty(),
            "{order:?}"
        );
        assert_close(report.baseline, 650.0, 1e-6);
        assert_after(&report.ranked[0], helm11, 876.0, 1e-6);
        assert_after(&report.ranked[1], body10, 470.0, 1e-6);
    }

    let rings = open(
        pack,
        BuildSpec {
            equipped_bases: vec![
                (SlotKind::Jewellery, "Metadata/Items/Rings/Ring1".into()),
                (SlotKind::Jewellery, "Metadata/Items/Rings/Ring2".into()),
            ],
            skip_base_implicits: true,
            ..Default::default()
        },
    );
    let ambiguous = rank_base_items(
        &rings,
        SlotKind::Jewellery,
        &["Metadata/Items/Rings/Ring3".into()],
        MaxLife,
        5,
    );
    assert_rejected(&ambiguous, 1);
}

fn check_lightning_passives(pack: &Arc<GamePack>) {
    // Elemental and lightning skill speed must leave per-element damage isolated.
    // Oracle-gated node 3544 (`Druid1` + 5571) is excluded until unlocked.
    let bolt = open(pack, skill(BOLT, &[]));
    let speed = rank_passives(&bolt, &[3544, 8821, 13738], CombinedDps, 5);
    assert!(speed.baseline_complete && speed.incomplete.is_empty());
    assert_eq!(speed.ranked.len(), 2);
    assert_after(&speed.ranked[0], "13738", 422.94, 1e-4);
    assert_after(&speed.ranked[1], "8821", 392.0, 1e-4);

    let oracle = open(
        pack,
        BuildSpec {
            allocated_passives: vec![5571],
            ..skill(BOLT, &[])
        },
    );
    let unlocked = rank_passives(&oracle, &[3544], CombinedDps, 5);
    assert_eq!(unlocked.ranked.len(), 1);
    assert_after(&unlocked.ranked[0], "3544", 402.5, 1e-4);
    let both = open(
        pack,
        BuildSpec {
            allocated_passives: vec![5088, 13576],
            ..skill(BOLT, &[])
        },
    )
    .eval(&[CombinedDps]);
    assert!(both.complete);
    assert_close(both.metrics[&CombinedDps], 371.0, 1e-4);

    // Electrocute buildup (5564) cannot stand in for shock effect (1953).
    let mut build = skill(BOLT, &[]);
    build.scenario.enemy_ailment_threshold = Some(1000.0);
    let shock = rank_passives(&open(pack, build.clone()), &[5564, 1953], ShockEffect, 5);
    assert!(shock.baseline_complete);
    assert_close(shock.baseline, 0.20, 1e-6);
    assert_eq!(shock.ranked.len(), 2);
    assert_after(&shock.ranked[0], "1953", 0.23, 1e-6);
    assert!(shock.incomplete.is_empty());
    assert_after(&shock.ranked[1], "5564", 0.20, 1e-6);
    build.allocated_passives.push(5564);
    build.scenario.enemy_hit_damage = Some([100., 0., 0., 0., 0.]);
    let inspect = pobr_planner::inspect_build(&open(pack, build), None, None);
    assert!(inspect.complete, "{:?}", inspect.coverage_gate);
    assert_eq!(inspect.coverage.inactive_count, 1);
    assert_eq!(inspect.coverage.unsupported_count, 0);
}

#[test]
fn pack_minion_support_removal_and_active_buff_fallback() {
    let pack = load_pack();

    // Single-support WolfPackPlayer: `what_if(RemoveLinkedSupport)` and `ablate` must drop
    // MinionMaxLife & MinionDps to the exact unlinked values while preserving sibling packs.
    let unlinked = open(pack, wolf_pack_build(&[])).eval(&[MinionMaxLife, MinionDps]);
    assert!(unlinked.complete);
    let single = open(pack, wolf_pack_build(&["SupportMinionMasteryPlayer"]));
    let wi = what_if(
        &single,
        &[BuildPatch::RemoveLinkedSupport {
            id: "SupportMinionMasteryPlayer".into(),
        }],
        &[MinionMaxLife, MinionDps],
    );
    assert!(wi.complete);
    assert_close(wi.deltas[0].after, unlinked.metrics[&MinionMaxLife], 1e-6);
    assert_close(wi.deltas[1].after, unlinked.metrics[&MinionDps], 1e-6);
    assert!(wi.deltas[0].delta < -100.0);
    assert!(wi.deltas[1].delta < -10.0);

    for metric in [MinionMaxLife, MinionDps] {
        let rows = ablate(&single, metric);
        let row = rows
            .iter()
            .find(|r| r.kind == "linked_support" && r.id == "SupportMinionMasteryPlayer")
            .expect("ablate must include SupportMinionMasteryPlayer");
        assert!(row.complete);
        assert_close(row.without, unlinked.metrics[&metric], 1e-6);
        assert!(row.impact > 10.0);
    }

    // Multi-support WolfPackPlayer: removing Minion Mastery leaves Added Fire active and matches
    // an Added-Fire-only baseline, and removing both matches the unlinked baseline.
    let fire_only = open(pack, wolf_pack_build(&["SupportAddedFireDamagePlayer"]))
        .eval(&[MinionMaxLife, MinionDps]);
    assert!(fire_only.complete);
    let multi = open(
        pack,
        wolf_pack_build(&["SupportMinionMasteryPlayer", "SupportAddedFireDamagePlayer"]),
    );
    let wi_one = what_if(
        &multi,
        &[BuildPatch::RemoveLinkedSupport {
            id: "SupportMinionMasteryPlayer".into(),
        }],
        &[MinionMaxLife, MinionDps],
    );
    assert!(wi_one.complete);
    assert_close(
        wi_one.deltas[0].after,
        fire_only.metrics[&MinionMaxLife],
        1e-6,
    );
    assert_close(wi_one.deltas[1].after, fire_only.metrics[&MinionDps], 1e-6);
    let wi_both = what_if(
        &multi,
        &[
            BuildPatch::RemoveLinkedSupport {
                id: "SupportMinionMasteryPlayer".into(),
            },
            BuildPatch::RemoveLinkedSupport {
                id: "SupportAddedFireDamagePlayer".into(),
            },
        ],
        &[MinionMaxLife, MinionDps],
    );
    assert!(wi_both.complete);
    assert_close(
        wi_both.deltas[0].after,
        unlinked.metrics[&MinionMaxLife],
        1e-6,
    );
    assert_close(wi_both.deltas[1].after, unlinked.metrics[&MinionDps], 1e-6);

    // Fallback links provided only via `active_buff_supports` must survive no-op
    // `what_if(RemoveLinkedSupport)` and preserve the remaining support when removing one.
    let wolf_fallback = BuildSpec {
        linked_supports: vec![],
        ..wolf_pack_build(&["SupportMinionMasteryPlayer", "SupportAddedFireDamagePlayer"])
    };
    let sess_fallback = open(pack, wolf_fallback);
    let base_fallback = sess_fallback.eval(&[MinionMaxLife, MinionDps]);
    assert!(base_fallback.complete);
    let wi_noop = what_if(
        &sess_fallback,
        &[BuildPatch::RemoveLinkedSupport {
            id: "SupportHexBloomPlayer".into(),
        }],
        &[MinionMaxLife, MinionDps],
    );
    assert!(wi_noop.complete);
    assert_close(
        wi_noop.deltas[0].after,
        base_fallback.metrics[&MinionMaxLife],
        1e-6,
    );
    assert_close(
        wi_noop.deltas[1].after,
        base_fallback.metrics[&MinionDps],
        1e-6,
    );
    let wi_rm_one = what_if(
        &sess_fallback,
        &[BuildPatch::RemoveLinkedSupport {
            id: "SupportMinionMasteryPlayer".into(),
        }],
        &[MinionMaxLife, MinionDps],
    );
    assert!(wi_rm_one.complete);
    assert_close(
        wi_rm_one.deltas[0].after,
        fire_only.metrics[&MinionMaxLife],
        1e-6,
    );
    assert_close(
        wi_rm_one.deltas[1].after,
        fire_only.metrics[&MinionDps],
        1e-6,
    );
}

#[test]
fn multi_active_group_rpn_support_routing_and_stale_hints() {
    let pack = load_pack();
    let arc_threshold = |links: &[&str]| {
        let mut b = skill("ArcPlayer", links);
        b.scenario.apply_crit_average = false;
        b.scenario.vars.insert(
            pobr_core::ScenarioVar::SecondsSinceSupportedManaThreshold,
            9.0,
        );
        b
    };

    // Web-reselected multi-active build carrying `linked_group_actives`: Session::init clears the
    // hint after normalizing, while retaining `GroupLinkContext` so incremental `LinkSupport` /
    // `RemoveLinkedSupport` / `rank_supports` / `what_if` recompute `GroupRpn` and fail closed.
    let mut arc_spark =
        arc_threshold(&["SupportArcaneSurgePlayer", "ProlongedDurationSupportPlayer"]);
    arc_spark.linked_group_actives = vec!["ArcPlayer".into(), "SparkPlayer".into()];
    let sess = open(pack, arc_spark);
    assert!(sess.build().linked_group_actives.is_empty());
    assert!(sess.build().linked_group_supports.is_empty());
    let full_dps = sess.eval(&[CombinedDps]);
    assert!(full_dps.complete);
    let rep = rank_supports(
        &sess,
        &[pobr_planner::SupportCandidate::Gem {
            gem: "SupportAncestralAidPlayer".into(),
            buffs: vec![],
        }],
        CombinedDps,
        5,
    );
    assert!(rep.baseline_complete);
    assert_rejected(&rep, 1);
    assert_eq!(rep.incomplete[0].added_unsupported_count, 1);

    // Reverse: removing Arcane Surge from `Arc + Spark + ArcaneSurge + ProlongedDuration` routes
    // ProlongedDuration back to sibling SparkPlayer with zero spurious `inapplicable_support`.
    let bare_dps = open(pack, arc_threshold(&[])).eval(&[CombinedDps]);
    assert!(bare_dps.complete);
    assert!(full_dps.metrics[&CombinedDps] > bare_dps.metrics[&CombinedDps] + 20.0);

    let rm_surge_wi = what_if(
        &sess,
        &[BuildPatch::RemoveLinkedSupport {
            id: "SupportArcaneSurgePlayer".into(),
        }],
        &[CombinedDps],
    );
    assert!(rm_surge_wi.complete, "{rm_surge_wi:?}");
    assert_close(
        rm_surge_wi.deltas[0].after,
        bare_dps.metrics[&CombinedDps],
        1e-6,
    );
    let abl_rows = ablate(&sess, CombinedDps);
    let surge_row = abl_rows
        .iter()
        .find(|r| r.kind == "linked_support" && r.id == "SupportArcaneSurgePlayer")
        .expect("ablate must include SupportArcaneSurgePlayer");
    assert!(surge_row.complete);
    assert_close(surge_row.without, bare_dps.metrics[&CombinedDps], 1e-6);

    // Forward: `Arc + Spark + ProlongedDuration` (XML-imported form with `linked_group_supports`,
    // plus Web-selected form with unfiltered `linked_supports`): adding `SupportArcaneSurgePlayer`
    // via `rank_supports`, `what_if`, and `eval_batch` unlocks ProlongedDuration and matches full DPS.
    let mut xml_arc_prolonged = arc_threshold(&[]);
    xml_arc_prolonged.linked_group_actives = vec!["ArcPlayer".into(), "SparkPlayer".into()];
    xml_arc_prolonged.linked_group_supports = vec![("ProlongedDurationSupportPlayer".into(), 1)];
    let mut web_arc_prolonged = arc_threshold(&["ProlongedDurationSupportPlayer"]);
    web_arc_prolonged.linked_group_actives = vec!["ArcPlayer".into(), "SparkPlayer".into()];
    for candidate_build in [xml_arc_prolonged, web_arc_prolonged] {
        let s = open(pack, candidate_build);
        assert!(s.build().linked_supports.is_empty());
        assert!(s.build().linked_group_actives.is_empty());
        assert!(s.build().linked_group_supports.is_empty());
        let plan = rank_supports(
            &s,
            &[
                pobr_planner::SupportCandidate::Gem {
                    gem: "SupportArcaneSurgePlayer".into(),
                    buffs: vec![],
                },
                pobr_planner::SupportCandidate::Gem {
                    gem: "SupportAncestralAidPlayer".into(),
                    buffs: vec![],
                },
            ],
            CombinedDps,
            5,
        );
        assert!(plan.baseline_complete);
        assert_close(plan.baseline, bare_dps.metrics[&CombinedDps], 1e-6);
        assert_after(
            only_ranked(&plan),
            "SupportArcaneSurgePlayer",
            full_dps.metrics[&CombinedDps],
            1e-6,
        );
        assert_eq!(plan.incomplete.len(), 1);
        assert_eq!(plan.incomplete[0].id, "SupportAncestralAidPlayer");
        assert_eq!(plan.incomplete[0].added_unsupported_count, 1);

        let link_surge = BuildPatch::LinkSupport {
            id: "SupportArcaneSurgePlayer".into(),
            buffs: vec![],
        };
        let wi = what_if(&s, std::slice::from_ref(&link_surge), &[CombinedDps]);
        assert!(wi.complete, "{wi:?}");
        assert_close(wi.deltas[0].after, full_dps.metrics[&CombinedDps], 1e-6);
        let batch = s.eval_batch(&[vec![link_surge]], &[CombinedDps]).unwrap();
        assert_eq!(batch.complete, [true]);
        assert_close(batch.metric(0, 0), full_dps.metrics[&CombinedDps], 1e-6);
    }

    // Sibling-only candidate `SupportHexBloomPlayer` on `Arc + ElementalWeakness` stays fail-closed.
    let mut arc_ew = skill("ArcPlayer", &[]);
    arc_ew.linked_group_actives = vec!["ArcPlayer".into(), "ElementalWeaknessPlayer".into()];
    arc_ew.linked_group_supports = vec![("SupportHexBloomPlayer".into(), 1)];
    let sess_ew = open(pack, arc_ew);
    let rep_ew = rank_supports(
        &sess_ew,
        &[pobr_planner::SupportCandidate::Gem {
            gem: "SupportHexBloomPlayer".into(),
            buffs: vec![],
        }],
        CombinedDps,
        5,
    );
    assert!(rep_ew.baseline_complete);
    assert_rejected(&rep_ew, 1);
    assert_eq!(rep_ew.incomplete[0].added_unsupported_count, 1);

    // Stale `linked_group_supports` missing `SupportArcaneSurgePlayer` must not alter
    // baseline on unrelated `RemoveLinkedSupport` in `eval_batch` / `what_if`.
    let mut stale_arc =
        arc_threshold(&["SupportArcaneSurgePlayer", "ProlongedDurationSupportPlayer"]);
    stale_arc.socketed_supports = vec![
        "SupportArcaneSurgePlayer".into(),
        "ProlongedDurationSupportPlayer".into(),
    ];
    stale_arc.linked_group_actives = vec!["ArcPlayer".into(), "SparkPlayer".into()];
    stale_arc.linked_group_supports = vec![("ProlongedDurationSupportPlayer".into(), 1)];
    let sess_stale = open(pack, stale_arc);
    let wi_stale = what_if(
        &sess_stale,
        &[BuildPatch::RemoveLinkedSupport {
            id: "SupportHexBloomPlayer".into(),
        }],
        &[CombinedDps],
    );
    assert!(wi_stale.complete);
    assert_close(
        wi_stale.deltas[0].before,
        full_dps.metrics[&CombinedDps],
        1e-6,
    );
    assert_close(
        wi_stale.deltas[0].after,
        full_dps.metrics[&CombinedDps],
        1e-6,
    );
}

#[test]
fn ranking_separates_spirit_shortfalls_from_calculation_coverage() {
    use pobr_core::SpiritStatus::{OverBudget, WithinBudget};
    let pack = load_pack();
    let xml = r#"<PathOfBuilding2><Build level="80" className="Witch" mainSocketGroup="1"/>
        <Skills><Skill><Gem skillId="GhostDancePlayer" level="20"/></Skill></Skills></PathOfBuilding2>"#;
    let code = pobr_core::build_export::encode_pob_xml(xml).unwrap();
    let mut build = pobr_core::import_build_code(&code, Some(pack), None)
        .unwrap()
        .build;
    build.packets.push(packet(
        "pool",
        SourceDomain::Passive,
        &[("base_spirit", 30.)],
    ));
    let session = open(pack, build);
    let link = BuildPatch::LinkSupport {
        id: "SupportClarityPlayer".into(),
        buffs: vec!["GhostDancePlayer".into()],
    };
    let plan = pobr_planner::rank_candidates(
        &session,
        &[("original".into(), vec![]), ("costly".into(), vec![link])],
        MaxLife,
        2,
    );
    assert_eq!(plan.baseline_spirit_status, Some(WithinBudget));
    assert_eq!(only_ranked(&plan).id, "original");
    assert_eq!(plan.incomplete.len(), 1);
    assert_eq!(plan.incomplete[0].spirit_status, Some(OverBudget));
    assert_eq!(plan.incomplete[0].unsupported_count, 0);

    let mut short = session.build().clone();
    short.packets.last_mut().unwrap().slots[0].value = 20.;
    let repair = BuildPatch::AddPacket {
        packet: packet("extra", SourceDomain::Passive, &[("base_spirit", 10.)]),
    };
    let repaired = pobr_planner::rank_candidates(
        &open(pack, short),
        &[("repair".into(), vec![repair])],
        MaxLife,
        1,
    );
    assert!(repaired.baseline_complete);
    assert_eq!(repaired.baseline_spirit_status, Some(OverBudget));
    assert_eq!(only_ranked(&repaired).spirit_status, Some(WithinBudget));
}

#[test]
fn projected_buff_main_skill_support_ranking() {
    let pack = load_pack();
    let buff_cand = |gem: &str, buff: &str| pobr_planner::SupportCandidate::Gem {
        gem: gem.into(),
        buffs: vec![buff.into()],
    };

    // 1. Single-active `WindDancerPlayer`.
    let mut wind = BuildSpec {
        base_life: 1000.0,
        skill_level: Some(("WindDancerPlayer".into(), 20)),
        active_buffs: vec![("WindDancerPlayer".into(), 20)],
        ..Default::default()
    };
    wind.class_name.clear();
    let wind_plan = rank_supports(
        &open(pack, wind),
        &[
            buff_cand("SupportVitalityPlayerTwo", "WindDancerPlayer"),
            buff_cand("SupportAncestralAidPlayer", "WindDancerPlayer"),
            buff_cand("SupportHexBloomPlayer", "WindDancerPlayer"),
        ],
        LifeRegen,
        5,
    );
    assert!(wind_plan.baseline_complete);
    assert_close(wind_plan.baseline, 0.0, 1e-6);
    assert_after(
        only_ranked(&wind_plan),
        "SupportVitalityPlayerTwo",
        20.0,
        1e-6,
    );
    assert_eq!(wind_plan.incomplete.len(), 2);
    assert!(
        wind_plan
            .incomplete
            .iter()
            .all(|r| r.added_unsupported_count >= 1)
    );

    // 2. Multi-active `WerewolfPackPlayer + ElementalWeaknessPlayer + SupportHexBloomPlayer`.
    const WEREWOLF: &str = "Metadata/Monsters/Werewolves/WerewolfCompanionPlayerSummoned";
    let ww_multi = BuildSpec {
        skill_level: Some(("WerewolfPackPlayer".into(), 20)),
        active_minion: Some((WEREWOLF.into(), 20, 1)),
        linked_group_actives: vec![
            "WerewolfPackPlayer".into(),
            "ElementalWeaknessPlayer".into(),
        ],
        linked_group_supports: vec![("SupportHexBloomPlayer".into(), 1)],
        socketed_supports: vec!["SupportHexBloomPlayer".into()],
        active_buffs: vec![
            ("WerewolfPackPlayer".into(), 20),
            ("ElementalWeaknessPlayer".into(), 20),
        ],
        active_buff_supports: vec![(
            "ElementalWeaknessPlayer".into(),
            "SupportHexBloomPlayer".into(),
        )],
        ..Default::default()
    };
    let ww_plan = rank_supports(
        &open(pack, ww_multi),
        &[
            buff_cand("SupportMinionMasteryPlayer", "WerewolfPackPlayer"),
            buff_cand("SupportAncestralAidPlayer", "WerewolfPackPlayer"),
            buff_cand("SupportHexBloomPlayer", "WerewolfPackPlayer"),
        ],
        MinionMaxLife,
        5,
    );
    assert!(ww_plan.baseline_complete);
    let ww_ranked = only_ranked(&ww_plan);
    assert_eq!(ww_ranked.id, "SupportMinionMasteryPlayer");
    assert!(ww_ranked.delta > 100.0);
    assert_eq!(ww_plan.incomplete.len(), 2);
    assert!(
        ww_plan
            .incomplete
            .iter()
            .all(|r| r.added_unsupported_count == 1)
    );

    // 3. Already-1-support `WolfPackPlayer`.
    let mut wolf_one = wolf_pack_build(&["SupportAddedFireDamagePlayer"]);
    wolf_one.socketed_supports = vec!["SupportAddedFireDamagePlayer".into()];
    let wolf_plan = rank_supports(
        &open(pack, wolf_one),
        &[
            buff_cand("SupportMinionMasteryPlayer", "WolfPackPlayer"),
            buff_cand("SupportAncestralAidPlayer", "WolfPackPlayer"),
            buff_cand("SupportHexBloomPlayer", "WolfPackPlayer"),
        ],
        MinionMaxLife,
        5,
    );
    assert!(wolf_plan.baseline_complete);
    let wolf_ranked = only_ranked(&wolf_plan);
    assert_eq!(wolf_ranked.id, "SupportMinionMasteryPlayer");
    assert!(wolf_ranked.delta > 100.0);
    assert_eq!(wolf_plan.incomplete.len(), 2);
    assert!(
        wolf_plan
            .incomplete
            .iter()
            .all(|r| r.added_unsupported_count == 1)
    );
}

#[test]
fn multi_active_sibling_buff_support_removal() {
    let pack = load_pack();

    // `what_if(RemoveLinkedSupport)` on multi-active sibling buff groups updates sibling
    // `active_buff_supports` in lockstep with `socketed_supports`.
    let mut arc_wind = BuildSpec {
        base_life: 1000.0,
        skill_level: Some(("ArcPlayer".into(), 20)),
        linked_group_actives: vec!["ArcPlayer".into(), "WindDancerPlayer".into()],
        linked_group_supports: vec![("SupportVitalityPlayerTwo".into(), 1)],
        socketed_supports: vec!["SupportVitalityPlayerTwo".into()],
        active_buffs: vec![("WindDancerPlayer".into(), 20)],
        active_buff_supports: vec![("WindDancerPlayer".into(), "SupportVitalityPlayerTwo".into())],
        ..Default::default()
    };
    arc_wind.class_name.clear();
    let wi_wind = what_if(
        &open(pack, arc_wind),
        &[BuildPatch::RemoveLinkedSupport {
            id: "SupportVitalityPlayerTwo".into(),
        }],
        &[LifeRegen],
    );
    assert!(wi_wind.complete);
    assert_close(wi_wind.deltas[0].before, 20.0, 1e-6);
    assert_close(wi_wind.deltas[0].after, 0.0, 1e-6);

    let mut blasp_enf = BuildSpec {
        base_life: 1000.0,
        skill_level: Some(("BlasphemyPlayer".into(), 20)),
        linked_group_actives: vec!["BlasphemyPlayer".into(), "EnfeeblePlayer".into()],
        linked_group_supports: vec![("SupportVitalityPlayerTwo".into(), 1)],
        socketed_supports: vec!["SupportVitalityPlayerTwo".into()],
        meta_links: [("EnfeeblePlayer".into(), ("BlasphemyPlayer".into(), 20))].into(),
        active_buffs: vec![("EnfeeblePlayer".into(), 20)],
        active_buff_supports: vec![("EnfeeblePlayer".into(), "SupportVitalityPlayerTwo".into())],
        ..Default::default()
    };
    blasp_enf.class_name.clear();
    blasp_enf.scenario.enemy_level = Some(82);
    blasp_enf.scenario.enemy_hit_damage = Some([1000.0, 0.0, 0.0, 0.0, 0.0]);
    let wi_blasp = what_if(
        &open(pack, blasp_enf),
        &[BuildPatch::RemoveLinkedSupport {
            id: "SupportVitalityPlayerTwo".into(),
        }],
        &[LifeRegen],
    );
    assert!(wi_blasp.complete);
    assert_close(wi_blasp.deltas[0].before, 20.0, 1e-6);
    assert_close(wi_blasp.deltas[0].after, 0.0, 1e-6);

    let unlinked = open(pack, wolf_pack_build(&[])).eval(&[MinionMaxLife]);
    assert!(unlinked.complete);
    let arc_wolf = BuildSpec {
        skill_level: Some(("ArcPlayer".into(), 20)),
        linked_group_actives: vec!["ArcPlayer".into(), "WolfPackPlayer".into()],
        linked_group_supports: vec![("SupportMinionMasteryPlayer".into(), 1)],
        socketed_supports: vec!["SupportMinionMasteryPlayer".into()],
        active_buffs: vec![("WolfPackPlayer".into(), 20)],
        active_buff_supports: vec![("WolfPackPlayer".into(), "SupportMinionMasteryPlayer".into())],
        ..Default::default()
    };
    let sess_arc_wolf = open(pack, arc_wolf);
    let r_wolf_before = sess_arc_wolf.eval(&[CombinedDps]);
    let r_wolf_after = sess_arc_wolf.eval_patched(
        &[BuildPatch::RemoveLinkedSupport {
            id: "SupportMinionMasteryPlayer".into(),
        }],
        &[CombinedDps],
    );
    assert!(r_wolf_before.complete && r_wolf_after.complete);
    assert_close(
        r_wolf_after.buff_stats["WolfPackPlayer"]["minion_max_life"],
        unlinked.metrics[&MinionMaxLife],
        1e-6,
    );
    assert!(
        r_wolf_before.buff_stats["WolfPackPlayer"]["minion_max_life"]
            > unlinked.metrics[&MinionMaxLife] + 200.0
    );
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
