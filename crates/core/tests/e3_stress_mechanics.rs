//! E3 mechanics, batch isolation and coverage gates.

pub mod common;
use common::{approx, eval_build, item_pkt, jewellery, main_hand, skill_pkt};
use pobr_core::{
    BuildPatch, BuildSpec, ConditionKey, DualWieldMode, MetricId::*, ScenarioInput, ScenarioVar,
    Session, SkillSetInput, SlotKind, SourceInstanceId, StatOrigin, TriggerSpec, WeaponSpec,
};

fn dual_wield(dual_wield_mode: DualWieldMode, off_hand_aps: f64) -> BuildSpec {
    BuildSpec {
        dual_wield_mode,
        weapons: vec![
            main_hand(100., 1., 5.),
            WeaponSpec {
                slot: SlotKind::WeaponOff,
                ..main_hand(100., off_hand_aps, 5.)
            },
        ],
        ..Default::default()
    }
}

#[test]
fn e3_case1_local_vs_global_attack_speed_and_hand_isolation() {
    let build = BuildSpec {
        packets: vec![
            item_pkt(
                "mh",
                SlotKind::WeaponMain,
                &[("local_attack_speed_+%", 20.0, true)],
            ),
            jewellery("ring1", &[("attack_speed_+%", 10.0)]),
        ],
        ..dual_wield(DualWieldMode::Simultaneous, 1.)
    };
    let values = common::complete_metrics(eval_build(build, &[CombinedAps]));
    // MH = 1.2 * 1.1 = 1.32, OH = 1.0 * 1.1 = 1.10 -> simultaneous mean = 1.21
    approx(values[&CombinedAps], 1.21);
}

#[test]
fn e3_case2_dual_wield_alternating_vs_simultaneous_cadence() {
    let alt = eval_build(
        dual_wield(DualWieldMode::Alternating, 3.),
        &[MainHandAps, OffHandAps, CombinedAps],
    );
    approx(alt.metrics[&MainHandAps], 0.75);
    approx(alt.metrics[&OffHandAps], 0.75);
    approx(alt.metrics[&CombinedAps], 1.50);

    let sim = eval_build(dual_wield(DualWieldMode::Simultaneous, 3.), &[CombinedAps]);
    approx(sim.metrics[&CombinedAps], 2.00);
}

#[test]
fn e3_case3_dual_wield_poison_cap_competition() {
    let weapon = |slot, base_poison_dps, ignore_poison_cap| WeaponSpec {
        slot,
        base_poison_dps,
        ignore_poison_cap,
        ..main_hand(0., 1., 5.)
    };
    for (ignore_cap, expected) in [(false, 100.0), (true, 140.0)] {
        let mut build = BuildSpec {
            weapons: vec![
                weapon(SlotKind::WeaponMain, 100.0, false),
                weapon(SlotKind::WeaponOff, 40.0, ignore_cap),
            ],
            ..Default::default()
        };
        let dps = |b| eval_build(b, &[PoisonDps]).metrics[&PoisonDps];
        approx(dps(build.clone()), expected);
        build.scenario.enemy_resists[pobr_core::DamageType::Chaos.idx()] = 50.;
        common::add_stat(&mut build, "speed", "faster_poison_%", 20.);
        approx(dps(build.clone()), expected * 1.2 * 0.5);
        common::add_stat(&mut build, "blocked", "deal_no_damage_over_time", 1.);
        approx(dps(build), 0.);
    }
}

#[test]
fn both_hands_fill_the_same_poison_limit() {
    use DualWieldMode::{Alternating, Simultaneous};
    // At 1 APS for four seconds, alternating hands supply two 20 and two 12 DPS rolls.
    for (mode, extra, bypass, stacks, dps) in [
        (Alternating, 2., false, 3., 52.),
        (Alternating, 4., false, 4., 64.),
        (Simultaneous, 3., false, 4., 80.),
        (Alternating, 0., true, 3., 44.),
    ] {
        let mut b = dual_wield(mode, 1.);
        let off = &mut b.weapons[1];
        off.base_phys_min = 60.;
        off.base_phys_max = 60.;
        off.ignore_poison_cap = bypass;
        common::add_stat(&mut b, "chance", "global_poison_on_hit", 1.);
        common::add_stat(&mut b, "limit", common::EXTRA_POISON_STACKS, extra);
        let r = eval_build(b, &[PoisonDps]);
        approx(r.skill_use["poison_active_stacks"], stacks);
        approx(r.skill_use["poison_dps_per_stack"], dps / stacks);
        approx(common::complete_metrics(r)[&PoisonDps], dps);
    }
}

