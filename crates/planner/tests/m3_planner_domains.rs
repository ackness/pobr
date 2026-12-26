use std::sync::Arc;

use pobr_core::{
    BaseItemRecord, BuildPatch, BuildSpec, GamePack, MetricId, PackMeta, PassiveNodeRecord,
    Session, SlotKind, WeaponProps,
};
use pobr_planner::{rank_base_items, rank_passives, what_if};

fn sample_pack() -> Arc<GamePack> {
    let passives = vec![
        PassiveNodeRecord {
            graph_id: 101,
            id: "node_101".into(),
            name: "Small Phys".into(),
            is_notable: false,
            is_keystone: false,
            is_jewel_socket: false,
            ascendancy: None,
            connections: Vec::new(),
            stats: vec![("attack_damage_+%".into(), 10)],
            pos: None,
        },
        PassiveNodeRecord {
            graph_id: 102,
            id: "node_102".into(),
            name: "Big Phys".into(),
            is_notable: true,
            is_keystone: false,
            is_jewel_socket: false,
            ascendancy: None,
            connections: Vec::new(),
            stats: vec![("attack_damage_+%".into(), 30)],
            pos: None,
        },
        PassiveNodeRecord {
            graph_id: 999,
            id: "node_999".into(),
            name: "Unbound Node".into(),
            is_notable: false,
            is_keystone: false,
            is_jewel_socket: false,
            ascendancy: None,
            connections: Vec::new(),
            stats: vec![("totally_unknown_stat_xyz".into(), 50)],
            pos: None,
        },
    ];

    let base_items = vec![
        BaseItemRecord {
            id: "base_sword_t1".into(),
            name: "Iron Sword".into(),
            item_class: 1,
            drop_level: 1,
            implicit_mods: Vec::new(),
            weapon: Some(WeaponProps {
                weapon_class: 1,
                damage_min: 10,
                damage_max: 20,
                speed_ms: 1000,
                crit_chance: 500,
                range_max: 11,
                reload_time_ms: 0,
            }),
            armour: None,
            req_str: 0,
        },
        BaseItemRecord {
            id: "base_sword_t2".into(),
            name: "Steel Sword".into(),
            item_class: 1,
            drop_level: 10,
            implicit_mods: Vec::new(),
            weapon: Some(WeaponProps {
                weapon_class: 1,
                damage_min: 30,
                damage_max: 50,
                speed_ms: 1000,
                crit_chance: 500,
                range_max: 11,
                reload_time_ms: 0,
            }),
            armour: None,
            req_str: 0,
        },
    ];

    Arc::new(GamePack {
        meta: PackMeta {
            schema_version: 3,
            game_patch: "test".into(),
            realm: "global".into(),
            facts_sha256: "0".repeat(64),
        },
        stats: Vec::new(),
        mods: Vec::new(),
        csd: Vec::new(),
        skill_sets: Vec::new(),
        skill_levels: Vec::new(),
        passives,
        base_items,
        monster_levels: Vec::new(),
        monster_varieties: Vec::new(),
        minion_level_scaling: Vec::new(),
        named_grants: Vec::new(),
        jewel_slots: Vec::new(),
        gem_effects: Vec::new(),
    })
}

fn base_build() -> BuildSpec {
    let mut b = BuildSpec::default();
    b.equipped_bases
        .push((SlotKind::WeaponMain, "base_sword_t1".into()));
    b
}

#[test]
fn native_candidates_use_the_same_links_as_an_imported_build() {
    use pobr_planner::{SupportCandidate, rank_supports};
    let s = Session::open_with_pack(base_build(), sample_pack()).unwrap();
    let candidates = [
        SupportCandidate::Gem {
            gem: "missing".into(),
            buffs: vec![],
        },
        SupportCandidate::Gem {
            gem: "missing".into(),
            buffs: vec!["Aura".into()],
        },
    ];
    let report = rank_supports(&s, &candidates, MetricId::CombinedDps, 2);
    assert!(report.ranked.is_empty());
    assert_eq!(report.incomplete.len(), 2);
    assert!(
        report
            .incomplete
            .iter()
            .all(|r| r.added_unsupported_count == 1)
    );
    assert_eq!(s.build(), &base_build());
}

