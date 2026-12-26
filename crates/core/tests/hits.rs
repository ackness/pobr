//! Counterexample regression suite for hit settlement, PoE2 two-phase conversion,
//! non-recursive gain-as-extra, zero-floored penetration, and honest support gating.

pub mod common;
use MetricId::*;
use common::{
    approx_strict as approx, assert_rejected, eval_build, eval_pack, item_pkt, load_pack,
    passive_pkt,
};
use std::sync::Arc;

use pobr_core::{
    BuildSpec, ConditionKey, MetricId, Provenance, ScenarioInput, ScenarioVar, Session, SlotKind,
    SourceDomain, SourceInstanceId, SourcePacket, SpellSpec, StatSlot, WeaponSpec,
};

fn weapon(slot: SlotKind, min: f64, max: f64) -> WeaponSpec {
    WeaponSpec {
        slot,
        base_phys_min: min,
        base_phys_max: max,
        base_aps: 1.0,
        base_crit_pct: 0.0,
        ..Default::default()
    }
}

fn physical_hit(id: &str, stats: &[(&str, f64)], expected: f64) {
    let build = BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 100.0)],
        packets: vec![passive_pkt(id, stats)],
        ..Default::default()
    };
    let r = eval_build(build, &[MainHandAvgHit]);
    assert!(r.complete, "{id}: {:?}", r.coverage_gate);
    approx(r.metrics[&MainHandAvgHit], expected);
}

#[test]
fn skill_then_global_conversion_uses_phase_inputs_and_never_loops() {
    // 1. Skill 40% Phys->Fire leaves 60 Phys; global 50% Phys->Fire takes 30 of those 60 (total 70 Fire, 30 Phys).
    // With 100% Fire inc and 0% Phys inc: 30 * 1 + 70 * 2 = 170.
    physical_hit(
        "conv",
        &[
            (
                "active_skill_base_physical_damage_%_to_convert_to_fire",
                40.0,
            ),
            ("non_skill_base_physical_damage_%_to_convert_to_fire", 50.0),
            ("fire_damage_+%", 100.0),
        ],
        170.0,
    );

    // 2. Skill 50% Phys->Cold chains into global 50% Cold->Fire -> 50 Phys, 25 Cold, 25 Fire.
    // With 100% Fire inc: 50 + 25 + 25 * 2 = 125.
    physical_hit(
        "chain",
        &[
            (
                "active_skill_base_physical_damage_%_to_convert_to_cold",
                50.0,
            ),
            ("non_skill_base_cold_damage_%_to_convert_to_fire", 50.0),
            ("fire_damage_+%", 100.0),
        ],
        125.0,
    );

    // 3. Global-only Phys->Cold 50% + Cold->Fire 50% does NOT chain inside phase 2:
    // result stays 50 Phys, 50 Cold, 0 Fire -> with 100% Fire inc, hit stays 100.
    physical_hit(
        "no_chain",
        &[
            ("non_skill_base_physical_damage_%_to_convert_to_cold", 50.0),
            ("non_skill_base_cold_damage_%_to_convert_to_fire", 50.0),
            ("fire_damage_+%", 100.0),
        ],
        100.0,
    );

    // 4. Reverse direction (Fire->Cold 100% in skill phase) works and ignores Fire inc.
    let reverse = BuildSpec {
        spell_base: Some(SpellSpec {
            base_fire: 100.0,
            base_cast_rate: 1.0,
            ..Default::default()
        }),
        packets: vec![passive_pkt(
            "rev",
            &[
                ("active_skill_fire_damage_%_to_convert_to_cold", 100.0),
                ("fire_damage_+%", 100.0),
                ("cold_damage_+%", 50.0),
            ],
        )],
        ..Default::default()
    };
    let r = eval_build(reverse, &[MainHandAvgHit]);
    assert!(r.complete);
    approx(r.metrics[&MainHandAvgHit], 150.0);

    // 5. Over-100% skill conversion leaves 0 Phys for global conversion (not additive).
    physical_hit(
        "over",
        &[
            (
                "active_skill_base_physical_damage_%_to_convert_to_fire",
                100.0,
            ),
            (
                "active_skill_base_physical_damage_%_to_convert_to_cold",
                50.0,
            ),
            ("base_physical_damage_%_to_convert_to_lightning", 100.0),
            ("lightning_damage_+%", 500.0),
        ],
        100.0,
    );
}

#[test]
fn gain_as_extra_has_no_double_application_or_recursion() {
    // 1. 100% Phys->Lightning + 10% All gain as Fire must grant 10 Fire (not 20).
    physical_hit(
        "nd",
        &[
            (
                "active_skill_base_physical_damage_%_to_convert_to_lightning",
                100.0,
            ),
            ("non_skill_base_all_damage_%_to_gain_as_fire", 10.0),
        ],
        110.0,
    );

    // 2. 100% Phys->Fire + 25% Phys gain as Cold must grant 0 Cold (Phys is already 0 post-conversion).
    physical_hit(
        "npcg",
        &[
            (
                "active_skill_base_physical_damage_%_to_convert_to_fire",
                100.0,
            ),
            ("non_skill_base_physical_damage_%_to_gain_as_cold", 25.0),
        ],
        100.0,
    );

    // 3. 20% Phys gain as Fire + 50% All gain as Cold: Cold gains from original 100 Phys (50), not from gained 20 Fire.
    physical_hit(
        "nr",
        &[
            ("non_skill_base_physical_damage_%_to_gain_as_fire", 20.0),
            ("non_skill_base_all_damage_%_to_gain_as_cold", 50.0),
        ],
        170.0,
    );
}

#[test]
fn penetration_floors_at_zero_and_skips_non_positive_resist() {
    for (enemy_res, pen, expected) in [
        (50.0, 20.0, 70.0),
        (50.0, 80.0, 100.0),
        (0.0, 30.0, 100.0),
        (-25.0, 30.0, 125.0),
        (120.0, 20.0, 30.0),
    ] {
        let build = BuildSpec {
            spell_base: Some(SpellSpec {
                base_lightning: 100.0,
                base_cast_rate: 1.0,
                ..Default::default()
            }),
            packets: vec![passive_pkt(
                "pen",
                &[("base_reduce_enemy_lightning_resistance_%", pen)],
            )],
            scenario: ScenarioInput {
                enemy_resists: [0.0, 0.0, 0.0, enemy_res, 0.0],
                ..Default::default()
            },
            ..Default::default()
        };
        let r = eval_build(build, &[MainHandAvgHit]);
        assert!(r.complete);
        approx(r.metrics[&MainHandAvgHit], expected);
    }
}

#[test]
fn local_weapon_flat_ordering_and_no_physical_flag() {
    // Base 100 + local flat 20 = 120; * 1.5 local inc = 180; + global flat 10 = 190.
    // Rally snapshot reads settled local weapon phys (180), excluding global flat (10).
    let ordering = BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 100.0)],
        packets: vec![
            item_pkt(
                "mh",
                SlotKind::WeaponMain,
                &[
                    ("local_minimum_added_physical_damage", 20.0, true),
                    ("local_maximum_added_physical_damage", 20.0, true),
                    ("local_physical_damage_+%", 50.0, true),
                ],
            ),
            item_pkt(
                "ring",
                SlotKind::Jewellery,
                &[
                    ("attack_minimum_added_physical_damage", 10.0, false),
                    ("attack_maximum_added_physical_damage", 10.0, false),
                ],
            ),
            passive_pkt(
                "rally",
                &[(
                    "rally_allies_in_presence_gain_%_of_main_hand_weapon_damage",
                    10.0,
                )],
            ),
        ],
        ..Default::default()
    };
    let r = eval_build(ordering, &[MainHandAvgHit, AllyInPresenceBonusDamage]);
    assert!(r.complete);
    approx(r.metrics[&MainHandAvgHit], 190.0);
    approx(r.metrics[&AllyInPresenceBonusDamage], 18.0);

    // local_weapon_no_physical_damage zeroes base phys AND local added phys,
    // while preserving local fire flat and global attack phys flat.
    let no_phys = BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 100.0)],
        packets: vec![
            item_pkt(
                "mh",
                SlotKind::WeaponMain,
                &[
                    ("local_weapon_no_physical_damage", 1.0, true),
                    ("local_minimum_added_physical_damage", 20.0, true),
                    ("local_maximum_added_physical_damage", 20.0, true),
                    ("local_physical_damage_+%", 50.0, true),
                    ("local_minimum_added_fire_damage", 30.0, true),
                    ("local_maximum_added_fire_damage", 30.0, true),
                ],
            ),
            item_pkt(
                "ring",
                SlotKind::Jewellery,
                &[
                    ("attack_minimum_added_physical_damage", 10.0, false),
                    ("attack_maximum_added_physical_damage", 10.0, false),
                ],
            ),
            passive_pkt(
                "rally",
                &[(
                    "rally_allies_in_presence_gain_%_of_main_hand_weapon_damage",
                    10.0,
                )],
            ),
        ],
        ..Default::default()
    };
    let r = eval_build(no_phys, &[MainHandAvgHit, AllyInPresenceBonusDamage]);
    assert!(r.complete);
    approx(r.metrics[&MainHandAvgHit], 40.0);
    approx(r.metrics[&AllyInPresenceBonusDamage], 0.0);
}

#[test]
fn close_combat_distance_ramp_and_heft_scales_only_max_physical() {
    // CloseCombat ramps linearly from +30% more at <=10 units down to 0% at >=35 units;
    // when enemy_distance is unset, the DistanceRamp tag evaluates to 0 (no bonus).
    let eval_cc = |dist: Option<f64>| {
        let cc = BuildSpec {
            weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 100.0)],
            packets: vec![passive_pkt(
                "sup",
                &[(
                    "support_close_combat_attack_damage_+%_final_from_distance",
                    30.0,
                )],
            )],
            scenario: ScenarioInput {
                enemy_distance: dist,
                ..Default::default()
            },
            ..Default::default()
        };
        let r = eval_build(cc, &[MainHandAvgHit]);
        assert!(r.complete, "unsupported: {:?}", r.coverage_gate.unsupported);
        r.metrics[&MainHandAvgHit]
    };
    approx(eval_cc(None), 100.0);
    approx(eval_cc(Some(10.0)), 130.0);
    approx(eval_cc(Some(22.5)), 115.0);
    approx(eval_cc(Some(35.0)), 100.0);

    // Heft scales ONLY maximum physical damage, leaving minimum unchanged:
    // [50, 150] with +30% more max phys -> [50, 195] -> avg = 122.5 (NOT 130.0!).
    let heft = BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 50.0, 150.0)],
        packets: vec![passive_pkt(
            "sup",
            &[("support_heft_maximum_physical_damage_+%_final", 30.0)],
        )],
        ..Default::default()
    };
    let rh = eval_build(heft, &[MainHandAvgHit]);
    assert!(
        rh.complete,
        "unsupported: {:?}",
        rh.coverage_gate.unsupported
    );
    approx(rh.metrics[&MainHandAvgHit], 122.5);
}

#[test]
fn m2_monster_level_armour_reduces_physical_dps() {
    let Some(pack) = load_pack() else {
        return;
    };

    let b_lvl1 = BuildSpec {
        scenario: ScenarioInput {
            enemy_level: Some(1),
            ..Default::default()
        },
        ..Default::default()
    };
    let r1 = Session::open_with_pack(b_lvl1, Arc::clone(&pack))
        .expect("open lvl1")
        .eval(&[CombinedDps]);

    let b_lvl80 = BuildSpec {
        scenario: ScenarioInput {
            enemy_level: Some(80),
            ..Default::default()
        },
        ..Default::default()
    };
    let r80 = Session::open_with_pack(b_lvl80, Arc::clone(&pack))
        .expect("open lvl80")
        .eval(&[CombinedDps]);

    assert!(r1.complete && r80.complete);
    let dps1 = r1.metrics[&CombinedDps];
    let dps80 = r80.metrics[&CombinedDps];
    assert!(
        dps80 < dps1,
        "level 80 monster armour must mitigate physical DPS: lvl80={dps80} >= lvl1={dps1}"
    );
}

#[test]
fn m2_skill_level_hit_and_aps_delta_multipliers() {
    let Some(pack) = load_pack() else {
        return;
    };
    let weapon_base = pack
        .base_items
        .iter()
        .find(|b| {
            b.weapon
                .is_some_and(|w| w.damage_max > 20 && w.speed_ms > 0)
        })
        .expect("real weapon base");

    // CrushingFearPlayer L1: BaseMultiplier = 1000 (+10% => 1.10x), AttackSpeedMultiplier = -25 (=> 0.75x),
    // and implicit `kill_enemy_on_hit_if_under_10%_life` (Culling Strike vs normal enemy => /0.65).
    let base_only = BuildSpec {
        equipped_bases: vec![(SlotKind::WeaponMain, weapon_base.id.clone())],
        ..Default::default()
    };
    let rep_base = Session::open_with_pack(base_only, Arc::clone(&pack))
        .expect("open base only")
        .eval(&[MainHandAvgHit, CombinedDps, CombinedAps]);

    let build = BuildSpec {
        equipped_bases: vec![(SlotKind::WeaponMain, weapon_base.id.clone())],
        skill_level: Some(("CrushingFearPlayer".into(), 1)),
        ..Default::default()
    };
    let rep = Session::open_with_pack(build, Arc::clone(&pack))
        .expect("open base+skill")
        .eval(&[MainHandAvgHit, CombinedDps, CombinedAps]);

    let base_hit = rep_base.metrics[&MainHandAvgHit];
    let skill_hit = rep.metrics[&MainHandAvgHit];
    assert!(
        (skill_hit / base_hit - 1.10).abs() < 1e-6,
        "expected 1.10x hit ratio, got {}",
        skill_hit / base_hit
    );

    let base_aps = rep_base.metrics[&CombinedAps];
    let skill_aps = rep.metrics[&CombinedAps];
    assert!(
        (skill_aps / base_aps - 0.75).abs() < 1e-6,
        "expected 0.75x APS ratio, got {}",
        skill_aps / base_aps
    );

    let base_dps = rep_base.metrics[&CombinedDps];
    let skill_dps = rep.metrics[&CombinedDps];
    assert!(
        (skill_dps / base_dps - 0.825 / 0.65).abs() < 1e-6,
        "expected culled 1.10*0.75/0.65 DPS ratio, got {}",
        skill_dps / base_dps
    );
}

