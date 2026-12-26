//! E3 verification: all 9 Codex stress mechanics + eval_batch isolation & coverage honesty.

use pobr_core::{
    BuildPatch, BuildSpec, ConditionKey, DualWieldMode, MetricId, Provenance, ScenarioInput,
    ScenarioVar, Session, SkillSetInput, SlotKind, SourceDomain, SourceInstanceId, SourcePacket,
    StatOrigin, StatSlot, TriggerSpec, WeaponSpec,
};

fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "expected {b}, got {a}");
}

fn weapon(slot: SlotKind, dmg: f64, aps: f64, poison_dps: f64, ignore_cap: bool) -> WeaponSpec {
    WeaponSpec {
        slot,
        base_phys_min: dmg,
        base_phys_max: dmg,
        base_aps: aps,
        base_crit_pct: 5.0,
        ignore_poison_cap: ignore_cap,
        base_poison_dps: poison_dps,
    }
}

fn item_packet(id: &str, slot: SlotKind, slots: &[(&str, f64, bool)]) -> SourcePacket {
    SourcePacket {
        instance_id: SourceInstanceId(id.into()),
        domain: SourceDomain::Item {
            slot,
            is_local_section: false,
        },
        slots: slots
            .iter()
            .map(|&(s, v, l)| StatSlot {
                stat_id: s.into(),
                value: v,
                is_local: l,
            })
            .collect(),
        provenance: Provenance::default(),
    }
}

fn skill_packet(id: &str, effect: &str, slots: &[(&str, f64)]) -> SourcePacket {
    SourcePacket {
        instance_id: SourceInstanceId(id.into()),
        domain: SourceDomain::Skill {
            effect_id: effect.into(),
            set_id: effect.into(),
        },
        slots: slots
            .iter()
            .map(|&(s, v)| StatSlot {
                stat_id: s.into(),
                value: v,
                is_local: false,
            })
            .collect(),
        provenance: Provenance::default(),
    }
}

#[test]
fn e3_case1_local_vs_global_attack_speed_and_hand_isolation() {
    let build = BuildSpec {
        dual_wield_mode: DualWieldMode::Simultaneous,
        weapons: vec![
            weapon(SlotKind::WeaponMain, 100.0, 1.0, 0.0, false),
            weapon(SlotKind::WeaponOff, 100.0, 1.0, 0.0, false),
        ],
        packets: vec![
            item_packet(
                "mh",
                SlotKind::WeaponMain,
                &[("local_attack_speed_+%", 20.0, true)],
            ),
            item_packet(
                "ring1",
                SlotKind::Jewellery,
                &[("attack_speed_+%", 10.0, false)],
            ),
        ],
        ..Default::default()
    };
    let rep = Session::open(build).unwrap().eval(&[MetricId::CombinedAps]);
    // MH = 1.2 * 1.1 = 1.32, OH = 1.0 * 1.1 = 1.10 -> simultaneous mean = 1.21
    approx(rep.metrics[&MetricId::CombinedAps], 1.21);
    assert!(rep.complete);
}

#[test]
fn e3_case2_dual_wield_alternating_vs_simultaneous_cadence() {
    let weapons = vec![
        weapon(SlotKind::WeaponMain, 100.0, 1.0, 0.0, false),
        weapon(SlotKind::WeaponOff, 100.0, 3.0, 0.0, false),
    ];
    let alt = Session::open(BuildSpec {
        dual_wield_mode: DualWieldMode::Alternating,
        weapons: weapons.clone(),
        ..Default::default()
    })
    .unwrap()
    .eval(&[
        MetricId::MainHandAps,
        MetricId::OffHandAps,
        MetricId::CombinedAps,
    ]);
    approx(alt.metrics[&MetricId::MainHandAps], 0.75);
    approx(alt.metrics[&MetricId::OffHandAps], 0.75);
    approx(alt.metrics[&MetricId::CombinedAps], 1.50);

    let sim = Session::open(BuildSpec {
        dual_wield_mode: DualWieldMode::Simultaneous,
        weapons,
        ..Default::default()
    })
    .unwrap()
    .eval(&[MetricId::CombinedAps]);
    approx(sim.metrics[&MetricId::CombinedAps], 2.00);
}