#[test]
fn replacing_a_gap_does_not_make_a_candidate_clean() {
    let mut build = base_build();
    build.allocated_passives.push(999);
    let s = Session::open_with_pack(build, sample_pack()).unwrap();
    let swap = vec![
        BuildPatch::DeallocatePassive { graph_id: 999 },
        BuildPatch::AllocatePassive { graph_id: 77777 },
    ];
    let report =
        pobr_planner::rank_candidates(&s, &[("swap".into(), swap.clone())], MetricId::MaxLife, 1);
    assert!(report.ranked.is_empty());
    assert_eq!(report.baseline_unsupported_count, 1);
    assert_eq!(report.incomplete[0].unsupported_count, 1);
    assert_eq!(report.incomplete[0].added_unsupported_count, 1);
    let batch = s.eval_batch(&[vec![], swap], &[MetricId::MaxLife]).unwrap();
    assert_eq!(batch.added_unsupported_counts, [0, 1]);
}

#[test]
fn ablation_includes_imported_sources_and_preserves_equipment() {
    let mut build = base_build();
    build.allocated_passives = vec![102, 42];
    build.socketed_jewels = vec![(42, vec![])];
    build.active_buffs = vec![("Aura".into(), 1)];
    build.linked_supports = vec!["Support".into()];
    let s = Session::open_with_pack(build.clone(), sample_pack()).unwrap();
    let rows = pobr_planner::ablate(&s, MetricId::CombinedDps);
    for kind in ["passive", "linked_support", "buff", "jewel", "base"] {
        assert_eq!(rows.iter().filter(|r| r.kind == kind).count(), 1);
    }
    assert!(rows.iter().all(|r| !r.complete));
    assert_eq!(s.build(), &build);
}

#[test]
fn rank_passives_orders_complete_and_segregates_incomplete() {
    let sess = Session::open_with_pack(base_build(), sample_pack()).unwrap();
    let rep = rank_passives(&sess, &[101, 102, 999, 77777], MetricId::CombinedDps, 5);
    assert!(rep.baseline_complete);
    assert_eq!(rep.ranked.len(), 2);
    assert_eq!(rep.ranked[0].id, "102");
    assert_eq!(rep.ranked[1].id, "101");
    assert!(rep.ranked[0].delta > rep.ranked[1].delta);
    // 999 (unknown stat) and 77777 (unknown passive id) are segregated as incomplete.
    assert_eq!(rep.incomplete.len(), 2);
}

#[test]
fn rank_base_items_and_what_if_equip_base_work_cleanly() {
    let sess = Session::open_with_pack(base_build(), sample_pack()).unwrap();
    let rep = rank_base_items(
        &sess,
        SlotKind::WeaponMain,
        &[
            "base_sword_t1".into(),
            "base_sword_t2".into(),
            "missing_base".into(),
        ],
        MetricId::CombinedDps,
        5,
    );
    assert!(rep.baseline_complete);
    assert_eq!(rep.ranked.len(), 2);
    assert_eq!(rep.ranked[0].id, "base_sword_t2");
    assert!(rep.ranked[0].delta > 0.0);
    assert_eq!(rep.incomplete.len(), 1);
    assert_eq!(rep.incomplete[0].id, "missing_base");

    let wi = what_if(
        &sess,
        &[
            BuildPatch::AllocatePassive { graph_id: 102 },
            BuildPatch::EquipBase {
                slot: SlotKind::WeaponMain,
                base_id: "base_sword_t2".into(),
            },
        ],
        &[MetricId::CombinedDps],
    );
    assert!(wi.complete);
    assert!(wi.deltas[0].delta > rep.ranked[0].delta);
    // Ensure baseline session was not mutated (CoW).
    assert!(sess.build().allocated_passives.is_empty());
    assert_eq!(sess.build().equipped_bases[0].1, "base_sword_t1");
}