#[test]
fn m2_armour_does_not_mitigate_gain_as_extra_elemental() {
    // Default weapon avg phys hit = 150.0. 12% gain as extra fire = 18.0 fire.
    // Enemy armour = 1500 => 50% PDR on 150 raw phys => 75.0 phys + 18.0 fire = 93.0 avg hit.
    // Default APS = 1.5 => 93.0 * 1.5 = 139.5 DPS.
    let build = BuildSpec {
        packets: vec![SourcePacket {
            instance_id: SourceInstanceId("extra_fire".into()),
            domain: SourceDomain::Passive,
            slots: vec![StatSlot {
                stat_id: "non_skill_base_physical_damage_%_to_gain_as_fire".into(),
                value: 12.0,
                is_local: false,
            }],
            provenance: Provenance::default(),
        }],
        scenario: ScenarioInput {
            enemy_armour: 1500.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let rep = Session::open(build).expect("open").eval(&[CombinedDps]);
    assert!(rep.complete);
    let dps = rep.metrics[&CombinedDps];
    assert!(
        (dps - 139.5).abs() < 1e-6,
        "expected 139.5 DPS (93.0 hit * 1.5 APS), got {dps}"
    );
}

#[test]
fn m2_unknown_packless_and_invalid_inputs_fail_closed() {
    let Some(pack) = load_pack() else {
        return;
    };
    let build = BuildSpec {
        allocated_passives: vec![999_999_999],
        equipped_bases: vec![(SlotKind::WeaponMain, "Metadata/Items/DoesNotExist".into())],
        skill_level: Some(("NonExistentSkill".into(), 1)),
        scenario: ScenarioInput {
            enemy_level: Some(999),
            ..Default::default()
        },
        ..Default::default()
    };

    // With pack: all 4 unknown refs fail closed.
    let rep = Session::open_with_pack(build.clone(), pack)
        .expect("open")
        .eval(&[CombinedDps]);
    assert!(!rep.complete);
    assert_eq!(rep.coverage_gate.unsupported.len(), 4);

    // Without pack: unresolved pack refs must also fail closed (missing_game_pack).
    let rep_no_pack = Session::open(build)
        .expect("open packless")
        .eval(&[CombinedDps]);
    assert_rejected(&rep_no_pack, |u| u.reason == "missing_game_pack");

    // Negative / NaN multipliers fail closed.
    let bad = BuildSpec {
        skill_base_multiplier: Some(-1.0),
        skill_attack_speed_multiplier: Some(f64::NAN),
        ..Default::default()
    };
    let rep_bad = Session::open(bad).expect("open bad").eval(&[CombinedDps]);
    assert!(!rep_bad.complete);
}

#[test]
fn lucky_damage_hit_chance_culling_strike_and_per_stat_tags() {
    use pobr_core::ConditionKey;

    // Defy II: Lucky attack damage while surrounded -> [100, 400] => (100 + 2*400)/3 = 300.0 (not 250.0).
    let mut lucky_build = BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 400.0)],
        packets: vec![passive_pkt(
            "defy",
            &[("attack_damage_is_lucky_if_surrounded", 1.0)],
        )],
        ..Default::default()
    };
    let r_off = eval_build(lucky_build.clone(), &[MainHandAvgHit]);
    assert!(r_off.complete);
    approx(r_off.metrics[&MainHandAvgHit], 250.0);

    lucky_build
        .scenario
        .conditions
        .insert(ConditionKey::WhileSurrounded);
    let r_on = eval_build(lucky_build, &[MainHandAvgHit]);
    assert!(r_on.complete);
    approx(r_on.metrics[&MainHandAvgHit], 300.0);

    // PoE2 hit chance: base accuracy at level 90 (no class) = -6 + 6*90 = 534.
    // Adding +466 flat accuracy => 1000 vs enemy_evasion = 1000 => raw = 1250 / 1300 = 96.15% -> 96%.
    // Effective crit = 10% * 0.96 = 9.6%; avg_hit = 100 * 0.96 = 96.0.
    let acc_build = BuildSpec {
        level: 90,
        weapons: vec![WeaponSpec {
            slot: SlotKind::WeaponMain,
            base_phys_min: 100.0,
            base_phys_max: 100.0,
            base_aps: 1.0,
            base_crit_pct: 10.0,
            ..Default::default()
        }],
        packets: vec![passive_pkt("acc", &[("accuracy_rating", 466.0)])],
        scenario: ScenarioInput {
            enemy_evasion: Some(1000.0),
            ..Default::default()
        },
        ..Default::default()
    };
    let ra = eval_build(acc_build.clone(), &[MainHandAvgHit, CritChance]);
    assert!(ra.complete);
    approx(ra.metrics[&MainHandAvgHit], 96.0);
    approx(ra.metrics[&CritChance], 0.096);

    // Culling strike vs Unique (5% -> /0.95) vs Normal (35% -> /0.65).
    let mut cull = BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 95.0, 95.0)],
        packets: vec![passive_pkt(
            "cull",
            &[("kill_enemy_on_hit_if_under_10%_life", 1.0)],
        )],
        ..Default::default()
    };
    cull.scenario
        .conditions
        .insert(ConditionKey::EnemyRareOrUnique);
    let rc_u = eval_build(cull.clone(), &[CombinedDps]);
    assert!(rc_u.complete);
    approx(rc_u.metrics[&CombinedDps], 100.0);

    cull.scenario.conditions.clear();
    let rc_n = eval_build(cull, &[CombinedDps]);
    assert!(rc_n.complete);
    approx(rc_n.metrics[&CombinedDps], 95.0 / 0.65);

    // Shield armour PerStat scaling (`attack_damage_+%_per_75_armour_or_evasion_on_shield`):
    // 300 shield armour => 4 steps * 10% = +40% inc attack damage => 100 -> 140.
    let shield_scale = BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 100.0)],
        equipped_bases: vec![(
            SlotKind::Shield,
            "Metadata/Items/Armours/Shields/ShieldStr1".into(),
        )],
        item_armour_overrides: vec![(
            SlotKind::Shield,
            "Metadata/Items/Armours/Shields/ShieldStr1".into(),
            [300.0, 0.0, 0.0, 25.0],
        )],
        packets: vec![passive_pkt(
            "sh",
            &[("attack_damage_+%_per_75_armour_or_evasion_on_shield", 10.0)],
        )],
        ..Default::default()
    };
    // Run without pack by setting resolved_slot_defences directly via base override fallback.
    let mut ss = shield_scale;
    ss.equipped_bases.clear();
    ss.resolved_slot_defences.push((
        SlotKind::Shield,
        "Metadata/Items/Armours/Shields/ShieldStr1".into(),
        [300.0, 0.0, 0.0],
    ));
    let rs = eval_build(ss, &[MainHandAvgHit]);
    assert!(rs.complete);
    approx(rs.metrics[&MainHandAvgHit], 140.0);
}

#[test]
fn glory_tracks_each_skill_without_boosting_auras_from_obsolete_valour() {
    let Some(pack) = load_pack() else { return };
    let war = "WarBannerPlayer";
    let dread = "DreadBannerPlayer";
    let mut b = BuildSpec {
        active_buffs: vec![(war.into(), 20), (dread.into(), 20)],
        active_buff_supports: vec![
            (war.into(), "SupportGloryOnKillPlayer".into()),
            (war.into(), "SupportDaressosPassionPlayer".into()),
        ],
        allocated_passives: vec![10371, 43791],
        packets: vec![passive_pkt(
            "gen",
            &[("glory_generation_+%_for_banners", 20.)],
        )],
        ..Default::default()
    };
    b.scenario.conditions.insert(ConditionKey::BannerPlanted);
    b.scenario.vars.insert(ScenarioVar::BannerValour, 50.);
    let r = eval_pack(&pack, b.clone(), &[MainHandAvgHit, GloryGenMult]);
    approx(r.metrics[&MainHandAvgHit], 150. * 1.25);
    approx(r.metrics[&GloryGenMult], 120.);
    for (id, cost) in [(war, 50.), (dread, 100.)] {
        let v = &r.buff_stats[id];
        approx(v["required_glory"], cost);
        approx(v["maximum_glory"], 2. * cost);
        approx(v["glory_on_expiry"], 0.15 * cost);
        approx(v["glory_per_second"], 6.);
        approx(v["glory_per_attack_hit_power_pct"], 120.);
    }
    approx(r.buff_stats[war]["glory_per_kill"], 1.2);
    assert!(!r.buff_stats[dread].contains_key("glory_per_kill"));
    b.scenario.conditions.insert(ConditionKey::EnemyUnique);
    b.skill_level = Some(("HammerOfTheGodsPlayer".into(), 20));
    let r = eval_pack(&pack, b, &[]);
    approx(r.skill_use["required_glory"], 20.);
    approx(r.skill_use["glory_per_heavy_stun_power_pct"], 100.);
    approx(r.buff_stats[war]["glory_per_attack_hit_power_pct"], 60.);
}

#[test]
fn strongest_active_exposure_applies_to_the_enemy_once() {
    let Some(pack) = load_pack() else { return };
    let banner = "WarBannerReservationPlayer";
    let herald = "HeraldOfAshPlayer";
    let mut b = BuildSpec {
        base_armour: 10_999.,
        spell_base: Some(SpellSpec {
            base_fire: 100.,
            base_cast_rate: 1.,
            ..Default::default()
        }),
        minion: Some(pobr_core::MinionSpec {
            base_damage: 100.,
            base_aps: 1.,
            base_crit_pct: 0.,
            damage_type: Some(pobr_core::DamageType::Cold),
            ..Default::default()
        }),
        active_buffs: vec![(banner.into(), 20), (herald.into(), 20)],
        active_buff_supports: vec![
            (banner.into(), "SupportRefractionPlayerThree".into()),
            (herald.into(), "SupportFireExposurePlayer".into()),
            (herald.into(), "SupportPotentExposurePlayer".into()),
        ],
        ..Default::default()
    };
    b.scenario.enemy_resists[1..3].fill(50.);
    b.scenario.enemy_ailment_threshold = Some(1.);
    b.scenario.conditions.insert(ConditionKey::BannerPlanted);
    let run = |b| eval_pack(&pack, b, &[MainHandAvgHit, MinionDps, IgniteDps]);
    approx(run(b.clone()).metrics[&MainHandAvgHit], 50.);
    b.scenario.conditions.insert(ConditionKey::EnemyInBanner);
    for (t, hit) in [(7.99, 89.), (8., 70.)] {
        b.scenario
            .vars
            .insert(ScenarioVar::SecondsSinceSupportedIgnite, t);
        let r = run(b.clone());
        approx(r.metrics[&MainHandAvgHit], hit);
        approx(r.metrics[&MinionDps], hit);
        approx(r.metrics[&IgniteDps], hit * 0.2);
        approx(r.buff_stats["WarBannerPlayer"]["banner_exposure_pct"], 20.);
    }
    b.base_armour = 30_000.;
    approx(run(b.clone()).metrics[&MainHandAvgHit], 100.);
    use ConditionKey::{EnemyMagic, EnemyRare, EnemyUnique};
    for (rarity, hit) in [(EnemyMagic, 92.5), (EnemyRare, 85.), (EnemyUnique, 75.)] {
        b.scenario.conditions.insert(rarity);
        approx(run(b.clone()).metrics[&MainHandAvgHit], hit);
        b.scenario.conditions.remove(&rarity);
    }
}

#[test]
fn granted_cooldowns_and_stored_uses_stay_on_their_skill() {
    let Some(pack) = load_pack() else { return };
    let mut b = BuildSpec {
        skill_level: Some(("LightningBoltPlayer".into(), 20)),
        linked_supports: vec!["SupportExpansePlayer".into()],
        active_buffs: vec![
            ("ElementalWeaknessPlayer".into(), 20),
            ("BarragePlayer".into(), 20),
        ],
        active_buff_supports: vec![
            (
                "ElementalWeaknessPlayer".into(),
                "SupportExpansePlayer".into(),
            ),
            ("BarragePlayer".into(), "SupportUhtredsConstellation".into()),
        ],
        ..Default::default()
    };
    let run = |b| eval_pack(&pack, b, &[CombinedAps, CooldownUses]);
    let r = run(b.clone());
    approx(r.metrics[&CombinedAps], 1. / (243. * 0.033));
    approx(r.metrics[&CooldownUses], 1.);
    approx(
        r.buff_stats["ElementalWeaknessPlayer"]["interval_seconds"],
        8.,
    );
    let barrage = &r.buff_stats["BarragePlayer"];
    approx(barrage["cooldown_uses"], 3.);
    approx(barrage["interval_seconds"], 4.);
    b.linked_supports.push("SupportSecondWindPlayerTwo".into());
    let r = run(b);
    approx(r.metrics[&CooldownUses], 2.);
    approx(r.metrics[&CombinedAps], 1. / (405. * 0.033));
}

#[test]
fn action_penalties_scale_equipped_speed_without_changing_normal_movement() {
    let Some(pack) = load_pack() else { return };
    let mut b = BuildSpec {
        skill_level: Some(("LightningBoltPlayer".into(), 20)),
        active_buffs: vec![
            ("ElementalWeaknessPlayer".into(), 20),
            ("WarBannerPlayer".into(), 20),
        ],
        equipped_bases: vec![
            (
                SlotKind::Armour,
                "Metadata/Items/Armours/BodyArmours/FourBodyInt1".into(),
            ),
            (
                SlotKind::Shield,
                "Metadata/Items/Armours/Shields/FourShieldStrDex1".into(),
            ),
        ],
        packets: vec![passive_pkt(
            "speed",
            &[
                ("base_movement_velocity_+%", 20.),
                ("movement_speed_penalty_+%_while_performing_spells", -10.),
            ],
        )],
        ..Default::default()
    };
    b.scenario.conditions.insert(ConditionKey::BannerPlanted);
    b.active_buff_supports = b
        .active_buffs
        .iter()
        .map(|(id, _)| (id.clone(), "SupportMobilityPlayer".into()))
        .collect();
    let r = eval_pack(&pack, b.clone(), &[MovementSpeed]);
    let run = 95.5 * 1.2;
    let key = "opening_movement_speed_pct";
    approx(r.metrics[&MovementSpeed], run);
    approx(r.skill_use[key], run * (1. - 0.7 * 0.9));
    approx(
        r.buff_stats["ElementalWeaknessPlayer"][key],
        run * (1. - 0.7 * 0.9 * 0.75),
    );
    approx(r.buff_stats["WarBannerPlayer"][key], run);
    b.packets.push(passive_pkt(
        "ignore",
        &[("ignore_armour_movement_penalties", 1.)],
    ));
    approx(
        eval_pack(&pack, b, &[MovementSpeed]).metrics[&MovementSpeed],
        120.,
    );
}

#[test]
fn cost_conversion_precedes_resource_efficiency_and_never_taxes_other_groups() {
    let Some(pack) = load_pack() else { return };
    let skill = "ElementalWeaknessPlayer";
    let efficiency = "SupportEfficiencyPlayerTwo";
    let mut b = BuildSpec {
        skill_level: Some(("CometPlayer".into(), 20)),
        linked_supports: vec![efficiency.into(), "SupportAtaluiBloodlettingPlayer".into()],
        active_buffs: vec![(skill.into(), 20)],
        active_buff_supports: vec![(skill.into(), efficiency.into())],
        packets: vec![passive_pkt(
            "eff",
            &[
                ("base_life_cost_efficiency_+%", 25.),
                ("base_mana_cost_efficiency_+%", 75.),
            ],
        )],
        ..Default::default()
    };
    let run = |b| eval_pack(&pack, b, &[MainHandAvgHit, ManaCostEfficiency]);
    let r = run(b.clone());
    approx(r.metrics[&ManaCostEfficiency], 175.);
    approx(r.skill_use["life_cost"], 83.);
    approx(r.skill_use["mana_cost"], 0.);
    approx(r.buff_stats[skill]["mana_cost"], 61.);
    b.scenario.vars.insert(ScenarioVar::SkillLifeCost, 0.);
    let free = run(b);
    approx(free.skill_use["life_cost"], 0.);
    // Elemental Weakness boosts Comet's cold hit, not the extra physical damage.
    approx(free.metrics[&MainHandAvgHit], 984. * 1.59);
    approx(
        r.metrics[&MainHandAvgHit] - free.metrics[&MainHandAvgHit],
        984. * 0.08,
    );
}

#[test]
fn upfront_and_ongoing_costs_share_only_their_own_resource_modifiers() {
    let Some(pack) = load_pack() else { return };
    let run = |id: &str| {
        eval_pack(
            &pack,
            BuildSpec {
                base_life: 1000.,
                skill_level: Some((id.into(), 20)),
                active_buffs: vec![("CurseOfRepulsionPlayer".into(), 20)],
                packets: vec![passive_pkt(
                    "speed",
                    &[
                        ("base_cast_speed_+%", 20.),
                        ("base_ward_cost_efficiency_+%", 100.),
                    ],
                )],
                ..Default::default()
            },
            &[MaxLife],
        )
    };
    let v = run("VolcanoPlayer");
    approx(v.skill_use["mana_cost"], 73.);
    approx(v.skill_use["mana_cost_per_second"], 3680. * 1.2 / 60.);
    approx(v.buff_stats["CurseOfRepulsionPlayer"]["ward_cost"], 16.);
    approx(run("BitterDeadPlayer").skill_use["ward_cost"], 30.);
    approx(run("ExsanguinatePlayer").skill_use["life_cost"], 50.);
    let rampage = run("BearRampagePlayer");
    approx(rampage.skill_use["rage_cost_per_second"], 4.);
    approx(rampage.skill_use["rage_cost_delay_seconds"], 2.5);
}