#[test]
fn e3_case3_dual_wield_poison_cap_competition() {
    let capped = Session::open(BuildSpec {
        weapons: vec![
            weapon(SlotKind::WeaponMain, 0.0, 1.0, 100.0, false),
            weapon(SlotKind::WeaponOff, 0.0, 1.0, 40.0, false),
        ],
        ..Default::default()
    })
    .unwrap()
    .eval(&[MetricId::PoisonDps]);
    approx(capped.metrics[&MetricId::PoisonDps], 100.0);

    let uncapped = Session::open(BuildSpec {
        weapons: vec![
            weapon(SlotKind::WeaponMain, 0.0, 1.0, 100.0, false),
            weapon(SlotKind::WeaponOff, 0.0, 1.0, 40.0, true),
        ],
        ..Default::default()
    })
    .unwrap()
    .eval(&[MetricId::PoisonDps]);
    approx(uncapped.metrics[&MetricId::PoisonDps], 140.0);
}

#[test]
fn e3_case4_server_tick_cooldown_quantization_and_shared_competition() {
    let single = Session::open(BuildSpec {
        triggers: vec![TriggerSpec {
            skill_id: "spark".into(),
            cooldown_s: 0.10, // 4 ticks = 0.132s -> 7.5757.../s
            source_trigger_rate: 20.0,
        }],
        ..Default::default()
    })
    .unwrap()
    .eval(&[MetricId::TotalTriggerRate]);
    approx(single.metrics[&MetricId::TotalTriggerRate], 1.0 / 0.132);

    let shared = Session::open(BuildSpec {
        triggers: vec![
            TriggerSpec {
                skill_id: "spark".into(),
                cooldown_s: 0.10,
                source_trigger_rate: 10.0,
            },
            TriggerSpec {
                skill_id: "arc".into(),
                cooldown_s: 0.10,
                source_trigger_rate: 10.0,
            },
        ],
        ..Default::default()
    })
    .unwrap()
    .eval(&[MetricId::TotalTriggerRate]);
    approx(shared.metrics[&MetricId::TotalTriggerRate], 10.0);
    approx(shared.trigger_rates["spark"], 5.0);
    approx(shared.trigger_rates["arc"], 5.0);
}

#[test]
fn e3_case5_chaos_double_es_loss_and_exemption() {
    let def = Session::open(BuildSpec {
        base_es: 100.0,
        scenario: ScenarioInput {
            incoming_chaos_hit: 100.0,
            ..Default::default()
        },
        ..Default::default()
    })
    .unwrap()
    .eval(&[MetricId::ChaosEsAbsorbed, MetricId::ChaosLifeTaken]);
    approx(def.metrics[&MetricId::ChaosEsAbsorbed], 50.0);
    approx(def.metrics[&MetricId::ChaosLifeTaken], 50.0);

    let exempt = Session::open(BuildSpec {
        base_es: 100.0,
        scenario: ScenarioInput {
            incoming_chaos_hit: 100.0,
            chaos_no_double_es_loss: true,
            ..Default::default()
        },
        ..Default::default()
    })
    .unwrap()
    .eval(&[MetricId::ChaosEsAbsorbed, MetricId::ChaosLifeTaken]);
    approx(exempt.metrics[&MetricId::ChaosEsAbsorbed], 100.0);
    approx(exempt.metrics[&MetricId::ChaosLifeTaken], 0.0);
}

