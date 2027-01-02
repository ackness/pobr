use std::sync::Arc;

use pobr_core::{
    BaseItemRecord, BuildPatch, BuildSpec, GamePack, MetricId, PackMeta, PassiveNodeRecord,
    Session, SlotKind, WeaponProps,
};
use pobr_planner::{rank_base_items, rank_passives, what_if};

fn sample_pack() -> Arc<GamePack> {
    let node = |graph_id, name: &str, is_notable, stat: &str, value| PassiveNodeRecord {
        graph_id,
        id: format!("node_{graph_id}"),
        name: name.into(),
        is_notable,
        is_keystone: false,
        is_jewel_socket: false,
        is_attribute: false,
        is_quest_reward: false,
        ascendancy: None,
        unlock_constraint: None,
        is_blighted: false,
        is_free: false,
        multiple_choice_parent: None,
        granted_passive_points: 0,
        weapon_passive_points: 0,
        connections: vec![],
        stats: vec![(stat.into(), value)],
        pos: None,
    };
    let passives = vec![
        node(101, "Small Phys", false, "attack_damage_+%", 10),
        node(102, "Big Phys", true, "attack_damage_+%", 30),
        node(999, "Unbound Node", false, "totally_unknown_stat_xyz", 50),
    ];
    let sword = |tier: u8, name: &str, drop_level, damage_min, damage_max| BaseItemRecord {
        id: format!("base_sword_t{tier}"),
        name: name.into(),
        item_class: 1,
        drop_level,
        implicit_mods: vec![],
        tags: vec![],
        weapon: Some(WeaponProps {
            weapon_class: 1,
            damage_min,
            damage_max,
            speed_ms: 1000,
            crit_chance: 500,
            range_max: 11,
            reload_time_ms: 0,
        }),
        armour: None,
        flask: None,
        flask_buff_stats: vec![],
        req_str: 0,
        req_dex: 0,
        req_int: 0,
        hidden: false,
        max_sockets: 0,
        granted_skills: vec![],
        no_reservation_grants: false,
    };
    let base_items = vec![
        sword(1, "Iron Sword", 1, 10, 20),
        sword(2, "Steel Sword", 10, 30, 50),
    ];

    Arc::new(GamePack {
        meta: PackMeta {
            schema_version: pobr_core::PACK_SCHEMA_VERSION,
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
        classes: Default::default(),
        base_items,
        item_classes: Default::default(),
        monster_levels: Vec::new(),
        monster_varieties: Vec::new(),
        minion_level_scaling: Vec::new(),
        class_overrides: Default::default(),
        socket_grants: Default::default(),
        buff_templates: Default::default(),
        legacies: Default::default(),
        affinities: Default::default(),
        jewel_slots: Vec::new(),
        jewel_radii: Default::default(),
        constants: Default::default(),
        extra_constants: Default::default(),
        gem_effects: Default::default(),
        base_skill_effects: Default::default(),
        specific_gems: Default::default(),
        passive_skills: Default::default(),
        item_granted_skills: Default::default(),
        jewel_limits: Default::default(),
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
    build.linked_supports = vec!["Support".into(), "Support".into()];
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

mod tree {
    use super::*;
    use pobr_planner::tree::{
        Route, TreeAction, TreeRequest, TreeResult, TreeRow, TreeScope, plan_tree,
    };

    const LIFE: MetricId = MetricId::MaxLife;

    fn scope() -> TreeScope {
        TreeScope {
            class_starts: [1, 2].into(),
            start_node: Some(1),
            ..Default::default()
        }
    }

    fn node(nodes: &mut [PassiveNodeRecord], id: u32) -> &mut PassiveNodeRecord {
        nodes.iter_mut().find(|n| n.graph_id == id).unwrap()
    }

    fn session(ids: &[u32], edit: impl FnOnce(&mut [PassiveNodeRecord])) -> Session {
        let mut pack = sample_pack();
        // One-way GamePack edges, including reverse travel and cross-plane links.
        let nodes = &mut Arc::make_mut(&mut pack).passives;
        *nodes = [
            (1, 0, vec![10, 900, 901, 902]),
            (2, 0, vec![10, 3]),
            (3, 500, vec![]),
            (10, 4, vec![11, 20, 30, 34570, 31, 32]),
            (11, 10, vec![]),
            (20, 1, vec![]),
            (21, 1, vec![20, 22, 23]),
            (22, 40, vec![]),
            (23, 50, vec![]),
            (30, 0, vec![]),
            (31, 500, vec![]),
            (32, 500, vec![]),
            (500, 5, vec![501]),
            (501, 5, vec![502]),
            (502, 0, vec![]),
            (900, 0, vec![]),
            (901, 0, vec![910]),
            (902, 999, vec![10]),
            (910, 999, vec![]),
            (34570, 50, vec![]),
        ]
        .into_iter()
        .map(|(id, life, connections)| PassiveNodeRecord {
            graph_id: id,
            id: if id == 34570 {
                "QuestFlagRewardPassiveCroneDropUsed".into()
            } else {
                id.to_string()
            },
            name: if matches!(id, 900 | 31) {
                String::new()
            } else {
                id.to_string()
            },
            is_notable: matches!(id, 11 | 22 | 23 | 500 | 910 | 34570),
            is_keystone: false,
            is_jewel_socket: matches!(id, 30 | 502),
            is_attribute: false,
            is_quest_reward: id == 34570,
            ascendancy: match id {
                900 => Some("Marauder1".into()),
                901 | 910 => Some("Warrior1".into()),
                902 => Some("Ranger3".into()),
                _ => None,
            },
            unlock_constraint: None,
            is_blighted: false,
            is_free: false,
            multiple_choice_parent: None,
            granted_passive_points: 0,
            weapon_passive_points: 0,
            connections,
            stats: vec![("base_maximum_life".into(), life)],
            pos: (id != 32).then_some((0, 0)),
        })
        .collect();
        edit(nodes);
        Session::open_with_pack(
            BuildSpec {
                base_life: 100.0,
                allocated_passives: ids.to_vec(),
                ..Default::default()
            },
            pack,
        )
        .unwrap()
    }

    fn run(s: &Session, scope: TreeScope, action: TreeAction) -> TreeResult {
        plan_tree(s, TreeRequest { scope, action }).unwrap()
    }

    fn refunds(s: &Session, scope: TreeScope) -> Vec<TreeRow> {
        let TreeResult::Refund { rows } = run(s, scope, TreeAction::Refund { metric: LIFE }) else {
            panic!()
        };
        rows
    }

    fn route(s: &Session, budget: usize, reallocate: bool) -> Route {
        let mut scope = scope();
        if reallocate {
            scope.ascendancy_start = Some(901);
        }
        let TreeResult::Route(plan) = run(
            s,
            scope,
            TreeAction::Route {
                metric: LIFE,
                budget,
                reallocate,
            },
        ) else {
            panic!()
        };
        plan
    }

    #[test]
    fn shortest_path_prefers_the_shortcut_and_skips_allocated_targets() {
        for ids in [&[10][..], &[10, 11, 22]] {
            let session = session(ids, |nodes| node(nodes, 11).connections.push(22));
            let TreeResult::Paths { paths, .. } = run(&session, scope(), TreeAction::Paths) else {
                panic!()
            };
            if ids.contains(&22) {
                assert!(!paths.contains_key(&22));
            } else {
                assert_eq!(paths[&22], [11, 22]);
            }
        }
    }

    #[test]
    fn empty_mastery_markers_cannot_connect_branches_or_cost_points() {
        use pobr_planner::{CatalogKind, CatalogQuery, rank_passives, search_catalog};

        let s = session(&[10], |nodes| {
            let marker = node(nodes, 11);
            marker.name = "Banner Mastery".into();
            marker.is_notable = false;
            marker.stats.clear();
            marker.connections.push(22);
            node(nodes, 30).stats.clear();
            let start = node(nodes, 1);
            start.name = "WITCH".into();
            start.stats.clear();
        });
        let TreeResult::Paths { paths, .. } = run(&s, scope(), TreeAction::Paths) else {
            panic!()
        };
        assert_eq!(paths[&22], [20, 21, 22]);
        assert_eq!(paths[&30], [30]);
        assert!(!paths.contains_key(&11));

        // Passive catalog excludes both decorative mastery markers and class-start markers.
        let pack = s.pack().unwrap();
        let catalog = search_catalog(
            pack,
            None,
            CatalogKind::Passives,
            &CatalogQuery {
                limit: Some(100),
                ..Default::default()
            },
        );
        assert!(catalog.items.iter().all(|i| i.id != "11" && i.id != "1"));

        // Direct passive ranking segregates decorative mastery markers into `incomplete`.
        let ranked = rank_passives(&s, &[11, 20], LIFE, 5);
        assert_eq!(ranked.ranked.len(), 1);
        assert_eq!(ranked.ranked[0].id, "20");
        assert_eq!(ranked.incomplete.len(), 1);
        assert_eq!(ranked.incomplete[0].id, "11");
    }

    #[test]
    fn paths_stay_on_plane_ignore_quests_and_never_seed_anoints() {
        for ids in [&[500][..], &[1, 21], &[10, 500]] {
            let session = session(ids, |_| {});
            let TreeResult::Paths { paths, .. } = run(&session, scope(), TreeAction::Paths) else {
                panic!()
            };
            for id in [2, 3, 31, 32, 501, 502, 900, 901, 902, 910, 34570] {
                assert!(!paths.contains_key(&id));
            }
            assert!(paths.contains_key(&11) && paths.contains_key(&30));
            if !ids.contains(&10) {
                assert_eq!(paths[&22], [10, 20, 21, 22]);
            }
            let mut active = scope();
            active.ascendancy_start = Some(901);
            let TreeResult::Paths { paths, .. } = run(&session, active, TreeAction::Paths) else {
                panic!()
            };
            assert_eq!(paths[&910], [910]);
            assert!(!paths.contains_key(&902));
        }
    }

    #[test]
    fn tree_suggestions_must_keep_the_selected_chain_reachable() {
        let s = session(&[10, 11, 20], |nodes| {
            node(nodes, 11).stats = vec![("number_of_chains".into(), 1)];
            node(nodes, 22).stats = vec![("projectiles_fork".into(), 1), ("damage_+%".into(), 100)];
        });
        let mut b = s.build().clone();
        b.active_skill_types = vec!["Projectile".into(), "Attack".into()];
        b.scenario.projectile = Some(pobr_core::ProjectilePath {
            chained: 1,
            ..Default::default()
        });
        let s = Session::open_with_pack(b, s.pack().unwrap().clone()).unwrap();
        let metric = MetricId::CombinedDps;
        assert!(s.eval(&[metric]).complete);
        let TreeResult::Refund { rows } = run(&s, scope(), TreeAction::Refund { metric }) else {
            panic!()
        };
        assert!(rows.iter().any(|r| r.ids == [20]));
        assert!(rows.iter().all(|r| !r.ids.contains(&11)));
        let TreeResult::Power { rows } = run(
            &s,
            scope(),
            TreeAction::Power {
                metric,
                include_small: false,
            },
        ) else {
            panic!()
        };
        assert!(rows.iter().any(|r| r.ids.contains(&23)));
        assert!(rows.iter().all(|r| !r.ids.contains(&22)));
    }

    #[test]
    fn power_separates_added_diagnostics_from_incomplete_baseline() {
        let s = session(&[500], |nodes| {
            for n in nodes.iter_mut().filter(|n| matches!(n.graph_id, 11 | 500)) {
                n.stats.push(("unknown_stat".into(), 1));
            }
        });
        for include_small in [false, true] {
            let TreeResult::Power { rows } = run(
                &s,
                scope(),
                TreeAction::Power {
                    metric: LIFE,
                    include_small,
                },
            ) else {
                panic!()
            };
            assert_eq!(rows.len(), if include_small { 6 } else { 3 });
            assert_eq!(rows[0].ids, [10, 20, 21, 23]);
            assert_eq!(rows[0].per_point, 14.0);
            assert!(
                rows.iter()
                    .all(|r| !r.complete && !r.ids.iter().any(|id| matches!(id, 30 | 501 | 502)))
            );
            for row in rows {
                assert_eq!(row.added_unsupported, usize::from(row.ids.contains(&11)));
            }
        }
        let plan = route(&s, 5, false);
        assert_eq!(plan.delta, 96.0);
        assert!(!plan.complete);
    }

    #[test]
    fn route_reuses_shared_travel_and_keeps_the_session_unchanged() {
        let s = session(&[], |_| {});
        let plan = route(&s, 5, false);
        assert!(plan.complete);
        assert_eq!(plan.steps.len(), 2);
        assert_eq!(plan.steps[1].ids, [22]);
        assert_eq!(plan.added, [10, 20, 21, 23, 22]);
        assert_eq!(plan.delta, 96.0);
        assert!(s.build().allocated_passives.is_empty());
    }

    #[test]
    fn cuts_require_a_known_root_and_protect_islands_sockets_and_inactive_sets() {
        let s = session(&[1, 10, 20, 22, 901, 910, 34570], |_| {});
        let rows = refunds(&s, scope());
        assert_eq!(
            rows.iter().map(|r| r.ids.clone()).collect::<Vec<_>>(),
            [vec![20], vec![10, 20]]
        );
        let mut filled = session(&[10, 30], |_| {});
        let mut build = filled.build().clone();
        build.socketed_jewel_anoints.push((30, vec![500]));
        filled = Session::open_with_pack(build, filled.pack().unwrap().clone()).unwrap();
        assert!(refunds(&filled, scope()).is_empty());
        let mut build = filled.build().clone();
        build.socketed_jewel_anoints.clear();
        build
            .radius_jewel_grants
            .push((30, 840, true, "additional_strength".into(), 10.0));
        let radius = Session::open_with_pack(build, filled.pack().unwrap().clone()).unwrap();
        assert!(refunds(&radius, scope()).is_empty());
        let mut protected = scope();
        protected.protected_ids.insert(20);
        assert!(refunds(&s, protected).is_empty());
        assert!(refunds(&s, TreeScope::default()).is_empty());
        let mut bad = scope();
        bad.start_node = Some(901);
        assert!(
            plan_tree(
                &s,
                TreeRequest {
                    scope: bad,
                    action: TreeAction::Paths
                }
            )
            .is_err()
        );

        let s = session(&[10, 11, 20, 21], |_| {});
        let mut weapons = scope();
        weapons.weapon_sets = [[11].into(), [22].into(), Default::default()];
        assert!(refunds(&s, weapons).is_empty());
        let TreeResult::Paths { bridges, .. } = run(&s, scope(), TreeAction::Paths) else {
            panic!()
        };
        assert_eq!(bridges, [10, 20].into());
    }

    #[test]
    fn refund_ranking_rechecks_alternative_paths_and_baseline_coverage() {
        let add_edge = |nodes: &mut [PassiveNodeRecord]| node(nodes, 11).connections.push(21);
        let s = session(&[10, 11, 20, 21], add_edge);
        let rows = refunds(&s, scope());
        assert!(rows.iter().any(|r| r.ids == [11]));
        assert!(rows.iter().any(|r| r.ids == [20]));
        let s = session(&[10, 20, 21], add_edge);
        assert!(refunds(&s, scope()).iter().any(|r| r.ids == [20, 21]));
        let s = session(&[10, 11, 20, 21], |nodes| {
            node(nodes, 11).stats =
                vec![("base_maximum_life".into(), 1), ("unknown_stat".into(), 1)];
            node(nodes, 20).stats[0].1 = 2;
        });
        let rows = refunds(&s, scope());
        assert_eq!(
            rows.iter().map(|r| r.ids.clone()).collect::<Vec<_>>(),
            [vec![11], vec![21], vec![20, 21], vec![10, 11, 20, 21]]
        );
        assert_eq!(rows[2].per_point, -1.5);
        assert!(rows.iter().all(|r| !r.complete));
    }

    #[test]
    fn swaps_recompute_combined_cuts_and_allow_zero_gain_travel_without_buyback() {
        let ids = [10, 11, 20, 21];
        let s = session(&ids, |nodes| {
            node(nodes, 10).connections.push(22);
            node(nodes, 11).stats[0].1 = 1;
            node(nodes, 20).stats[0].1 = 2;
            node(nodes, 22).connections.push(23);
        });
        let plan = route(&s, 2, true);
        assert_eq!(plan.removed, [11, 21]);
        assert_eq!(plan.refund_delta, -2.0);
        assert_eq!(plan.added, [22, 23]);
        assert_eq!(plan.delta, 88.0);
        assert_eq!(plan.after, s.eval(&[LIFE]).metrics[&LIFE] + 88.0);
        assert_eq!(s.build().allocated_passives, ids);

        let s = session(&[10, 20, 21], |nodes| {
            node(nodes, 11).stats[0].1 = 0;
            node(nodes, 11).connections.push(22);
            node(nodes, 22).stats[0].1 = 20;
        });
        let plan = route(&s, 2, true);
        assert_eq!(plan.removed, [20, 21]);
        assert_eq!(plan.added, [11, 22]);
        assert_eq!(plan.delta, 18.0);
    }

    #[test]
    fn swapping_one_unknown_stat_for_another_is_not_a_safe_gain() {
        let s = session(&[10, 11, 20, 21], |nodes| {
            for id in [11, 22, 23] {
                node(nodes, id).stats.push(("unknown_stat".into(), 1));
            }
        });
        let plan = route(&s, 1, true);
        assert!(plan.added.is_empty() && plan.removed.is_empty());
    }

    #[test]
    fn no_partial_non_improving_or_unsupported_swap() {
        let ids = [10, 11, 20, 21];
        for budget in [2, 5, 1] {
            let s = session(&ids, |nodes| {
                if budget == 1 {
                    for id in [22, 23] {
                        node(nodes, id).stats.push(("unknown_stat".into(), 1));
                    }
                }
            });
            let plan = route(&s, budget, true);
            assert!(plan.added.is_empty() && plan.removed.is_empty());
        }
    }

    #[test]
    fn infer_scope_and_dossier_catalog_work_with_pack() {
        use pobr_core::pack::{SkillLevelRecord, SkillStatSetRecord};
        use pobr_planner::{
            CatalogKind, CatalogQuery, TargetRef, apply_patches, diagnose_build, diff_builds,
            inspect_build, search_catalog, skill_detail,
        };

        let mut pack = (*super::sample_pack()).clone();
        pack.passives = vec![
            PassiveNodeRecord {
                graph_id: 1,
                id: "witch595".into(),
                name: "WITCH".into(),
                is_keystone: false,
                is_notable: false,
                is_jewel_socket: false,
                is_attribute: false,
                is_quest_reward: false,
                ascendancy: None,
                unlock_constraint: None,
                is_blighted: false,
                is_free: false,
                multiple_choice_parent: None,
                granted_passive_points: 0,
                weapon_passive_points: 0,
                connections: vec![10],
                stats: vec![],
                pos: Some((0, 0)),
            },
            PassiveNodeRecord {
                graph_id: 10,
                id: "notable_life".into(),
                name: "Vitality Core".into(),
                is_keystone: false,
                is_notable: true,
                is_jewel_socket: false,
                is_attribute: false,
                is_quest_reward: false,
                ascendancy: None,
                unlock_constraint: None,
                is_blighted: false,
                is_free: false,
                multiple_choice_parent: None,
                granted_passive_points: 0,
                weapon_passive_points: 0,
                connections: vec![1],
                stats: vec![("base_maximum_life".into(), 50)],
                pos: Some((10, 0)),
            },
        ];
        pack.skill_sets = vec![SkillStatSetRecord {
            effect_id: "ArcPlayer".into(),
            set_id: "ArcPlayer".into(),
            set_index: 0,
            is_support: false,
            is_primary: true,
            constant_stats: vec![("shock_effect_+%".into(), 50.0)],
            quality_stats: vec![("number_of_chains".into(), 100)],
            gem_tags: vec!["spell".into(), "lightning".into()],
            skill_types: vec!["Spell".into(), "Lightning".into()],
            ..Default::default()
        }];
        pack.skill_levels = vec![
            SkillLevelRecord {
                effect_id: "ArcPlayer".into(),
                set_index: 0,
                level: 1,
                attack_speed_multiplier: -20,
                attack_time_ms: 0,
                added_attack_time_ms: 0,
                cast_time_ms: 1100,
                cooldown_ms: 0,
                stored_uses: 0,
                cost_multiplier: 100,
                base_mana_cost: 8,
                other_costs: vec![],
                spirit_reservation: 0,
                reservation_multiplier: 100,
                base_multiplier: None,
                attack_crit_chance: None,
                spell_crit_chance: Some(900),
                level_stats: vec![("number_of_chains".into(), 5)],
            },
            SkillLevelRecord {
                effect_id: "ArcPlayer".into(),
                set_index: 0,
                level: 20,
                attack_speed_multiplier: 20,
                attack_time_ms: 0,
                added_attack_time_ms: 0,
                cast_time_ms: 1100,
                cooldown_ms: 0,
                stored_uses: 0,
                cost_multiplier: 100,
                base_mana_cost: 81,
                other_costs: vec![],
                spirit_reservation: 0,
                reservation_multiplier: 100,
                base_multiplier: None,
                attack_crit_chance: None,
                spell_crit_chance: Some(900),
                level_stats: vec![("number_of_chains".into(), 9)],
            },
        ];
        let mk_base = |id: &str, name: &str, armour: Option<pobr_core::ArmourProps>| {
            pobr_core::BaseItemRecord {
                id: id.into(),
                name: name.into(),
                item_class: 1,
                drop_level: 1,
                tags: vec![],
                req_str: 0,
                req_dex: 0,
                req_int: 0,
                hidden: false,
                max_sockets: 0,
                granted_skills: vec![],
                no_reservation_grants: false,
                weapon: None,
                armour,
                flask: None,
                flask_buff_stats: vec![],
                implicit_mods: vec![],
            }
        };
        pack.base_items = vec![
            mk_base(
                "Metadata/Items/Armours/BodyArmours/BodyStr1",
                "Plate Vest",
                Some(pobr_core::ArmourProps {
                    armour: 50,
                    evasion: 0,
                    energy_shield: 0,
                    ward: 0,
                    block: 0,
                    movement_speed_bp: 0,
                }),
            ),
            mk_base(
                "Metadata/Items/Armours/Shields/ShieldStr1",
                "Splintered Tower Shield",
                Some(pobr_core::ArmourProps {
                    armour: 30,
                    evasion: 0,
                    energy_shield: 0,
                    ward: 0,
                    block: 25,
                    movement_speed_bp: 0,
                }),
            ),
            mk_base("Metadata/Items/Quivers/Quiver1", "Broadhead Quiver", None),
            mk_base("Metadata/Items/Amulets/Amulet1", "Crimson Amulet", None),
        ];
        pack.sort_for_lookup();
        let pack = Arc::new(pack);

        let base_build = BuildSpec {
            class_name: "Witch".into(),
            level: 20,
            base_life: 500.0,
            allocated_passives: vec![10],
            ..Default::default()
        };
        let s1 = Session::open_with_pack(base_build.clone(), Arc::clone(&pack)).unwrap();

        let inferred = TreeScope::infer_from_session(&s1, None).unwrap();
        assert_eq!(inferred.start_node, Some(1));
        assert!(inferred.class_starts.contains(&1));

        // Caller-supplied protected_ids must be preserved when filling missing roots.
        let mut protected_scope = TreeScope {
            protected_ids: [10].into_iter().collect(),
            ..Default::default()
        };
        protected_scope
            .fill_missing_from_session(&s1, None)
            .unwrap();
        assert_eq!(protected_scope.start_node, Some(1));
        assert!(protected_scope.protected_ids.contains(&10));
        let refund = plan_tree(
            &s1,
            TreeRequest {
                scope: protected_scope,
                action: TreeAction::Refund { metric: LIFE },
            },
        )
        .unwrap();
        let TreeResult::Refund { rows } = refund else {
            panic!("expected refund rows");
        };
        assert!(
            rows.is_empty(),
            "protected node 10 must not be suggested for refund"
        );

        // Partial scope with only `start_node` fills missing `class_starts`.
        let mut start_only_scope = TreeScope {
            start_node: Some(1),
            ..Default::default()
        };
        start_only_scope
            .fill_missing_from_session(&s1, None)
            .unwrap();
        assert!(start_only_scope.class_starts.contains(&1));
        assert!(
            plan_tree(
                &s1,
                TreeRequest {
                    scope: start_only_scope,
                    action: TreeAction::Paths,
                },
            )
            .is_ok()
        );

        // Partial scope with explicit roots still fills missing document `weapon_sets`
        // so exclusive weapon-set nodes are not recommended for refund.
        let mut roots_only_scope = TreeScope {
            class_starts: [1].into_iter().collect(),
            start_node: Some(1),
            ..Default::default()
        };
        let doc_ws = [vec![10], vec![], vec![]];
        roots_only_scope
            .fill_missing_from_session(&s1, Some(&doc_ws))
            .unwrap();
        assert!(roots_only_scope.weapon_sets[0].contains(&10));
        let ws_refund = plan_tree(
            &s1,
            TreeRequest {
                scope: roots_only_scope,
                action: TreeAction::Refund { metric: LIFE },
            },
        )
        .unwrap();
        let TreeResult::Refund { rows: ws_rows } = ws_refund else {
            panic!("expected refund rows");
        };
        assert!(
            ws_rows.is_empty(),
            "weapon-set node 10 must be protected after partial scope fill"
        );

        let inspected = inspect_build(&s1, None, None);
        assert_eq!(inspected.passives.notables.len(), 1);
        assert_eq!(
            inspected.passives.notables[0].target_ref,
            TargetRef::Passive { graph_id: 10 }
        );

        let diag = diagnose_build(&s1, None, None, true);
        assert!(diag.findings.iter().any(|f| f.code == "missing_main_skill"));
        assert!(diag.findings.iter().any(|f| f.code == "uncapped_fire_res"));

        let applied = apply_patches(
            &s1,
            &[BuildPatch::DeallocatePassive { graph_id: 10 }],
            &[LIFE],
        );
        assert!(applied.build.allocated_passives.is_empty());
        assert_eq!(applied.what_if.deltas[0].delta, -50.0);

        let s2 = Session::open_with_pack(applied.build, Arc::clone(&pack)).unwrap();
        let diff = diff_builds(&s1, None, &s2, None, &[LIFE]);
        assert_eq!(diff.passives_removed, vec![10]);
        assert_eq!(diff.deltas[0].delta, -50.0);

        let page = search_catalog(
            &pack,
            None,
            CatalogKind::Skills,
            &CatalogQuery {
                query: "arc".into(),
                tags: vec!["lightning".into()],
                ..Default::default()
            },
        );
        assert_eq!(page.total, 1);
        assert_eq!(page.items[0].id, "ArcPlayer");

        // Verify Web-style BuildMeta (both items & slot_item_ids populated, vault_items empty)
        // resolves real item titles from `items`, plus Jewel meta slot -> JewelSocket TargetRef.
        let mut meta = pobr_core::BuildMeta::default();
        meta.items
            .push(("Jewel 512".into(), "Rarity: RARE\nTest Ruby\nRuby".into()));
        meta.items
            .push(("Weapon 1".into(), "Rarity: RARE\nTest Wand\nWand".into()));
        meta.slot_item_ids
            .insert("Weapon 1".into(), "vault_id_1".into());
        let with_meta = inspect_build(&s1, Some(&meta), None);
        assert!(
            with_meta
                .gear
                .iter()
                .any(|g| g.target_ref == TargetRef::JewelSocket { graph_id: 512 })
        );
        assert!(
            with_meta
                .gear
                .iter()
                .any(|g| g.slot == "Weapon 1" && g.label == "Test Wand · Wand")
        );
        let mut bare_weapon = base_build.clone();
        bare_weapon
            .equipped_bases
            .push((pobr_core::SlotKind::WeaponMain, "Wand".into()));
        let s_weapon = Session::open_with_pack(bare_weapon, Arc::clone(&pack)).unwrap();
        let bare_inspect = inspect_build(&s_weapon, None, None);
        assert_eq!(
            bare_inspect.gear[0].target_ref,
            TargetRef::Slot {
                slot: "weapon_main".into()
            }
        );

        let shields = search_catalog(
            &pack,
            None,
            CatalogKind::Bases,
            &CatalogQuery {
                slot: Some(pobr_core::SlotKind::Shield),
                ..Default::default()
            },
        );
        assert_eq!(
            shields
                .items
                .iter()
                .map(|i| i.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Splintered Tower Shield"]
        );
        let quivers = search_catalog(
            &pack,
            None,
            CatalogKind::Bases,
            &CatalogQuery {
                slot: Some(pobr_core::SlotKind::Quiver),
                ..Default::default()
            },
        );
        assert_eq!(
            quivers
                .items
                .iter()
                .map(|i| i.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Broadhead Quiver"]
        );
        let armours = search_catalog(
            &pack,
            None,
            CatalogKind::Bases,
            &CatalogQuery {
                slot: Some(pobr_core::SlotKind::Armour),
                ..Default::default()
            },
        );
        assert_eq!(
            armours
                .items
                .iter()
                .map(|i| i.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Plate Vest"]
        );

        let detail = skill_detail(&pack, None, "ArcPlayer", 0, &[1, 20]).unwrap();
        assert_eq!(detail.levels.len(), 2);
        assert_eq!(detail.levels[0].attack_speed_multiplier_pct, 80);
        assert_eq!(detail.levels[1].attack_speed_multiplier_pct, 120);
        assert_eq!(detail.levels[1].base_mana_cost, 81);
        assert_eq!(detail.levels[1].spell_crit_chance_pct, Some(9.0));
        assert!(skill_detail(&pack, None, "MissingSkill", 0, &[]).is_err());

        // Verify infer_from_session skips `[DNT` ascendancy starts that Graph::new rejects.
        let mut dnt_pack = (*pack).clone();
        dnt_pack.passives.push(PassiveNodeRecord {
            graph_id: 900,
            id: "Druid3Start".into(),
            name: "[DNT] Unused".into(),
            is_keystone: false,
            is_notable: false,
            is_jewel_socket: false,
            is_attribute: false,
            is_quest_reward: false,
            ascendancy: Some("Druid3".into()),
            unlock_constraint: None,
            is_blighted: false,
            is_free: false,
            multiple_choice_parent: None,
            granted_passive_points: 0,
            weapon_passive_points: 0,
            connections: vec![901],
            stats: vec![],
            pos: Some((50, 50)),
        });
        dnt_pack.passives.push(PassiveNodeRecord {
            graph_id: 901,
            id: "Druid3Node".into(),
            name: "Druid3 Node".into(),
            is_keystone: false,
            is_notable: true,
            is_jewel_socket: false,
            is_attribute: false,
            is_quest_reward: false,
            ascendancy: Some("Druid3".into()),
            unlock_constraint: None,
            is_blighted: false,
            is_free: false,
            multiple_choice_parent: None,
            granted_passive_points: 0,
            weapon_passive_points: 0,
            connections: vec![900],
            stats: vec![],
            pos: Some((60, 50)),
        });
        dnt_pack.sort_for_lookup();
        let mut asc_build = base_build;
        asc_build.allocated_passives.push(901);
        let s_dnt = Session::open_with_pack(asc_build, Arc::new(dnt_pack)).unwrap();
        let dnt_scope = TreeScope::infer_from_session(&s_dnt, None).unwrap();
        assert_eq!(dnt_scope.ascendancy_start, None);
    }

    #[test]
    fn rev7_planner_adaptation_covers_families_constraints_classes_catalog_and_dossier() {
        use pobr_core::pack_domains::{ClassRecord, UnlockConstraint};
        use pobr_planner::{
            CatalogItemDetail, CatalogKind, CatalogQuery, SupportCandidate, TargetRef,
            diagnose_build, rank_passives, rank_supports, search_catalog, skill_detail,
        };

        // --- 1. Synthetic pack checks: pack.classes start_node, is_blighted exclusion,
        //        multi-node ALL unlock_constraint, and multiple_choice_parent exclusivity. ---
        let mut synth = (*sample_pack()).clone();
        synth.passives = [
            (1u32, "CUSTOM_START", vec![2, 3, 4, 5, 6], 0),
            (2, "Prereq A", vec![1, 3], 10),
            (3, "Prereq B", vec![1, 2, 4], 10),
            (4, "Gated Notable", vec![3], 200),
            (5, "Anoint Notable", vec![1], 300),
            (6, "Choice Alpha", vec![1, 7], 40),
            (7, "Choice Beta", vec![6], 80),
        ]
        .into_iter()
        .map(|(graph_id, name, connections, life)| PassiveNodeRecord {
            graph_id,
            id: format!("n{graph_id}"),
            name: name.into(),
            is_keystone: false,
            is_notable: matches!(graph_id, 4..=7),
            is_jewel_socket: false,
            is_attribute: false,
            is_quest_reward: false,
            ascendancy: None,
            unlock_constraint: (graph_id == 4).then(|| UnlockConstraint {
                ascendancy: None,
                nodes: vec![2, 3],
            }),
            is_blighted: graph_id == 5,
            is_free: false,
            multiple_choice_parent: matches!(graph_id, 6 | 7).then_some(99),
            granted_passive_points: 0,
            weapon_passive_points: 0,
            connections,
            stats: if life > 0 {
                vec![("base_maximum_life".into(), life)]
            } else {
                vec![]
            },
            pos: Some((graph_id as i32 * 10, 0)),
        })
        .collect();
        synth.classes.insert(
            "Druid".into(),
            ClassRecord {
                base_str: 11,
                base_dex: 7,
                base_int: 11,
                start_node: Some(1),
                ascendancies: vec!["Druid1".into()],
            },
        );
        synth.sort_for_lookup();
        let synth = Arc::new(synth);

        // TreeScope consults pack.classes first even when start node name is not a legacy marker.
        let mut b = BuildSpec {
            class_name: "Druid".into(),
            allocated_passives: vec![2, 6],
            ..Default::default()
        };
        let sess = Session::open_with_pack(b.clone(), Arc::clone(&synth)).unwrap();
        let scope = TreeScope::infer_from_session(&sess, None).unwrap();
        assert_eq!(scope.start_node, Some(1));
        assert!(scope.class_starts.contains(&1));

        // Main-tree BFS excludes unallocated blighted node 5, unsatisfied multi-prereq node 4
        // (only prereq 2 allocated, missing 3), and conflicting sibling 7 (sibling 6 allocated).
        let TreeResult::Paths { paths, .. } = plan_tree(
            &sess,
            TreeRequest {
                scope: scope.clone(),
                action: TreeAction::Paths,
            },
        )
        .unwrap() else {
            panic!("expected Paths");
        };
        assert!(paths.contains_key(&3));
        assert!(!paths.contains_key(&4), "4 requires ALL of [2, 3]");
        assert!(!paths.contains_key(&5), "5 is is_blighted");
        assert!(
            !paths.contains_key(&7),
            "7 conflicts with allocated sibling 6"
        );

        // rank_passives enforces unlock_constraint and multiple_choice_parent too.
        let rp = rank_passives(&sess, &[3, 4, 7], LIFE, 5);
        assert_eq!(
            rp.ranked.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["3"]
        );

        // Allocating BOTH prerequisites (2 and 3) unlocks node 4 in both BFS and rank_passives.
        b.allocated_passives.push(3);
        let sess_unlocked = Session::open_with_pack(b.clone(), Arc::clone(&synth)).unwrap();
        let TreeResult::Paths { paths: p2, .. } = plan_tree(
            &sess_unlocked,
            TreeRequest {
                scope: scope.clone(),
                action: TreeAction::Paths,
            },
        )
        .unwrap() else {
            panic!("expected Paths");
        };
        assert!(p2.contains_key(&4));
        let rp2 = rank_passives(&sess_unlocked, &[4, 7], LIFE, 5);
        assert_eq!(
            rp2.ranked.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["4"]
        );

        // Route { reallocate: true } cannot refund prerequisite 2 and allocate gated node 4.
        let TreeResult::Route(route) = plan_tree(
            &sess_unlocked,
            TreeRequest {
                scope: scope.clone(),
                action: TreeAction::Route {
                    metric: LIFE,
                    budget: 0,
                    reallocate: true,
                },
            },
        )
        .unwrap() else {
            panic!("expected Route");
        };
        assert!(!(route.removed.contains(&2) && route.added.contains(&4)));

        // Once gated node 4 is allocated, non-adjacent prerequisite 2 is protected in bridges & Refund.
        let mut with_gated = b;
        with_gated.allocated_passives.push(4);
        let sess_gated = Session::open_with_pack(with_gated, Arc::clone(&synth)).unwrap();
        let TreeResult::Paths { bridges, .. } = plan_tree(
            &sess_gated,
            TreeRequest {
                scope: scope.clone(),
                action: TreeAction::Paths,
            },
        )
        .unwrap() else {
            panic!("expected Paths");
        };
        assert!(bridges.contains(&2));
        let TreeResult::Refund { rows } = plan_tree(
            &sess_gated,
            TreeRequest {
                scope: scope.clone(),
                action: TreeAction::Refund { metric: LIFE },
            },
        )
        .unwrap() else {
            panic!("expected Refund");
        };
        assert!(
            !rows
                .iter()
                .any(|row| row.ids.contains(&2) && !row.ids.contains(&4))
        );

        // When prerequisite 2 is exclusive to weapon set 1 and weapon set 2 already lacks it,
        // unrelated shared leaf node 6 must still remain refundable.
        let mut ws_scope = scope;
        ws_scope.weapon_sets[1].insert(2);
        ws_scope.weapon_sets[2].insert(5);
        let TreeResult::Refund { rows: ws_rows } = plan_tree(
            &sess_gated,
            TreeRequest {
                scope: ws_scope,
                action: TreeAction::Refund { metric: LIFE },
            },
        )
        .unwrap() else {
            panic!("expected Refund");
        };
        assert!(ws_rows.iter().any(|row| row.ids == vec![6]));

        // --- 2. Real data/1.0.1.2.2-7 pack verification ---
        let pack_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../web/public/data/game-pack.json");
        let bytes = std::fs::read(&pack_path).expect("rev7 game-pack.json");
        let pack = Arc::new(GamePack::from_json_slice(&bytes).expect("valid game-pack"));

        // 2a. TreeScope::infer_from_session resolves real class start nodes from pack.classes.
        let druid_sess = Session::open_with_pack(
            BuildSpec {
                class_name: "Druid".into(),
                ..Default::default()
            },
            Arc::clone(&pack),
        )
        .unwrap();
        let druid_scope = TreeScope::infer_from_session(&druid_sess, None).unwrap();
        assert_eq!(druid_scope.start_node, pack.classes["Druid"].start_node);

        // 2b. rank_supports excludes candidate supports sharing gem_families with linked supports.
        let spark_sess = Session::open_with_pack(
            BuildSpec {
                skill_level: Some(("SparkPlayer".into(), 20)),
                linked_supports: vec!["ProlongedDurationSupportPlayer".into()],
                ..Default::default()
            },
            Arc::clone(&pack),
        )
        .unwrap();
        let sup_plan = rank_supports(
            &spark_sess,
            &[
                SupportCandidate::Gem {
                    gem: "ProlongedDurationSupportPlayerTwo".into(),
                    buffs: vec![],
                },
                SupportCandidate::Gem {
                    gem: "SupportControlledDestructionPlayer".into(),
                    buffs: vec![],
                },
            ],
            MetricId::CombinedDps,
            5,
        );
        assert!(
            sup_plan
                .ranked
                .iter()
                .chain(&sup_plan.incomplete)
                .all(|c| c.id != "ProlongedDurationSupportPlayerTwo")
        );
        assert!(
            sup_plan
                .ranked
                .iter()
                .any(|c| c.id == "SupportControlledDestructionPlayer")
        );

        // 2c. Real multi-node unlock_constraint (22247 Vial of Tainted Blood requires BOTH 6475 and 8827).
        let one_prereq = Session::open_with_pack(
            BuildSpec {
                allocated_passives: vec![6475],
                ..Default::default()
            },
            Arc::clone(&pack),
        )
        .unwrap();
        assert!(
            rank_passives(&one_prereq, &[22247], LIFE, 5)
                .ranked
                .is_empty()
        );
        let both_prereqs = Session::open_with_pack(
            BuildSpec {
                allocated_passives: vec![6475, 8827],
                ..Default::default()
            },
            Arc::clone(&pack),
        )
        .unwrap();
        let unlocked_vial = rank_passives(&both_prereqs, &[22247], LIFE, 5);
        assert!(
            unlocked_vial
                .ranked
                .iter()
                .chain(&unlocked_vial.incomplete)
                .any(|c| c.id == "22247")
        );

        // 2d. Catalog & skill_detail expose rev7 metadata and filter hidden bases.
        let sup_page = search_catalog(
            &pack,
            None,
            CatalogKind::Supports,
            &CatalogQuery {
                query: "ArbitersReachWardPlayer".into(),
                ..Default::default()
            },
        );
        assert_eq!(sup_page.items.len(), 1);
        let CatalogItemDetail::Skill {
            gem_families,
            is_lineage,
            uncraftable_gem,
            ..
        } = &sup_page.items[0].detail
        else {
            panic!("expected Skill detail");
        };
        assert_eq!(gem_families, &["ArbitersReach"]);
        assert!(*is_lineage);
        assert!(*uncraftable_gem);

        let det = skill_detail(&pack, None, "ArbitersReachWardPlayer", 0, &[]).unwrap();
        assert_eq!(det.gem_families, vec!["ArbitersReach"]);
        assert!(det.is_lineage);
        assert!(det.uncraftable_gem);

        // The socket editor also needs capture provenance on inactive and zero-count groups.
        let captured = search_catalog(
            &pack,
            None,
            CatalogKind::Skills,
            &CatalogQuery {
                query: "SummonSpectrePlayer".into(),
                limit: Some(1),
                ..Default::default()
            },
        );
        assert!(matches!(
            &captured.items[0].detail,
            CatalogItemDetail::Skill { base_skill_effect: Some(parent), .. }
                if parent == "BindSpectrePlayer"
        ));

        // Passives catalog exposes anoint_only / free tags, unlock_constraint, and point grants.
        let anoint_page = search_catalog(
            &pack,
            None,
            CatalogKind::Passives,
            &CatalogQuery {
                query: "Kaom's Blessing".into(),
                tags: vec!["anoint_only".into()],
                ..Default::default()
            },
        );
        assert!(anoint_page.total >= 1);
        assert!(matches!(
            anoint_page.items[0].detail,
            CatalogItemDetail::Passive {
                is_blighted: true,
                ..
            }
        ));

        let free_page = search_catalog(
            &pack,
            None,
            CatalogKind::Passives,
            &CatalogQuery {
                query: "Sanguimancy".into(),
                tags: vec!["free".into()],
                ..Default::default()
            },
        );
        assert!(free_page.total >= 1);
        assert!(matches!(
            free_page.items[0].detail,
            CatalogItemDetail::Passive { is_free: true, .. }
        ));

        let wp_page = search_catalog(
            &pack,
            None,
            CatalogKind::Passives,
            &CatalogQuery {
                query: "Weapon Master".into(),
                ..Default::default()
            },
        );
        assert!(wp_page.items.iter().any(|it| matches!(
            it.detail,
            CatalogItemDetail::Passive {
                granted_passive_points: -100,
                weapon_passive_points: 100,
                ..
            }
        )));

        // Bases catalog excludes hidden bases while exposing max_sockets, reqs, granted_skills.
        let hidden_page = search_catalog(
            &pack,
            None,
            CatalogKind::Bases,
            &CatalogQuery {
                query: "Veridical Chain".into(),
                ..Default::default()
            },
        );
        assert_eq!(hidden_page.total, 0);
        assert!(
            pack.base_item("Metadata/Items/Amulets/FourAmuletUnique1")
                .is_some()
        );

        let sceptre_page = search_catalog(
            &pack,
            None,
            CatalogKind::Bases,
            &CatalogQuery {
                query: "Wrath Sceptre".into(),
                ..Default::default()
            },
        );
        assert_eq!(sceptre_page.total, 1);
        let CatalogItemDetail::Base {
            max_sockets,
            req_dex,
            granted_skills,
            ..
        } = &sceptre_page.items[0].detail
        else {
            panic!("expected Base detail");
        };
        assert_eq!(*max_sockets, 1);
        assert_eq!(*req_dex, 87);
        assert_eq!(granted_skills, &["FulminationPlayer"]);

        // 2e. diagnose_build reports all 4 new actionable findings.
        let mc_nodes: Vec<u32> = pack
            .passives
            .iter()
            .filter(|n| n.multiple_choice_parent == Some(16433))
            .map(|n| n.graph_id)
            .collect();
        assert_eq!(mc_nodes.len(), 2);

        let bad_build = BuildSpec {
            skill_level: Some(("BoneBlastPlayer".into(), 20)),
            linked_supports: vec![
                "ProlongedDurationSupportPlayer".into(),
                "ProlongedDurationSupportPlayerTwo".into(),
            ],
            socketed_supports: vec![
                "ArbitersReachWardPlayer".into(),
                "ArbitersReachWardPlayer".into(),
            ],
            allocated_passives: vec![3544, mc_nodes[0], mc_nodes[1]],
            active_buffs: vec![("ArcticArmourPlayer".into(), 20)],
            ..Default::default()
        };
        let diag_sess = Session::open_with_pack(bad_build.clone(), Arc::clone(&pack)).unwrap();
        let diag = diagnose_build(&diag_sess, None, None, false);
        assert!(
            diag.findings
                .iter()
                .any(|f| f.code == "duplicate_support_family")
        );
        assert!(
            diag.findings
                .iter()
                .any(|f| f.code == "duplicate_lineage_support")
        );
        assert!(
            diag.findings
                .iter()
                .any(|f| f.code == "unsatisfied_passive_unlock"
                    && f.target_ref == TargetRef::Passive { graph_id: 3544 })
        );
        assert!(
            diag.findings
                .iter()
                .any(|f| f.code == "conflicting_passive_choice")
        );
        assert!(diag.findings.iter().any(|f| {
            f.code == "missing_skill_granting_base"
                && f.target_ref
                    == TargetRef::Skill {
                        skill_id: "BoneBlastPlayer".into(),
                        group_id: None,
                    }
        }));
        // Craftable skill ArcticArmourPlayer must NOT trigger missing_skill_granting_base.
        assert!(!diag.findings.iter().any(|f| {
            f.code == "missing_skill_granting_base"
                && f.target_ref
                    == TargetRef::Skill {
                        skill_id: "ArcticArmourPlayer".into(),
                        group_id: None,
                    }
        }));

        // Equipping the granting wand clears missing_skill_granting_base for BoneBlastPlayer.
        let mut with_wand = bad_build;
        with_wand.equipped_bases.push((
            SlotKind::WeaponMain,
            "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2".into(),
        ));
        let wand_sess = Session::open_with_pack(with_wand, Arc::clone(&pack)).unwrap();
        let diag2 = diagnose_build(&wand_sess, None, None, false);
        assert!(
            !diag2
                .findings
                .iter()
                .any(|f| f.code == "missing_skill_granting_base")
        );

        // With BuildMeta skill_groups present, duplicate_support_family preserves each group_id
        // and reports conflicts independently across multiple groups.
        let gem = |skill_id: &str, is_support: bool| pobr_core::build_document::Gem {
            count: None,
            skill_id: skill_id.into(),
            gem_id: None,
            name_spec: skill_id.into(),
            level: 20,
            quality: 0,
            corrupted: false,
            enabled: true,
            stat_set_index: 0,
            is_support,
            skill_minion: None,
            pob_minion_key: None,
            skill_minion_skill: None,
        };
        let group = |id: &str, active: &str| pobr_core::build_document::SkillGroup {
            id: id.into(),
            label: id.into(),
            slot: None,
            source: None,
            enabled: true,
            include_in_full_dps: false,
            main_active_skill: 1,
            sets: None,
            gems: vec![
                gem(active, false),
                gem("ProlongedDurationSupportPlayer", true),
                gem("ProlongedDurationSupportPlayerTwo", true),
            ],
        };
        let meta = pobr_core::build_document::BuildMeta {
            skill_groups: vec![
                group("grp-main", "BoneBlastPlayer"),
                group("grp-second", "ArcticArmourPlayer"),
            ],
            ..Default::default()
        };
        let diag_meta = diagnose_build(&wand_sess, Some(&meta), None, false);
        let group_ids: Vec<_> = diag_meta
            .findings
            .iter()
            .filter(|f| f.code == "duplicate_support_family")
            .filter_map(|f| match &f.target_ref {
                TargetRef::Skill { group_id, .. } => group_id.as_deref(),
                _ => None,
            })
            .collect();
        assert_eq!(group_ids, vec!["grp-main", "grp-second"]);

        // Already-socketed Lineage support must be excluded from rank_supports candidates.
        let lineage_build = BuildSpec {
            skill_level: Some(("FireballPlayer".into(), 20)),
            socketed_supports: vec!["ArbitersReachWardPlayer".into()],
            ..Default::default()
        };
        let lineage_sess = Session::open_with_pack(lineage_build, Arc::clone(&pack)).unwrap();
        let lineage_rank = rank_supports(
            &lineage_sess,
            &[SupportCandidate::Gem {
                gem: "ArbitersReachWardPlayer".into(),
                buffs: vec![],
            }],
            MetricId::CombinedDps,
            5,
        );
        assert!(lineage_rank.ranked.is_empty());
        assert!(lineage_rank.incomplete.is_empty());
    }
}