#[test]
fn mana_events_respect_their_own_windows_and_keep_nominal_costs() {
    use ScenarioVar::*;
    let Some(pack) = load_pack() else { return };
    let mut b = BuildSpec {
        base_mana: 1000.,
        skill_level: Some(("CometPlayer".into(), 20)),
        active_buffs: vec![("SiphonElementsPlayer".into(), 20)],
        active_buff_supports: vec![(
            "SiphonElementsPlayer".into(),
            "SupportAtmosphericManaPlayer".into(),
        )],
        packets: vec![passive_pkt(
            "surge",
            &[
                (
                    "gain_arcane_surge_for_8_seconds_after_spending_100%_of_maximum_mana",
                    100.,
                ),
                ("arcane_surge_effect_on_self_+%_per_10%_missing_mana", 20.),
            ],
        )],
        ..Default::default()
    };
    b.scenario.vars.insert(MissingManaPct, 99.);
    let run = |b| eval_pack(&pack, b, &[ManaRegen]);
    for (time, regen, needed) in [(0., 62.4, 0.), (4., 62.4, 173.), (8., 40., 173.)] {
        b.scenario.vars.extend([
            (SecondsSinceSpendingMaxMana, time),
            (SecondsSinceReachingLowMana, time),
        ]);
        let r = run(b.clone());
        approx(r.metrics[&ManaRegen], regen);
        approx(r.skill_use["mana_cost"], 173.);
        approx(r.skill_use["mana_required_to_start"], needed);
    }
    b.linked_supports.push("SupportArcaneSurgePlayer".into());
    b.scenario
        .vars
        .insert(SecondsSinceSupportedManaThreshold, 7.99);
    let r = run(b.clone());
    approx(r.metrics[&ManaRegen], 62.4);
    approx(r.skill_use["linked_surge_mana_threshold"], 400.);
    b.packets.push(passive_pkt(
        "flask",
        &[("gain_arcane_surge_on_mana_flask_use", 1.)],
    ));
    b.scenario
        .conditions
        .insert(ConditionKey::UsedManaFlaskRecently);
    approx(run(b.clone()).metrics[&ManaRegen], 62.4);
    b.scenario
        .vars
        .insert(SecondsSinceSupportedManaThreshold, 8.);
    approx(run(b.clone()).metrics[&ManaRegen], 62.4);
    b.scenario.vars.insert(SecondsSinceManaFlaskUse, 8.);
    approx(run(b).metrics[&ManaRegen], 40.);
}

#[test]
fn current_mana_and_high_mana_scale_their_own_spell_effects() {
    let Some(pack) = load_pack() else { return };
    let mut b = BuildSpec {
        base_mana: 1000.,
        skill_level: Some(("CometPlayer".into(), 20)),
        active_buffs: vec![("PyromanticPactPlayer".into(), 20)],
        ..Default::default()
    };
    let run = |b| eval_pack(&pack, b, &[MainHandAvgHit]);
    for (missing, cost, damage) in [(35., 295., 1.48), (36., 234., 1.24), (61., 234., 1.12)] {
        b.scenario.vars.insert(ScenarioVar::MissingManaPct, missing);
        let r = run(b.clone());
        approx(r.skill_use["mana_cost"], cost);
        approx(r.metrics[&MainHandAvgHit], 984. * damage);
    }
    b.skill_level = Some(("IceShotPlayer".into(), 20));
    b.active_buffs.push(("ArchmagePlayer".into(), 20));
    let before = run(b.clone());
    b.packets
        .push(passive_pkt("quiver", &[("archmage_affects_attacks", 1.)]));
    let r = run(b);
    approx(before.skill_use["mana_cost"], 40.);
    approx(r.skill_use["mana_cost"], 101.);
    approx(
        r.metrics[&MainHandAvgHit],
        before.metrics[&MainHandAvgHit] * 1.4,
    );
}

#[test]
fn step3_cooldown_reload_res_modifiers_and_survival_defences() {
    // Cooldown rate cap: 1000ms base cooldown with +100% cooldown recovery -> 0.5s -> snapped up
    // to 33ms tick (16 ticks = 0.528s -> ~1.8939/s), below weapon's 4.0 APS.
    let cd_build = BuildSpec {
        weapons: vec![WeaponSpec {
            slot: SlotKind::WeaponMain,
            base_phys_min: 100.0,
            base_phys_max: 100.0,
            base_aps: 4.0,
            base_crit_pct: 0.0,
            ..Default::default()
        }],
        skill_cooldown_ms: Some(1000.0),
        packets: vec![passive_pkt("cd", &[("base_cooldown_speed_+%", 100.0)])],
        ..Default::default()
    };
    let rc = eval_build(cd_build, &[CombinedAps]);
    assert!(rc.complete);
    let expected_cd_rate = 1.0 / ((0.5_f64 / 0.033).ceil() * 0.033);
    approx(rc.metrics[&CombinedAps], expected_cd_rate);

    // Crossbow reload cycle: 2.0 APS (0.5s shot) + 1000ms reload -> 1.5s cycle -> 0.6667/s.
    let xbow = BuildSpec {
        weapons: vec![WeaponSpec {
            slot: SlotKind::WeaponMain,
            base_phys_min: 100.0,
            base_phys_max: 100.0,
            base_aps: 2.0,
            base_crit_pct: 0.0,
            ..Default::default()
        }],
        skill_reload_time_ms: Some(1000.0),
        ..Default::default()
    };
    let rx = eval_build(xbow, &[CombinedAps]);
    assert!(rx.complete);
    approx(rx.metrics[&CombinedAps], 1.0 / 1.5);

    // ExposureEffect + InvertEnemyRes (Rakiata's Flow) + IgnoreEnemyRes:
    // 100 fire dmg vs 50% enemy fire resist:
    //  - With -20% exposure + 50% increased exposure effect -> -30% -> net 20% res -> 80 dmg.
    //  - With InvertEnemyRes (vs 50% res, no exposure) -> -50% res -> 150 dmg.
    let exp_build = BuildSpec {
        spell_base: Some(pobr_core::SpellSpec {
            base_fire: 100.0,
            base_cast_rate: 1.0,
            ..Default::default()
        }),
        packets: vec![passive_pkt("exp", &[("exposure_effect_+%", 50.0)])],
        scenario: ScenarioInput {
            enemy_resists: [0.0, 50.0, 0.0, 0.0, 0.0],
            enemy_exposures: [0.0, -20.0, 0.0, 0.0, 0.0],
            ..Default::default()
        },
        ..Default::default()
    };
    let re = eval_build(exp_build, &[MainHandAvgHit]);
    assert!(re.complete);
    approx(re.metrics[&MainHandAvgHit], 80.0);

    let inv_build = BuildSpec {
        spell_base: Some(pobr_core::SpellSpec {
            base_fire: 100.0,
            base_cast_rate: 1.0,
            ..Default::default()
        }),
        packets: vec![passive_pkt(
            "rakiata",
            &[(
                "empowered_skills_treat_enemy_resistances_as_negated_on_elemental_damage_hit_%_chance",
                100.0,
            )],
        )],
        scenario: ScenarioInput {
            enemy_resists: [0.0, 50.0, 0.0, 0.0, 0.0],
            ..Default::default()
        },
        ..Default::default()
    };
    let ri = eval_build(inv_build, &[MainHandAvgHit]);
    assert!(ri.complete);
    approx(ri.metrics[&MainHandAvgHit], 150.0);

    // ArmourAppliesToElem + partial ManaBeforeLife + Deflection strictly raise FireMaxHit / EHP.
    let base_surv = BuildSpec {
        base_life: 1000.0,
        base_mana: 1000.0,
        base_armour: 10_000.0,
        base_evasion: 5_000.0,
        scenario: ScenarioInput {
            base_resistance_penalty: 0.0,
            enemy_accuracy: Some(1000.0),
            enemy_hit_damage: Some([500.0, 500.0, 500.0, 500.0, 500.0]),
            ..Default::default()
        },
        ..Default::default()
    };
    let s0 = eval_build(base_surv.clone(), &[FireMaxHit, Ehp]);
    let mut boosted = base_surv;
    boosted.packets.push(passive_pkt(
        "def",
        &[
            ("base_armour_%_applies_to_fire_damage", 100.0),
            ("base_damage_removed_from_mana_before_life_%", 50.0),
            ("base_deflection_rating_%_of_evasion_rating", 100.0),
        ],
    ));
    let s1 = eval_build(boosted, &[FireMaxHit, Ehp]);
    assert!(
        s1.complete,
        "unsupported: {:?}",
        s1.coverage_gate.unsupported
    );
    assert!(s1.metrics[&FireMaxHit] > s0.metrics[&FireMaxHit] * 1.5);
    assert!(s1.metrics[&Ehp] > s0.metrics[&Ehp] * 1.5);
}

#[test]
fn step3_pack_quality_multi_stat_set_and_rpn_support_compat() {
    let Some(pack) = load_pack() else {
        return;
    };
    let shield_id = pack
        .base_items
        .iter()
        .find(|b| b.id.contains("/Shields/"))
        .expect("pack has a shield base item")
        .id
        .clone();
    // Quality injection: ShieldWallPlayer Q20 grants +40% more damage (`shield_wall_damage_+%_final_when_slammed`),
    // gated on explicit `ConditionKey::ShieldWallSlammed` (default false).
    let sw_base = |quality: u16, slammed: bool| {
        let mut b = BuildSpec {
            skill_level: Some(("ShieldWallPlayer".into(), 20)),
            skill_quality: quality,
            equipped_bases: vec![(SlotKind::Shield, shield_id.clone())],
            item_armour_overrides: vec![(
                SlotKind::Shield,
                shield_id.clone(),
                [1000.0, 0.0, 0.0, 25.0],
            )],
            ..Default::default()
        };
        if slammed {
            b.scenario
                .conditions
                .insert(ConditionKey::ShieldWallSlammed);
        }
        b
    };
    let r0_unslammed = eval_pack(&pack, sw_base(0, false), &[MainHandAvgHit]);
    for (time, own, scale) in [(0.49, false, 0.2), (0.5, false, 1.), (0., true, 2.)] {
        let mut b = sw_base(0, own);
        b.scenario.vars.extend([
            (ScenarioVar::SecondsSinceShieldWallPlaced, time),
            (ScenarioVar::ShieldWallSegmentDamage, 100.),
        ]);
        let r = eval_pack(&pack, b, &[MainHandAvgHit]);
        approx(
            r.metrics[&MainHandAvgHit],
            r0_unslammed.metrics[&MainHandAvgHit] * scale,
        );
        approx(
            r.skill_use["segment_life_left"],
            if own { 0. } else { 12614. },
        );
        approx(r.skill_use["max_wall_span_m"], 14.);
    }
    let r20_unslammed = eval_pack(&pack, sw_base(20, false), &[MainHandAvgHit]);
    let r0_slammed = eval_pack(&pack, sw_base(0, true), &[MainHandAvgHit]);
    let r20_slammed = eval_pack(&pack, sw_base(20, true), &[MainHandAvgHit]);
    assert!(r0_unslammed.metrics[&MainHandAvgHit] > 0.0);
    approx(
        r20_unslammed.metrics[&MainHandAvgHit],
        r0_unslammed.metrics[&MainHandAvgHit],
    );
    approx(
        r0_slammed.metrics[&MainHandAvgHit],
        r0_unslammed.metrics[&MainHandAvgHit] * 2.0,
    );
    approx(
        r20_slammed.metrics[&MainHandAvgHit],
        r0_slammed.metrics[&MainHandAvgHit] * 1.4,
    );

    // ShieldBlockPlayer off-hand damage comes from `constant_stats` (`per_5_shield_armour`).
    let sb = BuildSpec {
        skill_level: Some(("ShieldBlockPlayer".into(), 20)),
        equipped_bases: vec![(SlotKind::Shield, shield_id.clone())],
        item_armour_overrides: vec![(SlotKind::Shield, shield_id, [1000.0, 0.0, 0.0, 25.0])],
        ..Default::default()
    };
    let rsb = eval_pack(&pack, sb, &[MainHandAvgHit]);
    assert!(
        rsb.metrics[&MainHandAvgHit] > 500.0,
        "expected ShieldBlockPlayer constant_stats off-hand damage > 500, got {}",
        rsb.metrics[&MainHandAvgHit]
    );

    // Multi-StatSet: GasArrowPlayer set 1 is GasDegen (`display_statset_no_hit_damage` -> 0 hit),
    // while set 2 is GasExplosion (damaging hit > 0).
    let ga1 = BuildSpec {
        skill_level: Some(("GasArrowPlayer".into(), 20)),
        skill_set_index: 1,
        ..Default::default()
    };
    let rga1 = eval_pack(&pack, ga1, &[MainHandAvgHit]);
    approx(rga1.metrics[&MainHandAvgHit], 0.0);

    let ga2 = BuildSpec {
        skill_level: Some(("GasArrowPlayer".into(), 20)),
        skill_set_index: 2,
        ..Default::default()
    };
    let rga2 = eval_pack(&pack, ga2, &[MainHandAvgHit]);
    assert!(rga2.metrics[&MainHandAvgHit] > 0.0);

    // RPN check: SupportCloseCombatPlayer requires Melee/Attack and must NOT apply to SparkPlayer.
    let spark_cc = BuildSpec {
        skill_level: Some(("SparkPlayer".into(), 20)),
        linked_supports: vec!["SupportCloseCombatPlayer".into()],
        scenario: ScenarioInput {
            enemy_distance: Some(10.0),
            ..Default::default()
        },
        ..Default::default()
    };
    let rcc = eval_pack(&pack, spark_cc, &[MainHandAvgHit]);
    let rbase = eval_pack(
        &pack,
        BuildSpec {
            skill_level: Some(("SparkPlayer".into(), 20)),
            scenario: ScenarioInput {
                enemy_distance: Some(10.0),
                ..Default::default()
            },
            ..Default::default()
        },
        &[MainHandAvgHit],
    );
    assert_rejected(&rcc, |u| u.reason == "inapplicable_support");
    approx(rcc.metrics[&MainHandAvgHit], rbase.metrics[&MainHandAvgHit]);
}