#[test]
fn e3_case6_frostfire_grouped_additive_more_and_guard_cases() {
    let build = BuildSpec {
        base_ignite_dps: 100.0,
        packets: vec![skill_packet(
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
    let batch = sess
        .eval_batch(
            &[
                vec![
                    BuildPatch::SetCondition {
                        condition: ConditionKey::EffectiveMode,
                        active: true,
                    },
                    BuildPatch::SetCondition {
                        condition: ConditionKey::EnemyFrozen,
                        active: true,
                    },
                    BuildPatch::SetScenarioVar {
                        var: ScenarioVar::FreezeConsumed,
                        value: 1.0,
                    },
                ],
                vec![
                    BuildPatch::SetCondition {
                        condition: ConditionKey::EffectiveMode,
                        active: true,
                    },
                    BuildPatch::SetScenarioVar {
                        var: ScenarioVar::FreezeConsumed,
                        value: 1.0,
                    },
                ],
                vec![
                    BuildPatch::SetCondition {
                        condition: ConditionKey::EffectiveMode,
                        active: true,
                    },
                    BuildPatch::SetCondition {
                        condition: ConditionKey::EnemyFrozen,
                        active: true,
                    },
                    BuildPatch::SetScenarioVar {
                        var: ScenarioVar::FreezeConsumed,
                        value: 1.5,
                    },
                ],
                vec![
                    BuildPatch::SetCondition {
                        condition: ConditionKey::EffectiveMode,
                        active: true,
                    },
                    BuildPatch::SetCondition {
                        condition: ConditionKey::EnemyFrozen,
                        active: true,
                    },
                    BuildPatch::SetScenarioVar {
                        var: ScenarioVar::FreezeConsumed,
                        value: 0.0,
                    },
                ],
            ],
            &[MetricId::IgniteMult, MetricId::IgniteDps],
        )
        .unwrap();
    approx(batch.metric(0, 0), 1.50);
    approx(batch.metric(0, 1), 150.0);
    approx(batch.metric(1, 0), 1.00);
    approx(batch.metric(2, 0), 1.00);
    approx(batch.metric(3, 0), 1.00);
}

#[test]
fn e3_case7_dark_effigy_plugin_non_bootstrapping_and_panel_mode() {
    let base = BuildSpec {
        skill_can_poison: true,
        packets: vec![skill_packet(
            "dark_effigy",
            "DarkEffigyPlayer",
            &[("dark_effigy_fires_projectile_per_chaos_dot_on_enemy", 1.0)],
        )],
        ..Default::default()
    };

    let zero = Session::open(base.clone())
        .unwrap()
        .eval(&[MetricId::ProjectileCount, MetricId::CombinedDps]);
    approx(zero.metrics[&MetricId::ProjectileCount], 0.0);
    approx(zero.metrics[&MetricId::CombinedDps], 0.0);

    let with_dot = Session::open(BuildSpec {
        scenario: ScenarioInput {
            existing_chaos_dot_types: vec!["contagion".into(), "contagion".into()],
            ..Default::default()
        },
        ..base.clone()
    })
    .unwrap()
    .eval(&[MetricId::ProjectileCount]);
    approx(with_dot.metrics[&MetricId::ProjectileCount], 2.0);

    let no_poison = Session::open(BuildSpec {
        scenario: ScenarioInput {
            existing_chaos_dot_types: vec!["contagion".into()],
            explicit_enemy_poisoned: Some(false),
            ..Default::default()
        },
        ..base.clone()
    })
    .unwrap()
    .eval(&[MetricId::ProjectileCount]);
    approx(no_poison.metrics[&MetricId::ProjectileCount], 1.0);

    let panel = Session::open(BuildSpec {
        scenario: ScenarioInput {
            is_panel_mode: true,
            ..Default::default()
        },
        ..base
    })
    .unwrap()
    .eval(&[MetricId::ProjectileCount]);
    approx(panel.metrics[&MetricId::ProjectileCount], 1.0);
}

#[test]
fn e3_case8_rally_cross_actor_snapshot_reads_settled_main_hand_only() {
    let build = BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 1.0, 0.0, false)],
        packets: vec![
            item_packet(
                "mh",
                SlotKind::WeaponMain,
                &[("local_physical_damage_+%", 50.0, true)],
            ),
            skill_packet(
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
    let rep = Session::open(build).unwrap().eval(&[
        MetricId::MainHandAvgHit,
        MetricId::AllyInPresenceBonusDamage,
        MetricId::AllyOutOfPresenceBonusDamage,
    ]);
    approx(rep.metrics[&MetricId::MainHandAvgHit], 150.0);
    approx(rep.metrics[&MetricId::AllyInPresenceBonusDamage], 30.0);
    approx(rep.metrics[&MetricId::AllyOutOfPresenceBonusDamage], 0.0);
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
    let rep = Session::open(build).unwrap().eval(&[MetricId::CombinedDps]);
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
    let batch = sess
        .eval_batch(
            &[
                vec![BuildPatch::AddPacket {
                    packet: item_packet(
                        "clean",
                        SlotKind::Jewellery,
                        &[("damage_+%", 50.0, false)],
                    ),
                }],
                vec![BuildPatch::AddPacket {
                    packet: item_packet(
                        "dirty",
                        SlotKind::Jewellery,
                        &[
                            ("damage_+%", 100.0, false),
                            ("unmodeled_future_stat", 10.0, false),
                        ],
                    ),
                }],
                vec![BuildPatch::AddPacket {
                    packet: item_packet(
                        "clean2",
                        SlotKind::Jewellery,
                        &[("damage_+%", 20.0, false)],
                    ),
                }],
            ],
            &[MetricId::CombinedDps],
        )
        .unwrap();
    assert_eq!(batch.complete, vec![true, false, true]);
    assert_eq!(batch.unsupported_counts, vec![0, 1, 0]);
    approx(batch.metric(0, 0), 337.5);
    approx(batch.metric(2, 0), 270.0);
}

#[test]
fn skill_batches_project_hits_separately_and_keep_source_slots_on_the_baseline() {
    let session = Session::open(BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 1.0, 40.0, false)],
        packets: vec![item_packet(
            "ring",
            SlotKind::Jewellery,
            &[("base_maximum_life", 50.0, false)],
        )],
        ..Default::default()
    })
    .unwrap();
    let metrics = [MetricId::HitDps, MetricId::PoisonDps, MetricId::CombinedDps];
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
