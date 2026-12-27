//! Counterexample regression suite for hit settlement, PoE2 two-phase conversion,
//! non-recursive gain-as-extra, zero-floored penetration, and honest support gating.

pub mod common;
use MetricId::*;
use SlotKind::{Shield, WeaponMain, WeaponOff};
use common::{
    approx_strict as approx, assert_complete, assert_reason, assert_rejected, eval_build,
    eval_pack, item_pkt, level_20, load_pack, passive_pkt,
};
use pobr_core::{
    BuildSpec, ConditionKey, DamageType, EvalReport, MetricId, ScenarioInput, ScenarioVar,
    SlotKind, SourceDomain, SourcePacket, SpellSpec, WeaponSpec,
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

fn physical(damage: f64) -> BuildSpec {
    BuildSpec {
        weapons: vec![weapon(WeaponMain, damage, damage)],
        ..Default::default()
    }
}

fn passive_build(id: &str, stats: &[(&str, f64)]) -> BuildSpec {
    BuildSpec {
        packets: vec![passive_pkt(id, stats)],
        ..Default::default()
    }
}

fn physical_with(damage: f64, id: &str, stats: &[(&str, f64)]) -> BuildSpec {
    BuildSpec {
        packets: vec![passive_pkt(id, stats)],
        ..physical(damage)
    }
}

fn fire_spell() -> BuildSpec {
    BuildSpec {
        spell_base: Some(SpellSpec {
            base_fire: 100.0,
            base_cast_rate: 1.0,
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn spell_range(element: DamageType, min: f64, max: f64) -> SpellSpec {
    let damage = |value| {
        let mut roll = [0.0; 5];
        roll[element.idx()] = value;
        Some(roll)
    };
    SpellSpec {
        base_min: damage(min),
        base_max: damage(max),
        base_cast_rate: 1.0,
        ..Default::default()
    }
}

fn skill(id: &str, level: u16) -> BuildSpec {
    BuildSpec {
        skill_level: Some((id.into(), level)),
        ..Default::default()
    }
}

fn weapon_without_implicits(id: &str) -> BuildSpec {
    BuildSpec {
        equipped_bases: vec![(WeaponMain, id.into())],
        skip_base_implicits: true,
        ..Default::default()
    }
}

fn shield_wall() -> BuildSpec {
    BuildSpec {
        equipped_bases: vec![(
            WeaponOff,
            "Metadata/Items/Armours/Shields/FourShieldStr1".into(),
        )],
        skip_base_implicits: true,
        ..skill("ShieldWallPlayer", 20)
    }
}

fn local_off_hand(id: &str, stat: &str, value: f64) -> SourcePacket {
    SourcePacket {
        domain: SourceDomain::Item {
            slot: WeaponOff,
            is_local_section: true,
        },
        ..item_pkt(id, WeaponOff, &[(stat, value, true)])
    }
}

#[track_caller]
fn assert_metrics<const N: usize>(build: BuildSpec, expected: [(MetricId, f64); N]) {
    let r = eval_build(build, &expected.map(|(id, _)| id));
    assert_complete(&r);
    for (id, value) in expected {
        approx(r.metrics[&id], value);
    }
}

#[track_caller]
fn assert_unsupported_stats(r: &EvalReport, expected: &[&str]) {
    assert!(!r.complete);
    assert_eq!(
        r.coverage_gate
            .unsupported
            .iter()
            .map(|u| u.stat_id.as_str())
            .collect::<Vec<_>>(),
        expected
    );
}

#[track_caller]
fn physical_hit(id: &str, stats: &[(&str, f64)], expected: f64) {
    let build = physical_with(100.0, id, stats);
    let r = eval_build(build, &[MainHandAvgHit]);
    assert_complete(&r);
    approx(r.metrics[&MainHandAvgHit], expected);
}

#[test]
fn shared_tree_positions_use_the_selected_class_effect() {
    let Some(pack) = load_pack() else { return };
    let hit = |class: &str, nodes: &[u32]| {
        let b = BuildSpec {
            class_name: class.into(),
            skill_level: Some(level_20("LightningBoltPlayer")),
            allocated_passives: nodes.to_vec(),
            ..Default::default()
        };
        eval_pack(&pack, b, &[MainHandAvgHit]).metrics[&MainHandAvgHit]
    };
    let base = hit("Witch", &[]);
    assert!(base > 0.);
    approx(hit("Witch", &[51184]), base * 1.16);
    approx(hit("Sorceress", &[51184]), base * 1.20);
}

#[test]
fn skill_then_global_conversion_uses_phase_inputs_and_never_loops() {
    // Global conversion sees the output of skill conversion. Two global conversions
    // see the same input so neither can convert the other's output.
    const COLD_TO_FIRE: &str = "non_skill_base_cold_damage_%_to_convert_to_fire";
    for (id, first, next, expected) in [
        (
            "conv",
            (
                "active_skill_base_physical_damage_%_to_convert_to_fire",
                40.,
            ),
            "non_skill_base_physical_damage_%_to_convert_to_fire",
            170.,
        ),
        (
            "chain",
            (
                "active_skill_base_physical_damage_%_to_convert_to_cold",
                50.,
            ),
            COLD_TO_FIRE,
            125.,
        ),
        (
            "no_chain",
            ("non_skill_base_physical_damage_%_to_convert_to_cold", 50.),
            COLD_TO_FIRE,
            100.,
        ),
    ] {
        physical_hit(
            id,
            &[first, (next, 50.), ("fire_damage_+%", 100.)],
            expected,
        );
    }

    // A fully converted fire spell scales with cold damage.
    let reverse = BuildSpec {
        packets: vec![passive_pkt(
            "rev",
            &[
                ("active_skill_fire_damage_%_to_convert_to_cold", 100.0),
                ("fire_damage_+%", 100.0),
                ("cold_damage_+%", 50.0),
            ],
        )],
        ..fire_spell()
    };
    assert_metrics(reverse, [(MainHandAvgHit, 150.0)]);

    // Converting over 100% leaves no physical damage for global conversion.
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
    // Gain uses the post-conversion pool once and cannot gain from other gains.
    for (id, first, second, expected) in [
        (
            "nd",
            (
                "active_skill_base_physical_damage_%_to_convert_to_lightning",
                100.,
            ),
            ("non_skill_base_all_damage_%_to_gain_as_fire", 10.),
            110.,
        ),
        (
            "npcg",
            (
                "active_skill_base_physical_damage_%_to_convert_to_fire",
                100.,
            ),
            ("non_skill_base_physical_damage_%_to_gain_as_cold", 25.),
            100.,
        ),
        (
            "nr",
            ("non_skill_base_physical_damage_%_to_gain_as_fire", 20.),
            ("non_skill_base_all_damage_%_to_gain_as_cold", 50.),
            170.,
        ),
    ] {
        physical_hit(id, &[first, second], expected);
    }
}

#[test]
fn enemy_gains_use_the_original_hit_before_player_mitigation() {
    #[rustfmt::skip]
    let mut b = physical_with(100., "nearby", &[
        ("enemies_in_presence_non_skill_base_all_damage_%_to_gain_as_chaos", 10.),
        ("enemies_in_presence_physical_damage_%_to_gain_as_fire", 25.),
        ("base_fire_damage_resistance_%", 60.),
        ("base_chaos_damage_resistance_%", 50.),
    ]);
    b.scenario.enemy_hit_damage = Some([500., 500., 0., 0., 0.]);
    for (distance, phys, fire, mixed) in [(40., 1.15, 0.45, 0.8), (41., 1., 0.4, 0.7)] {
        b.scenario.enemy_distance = Some(distance);
        assert_metrics(
            b.clone(),
            [
                (MainHandAvgHit, 100.),
                (PhysMaxHit, 1000. / phys),
                (FireMaxHit, 1000. / fire),
                (Ehp, 1000. / mixed),
            ],
        );
    }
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
        let mut build = passive_build("pen", &[("base_reduce_enemy_lightning_resistance_%", pen)]);
        build.spell_base = Some(SpellSpec {
            base_lightning: 100.0,
            base_cast_rate: 1.0,
            ..Default::default()
        });
        build.scenario.enemy_resists = [0.0, 0.0, 0.0, enemy_res, 0.0];
        assert_metrics(build, [(MainHandAvgHit, expected)]);
    }
}

#[test]
fn local_weapon_flat_ordering_and_no_physical_flag() {
    let check = |local: &[_], hit, bonus| {
        let build = BuildSpec {
            packets: vec![
                item_pkt("mh", WeaponMain, local),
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
            ..physical(100.0)
        };
        assert_metrics(
            build,
            [(MainHandAvgHit, hit), (AllyInPresenceBonusDamage, bonus)],
        );
    };

    // Base 100 + local flat 20 = 120; * 1.5 local inc = 180; + global flat 10 = 190.
    // Rally snapshot reads settled local weapon phys (180), excluding global flat (10).
    let mut local = vec![
        ("local_minimum_added_physical_damage", 20.0, true),
        ("local_maximum_added_physical_damage", 20.0, true),
        ("local_physical_damage_+%", 50.0, true),
    ];
    check(&local, 190.0, 18.0);

    // local_weapon_no_physical_damage zeroes base phys AND local added phys,
    // while preserving local fire flat and global attack phys flat.
    local.insert(0, ("local_weapon_no_physical_damage", 1.0, true));
    local.extend([
        ("local_minimum_added_fire_damage", 30.0, true),
        ("local_maximum_added_fire_damage", 30.0, true),
    ]);
    check(&local, 40.0, 0.0);
}

#[test]
fn close_combat_distance_ramp_and_heft_scales_only_max_physical() {
    // CloseCombat ramps linearly from +30% more at <=10 units down to 0% at >=35 units;
    // when enemy_distance is unset, the DistanceRamp tag evaluates to 0 (no bonus).
    let mut cc = physical_with(
        100.0,
        "sup",
        &[(
            "support_close_combat_attack_damage_+%_final_from_distance",
            30.0,
        )],
    );
    for (distance, expected) in [
        (None, 100.0),
        (Some(10.0), 130.0),
        (Some(22.5), 115.0),
        (Some(35.0), 100.0),
    ] {
        cc.scenario.enemy_distance = distance;
        assert_metrics(cc.clone(), [(MainHandAvgHit, expected)]);
    }

    // Heft scales ONLY maximum physical damage, leaving minimum unchanged:
    // [50, 150] with +30% more max phys -> [50, 195] -> avg = 122.5 (NOT 130.0!).
    let heft = BuildSpec {
        weapons: vec![weapon(WeaponMain, 50.0, 150.0)],
        packets: vec![passive_pkt(
            "sup",
            &[("support_heft_maximum_physical_damage_+%_final", 30.0)],
        )],
        ..Default::default()
    };
    assert_metrics(heft, [(MainHandAvgHit, 122.5)]);
}

#[test]
fn broken_armour_separates_damage_taken_from_armour_removed() {
    use ConditionKey::{EnemyArmourBroken, EnemyArmourSundered};
    use ScenarioVar::EnemyArmourRemoved;
    let mut b = physical(100.);
    let hit = |b: &BuildSpec, expected| assert_metrics(b.clone(), [(MainHandAvgHit, expected)]);
    b.scenario.enemy_armour = Some(1500.);
    hit(&b, 40.);
    b.scenario.conditions.insert(EnemyArmourBroken);
    for (removed, damage) in [(500., 50.), (1500., 125.), (0., 125.)] {
        b.scenario.vars.insert(EnemyArmourRemoved, removed);
        hit(&b, damage);
    }
    b.scenario.conditions = [EnemyArmourSundered].into();
    hit(&b, 150.);
    let effect = "broken_armour_and_sundered_armour_debuff_effect_+%";
    b.packets.push(passive_pkt("break", &[(effect, 20.)]));
    hit(&b, 160.);
    let mut spell = fire_spell();
    spell.scenario = b.scenario;
    hit(&spell, 100.);
    let fire = "fully_broken_armour_and_sundered_armour_you_inflict_also_applies_to_fire_damage";
    spell.packets.push(passive_pkt("applies", &[(fire, 1.)]));
    hit(&spell, 150.);
}

#[test]
fn m2_monster_level_armour_reduces_physical_dps() {
    let Some(pack) = load_pack() else {
        return;
    };

    let at_level = |level, armour, evasion| {
        let mut b = BuildSpec::default();
        b.scenario.enemy_level = Some(level);
        b.scenario.enemy_armour = armour;
        b.scenario.enemy_evasion = evasion;
        eval_pack(&pack, b, &[CombinedDps, MainHandAvgHit])
    };
    let r1 = at_level(1, None, None);
    let r80 = at_level(80, None, None);
    let bare = at_level(80, Some(0.0), Some(0.0));
    assert!(bare.complete);
    approx(bare.metrics[&MainHandAvgHit], 150.0);
    assert!(at_level(80, None, Some(0.0)).metrics[&MainHandAvgHit] < 150.0);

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
    let metrics = [MainHandAvgHit, CombinedDps, CombinedAps];
    let mut build = BuildSpec {
        equipped_bases: vec![(WeaponMain, weapon_base.id.clone())],
        ..Default::default()
    };
    let rep_base = eval_pack(&pack, build.clone(), &metrics);
    build.skill_level = Some(("CrushingFearPlayer".into(), 1));
    let rep = eval_pack(&pack, build, &metrics);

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
    let mut build = passive_build(
        "extra_fire",
        &[("non_skill_base_physical_damage_%_to_gain_as_fire", 12.0)],
    );
    build.scenario.enemy_armour = Some(1500.0);
    let rep = eval_build(build, &[CombinedDps]);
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
        equipped_bases: vec![(WeaponMain, "Metadata/Items/DoesNotExist".into())],
        scenario: ScenarioInput {
            enemy_level: Some(999),
            ..Default::default()
        },
        ..skill("NonExistentSkill", 1)
    };

    // With pack: all 4 unknown refs fail closed.
    let rep = eval_pack(&pack, build.clone(), &[CombinedDps]);
    assert!(!rep.complete);
    assert_eq!(rep.coverage_gate.unsupported.len(), 4);

    // Without pack: unresolved pack refs must also fail closed (missing_game_pack).
    let rep_no_pack = eval_build(build, &[CombinedDps]);
    assert_reason(&rep_no_pack, "missing_game_pack");

    // Negative / NaN multipliers fail closed.
    let bad = BuildSpec {
        skill_base_multiplier: Some(-1.0),
        skill_attack_speed_multiplier: Some(f64::NAN),
        ..Default::default()
    };
    let rep_bad = eval_build(bad, &[CombinedDps]);
    assert!(!rep_bad.complete);
}

#[test]
fn lucky_damage_hit_chance_culling_strike_and_per_stat_tags() {
    // Defy II: Lucky attack damage while surrounded -> [100, 400] => (100 + 2*400)/3 = 300.0 (not 250.0).
    let mut lucky = BuildSpec {
        weapons: vec![weapon(WeaponMain, 100.0, 400.0)],
        packets: vec![passive_pkt(
            "defy",
            &[("attack_damage_is_lucky_if_surrounded", 1.0)],
        )],
        ..Default::default()
    };
    assert_metrics(lucky.clone(), [(MainHandAvgHit, 250.0)]);
    lucky
        .scenario
        .conditions
        .insert(ConditionKey::WhileSurrounded);
    assert_metrics(lucky, [(MainHandAvgHit, 300.0)]);

    // PoE2 hit chance: base accuracy at level 90 (no class) = -6 + 6*90 = 534.
    // Adding +466 flat accuracy => 1000 vs enemy_evasion = 1000 => raw = 1250 / 1300 = 96.15% -> 96%.
    // Effective crit = 10% * 0.96 = 9.6%; avg_hit = 100 * 0.96 = 96.0.
    let mut acc = physical_with(100.0, "acc", &[("accuracy_rating", 466.0)]);
    acc.level = 90;
    acc.weapons[0].base_crit_pct = 10.0;
    acc.scenario.enemy_evasion = Some(1000.0);
    assert_metrics(acc.clone(), [(MainHandAvgHit, 96.0), (CritChance, 0.096)]);
    for (distance, expected) in [(20., 96.), (55., 81.), (90., 31.), (120., 31.)] {
        acc.scenario.enemy_distance = Some(distance);
        assert_metrics(acc.clone(), [(MainHandAvgHit, expected)]);
    }
    let per = "critical_hit_damage_bonus_+1%_per_X_accuracy_rating";
    acc.packets.push(passive_pkt(
        "range",
        &[("accuracy_range_penalty_+%", -50.), (per, 333.)],
    ));
    assert_metrics(acc.clone(), [(MainHandAvgHit, 81.), (CritMult, 2.03)]);
    let local = "local_weapon_accuracy_is_unaffected_by_distance";
    acc.packets
        .push(item_pkt("main", WeaponMain, &[(local, 1., true)]));
    assert_metrics(acc, [(MainHandAvgHit, 96.)]);

    // Culling strike vs Unique (5% -> /0.95) vs Normal (35% -> /0.65).
    let mut cull = physical_with(
        95.0,
        "cull",
        &[("kill_enemy_on_hit_if_under_10%_life", 1.0)],
    );
    cull.scenario
        .conditions
        .insert(ConditionKey::EnemyRareOrUnique);
    assert_metrics(cull.clone(), [(CombinedDps, 100.0)]);
    cull.scenario.conditions.clear();
    assert_metrics(cull, [(CombinedDps, 95.0 / 0.65)]);

    // Shield armour PerStat scaling (`attack_damage_+%_per_75_armour_or_evasion_on_shield`):
    // 300 shield armour => 4 steps * 10% = +40% inc attack damage => 100 -> 140.
    // A displayed shield value is also sufficient in a packless snapshot.
    let shield = "Metadata/Items/Armours/Shields/ShieldStr1";
    let shield_scale = BuildSpec {
        item_armour_overrides: vec![pobr_core::ArmourOverride(
            Shield,
            shield.into(),
            [300.0, 0.0, 0.0, 25.0],
            0.,
            0.,
        )],
        packets: vec![passive_pkt(
            "sh",
            &[("attack_damage_+%_per_75_armour_or_evasion_on_shield", 10.0)],
        )],
        ..physical(100.0)
    };
    assert_metrics(shield_scale, [(MainHandAvgHit, 140.0)]);
}

#[test]
fn glory_tracks_each_skill_without_boosting_auras_from_obsolete_valour() {
    let Some(pack) = load_pack() else { return };
    let war = "WarBannerPlayer";
    let dread = "DreadBannerPlayer";
    let mut b = BuildSpec {
        active_buffs: vec![level_20(war), level_20(dread)],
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
    b.skill_level = Some(level_20("HammerOfTheGodsPlayer"));
    let r = eval_pack(&pack, b, &[]);
    approx(r.skill_use["required_glory"], 20.);
    approx(r.skill_use["glory_per_heavy_stun_power_pct"], 100.);
    approx(r.buff_stats[war]["glory_per_attack_hit_power_pct"], 60.);
}

#[test]
fn scaling_supports_read_the_socketed_level_after_gem_bonuses() {
    let Some(pack) = load_pack() else { return };
    let mut b = physical_with(100., "level", &[("all_skill_gem_level_+", 1.)]);
    assert_reason(
        &eval_pack(&pack, b.clone(), &[MainHandAvgHit]),
        "missing_skill_target",
    );
    b.active_buffs.push(("HeraldOfAshPlayer".into(), 19));
    b.active_buff_supports
        .push(("HeraldOfAshPlayer".into(), "SupportCombustionPlayer".into()));
    for (time, hit) in [(0., 134.), (8., 100.)] {
        b.scenario
            .vars
            .insert(ScenarioVar::SecondsSinceCombustionKill, time);
        let r = eval_pack(&pack, b.clone(), &[MainHandAvgHit]);
        approx(r.metrics[&MainHandAvgHit], hit);
        assert_complete(&r);
    }
    let mut shield = skill("ShieldChargePlayer", 20);
    shield
        .scenario
        .conditions
        .insert(ConditionKey::StunnedEnemyRecently);
    shield
        .linked_supports
        .push("SupportVanguardPlayerTwo".into());
    approx(
        eval_pack(&pack, shield, &[GuardPool]).metrics[&GuardPool],
        66.,
    );
}

#[test]
fn strongest_active_exposure_applies_to_the_enemy_once() {
    let Some(pack) = load_pack() else { return };
    let banner = "WarBannerReservationPlayer";
    let herald = "HeraldOfAshPlayer";
    let mut b = BuildSpec {
        base_armour: 10_999.,
        minion: Some(pobr_core::MinionSpec {
            base_damage: 100.,
            base_aps: 1.,
            base_crit_pct: 0.,
            damage_type: Some(DamageType::Cold),
            ..Default::default()
        }),
        active_buffs: vec![level_20(banner), level_20(herald)],
        active_buff_supports: vec![
            (banner.into(), "SupportRefractionPlayerThree".into()),
            (herald.into(), "SupportFireExposurePlayer".into()),
            (herald.into(), "SupportPotentExposurePlayer".into()),
        ],
        ..fire_spell()
    };
    b.scenario.enemy_resists[1..3].fill(50.);
    b.scenario.enemy_ailment_threshold = Some(1.);
    b.scenario.conditions.insert(ConditionKey::BannerPlanted);
    let run = |b| eval_pack(&pack, b, &[MainHandAvgHit, MinionDps, IgniteDps]);
    let first = run(b.clone());
    approx(first.metrics[&MainHandAvgHit], 50.);
    let burn = "ignite_dps_per_100_overkill";
    approx(first.buff_stats[herald][burn], 49. * 0.2 * 0.5);
    b.active_buff_qualities.push((herald.into(), 20));
    for id in [
        "SupportDeadlyIgnitesPlayerThree",
        "SupportIgnitePlayerThree",
    ] {
        b.active_buff_supports.push((herald.into(), id.into()));
    }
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
        let ash = &r.buff_stats[herald];
        approx(ash["overkill_threshold_pct"], 20.);
        approx(ash[burn], 54. * 0.2 * 2.5 * 1.3 * hit / 100.);
        approx(ash["ignite_duration_seconds"], 5. / 1.3);
    }
    b.packets.push(passive_pkt(
        "nearby",
        &[("enemies_in_presence_have_exposure", 1.)],
    ));
    for (distance, expected) in [(40., 80.), (41., 70.)] {
        b.scenario.enemy_distance = Some(distance);
        approx(run(b.clone()).metrics[&MainHandAvgHit], expected);
    }
    b.scenario.enemy_distance = None;
    b.packets.pop();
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
    let curse = "ElementalWeaknessPlayer";
    let barrage = "BarragePlayer";
    let expanse = "SupportExpansePlayer";
    let mut b = BuildSpec {
        linked_supports: vec![expanse.into()],
        active_buffs: vec![level_20(curse), level_20(barrage)],
        active_buff_supports: vec![
            (curse.into(), expanse.into()),
            (barrage.into(), "SupportUhtredsConstellation".into()),
        ],
        ..skill("LightningBoltPlayer", 20)
    };
    let run = |b| eval_pack(&pack, b, &[CombinedAps, CooldownUses]);
    let r = run(b.clone());
    approx(r.metrics[&CombinedAps], 1. / (243. * 0.033));
    approx(r.metrics[&CooldownUses], 1.);
    approx(r.buff_stats[curse]["interval_seconds"], 8.);
    let stats = &r.buff_stats[barrage];
    approx(stats["cooldown_uses"], 3.);
    approx(stats["interval_seconds"], 4.);
    b.linked_supports.push("SupportSecondWindPlayerTwo".into());
    let r = run(b);
    approx(r.metrics[&CooldownUses], 2.);
    approx(r.metrics[&CombinedAps], 1. / (405. * 0.033));
}

#[test]
fn action_penalties_scale_equipped_speed_without_changing_normal_movement() {
    let Some(pack) = load_pack() else { return };
    let curse = "ElementalWeaknessPlayer";
    let banner = "WarBannerPlayer";
    let mobility = "SupportMobilityPlayer";
    let mut b = BuildSpec {
        active_buffs: vec![level_20(curse), level_20(banner)],
        active_buff_supports: vec![
            (curse.into(), mobility.into()),
            (banner.into(), mobility.into()),
        ],
        equipped_bases: vec![
            (
                SlotKind::Armour,
                "Metadata/Items/Armours/BodyArmours/FourBodyInt1".into(),
            ),
            (
                Shield,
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
        ..skill("LightningBoltPlayer", 20)
    };
    b.scenario.conditions.insert(ConditionKey::BannerPlanted);
    let r = eval_pack(&pack, b.clone(), &[MovementSpeed]);
    let run = 95.5 * 1.2;
    let key = "opening_movement_speed_pct";
    approx(r.metrics[&MovementSpeed], run);
    approx(r.skill_use[key], run * (1. - 0.7 * 0.9));
    approx(r.buff_stats[curse][key], run * (1. - 0.7 * 0.9 * 0.75));
    approx(r.buff_stats[banner][key], run);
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
    let curse = "ElementalWeaknessPlayer";
    let efficiency = "SupportEfficiencyPlayerTwo";
    let mut b = BuildSpec {
        linked_supports: vec![efficiency.into(), "SupportAtaluiBloodlettingPlayer".into()],
        active_buffs: vec![level_20(curse)],
        active_buff_supports: vec![(curse.into(), efficiency.into())],
        packets: vec![passive_pkt(
            "eff",
            &[
                ("base_life_cost_efficiency_+%", 25.),
                ("base_mana_cost_efficiency_+%", 75.),
            ],
        )],
        ..skill("CometPlayer", 20)
    };
    let run = |b| eval_pack(&pack, b, &[MainHandAvgHit, ManaCostEfficiency]);
    let r = run(b.clone());
    approx(r.metrics[&ManaCostEfficiency], 175.);
    approx(r.skill_use["life_cost"], 83.);
    approx(r.skill_use["mana_cost"], 0.);
    approx(r.buff_stats[curse]["mana_cost"], 61.);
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
                active_buffs: vec![level_20("CurseOfRepulsionPlayer")],
                packets: vec![passive_pkt(
                    "speed",
                    &[
                        ("base_cast_speed_+%", 20.),
                        ("base_ward_cost_efficiency_+%", 100.),
                    ],
                )],
                ..skill(id, 20)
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
    let siphon = "SiphonElementsPlayer";
    let mut b = BuildSpec {
        base_mana: 1000.,
        active_buffs: vec![level_20(siphon)],
        active_buff_supports: vec![(siphon.into(), "SupportAtmosphericManaPlayer".into())],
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
        ..skill("CometPlayer", 20)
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
fn infusion_pickup_does_not_consume_or_change_skill_duration() {
    let Some(pack) = load_pack() else { return };
    let mut b = passive_build(
        "infusions",
        &[
            ("infusion_duration_+%", 20.),
            ("additional_maximum_infusion_stacks", 1.),
            ("maximum_cold_infusion_stacks", 2.),
            ("chance_to_not_consume_infusion_%", 25.),
            ("additional_combo_gain_chance_%", 10.),
            (
                "lightning_damage_+%_if_lightning_infusion_collected_last_8_seconds",
                10.,
            ),
        ],
    );
    assert_metrics(
        b.clone(),
        [
            (SkillDuration, 100.),
            (InfusionDurationSec, 24.),
            (ExtraComboChance, 10.),
            (MaxColdInfusions, 6.),
            (MaxFireInfusions, 4.),
        ],
    );
    b.skill_level = Some(level_20("ArcPlayer"));
    let run = |b: &BuildSpec| eval_pack(&pack, b.clone(), &[MainHandAvgHit, ProjectileChains]);
    let hit = run(&b).metrics[&MainHandAvgHit];
    b.scenario
        .conditions
        .insert(ConditionKey::InfusionCollected(DamageType::Lightning));
    let picked = run(&b);
    approx(picked.metrics[&ProjectileChains], 9.);
    approx(picked.metrics[&MainHandAvgHit], hit * 1.1);
    b.scenario.conditions.insert(ConditionKey::LightningInfused);
    b.scenario
        .vars
        .insert(ScenarioVar::SecondsSinceLightningInfusion, 8.);
    let infused = run(&b);
    approx(infused.metrics[&MainHandAvgHit], hit * 2.);
    approx(infused.metrics[&ProjectileChains], 15.);
    approx(infused.skill_use["expected_infusions_removed"], 0.75);
    b.linked_supports
        .push("SupportLightningInhibitionPlayer".into());
    approx(run(&b).metrics[&ProjectileChains], 9.);
}

#[test]
fn decay_is_a_resource_not_a_damaging_ailment() {
    let Some(pack) = load_pack() else { return };
    let run = |b| {
        eval_pack(
            &pack,
            b,
            &[CombinedDps, HitDps, SkillDurationSec, IgniteMult],
        )
    };
    let mut b = skill("ProfaneRitualPlayer", 20);
    b.packets
        .push(passive_pkt("decay", &[("decay_inflicted_+%", 50.)]));
    let r = run(b.clone());
    approx(r.metrics[&CombinedDps], 39130. / 60.);
    approx(r.metrics[&IgniteMult], 1.);
    approx(r.skill_use["decay_per_second"], 19565. / 60. * 1.5);
    b.linked_supports.push("SupportDecayPlayer".into());
    let r = run(b);
    approx(r.metrics[&CombinedDps], 39130. / 60. * 0.75);
    approx(r.skill_use["decay_per_second"], 19565. / 60. * 3.);
    let r = run(skill("EssenceDrainPlayer", 20));
    approx(r.metrics[&CombinedDps], r.metrics[&HitDps] + 27288. / 60.);
    approx(r.skill_use["decay_per_second"], 13644. / 60.);
    approx(r.metrics[&SkillDurationSec], 4.);
    let mut b = physical(100.);
    b.active_buffs.push(level_20("HeraldOfChayulaPlayer"));
    let r = run(b);
    approx(r.skill_use["decay_per_hit"], 108.);
    approx(r.skill_use["decay_per_second"], 108.);
    for coverage in [0., 0.5, 1., 2.] {
        let mut consumer = skill("SoulExtractionPlayer", 20);
        consumer.scenario.vars.insert(
            ScenarioVar::ExternalDecayPerSecond,
            coverage * 160087. / 60.,
        );
        let r = run(consumer);
        approx(
            r.metrics[&CombinedDps],
            (9096. + 90958. * coverage.min(1.)) / 60.,
        );
    }
    approx(r.metrics[&CombinedDps], 100.);
}

#[test]
fn current_mana_and_high_mana_scale_their_own_spell_effects() {
    let Some(pack) = load_pack() else { return };
    let mut b = BuildSpec {
        base_mana: 1000.,
        active_buffs: vec![level_20("PyromanticPactPlayer")],
        ..skill("CometPlayer", 20)
    };
    let run = |b| eval_pack(&pack, b, &[MainHandAvgHit]);
    for low in [false, true] {
        let mut unknown = b.clone();
        if low {
            unknown.scenario.conditions.insert(ConditionKey::OnLowMana);
        }
        let r = run(unknown);
        assert_reason(&r, "missing_scenario_input:missing_mana_pct");
        approx(r.metrics[&MainHandAvgHit], 984.);
        approx(r.skill_use["mana_cost"], 234.);
    }
    for (missing, cost, damage) in [
        (0., 295., 1.8),
        (35., 295., 1.48),
        (36., 234., 1.24),
        (61., 234., 1.12),
        (100., 234., 1.),
    ] {
        b.scenario.vars.insert(ScenarioVar::MissingManaPct, missing);
        let r = run(b.clone());
        approx(r.skill_use["mana_cost"], cost);
        approx(r.metrics[&MainHandAvgHit], 984. * damage);
    }
    b.skill_level = Some(level_20("IceShotPlayer"));
    b.active_buffs.push(level_20("ArchmagePlayer"));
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
    let mut cd = physical_with(100.0, "cd", &[("base_cooldown_speed_+%", 100.0)]);
    cd.weapons[0].base_aps = 4.0;
    cd.skill_cooldown_ms = Some(1000.0);
    let expected_cd_rate = 1.0 / ((0.5_f64 / 0.033).ceil() * 0.033);
    assert_metrics(cd, [(CombinedAps, expected_cd_rate)]);

    // Crossbow reload cycle: 2.0 APS (0.5s shot) + 1000ms reload -> 1.5s cycle -> 0.6667/s.
    let mut xbow = physical(100.0);
    xbow.weapons[0].base_aps = 2.0;
    xbow.skill_reload_time_ms = Some(1000.0);
    assert_metrics(xbow, [(CombinedAps, 1.0 / 1.5)]);

    // ExposureEffect + InvertEnemyRes (Rakiata's Flow) + IgnoreEnemyRes:
    // 100 fire dmg vs 50% enemy fire resist:
    //  - With -20% exposure + 50% increased exposure effect -> -30% -> net 20% res -> 80 dmg.
    //  - With InvertEnemyRes (vs 50% res, no exposure) -> -50% res -> 150 dmg.
    let mut fire = fire_spell();
    fire.scenario.enemy_resists = [0.0, 50.0, 0.0, 0.0, 0.0];
    let mut exposed = fire.clone();
    exposed.scenario.enemy_exposures = [0.0, -20.0, 0.0, 0.0, 0.0];
    exposed
        .packets
        .push(passive_pkt("exp", &[("exposure_effect_+%", 50.0)]));
    assert_metrics(exposed, [(MainHandAvgHit, 80.0)]);

    fire.packets.push(passive_pkt(
        "rakiata",
        &[(
            "empowered_skills_treat_enemy_resistances_as_negated_on_elemental_damage_hit_%_chance",
            100.0,
        )],
    ));
    assert_metrics(fire, [(MainHandAvgHit, 150.0)]);

    // ArmourAppliesToElem + partial ManaBeforeLife + Deflection strictly raise FireMaxHit / EHP.
    let mut survival = BuildSpec {
        base_life: 1000.0,
        base_mana: 1000.0,
        base_armour: 10_000.0,
        base_evasion: 5_000.0,
        scenario: ScenarioInput {
            base_resistance_penalty: 0.0,
            enemy_accuracy: Some(1000.0),
            enemy_hit_damage: Some([500.0; 5]),
            ..Default::default()
        },
        ..Default::default()
    };
    let s0 = eval_build(survival.clone(), &[FireMaxHit, Ehp]);
    survival.packets.push(passive_pkt(
        "def",
        &[
            ("base_armour_%_applies_to_fire_damage", 100.0),
            ("base_damage_removed_from_mana_before_life_%", 50.0),
            ("base_deflection_rating_%_of_evasion_rating", 100.0),
        ],
    ));
    let s1 = eval_build(survival, &[FireMaxHit, Ehp]);
    assert_complete(&s1);
    assert!(s1.metrics[&FireMaxHit] > s0.metrics[&FireMaxHit] * 1.5);
    assert!(s1.metrics[&Ehp] > s0.metrics[&Ehp] * 1.5);
}

#[test]
fn ward_only_absorbs_lethal_damage_and_recovery_does_not_inflate_capacity() {
    let mut b = passive_build(
        "ward",
        &[
            ("base_maximum_ward", 200.),
            ("ward_regeneration_rate_+%", 20.),
            ("recover_X_ward_on_block", 40.),
            ("maximum_darkness", 5.),
            ("recover_ward_as_well_as_mana_from_mana_regeneration", 1.),
        ],
    );
    for (missing, hit, loss) in [(0., 500., 500.), (50., 1050., 999.), (100., 1050., 1050.)] {
        b.scenario.vars.insert(ScenarioVar::MissingWardPct, missing);
        b.scenario.incoming_chaos_hit = hit;
        let r = eval_build(
            b.clone(),
            &[MaxWard, ChaosLifeTaken, PhysMaxHit, LifeBeforeHit],
        );
        assert!(r.complete);
        for (k, v) in [
            (MaxWard, 200.),
            (ChaosLifeTaken, loss),
            (PhysMaxHit, 1200. - 2. * missing),
            (LifeBeforeHit, 1000.),
        ] {
            approx(r.metrics[&k], v);
        }
        approx(r.skill_use["ward_per_second"], 24.);
        approx(r.skill_use["ward_on_block"], 40.);
        approx(r.skill_use["max_darkness"], 35.);
    }
}

#[test]
fn local_defences_and_printed_totals_feed_the_same_shield() {
    let Some(pack) = load_pack() else { return };
    let id = "Metadata/Items/Armours/Shields/FourShieldStr6EndgameVerisium";
    let mut b = skill("ShieldWallPlayer", 20);
    b.skip_base_implicits = true;
    b.equipped_bases.push((WeaponOff, id.into()));
    b.packets.push(item_pkt(
        "shield",
        Shield,
        &[
            ("local_base_physical_damage_reduction_rating", 44., true),
            ("local_armour_and_energy_shield_+%", 50., true),
            ("local_additional_block_chance_%", 4., true),
            ("local_block_chance_+%", 20., true),
            ("local_ward", 24., true),
        ],
    ));
    let eval = |b| eval_pack(&pack, b, &[Armour, BlockChance, MaxWard, MainHandAvgHit]);
    // (156 + 44) × 1.5 × 1.2 armour, (26 + 4) × 1.2 block, (106 + 24) × 1.2 ward.
    b.item_armour_overrides.push(pobr_core::ArmourOverride(
        WeaponOff,
        id.into(),
        [0.; 4],
        0.,
        20.,
    ));
    let rolled = eval(b.clone());
    for (k, v) in [(Armour, 360.), (BlockChance, 36.), (MaxWard, 156.)] {
        approx(rolled.metrics[&k], v);
    }
    b.item_armour_overrides = serde_json::from_value(serde_json::json!([[
        "weapon_off",
        id,
        [360., 0., 0., 36.],
        156.
    ]]))
    .unwrap();
    let shown = eval(b.clone());
    assert_eq!(rolled.metrics, shown.metrics);
    assert_eq!(rolled.coverage_gate, shown.coverage_gate);
    assert!(
        shown
            .coverage_gate
            .unsupported
            .iter()
            .all(|u| u.instance_id.0 != "shield")
    );
    b.allocated_passives.push(23005);
    approx(eval(b.clone()).metrics[&BlockChance], 35.);
    b.allocated_passives.clear();

    let mut held = b.clone();
    held.weapon_quality[0] = 20.;
    held.packets.push(item_pkt(
        "mace",
        WeaponMain,
        &[
            ("local_physical_damage_+%", 50., true),
            ("local_life_gain_per_target", 7., true),
        ],
    ));
    held.packets.push(passive_pkt(
        "rally",
        &[(
            "rally_allies_in_presence_gain_%_of_main_hand_weapon_damage",
            10.,
        )],
    ));
    let r = eval_pack(
        &pack,
        held,
        &[LifeGainOnHit, AllyInPresenceBonusDamage, MainHandAvgHit],
    );
    approx(r.metrics[&LifeGainOnHit], 0.);
    approx(r.metrics[&AllyInPresenceBonusDamage], 27.);
    approx(r.metrics[&MainHandAvgHit], shown.metrics[&MainHandAvgHit]);
    assert!(
        r.coverage_gate
            .unsupported
            .iter()
            .all(|u| u.instance_id.0 != "mace")
    );
    let slam = eval_pack(
        &pack,
        skill("TriggeredThunderousImpactPlayer", 20),
        &[CritChance, MainHandAps],
    );
    approx(slam.metrics[&CritChance], 0.09);
    approx(slam.metrics[&MainHandAps], 1.);
    let body = "Metadata/Items/Armours/BodyArmours/FourBodyStr12";
    let share = "local_%_of_item_armour_granted_to_allies_in_presence";
    b.packets
        .push(item_pkt("body", SlotKind::Armour, &[(share, 13., true)]));
    common::assert_rejected_stat(&eval(b.clone()), "unmapped_stat_id", share);
    b.equipped_bases.push((SlotKind::Armour, body.into()));
    b.item_armour_overrides.push(pobr_core::ArmourOverride(
        SlotKind::Armour,
        body.into(),
        [1000., 0., 0., 0.],
        0.,
        0.,
    ));
    let granted = eval(b);
    approx(granted.metrics[&Armour], 1360.);
    approx(granted.skill_use["ally_armour"], 130.);
}

#[test]
fn step3_pack_quality_multi_stat_set_and_rpn_support_compat() {
    let Some(pack) = load_pack() else {
        return;
    };
    let hit = |build| eval_pack(&pack, build, &[MainHandAvgHit]);
    let shield_id = &pack
        .base_items
        .iter()
        .find(|b| b.id.contains("/Shields/"))
        .expect("pack has a shield base item")
        .id;
    let with_shield = |id| BuildSpec {
        equipped_bases: vec![(Shield, shield_id.clone())],
        item_armour_overrides: vec![pobr_core::ArmourOverride(
            Shield,
            shield_id.clone(),
            [1000.0, 0.0, 0.0, 25.0],
            0.,
            0.,
        )],
        ..skill(id, 20)
    };
    // Quality injection: ShieldWallPlayer Q20 grants +40% more damage (`shield_wall_damage_+%_final_when_slammed`),
    // gated on explicit `ConditionKey::ShieldWallSlammed` (default false).
    let sw_base = |quality: u16, slammed: bool| {
        let mut b = with_shield("ShieldWallPlayer");
        b.skill_quality = quality;
        if slammed {
            b.scenario
                .conditions
                .insert(ConditionKey::ShieldWallSlammed);
        }
        b
    };
    let wall_hit = |quality, slammed| hit(sw_base(quality, slammed)).metrics[&MainHandAvgHit];
    let base = wall_hit(0, false);
    for (time, own, scale) in [(0.49, false, 0.2), (0.5, false, 1.), (0., true, 2.)] {
        let mut b = sw_base(0, own);
        b.scenario.vars.extend([
            (ScenarioVar::SecondsSinceShieldWallPlaced, time),
            (ScenarioVar::ShieldWallSegmentDamage, 100.),
        ]);
        let r = hit(b);
        approx(r.metrics[&MainHandAvgHit], base * scale);
        approx(
            r.skill_use["segment_life_left"],
            if own { 0. } else { 12614. },
        );
        approx(r.skill_use["max_wall_span_m"], 14.);
        approx(r.skill_use["wall_step_seconds"], 0.04);
    }
    let mut wall = sw_base(0, false);
    wall.linked_supports.push("SupportAhnsCitadelPlayer".into());
    let line = hit(wall.clone());
    approx(line.skill_use["fissures_per_use"], 1.);
    approx(line.skill_use["max_wall_span_m"], 23.1);
    wall.linked_supports
        .push("SupportKaomsMadnessPlayer".into());
    let split = hit(wall);
    approx(split.skill_use["fissures_per_use"], 4.);
    approx(split.metrics[&MainHandAvgHit], base * 0.8);
    let quality = wall_hit(20, false);
    let slammed = wall_hit(0, true);
    let slammed_quality = wall_hit(20, true);
    assert!(base > 0.0);
    approx(quality, base);
    approx(slammed, base * 2.0);
    approx(slammed_quality, slammed * 1.4);

    // ShieldBlockPlayer off-hand damage comes from `constant_stats` (`per_5_shield_armour`).
    let block_hit = hit(with_shield("ShieldBlockPlayer")).metrics[&MainHandAvgHit];
    assert!(
        block_hit > 500.0,
        "expected ShieldBlockPlayer constant_stats off-hand damage > 500, got {block_hit}"
    );

    // Multi-StatSet: GasArrowPlayer set 1 is GasDegen (`display_statset_no_hit_damage` -> 0 hit),
    // while set 2 is GasExplosion (damaging hit > 0).
    let mut gas_arrow = skill("GasArrowPlayer", 20);
    gas_arrow.skill_set_index = 1;
    approx(hit(gas_arrow.clone()).metrics[&MainHandAvgHit], 0.0);
    gas_arrow.skill_set_index = 2;
    assert!(hit(gas_arrow).metrics[&MainHandAvgHit] > 0.0);

    // RPN check: SupportCloseCombatPlayer requires Melee/Attack and must NOT apply to SparkPlayer.
    let mut spark = skill("SparkPlayer", 20);
    spark.scenario.enemy_distance = Some(10.0);
    let rcc = hit(BuildSpec {
        linked_supports: vec!["SupportCloseCombatPlayer".into()],
        ..spark.clone()
    });
    let rbase = hit(spark);
    assert_reason(&rcc, "inapplicable_support");
    approx(rcc.metrics[&MainHandAvgHit], rbase.metrics[&MainHandAvgHit]);
}

#[test]
fn step4_rpn_implicit_or_surrounded_offset_and_chaos_dot() {
    // 1. Surrounded offset: NearbyEnemies=1 normally fails (<5), succeeds with offset=-4 (>=1).
    let mut surr = physical_with(
        100.0,
        "surr",
        &[("attack_damage_+%_while_surrounded", 100.0)],
    );
    surr.scenario.vars.insert(ScenarioVar::NearbyEnemies, 1.0);
    assert_metrics(surr.clone(), [(MainHandAvgHit, 100.0)]);

    surr.packets.push(passive_pkt(
        "helm",
        &[("required_enemies_to_be_considered_surrounded_offset", -4.0)],
    ));
    assert_metrics(surr, [(MainHandAvgHit, 200.0)]);

    let Some(pack) = load_pack() else {
        return;
    };
    // 2. Implicit-OR RPN: SupportRageforgedPlayerTwo (`allowed = ['Hit', 'DamageOverTime']`)
    //    must apply to a Hit skill like SunderPlayer when Rage >= 10.
    let hit = |build| eval_pack(&pack, build, &[MainHandAvgHit]);
    let mut sunder = skill("SunderPlayer", 20);
    let debuff = eval_pack(
        &pack,
        sunder.clone(),
        &[SkillDurationSec, ArmourBreakAmount],
    );
    approx(debuff.metrics[&SkillDurationSec], 15.);
    approx(debuff.metrics[&ArmourBreakAmount], 0.);
    approx(debuff.skill_use["last_wave_length_m"], 1.7);
    approx(debuff.skill_use["max_shockwaves_per_wave"], 7.);
    sunder.scenario.vars.insert(ScenarioVar::Rage, 30.0);
    let rs0 = hit(sunder.clone());
    sunder
        .linked_supports
        .push("SupportRageforgedPlayerTwo".into());
    let rs1 = hit(sunder.clone());
    approx(rs1.skill_use["expected_rage_left"], 23.);
    sunder.scenario.vars.insert(ScenarioVar::Rage, 9.);
    let under = hit(sunder.clone());
    approx(under.skill_use["expected_rage_left"], 9.);
    sunder.linked_supports = vec!["SupportMomentumPlayer".into()];
    for (moved, mult) in [(1.99, 1.), (2., 1.4)] {
        sunder
            .scenario
            .vars
            .insert(ScenarioVar::MetresMovedDuringSkill, moved);
        let moved_hit = hit(sunder.clone()).metrics[&MainHandAvgHit];
        approx(moved_hit, under.metrics[&MainHandAvgHit] * mult);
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
        let r = eval_pack(&pack, skill(eid, lv), &[CombinedDps]);
        assert!(
            r.metrics[&CombinedDps] > 100.0,
            "{eid} expected CombinedDps > 100, got {}",
            r.metrics[&CombinedDps]
        );
    }
}

#[test]
fn codex_audit_regressions() {
    // #4 Elemental gain-as-extra must expand to Fire/Cold/Lightning sources on Cold spell.
    let mut elem_gain = passive_build(
        "eg",
        &[("non_skill_base_elemental_damage_%_to_gain_as_fire", 20.0)],
    );
    elem_gain.spell_base = Some(SpellSpec {
        base_cold: 100.0,
        base_cast_rate: 1.0,
        ..Default::default()
    });
    assert_metrics(elem_gain, [(CombinedDps, 120.0)]);

    // #5 Melee physical support requires PHYS (must NOT scale 100% phys->fire converted hit);
    //    Pinpoint Crit More scales base 100% crit damage bonus (2.0 -> 1.70).
    let melee_conv = physical_with(
        780.0,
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
    );
    assert_metrics(melee_conv, [(MainHandAvgHit, 780.0), (CritMult, 1.70)]);

    // #7 Forbid-damage flags cover DoT: base_deal_no_chaos_damage blocks poison;
    //    never_ignite blocks explicit base_ignite_dps.
    let mut no_chaos_psn = physical_with(
        1000.0,
        "forbid",
        &[
            ("base_chance_to_poison_on_hit_%", 100.0),
            ("base_deal_no_chaos_damage", 1.0),
            ("never_ignite", 1.0),
        ],
    );
    no_chaos_psn.base_ignite_dps = 500.0;
    assert_metrics(no_chaos_psn, [(PoisonDps, 0.0), (IgniteDps, 0.0)]);

    // #8 Poison stack rate respects hit_chance and zero attack speed returns 0.0.
    let psn_base = physical_with(1000.0, "psn", &[("base_chance_to_poison_on_hit_%", 100.0)]);
    let mut psn_low_hit = psn_base.clone();
    psn_low_hit.scenario.enemy_evasion = Some(1_000_000.0); // floors hit_chance to 5%
    // 1.0 APS * 0.05 hit_chance * 1.0 chance * 4.0s = 0.20 stacks -> 40.0 DPS (not 200.0!)
    assert_metrics(psn_low_hit.clone(), [(PoisonDps, 40.0)]);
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
    let unexec = passive_build("proj", &[("number_of_additional_projectiles", 2.0)]);
    let ru = eval_build(unexec, &[ProjectileCount]);
    assert_reason(&ru, "unexecuted_mod_key");

    let mut shift = passive_build(
        "shift",
        &[
            ("physical_damage_taken_%_as_fire", 100.0),
            ("base_fire_damage_resistance_%", 75.0),
        ],
    );
    shift.base_life = 1000.0;
    assert_metrics(shift, [(PhysMaxHit, 4000.0)]);

    // #14 Partial ManaBeforeLife (50%, 500 mana, 0 ES) splits 100 chaos hit evenly (50 life taken).
    let mut mom_partial = passive_build(
        "mom",
        &[("base_damage_removed_from_mana_before_life_%", 50.0)],
    );
    mom_partial.base_life = 1000.0;
    mom_partial.base_mana = 500.0;
    mom_partial.base_es = 0.0;
    mom_partial.scenario.incoming_chaos_hit = 100.0;
    assert_metrics(mom_partial, [(ChaosLifeTaken, 50.0), (ChaosMaxHit, 1500.0)]);

    // #15 CooldownRecovery More (-50%) halves cooldown-capped APS.
    let mut cd_base = physical(100.0);
    cd_base.skill_cooldown_ms = Some(1000.0);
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
        let mut rb = physical_with(
            100.0,
            "rune",
            &[(
                "non_skill_base_all_damage_%_to_gain_as_random_element_per_socketed_rune",
                30.0,
            )],
        );
        rb.scenario.vars.insert(ScenarioVar::SocketedRunes, runes);
        assert_metrics(rb, [(MainHandAvgHit, expected)]);
    }

    let Some(pack) = load_pack() else {
        return;
    };

    let hit = |build| eval_pack(&pack, build, &[MainHandAvgHit]);

    // #1 SupportDefyPlayerTwo implicit lucky attack damage when surrounded (780 -> 936)
    //    AND honest CoverageGate for its unmodeled mana-cost implicit.
    let mut defy = BuildSpec {
        weapons: vec![weapon(WeaponMain, 312.0, 1248.0)],
        linked_supports: vec!["SupportDefyPlayerTwo".into()],
        ..Default::default()
    };
    defy.scenario
        .conditions
        .insert(ConditionKey::WhileSurrounded);
    let r_defy = hit(defy.clone());
    approx(r_defy.metrics[&MainHandAvgHit], 936.0);
    assert_rejected(&r_defy, |u| {
        u.stat_id == "skills_are_usable_without_mana_cost_while_surrounded"
    });
    defy.scenario.conditions.clear();
    let r_defy_off = hit(defy);
    approx(r_defy_off.metrics[&MainHandAvgHit], 780.0);

    // #3 Real crossbow WeaponProps.reload_time_ms scales with reload_speed_+% and bolt count.
    let xbow = pack
        .base_items
        .iter()
        .find(|b| b.weapon.is_some_and(|w| w.reload_time_ms > 0))
        .expect("pack must contain crossbows with reload_time_ms > 0");
    let mut xb = weapon_without_implicits(&xbow.id);
    let r_xb0 = eval_pack(&pack, xb.clone(), &[CombinedAps]);
    xb.packets
        .push(passive_pkt("rs", &[("reload_speed_+%", 100.0)]));
    let r_xb1 = eval_pack(&pack, xb, &[CombinedAps]);
    assert!(r_xb0.complete && r_xb1.complete);
    assert!(r_xb1.metrics[&CombinedAps] > r_xb0.metrics[&CombinedAps] * 1.1);

    // #6 ReapPlayer lv20 preserves [400, 599] range so 30% Heft yields exact 589.35 (not 574.425).
    let reap = BuildSpec {
        packets: vec![passive_pkt(
            "heft",
            &[("support_heft_maximum_physical_damage_+%_final", 30.0)],
        )],
        ..skill("ReapPlayer", 20)
    };
    approx(hit(reap).metrics[&MainHandAvgHit], 589.35);

    // #7 ProfaneRitualPlayer linked with SupportBrutalityPlayerThree -> 0 Chaos DoT DPS.
    let prof_brut = BuildSpec {
        linked_supports: vec!["SupportBrutalityPlayerThree".into()],
        ..skill("ProfaneRitualPlayer", 19)
    };
    let r_pb = eval_pack(&pack, prof_brut, &[CombinedDps]);
    approx(r_pb.metrics[&CombinedDps], 0.0);

    // #12 Enfeeble fails closed; Vulnerability reduces enemy_armour and consumes curse limit.
    let mut enf = BuildSpec {
        active_buffs: vec![level_20("EnfeeblePlayer")],
        ..Default::default()
    };
    let r_enf = eval_pack(&pack, enf.clone(), &[CombinedDps]);
    assert_reason(&r_enf, "unmodeled_curse_stat");

    enf.scenario.enemy_hit_damage = Some([500., 0., 0., 0., 0.]);
    let cursed = eval_pack(&pack, enf, &[Ehp, MaxLife]);
    assert!(cursed.complete);
    approx(cursed.metrics[&Ehp] * 0.71, cursed.metrics[&MaxLife]);

    let mut vuln = physical(1000.0);
    vuln.scenario.enemy_level = Some(82);
    let r_v0 = hit(vuln.clone());
    vuln.active_buffs = vec![
        level_20("VulnerabilityPlayer"),
        level_20("FlammabilityPlayer"),
    ];
    let r_v1 = hit(vuln);
    assert!(r_v1.complete);
    assert!(r_v1.metrics[&MainHandAvgHit] > r_v0.metrics[&MainHandAvgHit]);
}

#[test]
fn codex_recheck_regressions() {
    // #2 Poison on critical strike must NOT double-multiply hit_chance.
    //    1000 phys, 1 APS, 100% crit, 5% hit chance, poison_on_critical_strike=1
    //    -> 200 * 1.0 * 0.05 * 4.0 = 40.0 (not 2.0!).
    let mut crit_psn = physical_with(1000.0, "poc", &[("poison_on_critical_strike", 1.0)]);
    crit_psn.weapons[0].base_crit_pct = 100.0;
    crit_psn.scenario.enemy_evasion = Some(1_000_000.0); // floors hit_chance to 5%
    assert_metrics(crit_psn, [(PoisonDps, 40.0)]);

    // Count each source slot once, even for repeated identical rolls and coupled ranges.
    let hybrid = "ignite_shock_chill_duration_+%";
    let lo = "local_minimum_added_fire_damage";
    let hi = "local_maximum_added_fire_damage";
    let stats = [
        (hybrid, 10.),
        (hybrid, 10.),
        (lo, 5.),
        (hi, 10.),
        ("base_maximum_life", 10.),
    ];
    let r = eval_build(passive_build("tuples", &stats), &[MaxLife]);
    assert_unsupported_stats(&r, &[lo, hi, hybrid, hybrid]);
    assert_eq!(r.coverage_gate.modeled_slots, 1);
    approx(r.metrics[&MaxLife], 1010.);

    let (lo, hi) = (
        "attack_minimum_added_fire_damage",
        "attack_maximum_added_fire_damage",
    );
    let r = eval_build(
        physical_with(
            100.,
            "ranges",
            &[(hi, 20.), (lo, 10.), (lo, 30.), (hi, 40.), (hi, 50.)],
        ),
        &[MainHandAvgHit],
    );
    assert_unsupported_stats(&r, &[hi]);
    assert_eq!(r.coverage_gate.modeled_slots, 4);
    approx(r.metrics[&MainHandAvgHit], 150.);

    // #6 Unexecuted AilmentDuration (ignite) and ProjectileSpeed More fail closed.
    for stat in [
        "ignite_duration_+%",
        "support_slower_projectiles_projectile_speed_+%_final",
    ] {
        let r = eval_build(passive_build("unexec", &[(stat, 25.0)]), &[CombinedDps]);
        assert_rejected(&r, |u| {
            u.reason == "unexecuted_mod_key" && u.stat_id == stat
        });
    }

    let Some(pack) = load_pack() else {
        return;
    };
    let dps = |build| eval_pack(&pack, build, &[CombinedDps]);
    let bolt = "LightningBoltPlayer";

    // #1 Crossbow reload must NOT throttle spells or no-ammo crossbow skills;
    //    Double Barrel (+1 bolt) must increase APS over 1-bolt baseline.
    let xbow_base = pack
        .base_items
        .iter()
        .find(|b| b.id.ends_with("/FourCrossbow1"))
        .or_else(|| {
            pack.base_items
                .iter()
                .find(|b| b.weapon.is_some_and(|w| w.reload_time_ms > 0))
        })
        .expect("crossbow base");
    let mut xbow = weapon_without_implicits(&xbow_base.id);
    let lb_plain = dps(skill(bolt, 20));
    let lb_xbow = dps(BuildSpec {
        skill_level: Some(level_20(bolt)),
        ..xbow.clone()
    });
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

    let mut requiem = BuildSpec {
        skill_level: Some(level_20("CrossbowRequiemPlayer")),
        ..xbow.clone()
    };
    let r_req0 = eval_pack(&pack, requiem.clone(), &[CombinedDps, CombinedAps]);
    requiem
        .packets
        .push(passive_pkt("rs", &[("reload_speed_+%", 100.0)]));
    let r_req1 = eval_pack(&pack, requiem, &[CombinedDps, CombinedAps]);
    approx(r_req1.metrics[&CombinedDps], r_req0.metrics[&CombinedDps]);
    approx(r_req1.metrics[&CombinedAps], r_req0.metrics[&CombinedAps]);

    let r_db0 = eval_pack(&pack, xbow.clone(), &[CombinedAps]);
    xbow.linked_supports
        .push("SupportDoubleBarrelPlayerThree".into());
    let r_db1 = eval_pack(&pack, xbow, &[CombinedAps]);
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
        let r = dps(skill(skill_id, 20));
        assert_rejected(&r, |u| u.stat_id == expected_imp);
    }

    // #5 Support level_stats must be read so SupportChanceToFreezePlayer fails closed cleanly.
    let r_ctf = dps(BuildSpec {
        linked_supports: vec!["SupportChanceToFreezePlayer".into()],
        ..skill(bolt, 20)
    });
    assert_rejected(&r_ctf, |u| u.stat_id == "base_chance_to_freeze_%");

    // #6 Staff spells get TM::STAFF (passive 7936: 350 -> 392); ailments get skill_ctx (passive 1995: 25% -> 30%).
    let staff = pack
        .base_items
        .iter()
        .find(|b| b.name == "Ashen Staff" || b.id.contains("/Staves/"))
        .expect("staff base");
    let r_staff = dps(BuildSpec {
        skill_level: Some(level_20(bolt)),
        allocated_passives: vec![7936],
        ..weapon_without_implicits(&staff.id)
    });
    assert!(r_staff.complete);
    approx(r_staff.metrics[&CombinedDps], 392.0);

    let r_ga_psn = eval_pack(
        &pack,
        BuildSpec {
            allocated_passives: vec![1995],
            packets: vec![passive_pkt(
                "p25",
                &[("base_chance_to_poison_on_hit_%", 25.0)],
            )],
            ..skill("GasArrowPlayer", 20)
        },
        &[PoisonChance],
    );
    assert!(r_ga_psn.complete);
    approx(r_ga_psn.metrics[&PoisonChance], 0.30);

    // #8 Curse target level cap: ElementalWeaknessPlayer Lv1 (max level 20) does NOT apply vs enemy_level 82.
    let mut cursed = skill(bolt, 20);
    cursed
        .active_buffs
        .push(("ElementalWeaknessPlayer".into(), 1));
    cursed.scenario.enemy_level = Some(82);
    let ew_lv1 = dps(cursed);
    assert!(ew_lv1.complete);
    approx(ew_lv1.metrics[&CombinedDps], lb_plain.metrics[&CombinedDps]);

    // #10 War Banner Lv20 applies accuracy buff (+50%) as well as +25% More attack dmg;
    let mut wb = physical(1000.0);
    wb.level = 90;
    wb.active_buffs.push(level_20("WarBannerPlayer"));
    wb.scenario.enemy_evasion = Some(2500.0);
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

    // Defiance Banner scales both defences multiplicatively and movement speed additively.
    let mut db = BuildSpec {
        base_armour: 1000.,
        base_evasion: 2000.,
        active_buffs: vec![level_20("DefianceBannerPlayer")],
        ..passive_build("boots", &[("base_movement_velocity_+%", 20.)])
    };
    let check = |b: &BuildSpec, bonus| {
        let r = eval_pack(&pack, b.clone(), &[Armour, Evasion, MovementSpeed]);
        assert_complete(&r);
        approx(r.metrics[&Armour], 1000. * (1. + bonus / 100.));
        approx(r.metrics[&Evasion], 2000. * (1. + bonus / 100.));
        approx(r.metrics[&MovementSpeed], 120. + bonus);
    };
    check(&db, 0.);
    db.scenario.conditions.insert(ConditionKey::BannerPlanted);
    check(&db, 30.);
    db.active_buffs[0] = level_20("DefianceBannerReservationPlayer");
    db.packets.push(passive_pkt(
        "boost",
        &[("defiance_banner_aura_effect_+%", 25.)],
    ));
    check(&db, 37.);
    let raw = "base_skill_buff_movement_speed_+%_to_apply";
    db.active_buffs.clear();
    db.packets.push(passive_pkt("no_banner", &[(raw, 30.)]));
    let r = eval_pack(&pack, db, &[MovementSpeed]);
    assert_unsupported_stats(&r, &[raw]);
    approx(r.metrics[&MovementSpeed], 120.);

    // #11 Invalid skill_set_index (255) fails closed; pre-existing empty SourcePacket survives pack resolution.
    let bad_set = dps(BuildSpec {
        skill_set_index: 255,
        ..skill("GasArrowPlayer", 20)
    });
    assert_reason(&bad_set, "unknown_skill_set_index");

    let empty_pkt_pack = dps(BuildSpec {
        packets: vec![passive_pkt("empty_user_pkt", &[])],
        ..skill(bolt, 20)
    });
    assert_reason(&empty_pkt_pack, "empty_packet");

    // TransiencePlayer Lv20 applies +17% CDR & +8% skill speed (350 -> 378 DPS, complete);
    // FulminationPlayer fails closed with unmodeled_buff_stat.
    let buffed_bolt = |buff: &str| BuildSpec {
        active_buffs: vec![level_20(buff)],
        ..skill(bolt, 20)
    };
    let r_trans = eval_pack(
        &pack,
        buffed_bolt("TransiencePlayer"),
        &[CombinedDps, CombinedAps],
    );
    assert_complete(&r_trans);
    approx(
        r_trans.metrics[&CombinedDps],
        lb_plain.metrics[&CombinedDps] * 1.08,
    );

    let r_fulm = dps(buffed_bolt("FulminationPlayer"));
    assert_reason(&r_fulm, "unmodeled_buff_stat");

    // Non-support skill in linked_supports (`MeleeAtAnimationSpeedFire`) must fail closed
    // and NEVER apply its 40% phys->fire conversion to player.
    let mut nonsup = physical(1000.0);
    nonsup
        .linked_supports
        .push("MeleeAtAnimationSpeedFire".into());
    nonsup.scenario.enemy_resists = [0.0, 75.0, 0.0, 0.0, 0.0];
    let r_nonsup = dps(nonsup);
    approx(r_nonsup.metrics[&CombinedDps], 1000.0);
    assert_rejected(&r_nonsup, |u| {
        u.reason == "non_support_linked_skill" && u.stat_id == "MeleeAtAnimationSpeedFire"
    });

    // TransiencePlayer quality 20 adds +5% CDR (22% vs 17% at Q0).
    let mut trans = physical(100.0);
    trans.skill_cooldown_ms = Some(6000.0);
    trans.active_buffs.push(level_20("TransiencePlayer"));
    let r_tq0 = eval_pack(&pack, trans.clone(), &[CombinedAps]);
    trans
        .active_buff_qualities
        .push(level_20("TransiencePlayer"));
    let r_tq20 = eval_pack(&pack, trans, &[CombinedAps]);
    assert!(r_tq0.complete && r_tq20.complete);
    assert!(
        r_tq20.metrics[&CombinedAps] > r_tq0.metrics[&CombinedAps],
        "Transience Q20 must increase CDR APS over Q0: q0={}, q20={}",
        r_tq0.metrics[&CombinedAps],
        r_tq20.metrics[&CombinedAps]
    );

    // Non-defence local shield stats containing `armour_`
    // (`local_apply_X_armour_break_on_hit`) must NOT inflate shield armour damage.
    let r_sh0 = dps(shield_wall());
    let r_sh1 = dps(BuildSpec {
        packets: vec![local_off_hand(
            "sh_arm_break",
            "local_apply_X_armour_break_on_hit",
            100.0,
        )],
        ..shield_wall()
    });
    approx(r_sh0.metrics[&CombinedDps], 317.25);
    approx(r_sh1.metrics[&CombinedDps], 317.25);
    let mut sh_slammed = shield_wall();
    sh_slammed
        .scenario
        .conditions
        .insert(ConditionKey::ShieldWallSlammed);
    let r_sh_slammed = dps(sh_slammed);
    approx(r_sh_slammed.metrics[&CombinedDps], 634.5);

    // Support skill (`SupportAddedChaosDamagePlayer`) masquerading as
    // active `skill_level` must fail closed and NEVER boost DPS.
    let r_sup_active = dps(BuildSpec {
        skill_level: Some(("SupportAddedChaosDamagePlayer".into(), 1)),
        ..physical(1000.0)
    });
    approx(r_sup_active.metrics[&CombinedDps], 1000.0);
    assert_reason(&r_sup_active, "support_as_active_skill");

    // Single off-hand weapon build must report MainHandAvgHit = 0 (not off-hand's 150).
    let off_only = BuildSpec {
        weapons: vec![weapon(WeaponOff, 100.0, 100.0)],
        packets: vec![local_off_hand("oh_phys", "local_physical_damage_+%", 50.0)],
        ..Default::default()
    };
    assert_metrics(
        off_only,
        [
            (MainHandAps, 0.0),
            (MainHandAvgHit, 0.0),
            (OffHandAvgHit, 150.0),
        ],
    );

    // Local weapon mods on missing WeaponOff fail closed and NEVER grant bleed/phys;
    // dual-wielding keeps local bleed isolated to the owning weapon hand.
    for stat in ["local_chance_to_bleed_on_hit_%", "local_physical_damage_+%"] {
        let ghost = BuildSpec {
            packets: vec![local_off_hand(&format!("ghost_oh:{stat}"), stat, 25.0)],
            ..physical(1000.0)
        };
        let r_ghost = eval_build(ghost, &[CombinedDps, BleedChance]);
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

    let dual = BuildSpec {
        dual_wield_mode: pobr_core::DualWieldMode::Simultaneous,
        weapons: vec![
            weapon(WeaponMain, 1000.0, 1000.0),
            weapon(WeaponOff, 100.0, 100.0),
        ],
        packets: vec![local_off_hand(
            "oh_bleed",
            "local_chance_to_bleed_on_hit_%",
            25.0,
        )],
        ..Default::default()
    };
    // Only off-hand (100 phys) has local 25% bleed -> 100 * 0.15 * 0.25 = 3.75 (NOT 37.5 from main hand!).
    assert_metrics(dual, [(BleedDps, 3.75)]);
}

#[test]
fn wave4_deadly_poison_barrage_point_blank_crit_ignore_and_life_cost() {
    // 1. SupportDeadlyPoisonPlayerTwo `-30%` less Hit damage reduces MainHandAvgHit
    //    WITHOUT cutting PoisonDps (ailment base hit uses pre-HitDamage damaging_hit).
    let mut poison = physical_with(
        1000.0,
        "poison_100",
        &[("base_chance_to_poison_on_hit_%", 100.0)],
    );
    poison.skill_can_poison = true;
    poison.scenario.vars.insert(ScenarioVar::Rage, 20.0);
    let r_p0 = eval_build(poison.clone(), &[MainHandAvgHit, PoisonDps]);
    poison.packets.push(passive_pkt(
        "deadly_poison",
        &[
            ("support_deadly_poison_hit_damage_+%_final", -30.0),
            ("faster_poison_%_per_current_rage", 1.0),
        ],
    ));
    let r_p1 = eval_build(poison, &[MainHandAvgHit, PoisonDps]);
    assert!(r_p0.complete && r_p1.complete);
    approx(
        r_p1.metrics[&MainHandAvgHit],
        r_p0.metrics[&MainHandAvgHit] * 0.70,
    );
    // Pre-HitDamage poison base unchanged, scaled +20% faster from 20 Rage (Tacati's Ire).
    approx(r_p1.metrics[&PoisonDps], r_p0.metrics[&PoisonDps] * 1.20);

    // 2. Resolute Technique (`AlwaysHit` + `CannotCrit`) and `CritIgnorePositiveElemRes` +
    //    `attack_crit_chance_override_%`.
    let mut rt = physical_with(100.0, "rt", &[("resolute_technique", 1.0)]);
    rt.weapons[0].base_crit_pct = 50.0;
    rt.scenario.enemy_evasion = Some(50_000.0);
    // AlwaysHit overrides 50k enemy evasion, CannotCrit removes crit -> exact 100.0 DPS.
    assert_metrics(rt, [(CritChance, 0.0), (CombinedDps, 100.0)]);

    let mut crit_ign = physical_with(
        0.0,
        "crit_ign",
        &[
            ("attack_minimum_added_cold_damage", 100.0),
            ("attack_maximum_added_cold_damage", 100.0),
            ("attack_crit_chance_override_%", 50.0),
            (
                "critical_strikes_ignore_positive_elemental_resistances",
                1.0,
            ),
        ],
    );
    crit_ign.weapons[0].base_crit_pct = 5.0;
    crit_ign.scenario.apply_crit_average = true;
    crit_ign.scenario.enemy_resists = [0.0, 50.0, 50.0, 50.0, 0.0];
    let r_crit_ign = eval_build(crit_ign, &[MainHandAvgHit, CritChance]);
    assert!(r_crit_ign.complete);
    approx(r_crit_ign.metrics[&CritChance], 0.50);
    // 50% non-crit at 50% res (100 * 0.5 = 50) + 50% crit ignoring positive res (100 * 2.0 = 200) -> 125.
    approx(r_crit_ign.metrics[&MainHandAvgHit], 125.0);

    // 3. Pack-backed checks: BarragePlayer on Barrageable vs non-Barrageable + Point Blank on projectile +
    //    auto-derived SkillLifeCost feeding SupportAtaluiBloodlettingPlayer.
    let Some(pack) = load_pack() else {
        return;
    };
    let barrage = "BarragePlayer";
    let metrics = [CombinedDps, MainHandAvgHit, CombinedAps];
    let barrage_eval = |quality, frenzy, heightened| {
        let mut b = physical(100.0);
        b.skill_level = Some(level_20("IceShotPlayer"));
        b.active_buffs.push(level_20(barrage));
        if quality > 0 {
            b.active_buff_qualities.push((barrage.into(), quality));
        }
        if frenzy > 0.0 {
            b.scenario.vars.insert(ScenarioVar::FrenzyCharges, frenzy);
        }
        if heightened {
            b.active_buff_supports = [
                "SupportHeightenedChargesPlayer",
                "SupportPerpetualChargePlayer",
            ]
            .map(|link| (barrage.into(), link.into()))
            .into();
        }
        eval_pack(&pack, b, &metrics)
    };
    // IceShotPlayer is Barrageable: Q0 (2 repeats * 0.50) -> 2.00x; Q20 (2 repeats * 0.55) -> 2.10x;
    // Q20 + 3 Frenzy + HeightenedCharges (2 + 3*1.25 = 5.75 repeats * 0.55) -> 4.1625x.
    let r_b0 = barrage_eval(0, 0.0, false);
    let r_b20 = barrage_eval(20, 0.0, false);
    let r_bf = barrage_eval(20, 3.0, true);
    let mult = |r: &EvalReport| {
        r.metrics[&CombinedDps] / (r.metrics[&MainHandAvgHit] * r.metrics[&CombinedAps])
    };
    approx(mult(&r_b0), 2.00);
    approx(mult(&r_b20), 2.10);
    approx(mult(&r_bf), 4.1625);
    approx(r_bf.buff_stats[barrage]["expected_charges_left"], 0.75);

    // ShieldWallPlayer is NOT Barrageable -> Barrage must NOT multiply its DPS.
    let mut wall = shield_wall();
    wall.active_buffs.push(level_20(barrage));
    let r_non_barrage = eval_pack(&pack, wall, &metrics);
    approx(mult(&r_non_barrage), 1.0);

    // Point Blank on IceShotPlayer (Projectile) at 2.0m (20 units) gives full +20% more vs 7.0m (70 units).
    let hit = |build| eval_pack(&pack, build, &[MainHandAvgHit]).metrics[&MainHandAvgHit];
    let pb_hit = |distance| {
        let mut b = physical_with(
            100.0,
            "pb",
            &[(
                "deadeye_projectile_damage_+%_final_max_as_distance_travelled_decreases",
                20.0,
            )],
        );
        b.skill_level = Some(level_20("IceShotPlayer"));
        b.scenario.enemy_distance = Some(distance);
        hit(b)
    };
    approx(pb_hit(20.0) / pb_hit(70.0), 1.20);

    // Auto-derived SkillLifeCost feeds SupportAtaluiBloodlettingPlayer when base_mana_cost > 0.
    let atalui_pack = pack
        .find_skill_level("CometPlayer", 0, 20)
        .is_some_and(|l| l.base_mana_cost > 0);
    if atalui_pack {
        let mut comet = skill("CometPlayer", 20);
        let hit0 = hit(comet.clone());
        comet
            .linked_supports
            .push("SupportAtaluiBloodlettingPlayer".into());
        let hit1 = hit(comet);
        assert!(
            hit1 > hit0 * 1.05,
            "Atalui's Bloodletting with auto-derived SkillLifeCost must boost Comet hit: {hit0} -> {hit1}"
        );
    }
}

#[test]
fn wave4_ignite_flammability_beidat_pain_attunement_block_luck_pen_floor_and_partial_lucky() {
    // 1. Sustained PoE2 Ignite (`apply_crit_average: true` + threshold) stacks Flammability over 8s
    //    and picks the strongest Ignite roll & crit chance over 5s duration.
    let mut ignite = BuildSpec {
        spell_base: Some(SpellSpec {
            base_cast_rate: 2.0, // 2 casts/sec -> 16 Flammability hits over 8s, 10 Ignite hits over 5s
            base_crit_pct: 20.0,
            ..spell_range(DamageType::Fire, 100.0, 900.0)
        }),
        ..Default::default()
    };
    ignite.scenario.enemy_ailment_threshold = Some(10_000.0);
    let metrics = [IgniteChance, IgniteDps];
    ignite.scenario.apply_crit_average = false;
    let single = eval_build(ignite.clone(), &metrics);
    ignite.scenario.apply_crit_average = true;
    let sustained = eval_build(ignite, &metrics);
    assert!(sustained.complete);
    assert!(sustained.metrics[&IgniteChance] > single.metrics[&IgniteChance] * 5.0);
    assert!(sustained.metrics[&IgniteDps] > single.metrics[&IgniteDps] * 10.0);

    // 2. Beidat's Gaze/Will/Hand + Pain Attunement (requires BOTH OnLowLife AND BeenHitRecently)
    //    + Chaos Inoculation automatically implies OnFullLife.
    let mut pa = physical_with(
        100.0,
        "beidat_pa",
        &[
            ("ascendancy_beidats_gaze_mana_+_per_X_maximum_life", 6.0),
            ("ascendancy_beidats_will_spirit_+_per_X_maximum_life", 25.0),
            ("keystone_pain_attunement", 1.0),
        ],
    );
    pa.base_life = 1200.0;
    pa.base_mana = 100.0;
    let eval_pa = |build| eval_build(build, &[MaxMana, Spirit, MainHandAvgHit]);
    let pa00 = eval_pa(pa.clone());
    pa.scenario.conditions.insert(ConditionKey::OnLowLife);
    let pa10 = eval_pa(pa.clone());
    pa.scenario.conditions.insert(ConditionKey::BeenHitRecently);
    let pa11 = eval_pa(pa);
    assert!(pa11.complete);
    approx(pa00.metrics[&MaxMana], 300.0); // 100 + floor(1200/6)
    approx(pa00.metrics[&Spirit], 48.0); // floor(1200/25)
    approx(pa00.metrics[&MainHandAvgHit], 100.0);
    approx(pa10.metrics[&MainHandAvgHit], 100.0);
    approx(pa11.metrics[&MainHandAvgHit], 120.0);

    physical_hit(
        "ci_full",
        &[
            ("keystone_chaos_inoculation", 1.0),
            ("attack_damage_+%_when_on_full_life", 50.0),
        ],
        150.0,
    );

    // 3. Chernobog's Pillar + Turtle Charm (75% max block) + Lucky/Unlucky block chance.
    let blk = |luck: f64| {
        let mut b = physical_with(
            100.0,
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
        );
        b.base_block_chance = 40.0;
        eval_build(b, &[BlockChance, MainHandAvgHit])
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
    let mut leo = passive_build(
        "leo_lucky",
        &[
            ("base_reduce_enemy_lightning_resistance_%", 80.0), // clamps at -50% (not 0%, not -70%)
            ("elemental_penetration_can_go_down_to_override", 1.0),
            ("chance_for_extra_damage_roll_with_lightning_damage_%", 30.0),
        ],
    );
    leo.spell_base = Some(spell_range(DamageType::Lightning, 100.0, 700.0));
    leo.scenario.enemy_resists = [0.0, 0.0, 0.0, 10.0, 0.0];
    // expected_roll_prob(100, 700, 0.30) = 400 + 600/6*0.30 = 430; res=-50% => *1.5 = 645.
    assert_metrics(leo, [(MainHandAvgHit, 645.0)]);
}

#[test]
fn wave4_mainline_b_tricolor_stone_skin_tailwind_soulless_indomitable_doryani_and_oasis() {
    // 1. Tri-color jewel Exposure (gated on HasRubyEmerald + EffectiveMode), Debilitate
    //    (HasEmeraldSapphire -> -10% damage taken), and Blind (HasRubySapphire -> -20% enemy accuracy).
    let mut tri = BuildSpec {
        base_life: 1000.0,
        base_evasion: 1000.0,
        spell_base: Some(spell_range(DamageType::Fire, 100.0, 100.0)),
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
        scenario: ScenarioInput {
            enemy_accuracy: Some(1000.0),
            enemy_resists: [0.0, 20.0, 20.0, 20.0, 0.0],
            ..Default::default()
        },
        ..Default::default()
    };
    let tri_metrics = [MainHandAvgHit, PhysMaxHit, EvadeChance];
    let t0 = eval_build(tri.clone(), &tri_metrics);
    tri.scenario.conditions.extend([
        ConditionKey::HasRubyEmerald,
        ConditionKey::EffectiveMode,
        ConditionKey::HasEmeraldSapphire,
        ConditionKey::HasRubySapphire,
    ]);
    let t1 = eval_build(tri, &tri_metrics);
    assert!(t0.complete && t1.complete);
    approx(t0.metrics[&MainHandAvgHit], 80.0); // 20% fire res
    approx(t1.metrics[&MainHandAvgHit], 100.0); // 20% - 20% exposure = 0% res
    approx(t1.metrics[&PhysMaxHit], t0.metrics[&PhysMaxHit] / 0.90);
    assert!(t1.metrics[&EvadeChance] > t0.metrics[&EvadeChance]);

    // 2. Stone Skin toggle (`HasStoneSkin`) + Tailwind stacks (`TailwindStacks`, capped at 10).
    let eval_ss_tw = |ss, tw| {
        let mut b = physical_with(
            100.0,
            "ss_tw",
            &[
                (
                    "stone_skin_grants_attack_damage_+%_final_you_use_yourself",
                    15.0,
                ),
                ("stone_skin_grants_damage_taken_+%_final", -40.0),
                ("gain_tailwind_stack_on_skill_use", 1.0),
            ],
        );
        b.base_life = 1000.0;
        b.base_evasion = 1000.0;
        if ss {
            b.scenario.conditions.insert(ConditionKey::HasStoneSkin);
        }
        b.scenario.vars.insert(ScenarioVar::TailwindStacks, tw);
        eval_build(b, &[MainHandAvgHit, CombinedAps, Evasion, PhysMaxHit])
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
    let mut keystones = passive_build(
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
    );
    keystones.base_life = 2000.0;
    keystones.base_mana = 1000.0;
    keystones.base_es = 500.0;
    keystones.spell_base = Some(spell_range(DamageType::Lightning, 100.0, 100.0));
    keystones.scenario.base_resistance_penalty = -60.0;
    keystones.scenario.enemy_resists = [0.0, 0.0, 0.0, 50.0, 0.0];
    assert_metrics(
        keystones,
        [
            (ManaRegen, 120.0),
            (StunThreshold, 2500.0), // 2000 life + 50% of 1000 mana
            (FlaskRecoveryMult, 130.0),
            (CharmUtilityMult, 0.0),
            (Armour, 500.0),         // 50 spirit * 10
            (LightningRes, 0.0),     // player lightning res ignored
            (MainHandAvgHit, 160.0), // enemy lightning res = -60% => 1.6x
        ],
    );
}

#[test]
fn passive_counts_scale_in_whole_steps_and_require_paired_caps() {
    use ScenarioVar as V;
    for (attacks, missing, aps, regen) in [
        (0.0, 0.0, 1.0, 12.0),
        (2.0, 29.0, 1.06, 14.4),
        (9.0, 100.0, 1.12, 24.0),
    ] {
        let mut b = physical_with(
            100.0,
            "steps",
            &[
                ("attack_speed_+%_per_attack_used_recently_up_to_12%", 3.0),
                ("mana_regeneration_rate_+%_per_10%_missing_mana", 10.0),
            ],
        );
        b.scenario.vars.extend([
            (V::AttacksUsedRecently, attacks),
            (V::MissingManaPct, missing),
        ]);
        assert_metrics(b, [(MainHandAps, aps), (ManaRegen, regen)]);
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
            b.equipped_bases.push((WeaponMain, sword.id.clone()));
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
        assert_complete(&r);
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
    assert_unsupported_stats(&r, &unsupported);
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
        let mut b = skill(id, 20);
        b.skill_quality = 20;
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
                approx(r.skill_use["slice_delay_seconds"], 0.05);
            }
        }
    }
}

#[test]
fn ancestral_sources_share_one_boost_and_echoes_do_not_multiply_hits() {
    use ScenarioVar::*;
    let Some(pack) = load_pack() else { return };
    let run = |b| eval_pack(&pack, b, &[MainHandAvgHit, AreaOfEffect]);
    let mut slam = skill("SunderPlayer", 20);
    let base = run(slam.clone()).metrics[&MainHandAvgHit];
    slam.linked_supports
        .push("FistOfWarSupportPlayerThree".into());
    slam.packets.push(passive_pkt("boost", &[
        ("ancestral_slam_every_other_slam", 1.),
        ("next_attack_is_ancestrally_boosted_for_x_seconds_on_heavy_stunning_unique_or_rare_enemy", 4.),
    ]));
    for (since, prior, stun, n) in [
        (0., 0., 4., 0.),
        (10., 0., 8., 2.),
        (1., 1., 5., 2.),
        (2., 0., 3., 2.),
        (12., 1., 1., 2.),
    ] {
        slam.scenario.vars.extend([
            (SecondsSinceAncestralBoost, since),
            (PriorSlams, prior),
            (SecondsSinceRareHeavyStun, stun),
        ]);
        let r = run(slam.clone());
        approx(r.metrics[&MainHandAvgHit], base * (1. + 0.3 * n));
        approx(r.metrics[&AreaOfEffect], 100. + 25. * n);
    }
    let mut strike = skill("EngagePlayer", 20);
    let base = run(strike.clone()).metrics[&MainHandAvgHit];
    strike.linked_supports = [
        "SupportAncestralCallPlayerTwo",
        "SupportAncestralAdvantagePlayer",
    ]
    .map(String::from)
    .into();
    for (since, parry, echoes) in [(0., 8., 0.), (3., 10., 2.), (1., 7., 2.)] {
        strike.scenario.vars.extend([
            (SecondsSinceAncestralBoost, since),
            (SecondsSinceParryConsumed, parry),
        ]);
        let r = run(strike.clone());
        approx(r.metrics[&MainHandAvgHit], base);
        approx(
            r.skill_use
                .get("ancestral_echoes")
                .copied()
                .unwrap_or_default(),
            echoes,
        );
        approx(r.skill_use["ancestral_interval_seconds"], 3.);
        approx(r.skill_use["parry_boost_cooldown_seconds"], 2.);
    }
}

#[test]
fn empowered_and_boosted_are_independent_of_ambush_and_ready_stance() {
    let mut b = physical_with(
        100.,
        "conditions",
        &[
            ("ambushing_skill_damage_+%", 20.),
            ("base_leech_amount_+%_if_used_from_readied", 40.),
            ("boosted_skills_damage_+%", 10.),
            ("empowered_attack_damage_+%", 30.),
            (
                "non_skill_base_all_damage_%_to_gain_as_cold_with_empowered_attacks",
                50.,
            ),
        ],
    );
    for (c, hit, leech) in [
        (ConditionKey::EmpoweredAttack, 195., 100.),
        (ConditionKey::Boosted, 210., 100.),
        (ConditionKey::Ambushing, 120., 100.),
        (ConditionKey::UsedFromReadied, 100., 140.),
    ] {
        b.scenario.conditions = [c].into();
        assert_metrics(b.clone(), [(MainHandAvgHit, hit), (LifeLeechAmount, leech)]);
    }
}

#[test]
fn infernal_step_gains_before_striking_and_only_repeats_are_faster() {
    let Some(pack) = load_pack() else { return };
    for (before, n) in [(0., 1.), (1., 2.), (3., 3.)] {
        let mut b = physical_with(
            100.,
            "sword",
            &[
                (
                    "non_skill_base_all_damage_%_to_gain_as_fire_per_sacrificial_flame",
                    12.,
                ),
                (
                    "gain_frenzy_charge_every_x_ms_at_maximum_sacrificial_flame",
                    1000.,
                ),
            ],
        );
        b.skill_level = Some(level_20("InfernalStepPlayer"));
        b.skill_quality = 20;
        b.scenario
            .vars
            .insert(ScenarioVar::SacrificialFlames, before);
        let r = eval_pack(&pack, b, &[MainHandAvgHit, CombinedAps]);
        let strikes = 2. + 3. * n;
        approx(r.skill_use["strikes_per_use"], strikes);
        approx(r.skill_use["fire_self_hit"], 400. * n);
        approx(
            r.metrics[&MainHandAvgHit],
            245. * (1. + 0.19 * n) * (1. + 0.12 * n),
        );
        approx(
            r.metrics[&CombinedAps],
            0.49 * strikes / (1. + (strikes - 1.) / 2.13),
        );
        assert_eq!(
            r.skill_use.get("frenzy_charges_per_minute").copied(),
            (n == 3.).then_some(60.)
        );
    }
}

#[test]
fn extra_projectiles_count_launches_independently_of_hits() {
    let mut b = physical_with(
        100.,
        "arrows",
        &[
            ("base_number_of_projectiles", 4.),
            ("number_of_additional_arrows", 1.),
            ("number_of_additional_projectiles", 2.),
            (
                "chance_to_fire_1_additional_projectile_%_with_rollover",
                125.,
            ),
            (
                "projectile_attacks_%_chance_to_fire_2_additional_projectiles_while_moving",
                15.,
            ),
            ("base_arrow_speed_+%", 20.),
            ("support_slower_projectiles_projectile_speed_+%_final", -30.),
        ],
    );
    b.active_skill_types = ["Attack", "Bow", "Projectile"].map(String::from).into();
    for count in [8.25, 8.55] {
        let r = eval_build(b.clone(), &[ProjectileCount, CombinedDps]);
        assert_complete(&r);
        approx(r.metrics[&ProjectileCount], count);
        approx(r.metrics[&CombinedDps], 100.);
        approx(r.skill_use["projectile_speed_mult"], 84.);
        b.scenario.conditions.insert(ConditionKey::WhileMoving);
    }
}

#[test]
fn wildshards_change_launches_but_not_single_target_damage() {
    let Some(pack) = load_pack() else { return };
    let mut b = skill("ArcPlayer", 20);
    b.linked_supports
        .push("SupportWildshardsPlayerThree".into());
    b.packets.push(passive_pkt(
        "lightning",
        &[(
            "non_projectile_chaining_lightning_skill_additional_chains",
            2.,
        )],
    ));
    let run = |b| {
        eval_pack(
            &pack,
            b,
            &[ProjectileCount, MainHandAvgHit, ProjectileChains],
        )
    };
    let base = run(b.clone());
    assert_reason(&base, "missing_scenario_input:wildshards");
    for (n, chance) in [(0., 0.), (2., 0.4), (6., 1.)] {
        b.scenario.vars.insert(ScenarioVar::Wildshards, n);
        let r = run(b.clone());
        approx(r.metrics[&ProjectileCount], 1. + 8. * chance);
        approx(r.metrics[&MainHandAvgHit], base.metrics[&MainHandAvgHit]);
        approx(r.skill_use["lightning_rod_chain_budget"], 9.);
        approx(
            r.skill_use
                .get("wildshards_spent")
                .copied()
                .unwrap_or_default(),
            n * chance,
        );
    }
    b.skill_level = Some(level_20("OrbOfStormsPlayer"));
    b.linked_supports.clear();
    let chains = run(b.clone()).metrics[&ProjectileChains];
    b.packets.clear();
    approx(run(b).metrics[&ProjectileChains], chains - 2.);
}

#[test]
fn projectile_history_gates_secondary_hits_and_the_observed_arrow() {
    use pobr_core::{Arrow::*, ProjectilePath};
    let mut b = physical(100.);
    b.active_skill_types = ["Attack", "Bow", "Projectile"].map(String::from).into();
    let run = |b: &BuildSpec, path| {
        let mut b = b.clone();
        b.scenario.projectile = Some(path);
        eval_build(b, &[CombinedDps, ProjectileChains, StunBuildup])
    };
    let mut volleys = b.clone();
    volleys.packets.push(passive_pkt(
        "volley",
        &[
            ("base_chance_to_pierce_%", 150.),
            ("projectiles_fork", 1.),
            ("chance_to_fork_extra_projectile_%", 20.),
            ("number_of_chains", 2.),
            ("support_fork_forked_projectile_damage_+%_final", -30.),
            ("support_chain_hit_damage_+%_final_after_chaining", -50.),
        ],
    ));
    let mut path = ProjectilePath {
        pierced: 1,
        ..Default::default()
    };
    let r = run(&volleys, path);
    assert!(r.complete);
    approx(r.skill_use["pierce_chance_pct"], 50.);
    approx(r.skill_use["fork_chance_pct"], 50.);
    approx(r.skill_use["projectiles_per_fork"], 2.2);
    approx(r.metrics[&CombinedDps], 100.);
    path.chained = 1;
    assert_rejected(&run(&volleys, path), |u| {
        u.reason == "impossible_projectile_path"
    });
    path.forked = true;
    let r = run(&volleys, path);
    assert!(r.complete);
    approx(r.skill_use["chain_chance_pct"], 100.);
    approx(r.metrics[&CombinedDps], 35.);
    b.scenario.apply_crit_average = true;
    b.weapons[0].base_crit_pct = 20.;
    b.packets.push(item_pkt(
        "quiver",
        SlotKind::Quiver,
        &[("each_arrow_fired_gains_random_perdandus_prefix", 1., false)],
    ));
    #[rustfmt::skip]
    let cases = [
        (Diamond, 157.6, 0., 100., None),
        (Crescendo, 120., 6., 100., None),
        (Blunt, 120., 0., 700., None),
        (Reversing, 120., 0., 100., Some(("pierce_chance_pct", 100.))),
        (Splinter, 120., 0., 100., Some(("split_targets", 6.))),
        (Covetous, 120., 0., 100., Some(("kill_item_rarity_increase_pct", 600.))),
    ];
    for (arrow, dps, chains, stun, extra) in cases {
        let path = ProjectilePath {
            arrow: Some(arrow),
            ..Default::default()
        };
        let r = run(&b, path);
        assert_complete(&r);
        approx(r.metrics[&CombinedDps], dps);
        approx(r.metrics[&ProjectileChains], chains);
        approx(r.metrics[&StunBuildup], stun);
        if let Some((key, value)) = extra {
            approx(r.skill_use[key], value);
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
    assert_unsupported_stats(&r, &unsupported);
    approx(r.metrics[&ProjectileChains], 2.0);
    approx(r.metrics[&MainHandAvgHit], 150.0);

    let Some(pack) = load_pack() else { return };
    let r = eval_pack(
        &pack,
        BuildSpec {
            allocated_passives: vec![9151],
            linked_supports: vec!["SupportForkPlayer".into()],
            ..skill("SparkPlayer", 20)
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
    let mut tails = passive_build(
        "tails",
        &[
            ("projectile_attack_speed_+%", 20.0),
            ("projectile_attack_speed_+%_final", 50.0),
            ("projectile_cast_speed_+%", 100.0),
            ("projectile_critical_hit_damage_+%", 30.0),
            ("forked_projectile_damage_+%_final", 40.0),
            ("projectile_accuracy_rating_+%_final", 10.0),
        ],
    );
    tails.active_skill_types.push("Projectile".into());
    let r = eval_build(tails, &[MainHandAps, MainHandAvgHit, CritMult]);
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
            ..Default::default()
        },
        &[MeleeRange],
    );
    assert_eq!(report.coverage_gate.unsupported.len(), ids.len());
    assert_eq!(report.coverage_gate.no_combat_slots, 0);
    assert_rejected(&report, |u| {
        u.stat_id == "local_gain_shrine_buff_on_kill" && u.reason == "in_game_random_effect"
    });
    approx(report.metrics[&MeleeRange], 3.0);
}

#[test]
fn strike_range_is_per_hand_and_splash_uses_area_damage_only_on_other_targets() {
    let Some(pack) = load_pack() else { return };
    let sword = "Metadata/Items/Weapons/TwoHandWeapons/TwoHandSwords/FourTwoHandSword1";
    let axe = "Metadata/Items/Weapons/OneHandWeapons/OneHandAxes/FourOneHandAxe1";
    let mut b = BuildSpec {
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
        ..skill("MeleePlayer", 20)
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
fn on_hit_rewards_follow_the_action_and_timed_onslaught_does_not_stack() {
    use {ConditionKey as C, ScenarioVar as V};
    let mut b = physical_with(
        100.,
        "events",
        &[
            ("life_gained_on_attack_hit_if_crit_recently", 7.),
            ("life_gained_on_attack_hit_vs_cursed_enemies", 3.),
            ("mana_gained_on_attack_hit_vs_cursed_enemies", 5.),
            ("gain_onslaught_for_4_seconds_on_minion_death", 1.),
            ("unique_gain_onslaught_when_hit_duration_ms", 3000.),
            ("base_onlsaught_on_hit_%_chance", 20.),
            ("recover_10%_of_maximum_mana_on_skill_use_%", 25.),
        ],
    );
    let local = "local_chance_to_gain_onslaught_on_killing_blow_%";
    b.packets
        .push(item_pkt("local", WeaponMain, &[(local, 25., true)]));
    let run = |b| eval_build(b, &[LifeGainOnHit, MainHandAps, MovementSpeed]);
    let first = run(b.clone());
    assert_complete(&first);
    approx(first.metrics[&LifeGainOnHit], 0.);
    approx(first.metrics[&MainHandAps], 1.);
    approx(first.skill_use["onslaught_on_hit_pct"], 20.);
    approx(first.skill_use["onslaught_on_kill_pct"], 25.);
    approx(first.skill_use["expected_mana_on_use"], 7.5);
    b.scenario
        .conditions
        .extend([C::EnemyCursed, C::CritRecently]);
    for (time, speed) in [(0., 1.2), (3.5, 1.2), (4., 1.)] {
        b.scenario.vars.extend([
            (V::SecondsSinceMinionDeath, time),
            (V::SecondsSinceEnemyHitYou, time),
        ]);
        let r = run(b.clone());
        approx(r.metrics[&MainHandAps], speed);
        approx(
            r.metrics[&MovementSpeed],
            if time < 4. { 110. } else { 100. },
        );
        approx(r.metrics[&LifeGainOnHit], 10.);
        approx(r.skill_use["mana_gain_on_hit"], 5.);
    }
    b.spell_base = fire_spell().spell_base;
    let r = run(b);
    approx(r.metrics[&LifeGainOnHit], 0.);
    assert!(!r.skill_use.contains_key("mana_gain_on_hit"));
}

#[test]
fn target_debuffs_start_after_the_event_and_use_independent_durations() {
    use {ConditionKey as C, ScenarioVar as V};
    #[rustfmt::skip]
    let stats = [
        ("abyssal_wasting_on_hit", 1.), ("abyssal_wasting_also_blinds", 1.),
        ("abyssal_wasting_effect_+%", 20.),
        ("enemies_in_presence_life_regeneration_+%", -75.), ("blind_duration_+%", 20.),
        ("enemies_intimidated_x_seconds_when_immobilised", 4.),
        ("recover_X_mana_on_killing_blows_which_are_critical_hits",10.),
        ("max_rage_+_if_glory_skill_used_in_last_20_seconds",15.),
    ];
    let mut crush = physical_with(
        100.,
        "chance",
        &[
            ("base_chance_to_daze_%", 30.),
            ("daze_magnitude_+%", 20.),
            ("daze_duration_+%", 25.),
            ("chance_to_crush_on_hit_%", 100.),
        ],
    );
    let run = |b| eval_build(b, &[MainHandAvgHit, StunBuildup]);
    let r = run(crush.clone());
    assert_complete(&r);
    approx(r.metrics[&MainHandAvgHit], 100.);
    approx(r.metrics[&StunBuildup], 100.);
    approx(r.skill_use["daze_on_hit_pct"], 30.);
    approx(r.skill_use["daze_duration_seconds"], 10.);
    assert!(!r.skill_use.contains_key("archon_duration_seconds"));
    approx(r.skill_use["crush_on_hit_pct"], 100.);
    crush
        .scenario
        .conditions
        .extend([C::EnemyDazed, C::EnemyCrushed]);
    for (armour, damage) in [(0., 115.), (1500., 55.), (19000., 20.)] {
        crush.scenario.enemy_armour = Some(armour);
        let r = run(crush.clone());
        approx(r.metrics[&MainHandAvgHit], damage);
        approx(r.metrics[&StunBuildup], 160.);
    }
    let mut b = physical_with(100., "debuffs", &stats);
    b.level = 81;
    b.scenario.enemy_evasion = Some(1200.);
    let run = |b: &BuildSpec| eval_build(b.clone(), &[MainHandAvgHit, ManaOnKill, MaxRage]);
    let first = run(&b);
    assert_complete(&first);
    approx(first.metrics[&MainHandAvgHit], 71.);
    approx(first.metrics[&ManaOnKill], 0.);
    approx(first.skill_use["abyssal_wasting_regen_reduction_pct"], 60.);
    b.scenario.conditions.insert(C::CriticalKill);
    b.scenario.enemy_distance = Some(40.);
    let compare = |b: &BuildSpec, ranged, unpenalised| {
        let r = run(b);
        assert_complete(&r);
        approx(r.metrics[&MainHandAvgHit], ranged);
        let mut free = b.clone();
        free.packets.push(passive_pkt(
            "range",
            &[("deadeye_accuracy_unaffected_by_range", 1.)],
        ));
        assert_metrics(free, [(MainHandAvgHit, unpenalised)]);
        r
    };
    for (time, hit, ranged, regen) in [
        (0., 85.8, 75.9, 0.),
        (4., 78., 69., 0.),
        (6., 71., 62., 25.),
    ] {
        for v in [
            V::SecondsSinceHitOnTarget,
            V::SecondsSinceImmobilisingTarget,
            V::SecondsSinceGlorySkill,
        ] {
            b.scenario.vars.insert(v, time);
        }
        let r = compare(&b, ranged, hit);
        approx(r.metrics[&ManaOnKill], 10.);
        approx(r.metrics[&MaxRage], 45.);
        approx(r.skill_use["enemy_life_regen_mult"], regen);
    }
    b.scenario.enemy_distance = Some(41.);
    assert!(!run(&b).skill_use.contains_key("enemy_life_regen_mult"));
    for (t, hit, ranged) in [(4.79, 78., 69.), (4.8, 71., 62.)] {
        b.scenario.vars.insert(V::SecondsSinceBlindingTarget, t);
        compare(&b, ranged, hit);
    }
}

#[test]
fn explicit_clocks_override_recent_flags_without_merging_distinct_events() {
    use {ConditionKey as C, ScenarioVar as V};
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
    let mut b = physical_with(100., "windows", &bonuses);
    b.base_es = 100.;
    b.base_evasion = 100.;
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
        assert_complete(&r);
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
    let utility = passive_build(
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
            ("gain_x_rage_when_hit", 3.),
            ("base_gain_x_rage_on_hit", 2.),
            ("gain_X_rage_on_ignite_hit", 4.),
            ("ceaseless_rage_base_rage_regeneration_per_minute", 90.),
            ("body_armour_implicit_gain_power_charge_every_x_ms", 10000.),
            ("body_armour_implicit_gain_power_charge_every_x_ms", 5000.),
        ],
    );
    let r = eval_build(utility.clone(), &[RageOnHit]);
    for (key, value) in [
        ("rage_when_hit", 3.),
        ("rage_on_ignite", 4.),
        ("rage_per_second", 1.5),
        ("power_charges_per_minute", 18.),
    ] {
        approx(r.skill_use[key], value);
    }
    assert_metrics(
        utility,
        [
            (RageOnHit, 2.),
            (FlaskChargesPerMin, 60.0),
            (LifeFlaskChargesPerMin, 100.0),
            (ManaFlaskChargesPerMin, 60.0),
            (CharmChargesPerMin, 60.0),
            (CharmSpiritDuration, 7.0),
            (PresenceAreaMult, 140.0),
            (RemnantPickupRangeMult, 120.0),
            (DodgeRollDistanceBonus, 5.0),
        ],
    );
}

#[test]
fn stolen_mods_require_observed_player_rolls_and_expire_per_kill() {
    let Some(pack) = load_pack() else { return };
    let fire = "PlayerMonsterDamageGainedAsFire1".to_string();
    let mut b = BuildSpec {
        packets: vec![item_pkt(
            "belt",
            SlotKind::Jewellery,
            &[("gain_rare_monster_mods_on_kill_ms", 1., false)],
        )],
        ..physical(100.)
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