#[test]
fn step4_rpn_implicit_or_surrounded_offset_and_chaos_dot() {
    // 1. Surrounded offset: NearbyEnemies=1 normally fails (<5), succeeds with offset=-4 (>=1).
    let mut surr = BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 100.0)],
        packets: vec![passive_pkt(
            "surr",
            &[("attack_damage_+%_while_surrounded", 100.0)],
        )],
        ..Default::default()
    };
    surr.scenario
        .vars
        .insert(pobr_core::ScenarioVar::NearbyEnemies, 1.0);
    let r_off = eval_build(surr.clone(), &[MainHandAvgHit]);
    assert!(r_off.complete);
    approx(r_off.metrics[&MainHandAvgHit], 100.0);

    surr.packets.push(passive_pkt(
        "helm",
        &[("required_enemies_to_be_considered_surrounded_offset", -4.0)],
    ));
    let r_on = eval_build(surr, &[MainHandAvgHit]);
    assert!(r_on.complete);
    approx(r_on.metrics[&MainHandAvgHit], 200.0);

    let Some(pack) = load_pack() else {
        return;
    };
    // 2. Implicit-OR RPN: SupportRageforgedPlayerTwo (`allowed = ['Hit', 'DamageOverTime']`)
    //    must apply to a Hit skill like SunderPlayer when Rage >= 10.
    let mut sunder = BuildSpec {
        skill_level: Some(("SunderPlayer".into(), 20)),
        ..Default::default()
    };
    sunder
        .scenario
        .vars
        .insert(pobr_core::ScenarioVar::Rage, 30.0);
    let rs0 = eval_pack(&pack, sunder.clone(), &[MainHandAvgHit]);
    sunder
        .linked_supports
        .push("SupportRageforgedPlayerTwo".into());
    let rs1 = eval_pack(&pack, sunder.clone(), &[MainHandAvgHit]);
    approx(rs1.skill_use["expected_rage_left"], 23.);
    sunder.scenario.vars.insert(ScenarioVar::Rage, 9.);
    let under = eval_pack(&pack, sunder.clone(), &[MainHandAvgHit]);
    approx(under.skill_use["expected_rage_left"], 9.);
    sunder.linked_supports = vec!["SupportMomentumPlayer".into()];
    for (moved, mult) in [(1.99, 1.), (2., 1.4)] {
        sunder
            .scenario
            .vars
            .insert(ScenarioVar::MetresMovedDuringSkill, moved);
        let hit = eval_pack(&pack, sunder.clone(), &[MainHandAvgHit]);
        approx(
            hit.metrics[&MainHandAvgHit],
            under.metrics[&MainHandAvgHit] * mult,
        );
    }
    approx(
        rs1.metrics[&MainHandAvgHit],
        rs0.metrics[&MainHandAvgHit] * 1.35,
    );

    // 3. Non-hit Chaos Spell DoT (ProfaneRitualPlayer) + Multi-StatSet attack/spell fallback
    //    (HollowFocusPlayer, BitterDeadPlayer) must all yield non-zero CombinedDps.
    for (eid, lv) in [
        ("ProfaneRitualPlayer", 19),
        ("HollowFocusPlayer", 20),
        ("BitterDeadPlayer", 20),
    ] {
        let b = BuildSpec {
            skill_level: Some((eid.into(), lv)),
            ..Default::default()
        };
        let r = eval_pack(&pack, b, &[CombinedDps]);
        assert!(
            r.metrics[&CombinedDps] > 100.0,
            "{eid} expected CombinedDps > 100, got {}",
            r.metrics[&CombinedDps]
        );
    }
}

#[test]
fn codex_audit_regressions() {
    use pobr_core::{ConditionKey, ScenarioVar, SpellSpec};

    // #4 Elemental gain-as-extra must expand to Fire/Cold/Lightning sources on Cold spell.
    let elem_gain = BuildSpec {
        spell_base: Some(SpellSpec {
            base_cold: 100.0,
            base_cast_rate: 1.0,
            ..Default::default()
        }),
        packets: vec![passive_pkt(
            "eg",
            &[("non_skill_base_elemental_damage_%_to_gain_as_fire", 20.0)],
        )],
        ..Default::default()
    };
    let reg = eval_build(elem_gain, &[CombinedDps]);
    assert!(reg.complete);
    approx(reg.metrics[&CombinedDps], 120.0);

    // #5 Melee physical support requires PHYS (must NOT scale 100% phys->fire converted hit);
    //    Pinpoint Crit More scales base 100% crit damage bonus (2.0 -> 1.70).
    let melee_conv = BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 780.0, 780.0)],
        packets: vec![passive_pkt(
            "mc",
            &[
                (
                    "active_skill_base_physical_damage_%_to_convert_to_fire",
                    100.0,
                ),
                ("support_melee_physical_damage_+%_final", 35.0),
                (
                    "support_pinpoint_critical_strike_multiplier_+%_final",
                    -30.0,
                ),
            ],
        )],
        ..Default::default()
    };
    let rmc = eval_build(melee_conv, &[MainHandAvgHit, CritMult]);
    assert!(rmc.complete);
    approx(rmc.metrics[&MainHandAvgHit], 780.0);
    approx(rmc.metrics[&CritMult], 1.70);

    // #7 Forbid-damage flags cover DoT: base_deal_no_chaos_damage blocks poison;
    //    never_ignite blocks explicit base_ignite_dps.
    let no_chaos_psn = BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 1000.0, 1000.0)],
        base_ignite_dps: 500.0,
        packets: vec![passive_pkt(
            "forbid",
            &[
                ("base_chance_to_poison_on_hit_%", 100.0),
                ("base_deal_no_chaos_damage", 1.0),
                ("never_ignite", 1.0),
            ],
        )],
        ..Default::default()
    };
    let rfb = eval_build(no_chaos_psn, &[PoisonDps, IgniteDps]);
    assert!(rfb.complete);
    approx(rfb.metrics[&PoisonDps], 0.0);
    approx(rfb.metrics[&IgniteDps], 0.0);

    // #8 Poison stack rate respects hit_chance and zero attack speed returns 0.0.
    let psn_base = BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 1000.0, 1000.0)],
        packets: vec![passive_pkt(
            "psn",
            &[("base_chance_to_poison_on_hit_%", 100.0)],
        )],
        ..Default::default()
    };
    let mut psn_low_hit = psn_base.clone();
    psn_low_hit.scenario.enemy_evasion = Some(1_000_000.0); // floors hit_chance to 5%
    let r_low_1 = eval_build(psn_low_hit.clone(), &[PoisonDps]);
    assert!(r_low_1.complete);
    // 1.0 APS * 0.05 hit_chance * 1.0 chance * 4.0s = 0.20 stacks -> 40.0 DPS (not 200.0!)
    approx(r_low_1.metrics[&PoisonDps], 40.0);
    // Raising stack cap from 1 -> 2 when expected stacks = 0.20 must remain smooth (40.0).
    psn_low_hit.packets.push(passive_pkt(
        "cap",
        &[("number_of_additional_poison_stacks", 1.0)],
    ));
    let r_low_2 = eval_build(psn_low_hit, &[PoisonDps]);
    approx(r_low_2.metrics[&PoisonDps], 40.0);
    let mut psn_zero_aps = psn_base;
    psn_zero_aps.skill_attack_speed_multiplier = Some(0.0);
    let r_zero = eval_build(psn_zero_aps, &[PoisonDps]);
    approx(r_zero.metrics[&PoisonDps], 0.0);

    // #10 Unexecuted combat bindings fail closed; PhysTakenAs executes honestly.
    let unexec = BuildSpec {
        packets: vec![passive_pkt(
            "proj",
            &[("number_of_additional_projectiles", 2.0)],
        )],
        ..Default::default()
    };
    let ru = eval_build(unexec, &[ProjectileCount]);
    assert_rejected(&ru, |u| u.reason == "unexecuted_mod_key");

    let shift = BuildSpec {
        base_life: 1000.0,
        packets: vec![passive_pkt(
            "shift",
            &[
                ("physical_damage_taken_%_as_fire", 100.0),
                ("base_fire_damage_resistance_%", 75.0),
            ],
        )],
        ..Default::default()
    };
    let rsh = eval_build(shift, &[PhysMaxHit]);
    assert!(rsh.complete);
    approx(rsh.metrics[&PhysMaxHit], 4000.0);

    // #14 Partial ManaBeforeLife (50%, 500 mana, 0 ES) splits 100 chaos hit evenly (50 life taken).
    let mom_partial = BuildSpec {
        base_life: 1000.0,
        base_mana: 500.0,
        base_es: 0.0,
        packets: vec![passive_pkt(
            "mom",
            &[("base_damage_removed_from_mana_before_life_%", 50.0)],
        )],
        scenario: ScenarioInput {
            incoming_chaos_hit: 100.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let rmom = eval_build(mom_partial, &[ChaosLifeTaken, ChaosMaxHit]);
    assert!(rmom.complete);
    approx(rmom.metrics[&ChaosLifeTaken], 50.0);
    approx(rmom.metrics[&ChaosMaxHit], 1500.0);

    // #15 CooldownRecovery More (-50%) halves cooldown-capped APS.
    let mut cd_base = BuildSpec {
        skill_cooldown_ms: Some(1000.0),
        weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 100.0)],
        ..Default::default()
    };
    cd_base.weapons[0].base_aps = 5.0;
    let r_cd0 = eval_build(cd_base.clone(), &[CombinedAps]);
    cd_base.packets.push(passive_pkt(
        "sw",
        &[("base_cooldown_speed_+%_final", -50.0)],
    ));
    let r_cd1 = eval_build(cd_base, &[CombinedAps]);
    assert!(r_cd0.complete && r_cd1.complete);
    assert!(r_cd1.metrics[&CombinedAps] < r_cd0.metrics[&CombinedAps] * 0.55);

    // #16 Per-socketed-rune random element gain works for 1 and 2 runes (no floor(runes/3)).
    for (runes, expected) in [(1.0, 130.0), (2.0, 160.0)] {
        let mut rb = BuildSpec {
            weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 100.0)],
            packets: vec![passive_pkt(
                "rune",
                &[(
                    "non_skill_base_all_damage_%_to_gain_as_random_element_per_socketed_rune",
                    30.0,
                )],
            )],
            ..Default::default()
        };
        rb.scenario.vars.insert(ScenarioVar::SocketedRunes, runes);
        let rr = eval_build(rb, &[MainHandAvgHit]);
        assert!(rr.complete);
        approx(rr.metrics[&MainHandAvgHit], expected);
    }

    // Pack-backed Codex regressions (#1, #3, #6, #7, #12).
    let Some(pack) = load_pack() else {
        return;
    };

    // #1 SupportDefyPlayerTwo implicit lucky attack damage when surrounded (780 -> 936)
    //    AND honest CoverageGate for its unmodeled mana-cost implicit.
    let mut defy = BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 312.0, 1248.0)],
        linked_supports: vec!["SupportDefyPlayerTwo".into()],
        scenario: ScenarioInput {
            conditions: [ConditionKey::WhileSurrounded].into_iter().collect(),
            ..Default::default()
        },
        ..Default::default()
    };
    let r_defy = eval_pack(&pack, defy.clone(), &[MainHandAvgHit]);
    approx(r_defy.metrics[&MainHandAvgHit], 936.0);
    assert_rejected(&r_defy, |u| {
        u.stat_id == "skills_are_usable_without_mana_cost_while_surrounded"
    });
    defy.scenario.conditions.clear();
    let r_defy_off = eval_pack(&pack, defy, &[MainHandAvgHit]);
    approx(r_defy_off.metrics[&MainHandAvgHit], 780.0);

    // #3 Real crossbow WeaponProps.reload_time_ms scales with reload_speed_+% and bolt count.
    let xbow = pack
        .base_items
        .iter()
        .find(|b| b.weapon.is_some_and(|w| w.reload_time_ms > 0))
        .expect("pack must contain crossbows with reload_time_ms > 0");
    let xb_base = BuildSpec {
        equipped_bases: vec![(SlotKind::WeaponMain, xbow.id.clone())],
        skip_base_implicits: true,
        ..Default::default()
    };
    let r_xb0 = eval_pack(&pack, xb_base.clone(), &[CombinedAps]);
    let mut xb_fast = xb_base.clone();
    xb_fast
        .packets
        .push(passive_pkt("rs", &[("reload_speed_+%", 100.0)]));
    let r_xb1 = eval_pack(&pack, xb_fast, &[CombinedAps]);
    assert!(r_xb0.complete && r_xb1.complete);
    assert!(r_xb1.metrics[&CombinedAps] > r_xb0.metrics[&CombinedAps] * 1.1);

    // #6 ReapPlayer lv20 preserves [400, 599] range so 30% Heft yields exact 589.35 (not 574.425).
    let reap = BuildSpec {
        skill_level: Some(("ReapPlayer".into(), 20)),
        packets: vec![passive_pkt(
            "heft",
            &[("support_heft_maximum_physical_damage_+%_final", 30.0)],
        )],
        ..Default::default()
    };
    let r_reap = eval_pack(&pack, reap, &[MainHandAvgHit]);
    approx(r_reap.metrics[&MainHandAvgHit], 589.35);

    // #7 ProfaneRitualPlayer linked with SupportBrutalityPlayerThree -> 0 Chaos DoT DPS.
    let prof_brut = BuildSpec {
        skill_level: Some(("ProfaneRitualPlayer".into(), 19)),
        linked_supports: vec!["SupportBrutalityPlayerThree".into()],
        ..Default::default()
    };
    let r_pb = eval_pack(&pack, prof_brut, &[CombinedDps]);
    approx(r_pb.metrics[&CombinedDps], 0.0);

    // #12 Enfeeble fails closed; Vulnerability reduces enemy_armour and consumes curse limit.
    let enf = BuildSpec {
        active_buffs: vec![("EnfeeblePlayer".into(), 20)],
        ..Default::default()
    };
    let r_enf = eval_pack(&pack, enf.clone(), &[CombinedDps]);
    assert_rejected(&r_enf, |u| u.reason == "unmodeled_curse_stat");

    let mut against_hit = enf;
    against_hit.scenario.enemy_hit_damage = Some([500., 0., 0., 0., 0.]);
    let cursed = eval_pack(&pack, against_hit, &[Ehp, MaxLife]);
    assert!(cursed.complete);
    approx(cursed.metrics[&Ehp] * 0.71, cursed.metrics[&MaxLife]);

    let vuln_base = BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 1000.0, 1000.0)],
        scenario: ScenarioInput {
            enemy_level: Some(82),
            ..Default::default()
        },
        ..Default::default()
    };
    let r_v0 = eval_pack(&pack, vuln_base.clone(), &[MainHandAvgHit]);
    let mut vuln_on = vuln_base;
    vuln_on.active_buffs = vec![
        ("VulnerabilityPlayer".into(), 20),
        ("FlammabilityPlayer".into(), 20),
    ];
    let r_v1 = eval_pack(&pack, vuln_on, &[MainHandAvgHit]);
    assert!(r_v1.complete);
    assert!(r_v1.metrics[&MainHandAvgHit] > r_v0.metrics[&MainHandAvgHit]);
}