#[test]
fn both_hands_build_flammability_on_the_same_target() {
    use DualWieldMode::{Alternating, Simultaneous};
    // At 2% per hit, eight hits give 16% and sustain 5 × 0.16 Ignites.
    for (mode, sustained, rate, chance, dps) in [
        (Alternating, true, None, 0.16, 16.),
        (Simultaneous, true, None, 0.32, 20.),
        (Simultaneous, false, None, 0.02, 0.4),
        (Simultaneous, false, Some(0.), 0.02, 0.),
    ] {
        let mut b = dual_wield(mode, 1.);
        b.hit_rate_override = rate;
        for w in &mut b.weapons {
            w.base_crit_pct = 0.;
        }
        b.scenario.apply_crit_average = sustained;
        b.scenario.enemy_ailment_threshold = Some(1000.);
        common::add_stat(&mut b, "source", "all_damage_can_ignite", 1.);
        common::assert_values(b, [(IgniteChance, chance), (IgniteDps, dps)]);
    }
}

#[test]
fn e3_case4_server_tick_cooldown_quantization_and_shared_competition() {
    let trigger = |id: &str, source_trigger_rate| TriggerSpec {
        skill_id: id.into(),
        cooldown_s: 0.10, // 4 ticks = 0.132s -> 7.5757.../s
        source_trigger_rate,
    };
    let run = |triggers| {
        let build = BuildSpec {
            triggers,
            ..Default::default()
        };
        eval_build(build, &[TotalTriggerRate])
    };
    let single = run(vec![trigger("spark", 20.0)]);
    approx(single.metrics[&TotalTriggerRate], 1.0 / 0.132);

    let shared = run(vec![trigger("spark", 10.0), trigger("arc", 10.0)]);
    approx(shared.metrics[&TotalTriggerRate], 10.0);
    approx(shared.trigger_rates["spark"], 5.0);
    approx(shared.trigger_rates["arc"], 5.0);
}

#[test]
fn e3_case5_chaos_double_es_loss_and_exemption() {
    for (exempt, absorbed, taken) in [(false, 50.0, 50.0), (true, 100.0, 0.0)] {
        let build = BuildSpec {
            base_es: 100.0,
            scenario: ScenarioInput {
                incoming_chaos_hit: 100.0,
                chaos_no_double_es_loss: exempt,
                ..Default::default()
            },
            ..Default::default()
        };
        let report = eval_build(build, &[ChaosEsAbsorbed, ChaosLifeTaken]);
        approx(report.metrics[&ChaosEsAbsorbed], absorbed);
        approx(report.metrics[&ChaosLifeTaken], taken);
    }
}

#[test]
fn e3_case6_frostfire_grouped_additive_more_and_guard_cases() {
    let build = BuildSpec {
        base_ignite_dps: 100.0,
        packets: vec![skill_pkt(
            "frostfire",
            "SupportFrostfirePlayer",
            &[
                ("ignite_effect_+%_final_against_frozen_enemies", 25.0),
                (
                    "support_frostfire_ignite_effect_+%_final_per_freeze_consumption",
                    25.0,
                ),
            ],
        )],
        ..Default::default()
    };
    let sess = Session::open(build).unwrap();
    let patches = [(true, 1.), (false, 1.), (true, 1.5), (true, 0.)].map(|(frozen, value)| {
        let enable = |condition| BuildPatch::SetCondition {
            condition,
            active: true,
        };
        let mut row = vec![enable(ConditionKey::EffectiveMode)];
        if frozen {
            row.push(enable(ConditionKey::EnemyFrozen));
        }
        row.push(BuildPatch::SetScenarioVar {
            var: ScenarioVar::FreezeConsumed,
            value,
        });
        row
    });
    let batch = sess.eval_batch(&patches, &[IgniteMult, IgniteDps]).unwrap();
    approx(batch.metric(0, 0), 1.50);
    approx(batch.metric(0, 1), 150.0);
    approx(batch.metric(1, 0), 1.00);
    approx(batch.metric(2, 0), 1.00);
    approx(batch.metric(3, 0), 1.00);
}

