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
            "melee_phys",
            &[("support_melee_physical_damage_+%_final", 40.0)],
        ),
    ];

    let rep = rank_supports(&sess, &candidates, MetricId::CombinedDps, 5);
    assert!(rep.baseline_complete);
    // Incomplete candidate MUST NEVER appear in `ranked` even though its partial DPS is higher!
    let ids: Vec<&str> = rep.ranked.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, vec!["melee_phys", "brutality", "faster_attacks"]);
    assert_eq!(rep.incomplete.len(), 1);
    assert_eq!(rep.incomplete[0].id, "broken_huge_more");
    assert!(!rep.incomplete[0].complete);
    assert_eq!(rep.incomplete[0].unsupported_count, 1);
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