#[test]
fn codex_recheck_regressions() {
    use pobr_core::ConditionKey;

    // #2 Poison on critical strike must NOT double-multiply hit_chance.
    //    1000 phys, 1 APS, 100% crit, 5% hit chance, poison_on_critical_strike=1
    //    -> 200 * 1.0 * 0.05 * 4.0 = 40.0 (not 2.0!).
    let mut crit_psn = BuildSpec {
        weapons: vec![WeaponSpec {
            slot: SlotKind::WeaponMain,
            base_phys_min: 1000.0,
            base_phys_max: 1000.0,
            base_aps: 1.0,
            base_crit_pct: 100.0,
            ..Default::default()
        }],
        packets: vec![passive_pkt("poc", &[("poison_on_critical_strike", 1.0)])],
        ..Default::default()
    };
    crit_psn.scenario.enemy_evasion = Some(1_000_000.0); // floors hit_chance to 5%
    let r_cp = eval_build(crit_psn, &[PoisonDps]);
    assert!(r_cp.complete);
    approx(r_cp.metrics[&PoisonDps], 40.0);

    // #6 Unexecuted AilmentDuration (ignite) and ProjectileSpeed More fail closed.
    for stat in [
        "ignite_duration_+%",
        "support_slower_projectiles_projectile_speed_+%_final",
    ] {
        let r = eval_build(
            BuildSpec {
                packets: vec![passive_pkt("unexec", &[(stat, 25.0)])],
                ..Default::default()
            },
            &[CombinedDps],
        );
        assert!(!r.complete, "{stat} must fail closed");
        assert!(
            r.coverage_gate
                .unsupported
                .iter()
                .any(|u| u.reason == "unexecuted_mod_key" && u.stat_id == stat),
            "expected unexecuted_mod_key for {stat}, got {:?}",
            r.coverage_gate.unsupported
        );
    }

    let Some(pack) = load_pack() else {
        return;
    };

    // #1 Crossbow reload must NOT throttle spells or no-ammo crossbow skills;
    //    Double Barrel (+1 bolt) must increase APS over 1-bolt baseline.
    let xbow_id = pack
        .base_items
        .iter()
        .find(|b| b.id.ends_with("/FourCrossbow1"))
        .or_else(|| {
            pack.base_items
                .iter()
                .find(|b| b.weapon.is_some_and(|w| w.reload_time_ms > 0))
        })
        .expect("crossbow base")
        .id
        .clone();
    let lb_plain = eval_pack(
        &pack,
        BuildSpec {
            skill_level: Some(("LightningBoltPlayer".into(), 20)),
            ..Default::default()
        },
        &[CombinedDps],
    );
    let lb_xbow = eval_pack(
        &pack,
        BuildSpec {
            skill_level: Some(("LightningBoltPlayer".into(), 20)),
            equipped_bases: vec![(SlotKind::WeaponMain, xbow_id.clone())],
            skip_base_implicits: true,
            ..Default::default()
        },
        &[CombinedDps],
    );
    assert!(
        lb_plain.complete && lb_xbow.complete,
        "{:?}",
        lb_plain.coverage_gate.unsupported
    );
    approx(
        lb_plain.active_skill_stats["active_skill_base_area_of_effect_radius"].0,
        8.0,
    );
    approx(
        lb_plain.active_skill_stats["movement_speed_+%_final_while_performing_action"].0,
        -70.0,
    );
    approx(
        lb_xbow.metrics[&CombinedDps],
        lb_plain.metrics[&CombinedDps],
    );

    let req_base = BuildSpec {
        skill_level: Some(("CrossbowRequiemPlayer".into(), 20)),
        equipped_bases: vec![(SlotKind::WeaponMain, xbow_id.clone())],
        skip_base_implicits: true,
        ..Default::default()
    };
    let r_req0 = eval_pack(&pack, req_base.clone(), &[CombinedDps, CombinedAps]);
    let mut req_rs = req_base;
    req_rs
        .packets
        .push(passive_pkt("rs", &[("reload_speed_+%", 100.0)]));
    let r_req1 = eval_pack(&pack, req_rs, &[CombinedDps, CombinedAps]);
    approx(r_req1.metrics[&CombinedDps], r_req0.metrics[&CombinedDps]);
    approx(r_req1.metrics[&CombinedAps], r_req0.metrics[&CombinedAps]);

    let xb_1 = BuildSpec {
        equipped_bases: vec![(SlotKind::WeaponMain, xbow_id)],
        skip_base_implicits: true,
        ..Default::default()
    };
    let r_db0 = eval_pack(&pack, xb_1.clone(), &[CombinedAps]);
    let mut xb_2 = xb_1;
    xb_2.linked_supports
        .push("SupportDoubleBarrelPlayerThree".into());
    let r_db1 = eval_pack(&pack, xb_2, &[CombinedAps]);
    assert!(r_db0.complete && r_db1.complete);
    assert!(
        r_db1.metrics[&CombinedAps] > r_db0.metrics[&CombinedAps] * 1.2,
        "Double Barrel (+1 bolt) must increase crossbow APS: {} vs {}",
        r_db1.metrics[&CombinedAps],
        r_db0.metrics[&CombinedAps]
    );

    // #4 Unrecognized combat implicits on active skills must fail closed.
    for (skill_id, expected_imp) in [
        (
            "TriggeredElementalDischargePlayer",
            "elemental_discharge_no_physical_chaos_damage",
        ),
        (
            "BloodstalkerProjectilePlayer",
            "hits_ignore_enemy_monster_physical_damage_reduction",
        ),
    ] {
        let r = eval_pack(
            &pack,
            BuildSpec {
                skill_level: Some((skill_id.into(), 20)),
                ..Default::default()
            },
            &[CombinedDps],
        );
        assert!(!r.complete, "{skill_id} must fail closed");
        assert!(
            r.coverage_gate
                .unsupported
                .iter()
                .any(|u| u.stat_id == expected_imp),
            "expected {expected_imp} in gate for {skill_id}, got {:?}",
            r.coverage_gate.unsupported
        );
    }

    // #5 Support level_stats must be read so SupportChanceToFreezePlayer fails closed cleanly.
    let r_ctf = eval_pack(
        &pack,
        BuildSpec {
            skill_level: Some(("LightningBoltPlayer".into(), 20)),
            linked_supports: vec!["SupportChanceToFreezePlayer".into()],
            ..Default::default()
        },
        &[CombinedDps],
    );
    assert!(!r_ctf.complete);
    assert!(
        r_ctf
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.stat_id == "base_chance_to_freeze_%"),
        "expected base_chance_to_freeze_% from level_stats, got {:?}",
        r_ctf.coverage_gate.unsupported
    );

    // #6 Staff spells get TM::STAFF (passive 7936: 350 -> 392); ailments get skill_ctx (passive 1995: 25% -> 30%).
    let staff_id = pack
        .base_items
        .iter()
        .find(|b| b.name == "Ashen Staff" || b.id.contains("/Staves/"))
        .expect("staff base")
        .id
        .clone();
    let r_staff = eval_pack(
        &pack,
        BuildSpec {
            skill_level: Some(("LightningBoltPlayer".into(), 20)),
            equipped_bases: vec![(SlotKind::WeaponMain, staff_id)],
            skip_base_implicits: true,
            allocated_passives: vec![7936],
            ..Default::default()
        },
        &[CombinedDps],
    );
    assert!(r_staff.complete);
    approx(r_staff.metrics[&CombinedDps], 392.0);

    let r_ga_psn = eval_pack(
        &pack,
        BuildSpec {
            skill_level: Some(("GasArrowPlayer".into(), 20)),
            allocated_passives: vec![1995],
            packets: vec![passive_pkt(
                "p25",
                &[("base_chance_to_poison_on_hit_%", 25.0)],
            )],
            ..Default::default()
        },
        &[PoisonChance],
    );
    assert!(r_ga_psn.complete);
    approx(r_ga_psn.metrics[&PoisonChance], 0.30);

    // #8 Curse target level cap: ElementalWeaknessPlayer Lv1 (max level 20) does NOT apply vs enemy_level 82.
    let ew_lv1 = eval_pack(
        &pack,
        BuildSpec {
            skill_level: Some(("LightningBoltPlayer".into(), 20)),
            active_buffs: vec![("ElementalWeaknessPlayer".into(), 1)],
            scenario: ScenarioInput {
                enemy_level: Some(82),
                ..Default::default()
            },
            ..Default::default()
        },
        &[CombinedDps],
    );
    assert!(ew_lv1.complete);
    approx(ew_lv1.metrics[&CombinedDps], lb_plain.metrics[&CombinedDps]);

    // #10 War Banner Lv20 applies accuracy buff (+50%) as well as +25% More attack dmg;
    //     Defiance Banner Lv20 surfaces unmodeled movement speed buff honestly.
    let mut wb = BuildSpec {
        level: 90,
        weapons: vec![weapon(SlotKind::WeaponMain, 1000.0, 1000.0)],
        active_buffs: vec![("WarBannerPlayer".into(), 20)],
        scenario: ScenarioInput {
            enemy_evasion: Some(2500.0),
            ..Default::default()
        },
        ..Default::default()
    };
    let r_wb_off = eval_pack(&pack, wb.clone(), &[MainHandAvgHit]);
    wb.scenario.conditions.insert(ConditionKey::BannerPlanted);
    let r_wb_on = eval_pack(&pack, wb, &[MainHandAvgHit]);
    assert!(r_wb_off.complete && r_wb_on.complete);
    // Without accuracy buff, +25% More dmg alone would yield exactly 1.25x; accuracy buff lifts it further.
    assert!(
        r_wb_on.metrics[&MainHandAvgHit] > r_wb_off.metrics[&MainHandAvgHit] * 1.35,
        "War Banner accuracy buff must lift AvgHit beyond 1.25x: off={} on={}",
        r_wb_off.metrics[&MainHandAvgHit],
        r_wb_on.metrics[&MainHandAvgHit]
    );

    let db = BuildSpec {
        active_buffs: vec![("DefianceBannerPlayer".into(), 20)],
        scenario: ScenarioInput {
            conditions: [ConditionKey::BannerPlanted].into_iter().collect(),
            ..Default::default()
        },
        ..Default::default()
    };
    let r_db_unmod = eval_pack(&pack, db, &[Armour]);
    assert_rejected(&r_db_unmod, |u| {
        u.reason == "unmodeled_buff_stat"
            && u.stat_id == "base_skill_buff_movement_speed_+%_to_apply"
    });

    // #11 Invalid skill_set_index (255) fails closed; pre-existing empty SourcePacket survives pack resolution.
    let bad_set = eval_pack(
        &pack,
        BuildSpec {
            skill_level: Some(("GasArrowPlayer".into(), 20)),
            skill_set_index: 255,
            ..Default::default()
        },
        &[CombinedDps],
    );
    assert_rejected(&bad_set, |u| u.reason == "unknown_skill_set_index");

    let empty_pkt_pack = eval_pack(
        &pack,
        BuildSpec {
            skill_level: Some(("LightningBoltPlayer".into(), 20)),
            packets: vec![SourcePacket {
                instance_id: SourceInstanceId("empty_user_pkt".into()),
                domain: SourceDomain::Passive,
                slots: vec![],
                provenance: Provenance::default(),
            }],
            ..Default::default()
        },
        &[CombinedDps],
    );
    assert_rejected(&empty_pkt_pack, |u| u.reason == "empty_packet");

    // Codex 373c3d0a #3: TransiencePlayer Lv20 applies +17% CDR & +8% skill speed (350 -> 378 DPS, complete);
    //                    FulminationPlayer fails closed with unmodeled_buff_stat.
    let r_trans = eval_pack(
        &pack,
        BuildSpec {
            skill_level: Some(("LightningBoltPlayer".into(), 20)),
            active_buffs: vec![("TransiencePlayer".into(), 20)],
            ..Default::default()
        },
        &[CombinedDps, CombinedAps],
    );
    assert!(
        r_trans.complete,
        "TransiencePlayer must be complete: {:?}",
        r_trans.coverage_gate.unsupported
    );
    approx(
        r_trans.metrics[&CombinedDps],
        lb_plain.metrics[&CombinedDps] * 1.08,
    );

    let r_fulm = eval_pack(
        &pack,
        BuildSpec {
            skill_level: Some(("LightningBoltPlayer".into(), 20)),
            active_buffs: vec![("FulminationPlayer".into(), 20)],
            ..Default::default()
        },
        &[CombinedDps],
    );
    assert_rejected(&r_fulm, |u| u.reason == "unmodeled_buff_stat");

    // Codex 373c3d0a #5: Non-support skill in linked_supports (`MeleeAtAnimationSpeedFire`) must fail closed
    //                    and NEVER apply its 40% phys->fire conversion to player.
    let r_nonsup = eval_pack(
        &pack,
        BuildSpec {
            weapons: vec![weapon(SlotKind::WeaponMain, 1000.0, 1000.0)],
            linked_supports: vec!["MeleeAtAnimationSpeedFire".into()],
            scenario: ScenarioInput {
                enemy_resists: [0.0, 75.0, 0.0, 0.0, 0.0],
                ..Default::default()
            },
            ..Default::default()
        },
        &[CombinedDps],
    );
    assert!(!r_nonsup.complete);
    approx(r_nonsup.metrics[&CombinedDps], 1000.0);
    assert_rejected(&r_nonsup, |u| {
        u.reason == "non_support_linked_skill" && u.stat_id == "MeleeAtAnimationSpeedFire"
    });

    // Codex 15200e9c #4 (core): TransiencePlayer quality 20 adds +5% CDR (22% vs 17% at Q0).
    let trans_cd = |q: u16| {
        eval_pack(
            &pack,
            BuildSpec {
                weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 100.0)],
                skill_cooldown_ms: Some(6000.0),
                active_buffs: vec![("TransiencePlayer".into(), 20)],
                active_buff_qualities: if q > 0 {
                    vec![("TransiencePlayer".into(), q)]
                } else {
                    vec![]
                },
                ..Default::default()
            },
            &[CombinedAps],
        )
    };
    let r_tq0 = trans_cd(0);
    let r_tq20 = trans_cd(20);
    assert!(r_tq0.complete && r_tq20.complete);
    assert!(
        r_tq20.metrics[&CombinedAps] > r_tq0.metrics[&CombinedAps],
        "Transience Q20 must increase CDR APS over Q0: q0={}, q20={}",
        r_tq0.metrics[&CombinedAps],
        r_tq20.metrics[&CombinedAps]
    );

    // Codex 0f0597eb #7: Non-defence local shield stats containing `armour_`
    //                    (`local_apply_X_armour_break_on_hit`) must NOT inflate shield armour damage.
    let sh_base = BuildSpec {
        equipped_bases: vec![(
            SlotKind::WeaponOff,
            "Metadata/Items/Armours/Shields/FourShieldStr1".into(),
        )],
        skill_level: Some(("ShieldWallPlayer".into(), 20)),
        skip_base_implicits: true,
        ..Default::default()
    };
    let r_sh0 = eval_pack(&pack, sh_base.clone(), &[CombinedDps]);
    let mut sh_brk = sh_base.clone();
    sh_brk.packets.push(SourcePacket {
        instance_id: SourceInstanceId("sh_arm_break".into()),
        domain: SourceDomain::Item {
            slot: SlotKind::WeaponOff,
            is_local_section: true,
        },
        slots: vec![StatSlot {
            stat_id: "local_apply_X_armour_break_on_hit".into(),
            value: 100.0,
            is_local: true,
        }],
        provenance: Provenance::default(),
    });
    let r_sh1 = eval_pack(&pack, sh_brk, &[CombinedDps]);
    approx(r_sh0.metrics[&CombinedDps], 317.25);
    approx(r_sh1.metrics[&CombinedDps], 317.25);
    let mut sh_slammed = sh_base;
    sh_slammed
        .scenario
        .conditions
        .insert(ConditionKey::ShieldWallSlammed);
    let r_sh_slammed = eval_pack(&pack, sh_slammed, &[CombinedDps]);
    approx(r_sh_slammed.metrics[&CombinedDps], 634.5);

    // Codex 15200e9c #6: Support skill (`SupportAddedChaosDamagePlayer`) masquerading as
    //                    active `skill_level` must fail closed and NEVER boost DPS.
    let r_sup_active = eval_pack(
        &pack,
        BuildSpec {
            weapons: vec![weapon(SlotKind::WeaponMain, 1000.0, 1000.0)],
            skill_level: Some(("SupportAddedChaosDamagePlayer".into(), 1)),
            ..Default::default()
        },
        &[CombinedDps],
    );
    assert!(!r_sup_active.complete);
    approx(r_sup_active.metrics[&CombinedDps], 1000.0);
    assert_rejected(&r_sup_active, |u| u.reason == "support_as_active_skill");

    // Codex 15200e9c #8: Single off-hand weapon build must report MainHandAvgHit = 0 (not off-hand's 150).
    let r_oh_only = eval_build(
        BuildSpec {
            weapons: vec![weapon(SlotKind::WeaponOff, 100.0, 100.0)],
            packets: vec![SourcePacket {
                instance_id: SourceInstanceId("oh_phys".into()),
                domain: SourceDomain::Item {
                    slot: SlotKind::WeaponOff,
                    is_local_section: true,
                },
                slots: vec![StatSlot {
                    stat_id: "local_physical_damage_+%".into(),
                    value: 50.0,
                    is_local: true,
                }],
                provenance: Provenance::default(),
            }],
            ..Default::default()
        },
        &[MainHandAps, MainHandAvgHit, OffHandAvgHit],
    );
    assert!(r_oh_only.complete);
    approx(r_oh_only.metrics[&MainHandAps], 0.0);
    approx(r_oh_only.metrics[&MainHandAvgHit], 0.0);
    approx(r_oh_only.metrics[&OffHandAvgHit], 150.0);

    // Codex 373c3d0a #6: Local weapon mods on missing WeaponOff fail closed and NEVER grant bleed/phys;
    //                    dual-wielding keeps local bleed isolated to the owning weapon hand.
    for stat in ["local_chance_to_bleed_on_hit_%", "local_physical_damage_+%"] {
        let r_ghost = eval_build(
            BuildSpec {
                weapons: vec![weapon(SlotKind::WeaponMain, 1000.0, 1000.0)],
                packets: vec![SourcePacket {
                    instance_id: SourceInstanceId(format!("ghost_oh:{stat}")),
                    domain: SourceDomain::Item {
                        slot: SlotKind::WeaponOff,
                        is_local_section: true,
                    },
                    slots: vec![StatSlot {
                        stat_id: stat.into(),
                        value: 25.0,
                        is_local: true,
                    }],
                    provenance: Provenance::default(),
                }],
                ..Default::default()
            },
            &[CombinedDps, BleedChance],
        );
        assert!(
            !r_ghost.complete,
            "{stat} on missing WeaponOff must fail closed"
        );
        approx(r_ghost.metrics[&CombinedDps], 1000.0);
        approx(r_ghost.metrics[&BleedChance], 0.0);
        assert_rejected(&r_ghost, |u| {
            u.reason == "unexecuted_mod_key" && u.stat_id == stat
        });
    }

    let r_dw_bleed = eval_build(
        BuildSpec {
            dual_wield_mode: pobr_core::DualWieldMode::Simultaneous,
            weapons: vec![
                weapon(SlotKind::WeaponMain, 1000.0, 1000.0),
                weapon(SlotKind::WeaponOff, 100.0, 100.0),
            ],
            packets: vec![SourcePacket {
                instance_id: SourceInstanceId("oh_bleed".into()),
                domain: SourceDomain::Item {
                    slot: SlotKind::WeaponOff,
                    is_local_section: true,
                },
                slots: vec![StatSlot {
                    stat_id: "local_chance_to_bleed_on_hit_%".into(),
                    value: 25.0,
                    is_local: true,
                }],
                provenance: Provenance::default(),
            }],
            ..Default::default()
        },
        &[BleedDps],
    );
    assert!(r_dw_bleed.complete);
    // Only off-hand (100 phys) has local 25% bleed -> 100 * 0.15 * 0.25 = 3.75 (NOT 37.5 from main hand!).
    approx(r_dw_bleed.metrics[&BleedDps], 3.75);
}