#[test]
fn e3_case7_dark_effigy_plugin_non_bootstrapping_and_panel_mode() {
    let mut build = BuildSpec {
        skill_can_poison: true,
        packets: vec![skill_pkt(
            "dark_effigy",
            "DarkEffigyPlayer",
            &[("dark_effigy_fires_projectile_per_chaos_dot_on_enemy", 1.0)],
        )],
        ..Default::default()
    };

    let zero = eval_build(build.clone(), &[ProjectileCount, CombinedDps]);
    approx(zero.metrics[&ProjectileCount], 0.0);
    approx(zero.metrics[&CombinedDps], 0.0);

    common::add_stat(&mut build, "poison", "base_chance_to_poison_on_hit_%", 100.);
    let idle = eval_build(build.clone(), &[PoisonDps, CombinedDps]);
    approx(idle.metrics[&PoisonDps], 0.);
    approx(idle.metrics[&CombinedDps], 0.);

    for (dots, explicit_enemy_poisoned, is_panel_mode, expected) in [
        (2, None, false, 2.0),
        (1, Some(false), false, 1.0),
        (0, None, true, 1.0),
    ] {
        build.scenario = ScenarioInput {
            existing_chaos_dot_types: vec!["contagion".into(); dots],
            explicit_enemy_poisoned,
            is_panel_mode,
            ..Default::default()
        };
        let report = eval_build(build.clone(), &[ProjectileCount]);
        approx(report.metrics[&ProjectileCount], expected);
    }
}

#[test]
fn e3_case8_rally_cross_actor_snapshot_reads_settled_main_hand_only() {
    let build = BuildSpec {
        weapons: vec![main_hand(100., 1., 5.)],
        packets: vec![
            item_pkt(
                "mh",
                SlotKind::WeaponMain,
                &[("local_physical_damage_+%", 50.0, true)],
            ),
            skill_pkt(
                "rally",
                "RallyingCryPlayer",
                &[(
                    "rally_allies_in_presence_gain_%_of_main_hand_weapon_damage",
                    20.0,
                )],
            ),
        ],
        ..Default::default()
    };
    let rep = eval_build(
        build,
        &[
            MainHandAvgHit,
            AllyInPresenceBonusDamage,
            AllyOutOfPresenceBonusDamage,
        ],
    );
    approx(rep.metrics[&MainHandAvgHit], 150.0);
    approx(rep.metrics[&AllyInPresenceBonusDamage], 30.0);
    approx(rep.metrics[&AllyOutOfPresenceBonusDamage], 0.0);
}

#[test]
fn e3_case9_blood_nova_subset_ignored_filters_inherited_but_preserves_authored() {
    let build = BuildSpec {
        skill_set: Some(SkillSetInput {
            effect_id: "TriggeredBloodNovaFromLifeFlaskPlayer".into(),
            set_id: "ground_subset".into(),
            authored_stats: vec![("active_skill_base_radius_+_metres".into(), 16.0)],
            inherited_stats: vec![
                ("active_skill_base_radius_+_metres".into(), 25.0),
                ("blood_nova_life_cost_to_hit".into(), 100.0),
                ("is_area_damage".into(), 1.0),
            ],
            ignored_stats: vec![
                "active_skill_base_radius_+_metres".into(),
                "blood_nova_life_cost_to_hit".into(),
            ],
        }),
        ..Default::default()
    };
    let rep = eval_build(build, &[CombinedDps]);
    assert_eq!(
        rep.active_skill_stats
            .get("active_skill_base_radius_+_metres"),
        Some(&(16.0, StatOrigin::Authored))
    );
    assert!(
        !rep.active_skill_stats
            .contains_key("blood_nova_life_cost_to_hit")
    );
    assert_eq!(
        rep.active_skill_stats.get("is_area_damage"),
        Some(&(1.0, StatOrigin::Inherited))
    );
}