#[test]
fn wave4_deadly_poison_barrage_point_blank_crit_ignore_and_life_cost() {
    // 1. SupportDeadlyPoisonPlayerTwo `-30%` less Hit damage reduces MainHandAvgHit
    //    WITHOUT cutting PoisonDps (ailment base hit uses pre-HitDamage damaging_hit).
    let mut base_poison = BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 1000.0, 1000.0)],
        skill_can_poison: true,
        packets: vec![SourcePacket {
            instance_id: SourceInstanceId("poison_100".into()),
            domain: SourceDomain::Passive,
            slots: vec![StatSlot {
                stat_id: "base_chance_to_poison_on_hit_%".into(),
                value: 100.0,
                is_local: false,
            }],
            provenance: Provenance::default(),
        }],
        ..Default::default()
    };
    base_poison.scenario.vars.insert(ScenarioVar::Rage, 20.0);
    let r_p0 = eval_build(base_poison.clone(), &[MainHandAvgHit, PoisonDps]);
    let mut with_dp = base_poison.clone();
    with_dp.packets.push(SourcePacket {
        instance_id: SourceInstanceId("deadly_poison".into()),
        domain: SourceDomain::Passive,
        slots: vec![
            StatSlot {
                stat_id: "support_deadly_poison_hit_damage_+%_final".into(),
                value: -30.0,
                is_local: false,
            },
            StatSlot {
                stat_id: "faster_poison_%_per_current_rage".into(),
                value: 1.0,
                is_local: false,
            },
        ],
        provenance: Provenance::default(),
    });
    let r_p1 = eval_build(with_dp, &[MainHandAvgHit, PoisonDps]);
    assert!(r_p0.complete && r_p1.complete);
    approx(
        r_p1.metrics[&MainHandAvgHit],
        r_p0.metrics[&MainHandAvgHit] * 0.70,
    );
    // Pre-HitDamage poison base unchanged, scaled +20% faster from 20 Rage (Tacati's Ire).
    approx(r_p1.metrics[&PoisonDps], r_p0.metrics[&PoisonDps] * 1.20);

    // 2. Resolute Technique (`AlwaysHit` + `CannotCrit`) and `CritIgnorePositiveElemRes` +
    //    `attack_crit_chance_override_%`.
    let r_rt = eval_build(
        BuildSpec {
            weapons: vec![WeaponSpec {
                base_crit_pct: 50.0,
                ..weapon(SlotKind::WeaponMain, 100.0, 100.0)
            }],
            scenario: ScenarioInput {
                enemy_evasion: Some(50_000.0),
                ..Default::default()
            },
            packets: vec![SourcePacket {
                instance_id: SourceInstanceId("rt".into()),
                domain: SourceDomain::Passive,
                slots: vec![StatSlot {
                    stat_id: "resolute_technique".into(),
                    value: 1.0,
                    is_local: false,
                }],
                provenance: Provenance::default(),
            }],
            ..Default::default()
        },
        &[CritChance, CombinedDps],
    );
    assert!(r_rt.complete);
    approx(r_rt.metrics[&CritChance], 0.0);
    // AlwaysHit overrides 50k enemy evasion, CannotCrit removes crit -> exact 100.0 DPS.
    approx(r_rt.metrics[&CombinedDps], 100.0);

    let r_crit_ign = eval_build(
        BuildSpec {
            weapons: vec![WeaponSpec {
                base_crit_pct: 5.0,
                ..weapon(SlotKind::WeaponMain, 0.0, 0.0)
            }],
            scenario: ScenarioInput {
                apply_crit_average: true,
                enemy_resists: [0.0, 50.0, 50.0, 50.0, 0.0],
                ..Default::default()
            },
            packets: vec![SourcePacket {
                instance_id: SourceInstanceId("crit_ign".into()),
                domain: SourceDomain::Passive,
                slots: vec![
                    StatSlot {
                        stat_id: "attack_minimum_added_cold_damage".into(),
                        value: 100.0,
                        is_local: false,
                    },
                    StatSlot {
                        stat_id: "attack_maximum_added_cold_damage".into(),
                        value: 100.0,
                        is_local: false,
                    },
                    StatSlot {
                        stat_id: "attack_crit_chance_override_%".into(),
                        value: 50.0,
                        is_local: false,
                    },
                    StatSlot {
                        stat_id: "critical_strikes_ignore_positive_elemental_resistances".into(),
                        value: 1.0,
                        is_local: false,
                    },
                ],
                provenance: Provenance::default(),
            }],
            ..Default::default()
        },
        &[MainHandAvgHit, CritChance],
    );
    assert!(r_crit_ign.complete);
    approx(r_crit_ign.metrics[&CritChance], 0.50);
    // 50% non-crit at 50% res (100 * 0.5 = 50) + 50% crit ignoring positive res (100 * 2.0 = 200) -> 125.
    approx(r_crit_ign.metrics[&MainHandAvgHit], 125.0);

    // 3. Pack-backed checks: BarragePlayer on Barrageable vs non-Barrageable + Point Blank on projectile +
    //    auto-derived SkillLifeCost feeding SupportAtaluiBloodlettingPlayer.
    let Some(pack) = load_pack() else {
        return;
    };
    let barrage_eval = |skill: &str, q: u16, frenzy: f64, heightened: bool| {
        let mut sc = ScenarioInput::default();
        if frenzy > 0.0 {
            sc.vars.insert(ScenarioVar::FrenzyCharges, frenzy);
        }
        eval_pack(
            &pack,
            BuildSpec {
                weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 100.0)],
                skill_level: Some((skill.into(), 20)),
                active_buffs: vec![("BarragePlayer".into(), 20)],
                active_buff_qualities: if q > 0 {
                    vec![("BarragePlayer".into(), q)]
                } else {
                    vec![]
                },
                active_buff_supports: if heightened {
                    [
                        "SupportHeightenedChargesPlayer",
                        "SupportPerpetualChargePlayer",
                    ]
                    .map(|link| ("BarragePlayer".into(), link.into()))
                    .into()
                } else {
                    vec![]
                },
                scenario: sc,
                ..Default::default()
            },
            &[CombinedDps, MainHandAvgHit, CombinedAps],
        )
    };
    // IceShotPlayer is Barrageable: Q0 (2 repeats * 0.50) -> 2.00x; Q20 (2 repeats * 0.55) -> 2.10x;
    // Q20 + 3 Frenzy + HeightenedCharges (2 + 3*1.25 = 5.75 repeats * 0.55) -> 4.1625x.
    let r_b0 = barrage_eval("IceShotPlayer", 0, 0.0, false);
    let r_b20 = barrage_eval("IceShotPlayer", 20, 0.0, false);
    let r_bf = barrage_eval("IceShotPlayer", 20, 3.0, true);
    let mult = |r: &pobr_core::EvalReport| {
        r.metrics[&CombinedDps] / (r.metrics[&MainHandAvgHit] * r.metrics[&CombinedAps])
    };
    approx(mult(&r_b0), 2.00);
    approx(mult(&r_b20), 2.10);
    approx(mult(&r_bf), 4.1625);
    approx(
        r_bf.buff_stats["BarragePlayer"]["expected_charges_left"],
        0.75,
    );

    // ShieldWallPlayer is NOT Barrageable -> Barrage must NOT multiply its DPS.
    let r_non_barrage = eval_pack(
        &pack,
        BuildSpec {
            equipped_bases: vec![(
                SlotKind::WeaponOff,
                "Metadata/Items/Armours/Shields/FourShieldStr1".into(),
            )],
            skill_level: Some(("ShieldWallPlayer".into(), 20)),
            active_buffs: vec![("BarragePlayer".into(), 20)],
            skip_base_implicits: true,
            ..Default::default()
        },
        &[CombinedDps, MainHandAvgHit, CombinedAps],
    );
    approx(mult(&r_non_barrage), 1.0);

    // Point Blank on IceShotPlayer (Projectile) at 2.0m (20 units) gives full +20% more vs 7.0m (70 units).
    let pb_eval = |dist: f64| {
        eval_pack(
            &pack,
            BuildSpec {
                weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 100.0)],
                skill_level: Some(("IceShotPlayer".into(), 20)),
                scenario: ScenarioInput {
                    enemy_distance: Some(dist),
                    ..Default::default()
                },
                packets: vec![SourcePacket {
                    instance_id: SourceInstanceId("pb".into()),
                    domain: SourceDomain::Passive,
                    slots: vec![StatSlot {
                        stat_id:
                            "deadeye_projectile_damage_+%_final_max_as_distance_travelled_decreases"
                                .into(),
                        value: 20.0,
                        is_local: false,
                    }],
                    provenance: Provenance::default(),
                }],
                ..Default::default()
            },
            &[MainHandAvgHit],
        )
    };
    approx(
        pb_eval(20.0).metrics[&MainHandAvgHit] / pb_eval(70.0).metrics[&MainHandAvgHit],
        1.20,
    );

    // Auto-derived SkillLifeCost feeds SupportAtaluiBloodlettingPlayer when base_mana_cost > 0.
    let atalui_pack = pack
        .find_skill_level("CometPlayer", 0, 20)
        .is_some_and(|l| l.base_mana_cost > 0);
    if atalui_pack {
        let eval_comet = |with_atalui: bool| {
            eval_pack(
                &pack,
                BuildSpec {
                    skill_level: Some(("CometPlayer".into(), 20)),
                    linked_supports: if with_atalui {
                        vec!["SupportAtaluiBloodlettingPlayer".into()]
                    } else {
                        vec![]
                    },
                    ..Default::default()
                },
                &[MainHandAvgHit],
            )
        };
        let hit0 = eval_comet(false).metrics[&MainHandAvgHit];
        let hit1 = eval_comet(true).metrics[&MainHandAvgHit];
        assert!(
            hit1 > hit0 * 1.05,
            "Atalui's Bloodletting with auto-derived SkillLifeCost must boost Comet hit: {hit0} -> {hit1}"
        );
    }
}

#[test]
fn wave4_ignite_flammability_beidat_pain_attunement_block_luck_pen_floor_and_partial_lucky() {
    use pobr_core::SpellSpec;

    // 1. Sustained PoE2 Ignite (`apply_crit_average: true` + threshold) stacks Flammability over 8s
    //    and picks the strongest Ignite roll & crit chance over 5s duration.
    let ign_eval = |crit_avg: bool| {
        eval_build(
            BuildSpec {
                spell_base: Some(SpellSpec {
                    base_min: Some([0.0, 100.0, 0.0, 0.0, 0.0]),
                    base_max: Some([0.0, 900.0, 0.0, 0.0, 0.0]),
                    base_cast_rate: 2.0, // 2 casts/sec -> 16 Flammability hits over 8s, 10 Ignite hits over 5s
                    base_crit_pct: 20.0,
                    ..Default::default()
                }),
                scenario: ScenarioInput {
                    enemy_ailment_threshold: Some(10_000.0),
                    apply_crit_average: crit_avg,
                    ..Default::default()
                },
                ..Default::default()
            },
            &[IgniteChance, IgniteDps],
        )
    };
    let single = ign_eval(false);
    let sustained = ign_eval(true);
    assert!(sustained.complete);
    assert!(sustained.metrics[&IgniteChance] > single.metrics[&IgniteChance] * 5.0);
    assert!(sustained.metrics[&IgniteDps] > single.metrics[&IgniteDps] * 10.0);

    // 2. Beidat's Gaze/Will/Hand + Pain Attunement (requires BOTH OnLowLife AND BeenHitRecently)
    //    + Chaos Inoculation automatically implies OnFullLife.
    let eval_pa = |ll: bool, hit_rec: bool| {
        let mut sc = ScenarioInput::default();
        if ll {
            sc.conditions.insert(ConditionKey::OnLowLife);
        }
        if hit_rec {
            sc.conditions.insert(ConditionKey::BeenHitRecently);
        }
        eval_build(
            BuildSpec {
                base_life: 1200.0,
                base_mana: 100.0,
                weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 100.0)],
                packets: vec![passive_pkt(
                    "beidat_pa",
                    &[
                        ("ascendancy_beidats_gaze_mana_+_per_X_maximum_life", 6.0),
                        ("ascendancy_beidats_will_spirit_+_per_X_maximum_life", 25.0),
                        ("keystone_pain_attunement", 1.0),
                    ],
                )],
                scenario: sc,
                ..Default::default()
            },
            &[MaxMana, Spirit, MainHandAvgHit],
        )
    };
    let pa00 = eval_pa(false, false);
    let pa10 = eval_pa(true, false);
    let pa11 = eval_pa(true, true);
    assert!(pa11.complete);
    approx(pa00.metrics[&MaxMana], 300.0); // 100 + floor(1200/6)
    approx(pa00.metrics[&Spirit], 48.0); // floor(1200/25)
    approx(pa00.metrics[&MainHandAvgHit], 100.0);
    approx(pa10.metrics[&MainHandAvgHit], 100.0);
    approx(pa11.metrics[&MainHandAvgHit], 120.0);

    let ci_full = eval_build(
        BuildSpec {
            weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 100.0)],
            packets: vec![passive_pkt(
                "ci_full",
                &[
                    ("keystone_chaos_inoculation", 1.0),
                    ("attack_damage_+%_when_on_full_life", 50.0),
                ],
            )],
            ..Default::default()
        },
        &[MainHandAvgHit],
    );
    assert!(ci_full.complete);
    approx(ci_full.metrics[&MainHandAvgHit], 150.0);

    // 3. Chernobog's Pillar + Turtle Charm (75% max block) + Lucky/Unlucky block chance.
    let blk = |luck: f64| {
        eval_build(
            BuildSpec {
                base_block_chance: 40.0,
                weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 100.0)],
                packets: vec![passive_pkt(
                    "blk",
                    &[
                        ("maximum_block_chance_override", 75.0),
                        ("block_chance_+%", 50.0), // 40 * 1.5 = 60% (above default 50% cap!)
                        ("base_block_chance_luck", luck),
                        (
                            "non_skill_all_damage_%_to_gain_as_fire_+_per_1%_attack_block_chance",
                            1.0,
                        ),
                    ],
                )],
                ..Default::default()
            },
            &[BlockChance, MainHandAvgHit],
        )
    };
    let b0 = blk(0.0);
    let bl = blk(1.0);
    let bu = blk(-1.0);
    assert!(b0.complete && bl.complete && bu.complete);
    approx(b0.metrics[&BlockChance], 60.0);
    approx(b0.metrics[&MainHandAvgHit], 160.0); // 100 phys + 60% extra fire
    approx(bl.metrics[&BlockChance], 84.0); // 1 - 0.4^2 = 0.84
    approx(bu.metrics[&BlockChance], 36.0); // 0.6^2 = 0.36

    // 4. Leopold's Applause negative elem penetration floor (-50%) & partial Lucky roll (30%).
    let leo = eval_build(
        BuildSpec {
            spell_base: Some(SpellSpec {
                base_min: Some([0.0, 0.0, 0.0, 100.0, 0.0]),
                base_max: Some([0.0, 0.0, 0.0, 700.0, 0.0]),
                base_cast_rate: 1.0,
                ..Default::default()
            }),
            scenario: ScenarioInput {
                enemy_resists: [0.0, 0.0, 0.0, 10.0, 0.0],
                ..Default::default()
            },
            packets: vec![passive_pkt(
                "leo_lucky",
                &[
                    ("base_reduce_enemy_lightning_resistance_%", 80.0), // clamps at -50% (not 0%, not -70%)
                    ("elemental_penetration_can_go_down_to_override", 1.0),
                    ("chance_for_extra_damage_roll_with_lightning_damage_%", 30.0),
                ],
            )],
            ..Default::default()
        },
        &[MainHandAvgHit],
    );
    assert!(leo.complete);
    // expected_roll_prob(100, 700, 0.30) = 400 + 600/6*0.30 = 430; res=-50% => *1.5 = 645.
    approx(leo.metrics[&MainHandAvgHit], 645.0);
}