#[test]
fn e3_eval_batch_propagates_incomplete_gate_without_polluting_neighbors() {
    let sess = Session::open(BuildSpec::default()).unwrap();
    let patches = [
        jewellery("clean", &[("damage_+%", 50.0)]),
        jewellery(
            "dirty",
            &[("damage_+%", 100.0), ("unmodeled_future_stat", 10.0)],
        ),
        jewellery("clean2", &[("damage_+%", 20.0)]),
    ]
    .map(|packet| vec![BuildPatch::AddPacket { packet }]);
    let batch = sess.eval_batch(&patches, &[CombinedDps]).unwrap();
    assert_eq!(batch.complete, vec![true, false, true]);
    assert_eq!(batch.unsupported_counts, vec![0, 1, 0]);
    approx(batch.metric(0, 0), 337.5);
    approx(batch.metric(2, 0), 270.0);
}

#[test]
fn skill_batches_project_hits_separately_and_keep_source_slots_on_the_baseline() {
    let session = Session::open(BuildSpec {
        weapons: vec![WeaponSpec {
            base_poison_dps: 40.0,
            ..main_hand(100., 1., 5.)
        }],
        packets: vec![jewellery("ring", &[("base_maximum_life", 50.0)])],
        ..Default::default()
    })
    .unwrap();
    let metrics = [HitDps, PoisonDps, CombinedDps];
    let report = session.eval_with_sources(&metrics);
    approx(report.source_stats["ring"][0].value, 50.0);
    let skill = serde_json::from_str(r#"{"op":"set_skill_group","skill_level":["Test",20],"skill_quality":5,"skill_set_index":1,"linked_supports":["A"],"linked_support_levels":[["A",2]],"has_squire":false}"#).unwrap();
    let batch = session
        .eval_batch(&[vec![skill], vec![]], &metrics)
        .unwrap();
    assert_eq!(batch.complete, [false, true]);
    approx(batch.metric(1, 0), 100.0);
    approx(batch.metric(1, 1), 40.0);
    approx(batch.metric(1, 2), 140.0);
    assert!(session.build().skill_level.is_none());
}

#[test]
fn issue_comparison_preserves_multiplicity_ambiguity_and_source_identity() {
    use pobr_core::{CoverageGate, UnsupportedEntry};
    let issue = UnsupportedEntry::new("one", "stat", 1.0, "missing");
    let before = CoverageGate {
        unsupported: vec![issue.clone()],
        ambiguous: vec!["line".into()],
        ..Default::default()
    };
    let mut after = before.clone();
    assert_eq!(after.added_since(&before), 0);
    after.unsupported.push(issue);
    after.ambiguous.push("line".into());
    assert_eq!(after.added_since(&before), 2);
    after
        .unsupported
        .iter_mut()
        .for_each(|u| u.instance_id = SourceInstanceId("other".into()));
    assert_eq!(after.added_since(&before), 3);
}

#[test]
fn build_input_rejects_foreign_documents_and_misspellings() {
    for invalid in [
        r#"{"name":"plan","passives":[]}"#,
        r#"{"build":{"base_life":12345}}"#,
        r#"{"level":75,"base_lfie":12345}"#,
        r#"{"scenario":{"conditions":["always"]}}"#,
    ] {
        assert!(serde_json::from_str::<BuildSpec>(invalid).is_err());
    }
    let b: BuildSpec = serde_json::from_str(r#"{"base_life":12345}"#).unwrap();
    approx(b.base_life, 12345.0);
    assert_eq!(
        serde_json::from_value::<BuildSpec>(serde_json::to_value(&b).unwrap()).unwrap(),
        b
    );
}

#[test]
fn charge_limits_follow_routed_modifiers_and_manual_counts_override_them() {
    use pobr_core::ScenarioSource::{Derived, Explicit};
    let mut b = common::physical(100.);
    b.use_max_charges[1] = true;
    // Old imports saved a provisional 3 alongside the "use maximum" flag.
    common::set_var(&mut b, ScenarioVar::FrenzyCharges, 3.);
    common::add_stat(&mut b, "limit", "max_frenzy_charges", 2.);
    common::add_passives(
        &mut b,
        "cold",
        &[
            ("minimum_added_cold_damage_per_frenzy_charge", 10.),
            ("maximum_added_cold_damage_per_frenzy_charge", 10.),
        ],
    );
    let metrics = [MaxFrenzyCharges, MainHandAvgHit];
    let manual = |value| BuildPatch::SetScenarioVar {
        var: ScenarioVar::FrenzyCharges,
        value,
    };
    for session in [
        Session::open(b.clone()).unwrap(),
        Session::open_with_pack(b, common::load_pack()).unwrap(),
    ] {
        let r = common::checked(session.eval_with_sources(&metrics));
        assert_eq!(r.scenario_sources[&ScenarioVar::FrenzyCharges], Derived);
        approx(r.metrics[&MaxFrenzyCharges], 5.);
        approx(r.metrics[&MainHandAvgHit], 150.);
        let fixed = common::checked(session.eval_patched(&[manual(3.)], &metrics));
        assert_eq!(
            fixed.scenario_sources[&ScenarioVar::FrenzyCharges],
            Explicit
        );
        approx(fixed.metrics[&MainHandAvgHit], 130.);
        let batch = session
            .eval_batch(
                &[
                    vec![manual(0.)],
                    vec![BuildPatch::RemovePacket {
                        instance_id: SourceInstanceId("limit".into()),
                    }],
                    vec![],
                ],
                &metrics,
            )
            .unwrap();
        assert_eq!(batch.values, [5., 100., 3., 130., 5., 150.]);
        assert!(batch.complete.iter().all(|&ok| ok));
    }
}

#[test]
fn manual_charge_overrides_only_disable_the_edited_maximum() {
    let mut session = Session::open(BuildSpec {
        use_max_charges: [true; 3],
        ..Default::default()
    })
    .unwrap();
    for (i, var) in [
        ScenarioVar::PowerCharges,
        ScenarioVar::FrenzyCharges,
        ScenarioVar::EnduranceCharges,
    ]
    .into_iter()
    .enumerate()
    {
        session.apply_patch(&BuildPatch::SetScenarioVar { var, value: 0.0 });
        assert_eq!(
            session.build().use_max_charges,
            std::array::from_fn(|j| j > i)
        );
    }
}

#[test]
fn ablation_preserves_sibling_slots_and_removes_dependent_metadata() {
    let mut session = Session::open(BuildSpec {
        equipped_bases: vec![
            (SlotKind::Jewellery, "A".into()),
            (SlotKind::Jewellery, "B".into()),
        ],
        linked_supports: vec!["S".into()],
        linked_support_levels: vec![("S".into(), 5)],
        active_buffs: vec![("B".into(), 10)],
        active_buff_qualities: vec![("B".into(), 20)],
        active_buff_supports: vec![("B".into(), "X".into())],
        socketed_jewels: vec![(42, vec![])],
        socketed_jewel_anoints: vec![(42, vec![11])],
        radius_jewel_grants: vec![(42, 840, true, "damage_+%".into(), 5.0)],
        life_reserved_groups: vec![("B".into(), 10, vec!["X".into()])],
        ..Default::default()
    })
    .unwrap();
    for patch in [
        BuildPatch::UnequipBaseAt { index: 1 },
        BuildPatch::RemoveLinkedSupport { id: "S".into() },
        BuildPatch::RemoveBuff { id: "B".into() },
        BuildPatch::RemoveJewel { graph_id: 42 },
    ] {
        session.apply_patch(&patch);
    }
    assert_eq!(
        session.build(),
        &BuildSpec {
            equipped_bases: vec![(SlotKind::Jewellery, "A".into())],
            ..Default::default()
        }
    );
}