#[test]
fn wave4_mainline_b_tricolor_stone_skin_tailwind_soulless_indomitable_doryani_and_oasis() {
    use pobr_core::SpellSpec;

    // 1. Tri-color jewel Exposure (gated on HasRubyEmerald + EffectiveMode), Debilitate
    //    (HasEmeraldSapphire -> -10% damage taken), and Blind (HasRubySapphire -> -20% enemy accuracy).
    let eval_tri = |on: bool| {
        let mut sc = ScenarioInput {
            enemy_accuracy: Some(1000.0),
            enemy_resists: [0.0, 20.0, 20.0, 20.0, 0.0],
            ..Default::default()
        };
        if on {
            sc.conditions.insert(ConditionKey::HasRubyEmerald);
            sc.conditions.insert(ConditionKey::EffectiveMode);
            sc.conditions.insert(ConditionKey::HasEmeraldSapphire);
            sc.conditions.insert(ConditionKey::HasRubySapphire);
        }
        eval_build(
            BuildSpec {
                base_life: 1000.0,
                base_evasion: 1000.0,
                spell_base: Some(SpellSpec {
                    base_min: Some([0.0, 100.0, 0.0, 0.0, 0.0]),
                    base_max: Some([0.0, 100.0, 0.0, 0.0, 0.0]),
                    base_cast_rate: 1.0,
                    ..Default::default()
                }),
                packets: vec![passive_pkt(
                    "tri",
                    &[
                        ("apply_exposure_on_hit_while_ruby_emerald_socketed", 1.0),
                        (
                            "apply_debilitate_on_hit_while_emerald_sapphire_socketed",
                            1.0,
                        ),
                        ("apply_blind_on_hit_while_ruby_sapphire_socketed", 1.0),
                    ],
                )],
                scenario: sc,
                ..Default::default()
            },
            &[MainHandAvgHit, PhysMaxHit, EvadeChance],
        )
    };
    let t0 = eval_tri(false);
    let t1 = eval_tri(true);
    assert!(t0.complete && t1.complete);
    approx(t0.metrics[&MainHandAvgHit], 80.0); // 20% fire res
    approx(t1.metrics[&MainHandAvgHit], 100.0); // 20% - 20% exposure = 0% res
    approx(t1.metrics[&PhysMaxHit], t0.metrics[&PhysMaxHit] / 0.90);
    assert!(t1.metrics[&EvadeChance] > t0.metrics[&EvadeChance]);

    // 2. Stone Skin toggle (`HasStoneSkin`) + Tailwind stacks (`TailwindStacks`, capped at 10).
    let eval_ss_tw = |ss: bool, tw: f64| {
        let mut sc = ScenarioInput::default();
        if ss {
            sc.conditions.insert(ConditionKey::HasStoneSkin);
        }
        sc.vars.insert(ScenarioVar::TailwindStacks, tw);
        eval_build(
            BuildSpec {
                base_life: 1000.0,
                base_evasion: 1000.0,
                weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 100.0)],
                packets: vec![passive_pkt(
                    "ss_tw",
                    &[
                        (
                            "stone_skin_grants_attack_damage_+%_final_you_use_yourself",
                            15.0,
                        ),
                        ("stone_skin_grants_damage_taken_+%_final", -40.0),
                        ("gain_tailwind_stack_on_skill_use", 1.0),
                    ],
                )],
                scenario: sc,
                ..Default::default()
            },
            &[MainHandAvgHit, CombinedAps, Evasion, PhysMaxHit],
        )
    };
    let s0 = eval_ss_tw(false, 0.0);
    let s1 = eval_ss_tw(true, 15.0); // Tailwind clamps at 10 stacks (+20% atk speed, +100% eva)
    assert!(s0.complete && s1.complete);
    approx(
        s1.metrics[&MainHandAvgHit],
        s0.metrics[&MainHandAvgHit] * 1.15,
    );
    approx(s1.metrics[&CombinedAps], s0.metrics[&CombinedAps] * 1.20);
    approx(s1.metrics[&Evasion], 2000.0);
    approx(s1.metrics[&PhysMaxHit], s0.metrics[&PhysMaxHit] / 0.60);

    // 3. Soulless Form (no inherent mana regen + 6% max life/s as mana regen), Indomitable Will
    //    (adds % max mana instead of max ES to stun threshold), Oasis (no charms + 30% more flask),
    //    and Doryani's Prototype (enemy lightning resist equals player's; player lightning res = 0).
    let sf = eval_build(
        BuildSpec {
            base_life: 2000.0,
            base_mana: 1000.0,
            base_es: 500.0,
            spell_base: Some(SpellSpec {
                base_min: Some([0.0, 0.0, 0.0, 100.0, 0.0]),
                base_max: Some([0.0, 0.0, 0.0, 100.0, 0.0]),
                base_cast_rate: 1.0,
                ..Default::default()
            }),
            scenario: ScenarioInput {
                base_resistance_penalty: -60.0,
                enemy_resists: [0.0, 0.0, 0.0, 50.0, 0.0],
                ..Default::default()
            },
            packets: vec![passive_pkt(
                "keystones_b",
                &[
                    ("no_inherent_mana_regeneration", 1.0),
                    ("regenerate_mana_equal_to_x%_of_life_per_minute", 360.0), // 6% of 2000 = 120/s
                    (
                        "keystone_add_mana_to_thresholds_instead_of_energy_shield",
                        1.0,
                    ),
                    ("add_%_maximum_energy_shield_to_stun_threshold", 50.0), // 50% of 1000 mana = +500
                    ("keystone_oasis", 1.0),
                    ("enemies_in_presence_lightning_resist_equal_to_yours", 1.0),
                    (
                        "lightning_resistance_does_not_apply_to_lighting_damage",
                        1.0,
                    ),
                    ("armour_+_per_1_spirit", 10.0),
                    ("local_spirit", 50.0),
                    (
                        "hits_ignore_enemy_monster_physical_damage_reduction_%_chance",
                        50.0,
                    ),
                ],
            )],
            ..Default::default()
        },
        &[
            ManaRegen,
            StunThreshold,
            FlaskRecoveryMult,
            CharmUtilityMult,
            Armour,
            LightningRes,
            MainHandAvgHit,
        ],
    );
    assert!(sf.complete);
    approx(sf.metrics[&ManaRegen], 120.0);
    approx(sf.metrics[&StunThreshold], 2500.0); // 2000 life + 50% of 1000 mana
    approx(sf.metrics[&FlaskRecoveryMult], 130.0);
    approx(sf.metrics[&CharmUtilityMult], 0.0);
    approx(sf.metrics[&Armour], 500.0); // 50 spirit * 10
    approx(sf.metrics[&LightningRes], 0.0); // player lightning res ignored
    approx(sf.metrics[&MainHandAvgHit], 160.0); // enemy lightning res = -60% => 1.6x
}

#[test]
fn passive_counts_scale_in_whole_steps_and_require_paired_caps() {
    use ScenarioVar as V;
    for (attacks, missing, aps, regen) in [
        (0.0, 0.0, 1.0, 12.0),
        (2.0, 29.0, 1.06, 14.4),
        (9.0, 100.0, 1.12, 24.0),
    ] {
        let r = eval_build(
            BuildSpec {
                weapons: vec![weapon(SlotKind::WeaponMain, 100.0, 100.0)],
                scenario: ScenarioInput {
                    vars: [
                        (V::AttacksUsedRecently, attacks),
                        (V::MissingManaPct, missing),
                    ]
                    .into(),
                    ..Default::default()
                },
                packets: vec![passive_pkt(
                    "steps",
                    &[
                        ("attack_speed_+%_per_attack_used_recently_up_to_12%", 3.0),
                        ("mana_regeneration_rate_+%_per_10%_missing_mana", 10.0),
                    ],
                )],
                ..Default::default()
            },
            &[MainHandAps, ManaRegen],
        );
        assert!(r.complete);
        approx(r.metrics[&MainHandAps], aps);
        approx(r.metrics[&ManaRegen], regen);
    }
    let reg = pobr_core::build_default_registry().unwrap();
    for stat in [
        "sword_notable_attack_speed_+%_per_enemy_killed_recently_with_cap",
        "sword_notable_attack_speed_+%_per_enemy_killed_recently_cap",
        "life_recovery_rate_+%_per_5%_missing_life",
        "missing_life_%_gained_as_life_before_hit",
    ] {
        let (effects, gate) = reg.bind_packet(&passive_pkt("partial", &[(stat, 5.0)]));
        assert!(effects.is_empty());
        assert_eq!(gate.unsupported[0].stat_id, stat);
    }
}

#[test]
fn real_passives_distinguish_warcry_counts_and_cap_sword_bonuses() {
    use ScenarioVar as V;
    let Some(pack) = load_pack() else { return };
    let sword = pack
        .base_items
        .iter()
        .find(|b| b.weapon.is_some() && b.id.contains("Sword"))
        .unwrap();
    let eval = |sword_equipped, different, uses, count| {
        let mut b = BuildSpec {
            allocated_passives: vec![9187, 38053, 27290, 59263, 2814, 48925, 1352, 52684],
            ..Default::default()
        };
        b.scenario.vars = [
            (V::DifferentWarcriesUsedRecently, different),
            (V::WarcriesUsedRecently, uses),
            (V::EnemiesKilledRecently, count),
            (V::EnemiesIgnitedLastEightSeconds, count),
            (V::EnemiesFrozenLastEightSeconds, count),
            (V::EnemyHitsTakenRecently, count),
            (V::BlindedEnemiesInPresence, count),
        ]
        .into();
        if sword_equipped {
            b.equipped_bases
                .push((SlotKind::WeaponMain, sword.id.clone()));
        }
        let r = eval_pack(
            &pack,
            b,
            &[
                MainHandAvgHit,
                MainHandAps,
                AreaOfEffect,
                SkillDuration,
                StunThreshold,
            ],
        );
        assert!(r.complete, "{:?}", r.coverage_gate.unsupported);
        r.metrics
    };
    let plain = eval(false, 0.0, 0.0, 0.0);
    approx(plain[&MainHandAvgHit], 150.0);
    let cries = eval(false, 2.0, 3.0, 0.0);
    approx(cries[&MainHandAvgHit], 246.0);
    let no_sword = eval(false, 0.0, 0.0, 2.0);
    approx(no_sword[&MainHandAvgHit], 165.0);
    approx(no_sword[&MainHandAps], plain[&MainHandAps]);
    approx(no_sword[&AreaOfEffect], 108.0);
    let base = eval(true, 0.0, 0.0, 0.0);
    for (count, speed, area, duration, stun) in [
        (2.0, 1.04, 114.0, 116.0, 1.2),
        (15.0, 1.2, 170.0, 140.0, 2.0),
    ] {
        let m = eval(true, 0.0, 0.0, count);
        approx(m[&MainHandAps], base[&MainHandAps] * speed);
        approx(m[&AreaOfEffect], area);
        approx(m[&SkillDuration], duration);
        approx(m[&StunThreshold], base[&StunThreshold] * stun);
    }
}

#[test]
fn flask_and_charm_utility_cannot_stand_in_for_recovery_amount() {
    use MetricId::{CharmUtilityMult, FlaskManaRecoveryMult, FlaskRecoveryMult};
    let metrics = [
        FlaskRecoveryMult,
        FlaskManaRecoveryMult,
        CharmUtilityMult,
        FlaskLifeRecoveryRateMult,
        FlaskManaRecoveryRateMult,
        LifeFlaskChargesGainedMult,
        ManaFlaskChargesGainedMult,
        LifeFlaskChargesUsedMult,
        ManaFlaskChargesUsedMult,
        FlaskDurationMult,
        CharmChargesGainedMult,
        CharmChargesUsedMult,
        CharmDurationMult,
    ];
    let unsupported = [
        "local_charges_used_+%",
        "local_flask_duration_+%_final",
        "local_flask_enemies_ignited_during_flask_effect_damage_taken_+%",
        "local_flask_recovery_speed_+%",
        "flasks_%_chance_to_not_consume_charges",
        "magic_charm_effect_+%",
    ];
    let r = eval_build(
        BuildSpec {
            packets: vec![
                passive_pkt("utility", &unsupported.map(|s| (s, 50.0))),
                passive_pkt(
                    "charm",
                    &[
                        ("charm_charges_gained_+%", 50.0),
                        ("charm_charges_used_+%", -25.0),
                        ("charm_duration_+%", 30.0),
                    ],
                ),
                item_pkt(
                    "amount",
                    SlotKind::Flask,
                    &[
                        ("local_flask_life_to_recover_+%", 20.0, true),
                        ("local_flask_life_to_recover_+%_final", 25.0, true),
                        ("local_flask_mana_to_recover_+%", 15.0, true),
                    ],
                ),
            ],
            ..Default::default()
        },
        &metrics,
    );
    assert!(!r.complete);
    assert_eq!(
        r.coverage_gate
            .unsupported
            .iter()
            .map(|u| u.stat_id.as_str())
            .collect::<Vec<_>>(),
        unsupported
    );
    approx(r.metrics[&FlaskRecoveryMult], 150.0);
    approx(r.metrics[&FlaskManaRecoveryMult], 115.0);
    approx(r.metrics[&CharmUtilityMult], 100.0);
    approx(r.metrics[&CharmChargesGainedMult], 150.0);
    approx(r.metrics[&CharmChargesUsedMult], 75.0);
    approx(r.metrics[&CharmDurationMult], 130.0);
    approx(r.metrics[&FlaskLifeRecoveryRateMult], 100.0);
    approx(r.metrics[&FlaskManaRecoveryRateMult], 100.0);

    let Some(pack) = load_pack() else { return };
    let r = eval_pack(
        &pack,
        BuildSpec {
            allocated_passives: vec![16, 413, 17706, 16329, 7183, 247, 989, 1973, 17133],
            ..Default::default()
        },
        &metrics,
    );
    assert!(!r.complete);
    assert_eq!(r.coverage_gate.unsupported.len(), 1);
    assert_eq!(
        r.coverage_gate.unsupported[0].stat_id,
        "guard_flask_effect_+%"
    );
    approx(r.metrics[&LifeFlaskChargesGainedMult], 120.0);
    approx(r.metrics[&ManaFlaskChargesGainedMult], 115.0);
    approx(r.metrics[&LifeFlaskChargesUsedMult], 95.0);
    approx(r.metrics[&ManaFlaskChargesUsedMult], 91.0);
    approx(r.metrics[&FlaskDurationMult], 110.0);
    approx(r.metrics[&FlaskRecoveryMult], 120.0);
    approx(r.metrics[&FlaskManaRecoveryMult], 125.0);
    approx(r.metrics[&FlaskLifeRecoveryRateMult], 140.0);
    approx(r.metrics[&FlaskManaRecoveryRateMult], 100.0);
}

#[test]
fn charge_sequences_use_whole_charges_and_kills_during_this_use() {
    use ScenarioVar::*;
    let Some(pack) = load_pack() else { return };
    for (id, charges, kills, hits) in [
        ("FlickerStrikePlayer", 2., 0., 5.),
        ("EvisceratePlayer", 0., 0., 0.),
        ("EvisceratePlayer", 1., 0., 4.),
        ("EvisceratePlayer", 2., 1., 14.),
    ] {
        let mut b = BuildSpec {
            skill_level: Some((id.into(), 20)),
            skill_quality: 20,
            ..Default::default()
        };
        b.scenario.vars.extend([
            (FrenzyCharges, charges),
            (PowerCharges, charges),
            (NormalKillsDuringSkill, kills),
            (MagicKillsDuringSkill, kills),
            (RareOrUniqueKillsDuringSkill, kills),
        ]);
        let r = eval_pack(&pack, b, &[CombinedDps, CombinedAps]);
        if hits == 0. {
            assert_eq!(r.metrics[&CombinedDps], 0.);
            assert_eq!(r.skill_use["frenzy_charges_needed"], 1.);
        } else {
            approx(r.skill_use["strikes_per_use"], hits);
            approx(
                r.skill_use["seconds_per_use"] * r.metrics[&CombinedAps],
                hits,
            );
            if id == "EvisceratePlayer" {
                approx(
                    r.skill_use["average_strike_damage_mult"],
                    100. + 2.5 * (hits - 1.),
                );
                approx(r.skill_use["zone_radius_m"], 6. * (1. + 0.3 * kills));
            }
        }
    }
}

#[test]
fn fork_pierce_and_chance_modifiers_do_not_grant_chains() {
    let unsupported = [
        "projectiles_fork",
        "projectile_chance_to_fork_%",
        "chance_to_fork_extra_projectile_%",
        "support_fork_forked_projectile_damage_+%_final",
        "always_pierce",
        "base_chance_to_pierce_%",
        "projectile_base_number_of_targets_to_pierce",
        "arrow_base_number_of_targets_to_pierce",
        "base_additional_chain_chance_%",
        "local_additional_attack_chain_chance_%",
        "projectile_chance_to_chain_1_extra_time_from_terrain_%",
    ];
    let r = eval_build(
        BuildSpec {
            active_skill_types: vec!["Projectile".into()],
            packets: vec![
                passive_pkt("chains", &[("number_of_chains", 2.0)]),
                passive_pkt("other", &unsupported.map(|s| (s, 25.0))),
            ],
            ..Default::default()
        },
        &[ProjectileChains, MainHandAvgHit],
    );
    assert!(!r.complete);
    assert_eq!(
        r.coverage_gate
            .unsupported
            .iter()
            .map(|u| u.stat_id.as_str())
            .collect::<Vec<_>>(),
        unsupported
    );
    approx(r.metrics[&ProjectileChains], 2.0);
    approx(r.metrics[&MainHandAvgHit], 150.0);

    let Some(pack) = load_pack() else { return };
    let r = eval_pack(
        &pack,
        BuildSpec {
            allocated_passives: vec![9151],
            skill_level: Some(("SparkPlayer".into(), 20)),
            linked_supports: vec!["SupportForkPlayer".into()],
            ..Default::default()
        },
        &[ProjectileChains],
    );
    assert!(!r.complete);
    approx(r.metrics[&ProjectileChains], 0.0);
    for id in [
        "chance_to_fork_extra_projectile_%",
        "projectiles_fork",
        "support_fork_forked_projectile_damage_+%_final",
    ] {
        assert!(
            r.coverage_gate.unsupported.iter().any(|u| u.stat_id == id),
            "{:?}",
            r.coverage_gate.unsupported
        );
    }
}

#[test]
fn pattern_tails_keep_skill_tags_modes_and_unknown_qualifiers() {
    let r = eval_build(
        BuildSpec {
            active_skill_types: vec!["Projectile".into()],
            packets: vec![passive_pkt(
                "tails",
                &[
                    ("projectile_attack_speed_+%", 20.0),
                    ("projectile_attack_speed_+%_final", 50.0),
                    ("projectile_cast_speed_+%", 100.0),
                    ("projectile_critical_hit_damage_+%", 30.0),
                    ("forked_projectile_damage_+%_final", 40.0),
                    ("projectile_accuracy_rating_+%_final", 10.0),
                ],
            )],
            ..Default::default()
        },
        &[MainHandAps, MainHandAvgHit, CritMult],
    );
    assert!(!r.complete);
    assert_eq!(r.coverage_gate.unsupported.len(), 2);
    approx(r.metrics[&MainHandAps], 2.7);
    approx(r.metrics[&MainHandAvgHit], 150.0);
    approx(r.metrics[&CritMult], 2.3);
}

#[test]
fn combat_mechanics_are_never_presentation_metadata() {
    let ids = [
        "melee_splash",
        "you_have_packleader_buff",
        "local_gain_shrine_buff_on_kill",
        "gain_arcane_surge_on_mana_flask_use",
        "local_socketed_items_effect_+%",
        "lose_all_rage_on_reaching_maximum_rage",
        "remove_bleed_on_life_flask_use",
        "support_last_gasp_duration_ms",
        "local_ring_duplicate_other_ring",
        "local_display_unknown_combat_stat",
        "dodge_roll_avoid_damage",
    ];
    let report = eval_build(
        BuildSpec {
            packets: vec![
                passive_pkt("combat", &ids.map(|id| (id, 1.0))),
                passive_pkt("range", &[("melee_range_+", 3.0)]),
            ],
            ..BuildSpec::default()
        },
        &[MeleeRange],
    );
    assert_eq!(report.coverage_gate.unsupported.len(), ids.len());
    assert_eq!(report.coverage_gate.no_combat_slots, 0);
    approx(report.metrics[&MeleeRange], 3.0);
}

#[test]
fn strike_range_is_per_hand_and_splash_uses_area_damage_only_on_other_targets() {
    use {
        MetricId::{HitDps, MeleeRange},
        SlotKind::{WeaponMain, WeaponOff},
    };
    let Some(pack) = load_pack() else { return };
    let sword = "Metadata/Items/Weapons/TwoHandWeapons/TwoHandSwords/FourTwoHandSword1";
    let axe = "Metadata/Items/Weapons/OneHandWeapons/OneHandAxes/FourOneHandAxe1";
    let mut b = BuildSpec {
        skill_level: Some(("MeleePlayer".into(), 20)),
        equipped_bases: vec![(WeaponMain, sword.into()), (WeaponOff, axe.into())],
        packets: vec![
            item_pkt("main", WeaponMain, &[("local_+%_weapon_range", 25., true)]),
            item_pkt("off", WeaponOff, &[("local_weapon_range_+", 2., true)]),
            passive_pkt(
                "area",
                &[
                    ("area_damage_+%", 50.),
                    ("base_skill_area_of_effect_+%", 44.),
                    ("melee_range_+_with_axe", 2.),
                ],
            ),
        ],
        ..Default::default()
    };
    let eval = |b| eval_pack(&pack, b, &[HitDps, MeleeRange]);
    let base = eval(b.clone());
    b.allocated_passives.push(750);
    b.scenario
        .vars
        .insert(ScenarioVar::NearbySecondaryEnemies, 3.);
    let r = eval(b);
    assert!(
        r.complete && base.complete,
        "{:?}",
        r.coverage_gate.unsupported
    );
    approx(r.metrics[&MeleeRange], 20.);
    approx(r.skill_use["main_strike_range_m"], 2.);
    approx(r.skill_use["off_strike_range_m"], 1.7);
    approx(r.skill_use["splash_radius_m"], 1.8);
    approx(r.metrics[&HitDps], base.metrics[&HitDps]);
    approx(
        r.skill_use["splash_secondary_dps"],
        base.metrics[&HitDps] * 4.5,
    );
}

#[test]
fn explicit_clocks_override_recent_flags_without_merging_distinct_events() {
    use {ConditionKey as C, MetricId::*, ScenarioVar as V};
    #[rustfmt::skip]
    let bonuses = [
        ("active_skill_base_physical_damage_%_to_convert_to_fire", 100.),
        ("damage_+%_if_have_crit_in_past_8_seconds", 10.),
        ("damage_+%_if_used_life_flask_in_past_8_seconds", 20.),
        ("attack_speed_+%_if_have_crit_recently", 15.),
        ("life_regeneration_rate_per_minute_%_if_used_life_flask_in_past_10_seconds", 60.),
        ("elemental_damage_+%_if_enemy_shocked_recently", 40.),
        ("damage_+%_vs_heavy_stunned_enemies", 50.),
        ("evasion_rating_+%_if_energy_shield_recharge_started_in_past_2_seconds", 20.),
        ("evasion_rating_+%_while_you_have_energy_shield", 10.),
    ];
    let mut b = BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 100., 100.)],
        base_es: 100.,
        base_evasion: 100.,
        packets: vec![passive_pkt("windows", &bonuses)],
        ..Default::default()
    };
    b.scenario.conditions = [
        C::CritRecently,
        C::UsedLifeFlaskRecently,
        C::EnemyDazed,
        C::EnemyImmobilised,
        C::EnemyIgnited,
    ]
    .into();
    b.scenario.vars.insert(V::EnemyElementalAilments, 1.);
    for (t, hit, aps, regen) in [
        (0., 130., 1.15, 0.01),
        (4., 130., 1., 0.01),
        (8., 100., 1., 0.01),
        (10., 100., 1., 0.),
    ] {
        for v in [V::SecondsSinceCrit, V::SecondsSinceLifeFlaskUse] {
            b.scenario.vars.insert(v, t);
        }
        let r = eval_build(
            b.clone(),
            &[MainHandAvgHit, MainHandAps, LifeRegen, MaxLife],
        );
        assert!(r.complete, "{:?}", r.coverage_gate.unsupported);
        approx(r.metrics[&MainHandAvgHit], hit);
        approx(r.metrics[&MainHandAps], aps);
        approx(r.metrics[&LifeRegen] / r.metrics[&MaxLife], regen);
    }
    b.scenario.conditions.insert(C::NotHitRecently);
    let mut evasion = |age, missing| {
        b.scenario.vars.insert(V::MissingEnergyShieldPct, missing);
        b.scenario.vars.insert(V::SecondsSinceEsRechargeStart, age);
        eval_build(b.clone(), &[Evasion]).metrics[&Evasion]
    };
    let base = evasion(2., 100.);
    approx(evasion(2., 0.) - base, 10.);
    approx(evasion(1.99, 0.) - base, 30.);
    b.scenario.conditions = [C::EnemyHeavyStunned, C::ShockedEnemyRecently].into();
    approx(
        eval_build(b, &[MainHandAvgHit]).metrics[&MainHandAvgHit],
        190.,
    );
}

#[test]
fn charge_generation_is_per_minute_and_spatial_modifiers_are_independent() {
    let r = eval_build(
        BuildSpec {
            packets: vec![passive_pkt(
                "utility",
                &[
                    ("generate_x_charges_for_any_flask_per_minute", 60.0),
                    ("generate_x_charges_for_life_flasks_per_minute", 20.0),
                    ("generate_x_charges_for_charms_per_minute", 40.0),
                    ("life_flask_charges_gained_+%", 25.0),
                    ("charm_charges_gained_+%", 50.0),
                    ("charm_duration_+%", 40.0),
                    ("charm_possesed_by_stag_spirit_for_x_seconds_when_used", 5.0),
                    ("presence_area_+%", 40.0),
                    ("remnant_pickup_range_+%", 20.0),
                    ("dodge_roll_base_travel_distance", 5.0),
                ],
            )],
            ..Default::default()
        },
        &[
            FlaskChargesPerMin,
            LifeFlaskChargesPerMin,
            ManaFlaskChargesPerMin,
            CharmChargesPerMin,
            CharmSpiritDuration,
            PresenceAreaMult,
            RemnantPickupRangeMult,
            DodgeRollDistanceBonus,
        ],
    );
    assert!(r.complete, "{:?}", r.coverage_gate.unsupported);
    for (metric, value) in [
        (FlaskChargesPerMin, 60.0),
        (LifeFlaskChargesPerMin, 100.0),
        (ManaFlaskChargesPerMin, 60.0),
        (CharmChargesPerMin, 60.0),
        (CharmSpiritDuration, 7.0),
        (PresenceAreaMult, 140.0),
        (RemnantPickupRangeMult, 120.0),
        (DodgeRollDistanceBonus, 5.0),
    ] {
        approx(r.metrics[&metric], value);
    }
}

#[test]
fn stolen_mods_require_observed_player_rolls_and_expire_per_kill() {
    use MetricId::{CombinedAps, MainHandAvgHit};
    let Some(pack) = load_pack() else { return };
    let fire = "PlayerMonsterDamageGainedAsFire1".to_string();
    let mut b = BuildSpec {
        weapons: vec![weapon(SlotKind::WeaponMain, 100., 100.)],
        packets: vec![item_pkt(
            "belt",
            SlotKind::Jewellery,
            &[("gain_rare_monster_mods_on_kill_ms", 1., false)],
        )],
        ..Default::default()
    };
    let eval = |b| eval_pack(&pack, b, &[MainHandAvgHit, CombinedAps]);
    assert!(!eval(b.clone()).complete);
    for observed in [
        vec![],
        vec![(fire.clone(), 60.)],
        vec![("MonsterDamageGainedAsFire1".into(), 1.)],
        vec![(fire.clone(), 0.); 2],
        vec![(fire.clone(), -1.)],
    ] {
        let inactive = observed.is_empty() || observed[0].1 >= 60.;
        b.scenario.stolen_mods = Some(observed);
        let r = eval(b.clone());
        assert_eq!(r.complete, inactive);
        approx(r.metrics[&MainHandAvgHit], 100.);
    }
    b.scenario.stolen_mods = Some(vec![
        (fire, 59.99),
        ("PlayerMonsterIncreasedSpeed1".into(), 0.),
    ]);
    let r = eval(b);
    assert!(r.complete);
    approx(r.metrics[&MainHandAvgHit], 140.);
    approx(r.metrics[&CombinedAps], 1.3);
}
