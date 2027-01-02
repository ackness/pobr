//! Tests for independent Minion / Companion actor evaluation (`TargetSel::Minion`).

pub mod common;
use MetricId::*;
use common::{
    add_passives, add_stat, approx, assert_no_unsupported_stat, assert_pack, assert_reason,
    assert_rejected_stat, assert_same_unsupported, assert_values, checked, complete_metrics,
    eval_build, eval_pack, level_20, link_buff, link_main_support, load_pack, main_hand, pack_eval,
    passive_build, passive_pkt, physical, set_var, skill_pkt, with_support,
};
use pobr_core::{BuildSpec, ConditionKey::HasAllyInPresence, MetricId, MinionSpec, SupportSpec};

const GORE_CHARGER: &str = "Metadata/Monsters/GoreCharger/GoreCharger";

fn explicit_minion(base_damage: f64, base_aps: f64) -> MinionSpec {
    MinionSpec {
        base_damage,
        base_aps,
        ..Default::default()
    }
}

fn monster(id: &str, level: u16, skill: u8) -> BuildSpec {
    BuildSpec {
        active_minion: Some((id.into(), level, skill)),
        ..Default::default()
    }
}

fn monster_with_skill(id: &str, level: u16, index: u8, skill: &str) -> BuildSpec {
    BuildSpec {
        skill_level: Some((skill.into(), level)),
        ..monster(id, level, index)
    }
}

#[test]
fn minion_and_companion_stats_scale_minion_actor_without_polluting_player() {
    let mut build = BuildSpec {
        base_life: 1000.0,
        minion: Some(MinionSpec {
            base_life: 2000.0,
            base_crit_pct: 10.0,
            base_elem_resist: 20.0,
            ..explicit_minion(100.0, 1.5)
        }),
        ..Default::default()
    };
    build.scenario.apply_crit_average = true;
    let metrics = &[
        CombinedDps,
        MaxLife,
        MinionDps,
        MinionMaxLife,
        MinionAps,
        MinionElemResist,
    ];
    let base = complete_metrics(eval_build(build.clone(), metrics));
    // Base minion: 100 * (1 + 0.10 * 1.0) * 1.5 = 165.0 DPS; Life = 2000; Res = 20.
    approx(base[&MinionDps], 165.0);
    approx(base[&MinionMaxLife], 2000.0);
    approx(base[&MinionAps], 1.5);
    approx(base[&MinionElemResist], 20.0);

    // The recipient is the minion. Both step counts use the player's final life.
    let mut steps = build.clone();
    steps.base_life = 999.;
    steps.base_chaos_dot_dps = 100.;
    let attribute_steps = [
        ("maximum_life_per_10_dexterity", 1.),
        ("minion_damage_+%_per_100_max_life", 1.),
        ("minion_critical_strike_chance_+%_per_100_max_life", 2.),
        ("minion_attack_speed_+%_per_five_rage", 2.),
        ("damage_over_time_+%_per_100_max_life", 3.),
    ];
    add_passives(&mut steps, "steps", &attribute_steps);
    for (dex, life, n) in [(9., 999., 9.), (10., 1000., 10.)] {
        let mut b = steps.clone();
        add_stat(&mut b, "attribute", "base_dexterity", dex);
        let r = checked(eval_build(b, metrics));
        approx(r.metrics[&MaxLife], life);
        approx(r.metrics[&MinionDps], (100. + n) * (1.1 + 0.002 * n) * 1.5);
        approx(r.skill_use["chaos_dot_dps"], 100. + 3. * n);
    }
    for (rage, aps) in [(4., 1.5), (5., 1.53), (10., 1.56)] {
        set_var(&mut steps, pobr_core::ScenarioVar::Rage, rage);
        assert_values(steps.clone(), [(MinionAps, aps)]);
    }

    let companion_mods = [
        ("minion_damage_+%", 50.0),
        ("companion_damage_+%", 50.0),
        ("companion_maximum_life_+%", 40.0),
        ("minion_attack_and_cast_speed_+%", 20.0),
        ("minion_elemental_resistance_%", 80.0),
        ("minion_hit_damage_immobilisation_multiplier_+%", 20.),
    ];
    add_passives(&mut build, "minion-companion", &companion_mods);
    let report = checked(eval_build(build.clone(), metrics));
    for kind in ["stun", "pin", "freeze", "electrocute"] {
        approx(
            report.skill_use[&format!("minion_{kind}_buildup_mult")],
            120.,
        );
    }
    // Player DPS and Life must remain completely unchanged.
    let scaled = report.metrics;
    approx(scaled[&CombinedDps], base[&CombinedDps]);
    approx(scaled[&MaxLife], 1000.0);

    // Minion: dmg = 100 * (1 + 1.0) = 200; crit avg = 200 * 1.1 = 220; aps = 1.5 * 1.2 = 1.8 -> 396.0 DPS.
    // Life = 2000 * 1.4 = 2800; ElemResist capped at 75.
    approx(scaled[&MinionDps], 396.0);
    approx(scaled[&MinionMaxLife], 2800.0);
    approx(scaled[&MinionAps], 1.8);
    approx(scaled[&MinionElemResist], 75.0);

    use pobr_core::ConditionKey::CompanionInPresence;
    build.minion.as_mut().unwrap().skill_types = vec!["Attack".into()];
    build.weapons = vec![main_hand(100., 1., 0.)];
    let presence_mods = [
        ("damage_+%_while_in_presence_of_companion", 10.),
        ("attack_damage_+%_while_ally_in_presence", 20.),
        (
            "companion_damage_increases_and_reductions_also_affects_you",
            1.,
        ),
        ("allies_in_presence_life_regeneration_rate_per_minute", 600.),
        (
            "allies_in_presence_life_regeneration_rate_per_minute_equal_to_your_maximum_life_%",
            60.,
        ),
    ];
    add_passives(&mut build, "presence", &presence_mods);
    let mut solo = build.clone();
    solo.minion = None;
    solo.base_mana = 500.;
    let shared = [
        (
            "allies_in_your_presence_gain_x_life_regen_per_second_equal_to_%_of_your_maximum_life",
            3.,
        ),
        (
            "allies_in_your_presence_gain_x_mana_regen_per_second_equal_to_%_of_your_maximum_mana",
            2.,
        ),
        ("allies_in_presence_mana_regeneration_rate_+%", 50.),
        ("you_and_allies_in_presence_cast_speed_+%", 15.),
        ("allies_in_presence_stun_and_ailment_threshold_+%", 50.),
        ("allies_in_presence_all_ailment_duration_on_self_+%", -50.),
    ];
    add_passives(&mut solo, "share", &shared);
    let mut recipient = solo.clone();
    recipient.minion = Some(explicit_minion(100., 1.));
    let outside = checked(eval_build(recipient.clone(), &[MinionDps]));
    recipient.scenario.conditions.insert(HasAllyInPresence);
    let inside = checked(eval_build(recipient, &[MinionDps]));
    for (field, expected) in [
        ("minion_mana_regen_mult", 150.),
        ("minion_added_mana_regen", 15.),
        ("minion_stun_threshold_mult", 150.),
        ("minion_ailment_threshold_mult", 150.),
        ("minion_self_ailment_duration_mult", 50.),
    ] {
        assert!(!outside.skill_use.contains_key(field));
        approx(inside.skill_use[field], expected);
    }
    add_stat(
        &mut solo,
        "accuracy",
        "allies_in_presence_accuracy_rating",
        133.,
    );
    let r = assert_values(solo, [(LifeRegen, 0.)]);
    for (k, v) in [
        ("ally_life_regen", 50.),
        ("ally_mana_regen", 10.),
        ("ally_accuracy_rating", 133.),
        ("ally_mana_regen_mult", 150.),
        ("ally_cast_speed_mult", 115.),
        ("ally_stun_threshold_mult", 150.),
        ("ally_ailment_threshold_mult", 150.),
        ("ally_self_ailment_duration_mult", 50.),
    ] {
        approx(r.skill_use[k], v);
    }
    let nearby = [
        (
            "allies_in_presence_additional_maximum_all_elemental_resistances_%",
            2.,
        ),
        (
            "allies_in_presence_attack_minimum_added_physical_damage",
            10.,
        ),
        (
            "allies_in_presence_attack_maximum_added_physical_damage",
            30.,
        ),
        ("allies_in_presence_damage_%_to_gain_as_fire", 25.),
    ];
    add_passives(&mut build, "nearby", &nearby);
    for (cond, hit, regen, resist, dps) in [
        (None, 150., 0., 75., 297.),
        (Some(HasAllyInPresence), 170., 20., 77., 297. * 1.2 * 1.25),
        (Some(CompanionInPresence), 180., 20., 77., 297. * 1.2 * 1.25),
    ] {
        build.scenario.conditions = cond.into_iter().collect();
        let expected = [
            (MainHandAvgHit, hit),
            (MinionDps, dps),
            (MinionLifeRegen, regen),
            (MinionElemResist, resist),
            (AllyInPresenceBonusDamage, 20.),
        ];
        let r = assert_values(build.clone(), expected);
        approx(r.skill_use["ally_fire_gain_pct"], 25.);
    }

    // Skill-local modifiers cannot create permanent grants, regardless of operation.
    build.packets.pop();
    build.packets.push(skill_pkt("local", "Attack", &nearby));
    let r = eval_build(
        build,
        &[MinionDps, MinionElemResist, AllyInPresenceBonusDamage],
    );
    for (id, _) in nearby {
        assert_rejected_stat(&r, "unexecuted_mod_key", id);
    }
    approx(r.metrics[&MinionDps], 297.);
    approx(r.metrics[&MinionElemResist], 75.);
    approx(r.metrics[&AllyInPresenceBonusDamage], 0.);
}

#[test]
fn native_element_resists_and_caps_follow_the_minion_only() {
    let mut b = BuildSpec {
        minion: Some(MinionSpec {
            native_resists: [71, 72, 73, 35],
            ..Default::default()
        }),
        ..Default::default()
    };
    for (element, total) in [
        ("fire", 78. + 72. + 73.),
        ("cold", 78. + 78. + 73.),
        ("lightning", 78. * 3.),
    ] {
        let resists: &[(&str, f64)] = &[
            (&format!("minion_{element}_damage_resistance_%"), 20.),
            (
                &format!("minion_base_maximum_{element}_damage_resistance_%"),
                3.,
            ),
        ];
        add_passives(&mut b, element, resists);
        let expected = [
            (MinionElemResist, total / 3.),
            (MinionChaosResist, 35.),
            (FireRes, 0.),
        ];
        assert_values(b.clone(), expected);
    }
}

#[test]
fn unholy_might_uses_the_grantors_settled_mana_once_for_each_recipient() {
    let mut build = BuildSpec {
        minion: Some(MinionSpec {
            base_damage: 100.,
            base_crit_pct: 0.,
            ..Default::default()
        }),
        allocated_passives: vec![26085, 2877], // Necromantic Conduit and Blackened Heart
        packets: vec![passive_pkt("mana", &[("base_maximum_mana", 50.)])],
        ..physical(100.)
    };
    let check = |b: &BuildSpec, player, minion, ally| {
        let expected = [
            (MainHandAvgHit, 100. + player),
            (MinionAvgHit, 100. + minion),
        ];
        let r = assert_pack(b.clone(), expected);
        assert_eq!(r.skill_use.contains_key("ally_unholy_might_gain_pct"), ally);
        if ally {
            approx(r.skill_use["ally_unholy_might_gain_pct"], minion);
        }
    };
    common::activate(&mut build, HasAllyInPresence);
    for (mana, missing, gain) in [(149., 0., 31.2), (150., 64., 32.4), (150., 65., 0.)] {
        build.base_mana = mana;
        set_var(&mut build, pobr_core::ScenarioVar::MissingManaPct, missing);
        check(&build, gain, gain, gain > 0.);
    }
    build.scenario.vars.clear();
    let unholy_might = [
        ("have_unholy_might", 1.),
        ("base_unholy_might_granted_magnitude_+%", 32.),
    ];
    add_passives(&mut build, "unborn", &unholy_might);
    check(&build, 42., 42., true);
    build.allocated_passives.remove(0);
    build.scenario.conditions.clear();
    build.packets.pop();
    add_stat(&mut build, "vestment", "minions_have_unholy_might", 1.);
    check(&build, 0., 32.4, false);
}

#[test]
fn pack_minion_resolution_scales_life_aps_and_supported_skill_mods() {
    let mut build = monster_with_skill(GORE_CHARGER, 12, 1, "SummonBeastPlayer");
    build.scenario.enemy_level = Some(82);
    let base = pack_eval(build.clone(), &[MinionMaxLife, MinionDps, MinionAps]).metrics;
    // Lv12 -> minion_lvl 24 -> ally_life 1135 * 1.70 = 1929.5
    approx(base[&MinionMaxLife], 1929.5);
    assert!(base[&MinionDps] > 0.0);
    assert!(base[&MinionAps] > 0.9);

    let mut linked = with_support(build.clone(), "SupportRomirasRequitalPlayer");
    let share = |b| pack_eval(b, &[MinionMaxLife, PhysMaxHit]);
    linked.scenario.enemy_level = None;
    assert_reason(&share(linked.clone()), "missing_companion_hit");
    linked.scenario.enemy_hit_damage = Some([1000., 0., 0., 0., 0.]);
    let missing = pobr_core::ScenarioVar::MissingCompanionLifePct;
    let full = checked(share(linked.clone()));
    assert!(full.relevant_vars.contains(&missing));
    approx(full.metrics[&MinionMaxLife], 1929.5 * 0.7);
    approx(full.skill_use["companion_hit_taken"], 100.);
    approx(full.skill_use["companion_life_recoup"], 200.);
    let mut competing = linked.clone();
    competing.active_buffs.push(level_20("WolfPackPlayer"));
    link_buff(&mut competing, "WolfPackPlayer", "SupportLoyaltyPlayer");
    let conflict = share(competing);
    assert_reason(&conflict, "ambiguous_companion_redirect");
    approx(conflict.metrics[&PhysMaxHit], 1000.);
    assert!(!conflict.skill_use.contains_key("companion_hit_taken"));

    set_var(&mut linked, missing, 99.);
    let hurt = checked(share(linked));
    let cap = 1929.5 * 0.7 * 0.01;
    approx(hurt.skill_use["companion_hit_taken"], cap);
    approx(hurt.skill_use["companion_life_recoup"], cap * 2.);
    approx(hurt.metrics[&PhysMaxHit], 1000. + cap);

    // Allies-in-presence attack speed must boost the resolved minion actor.
    add_stat(
        &mut build,
        "sceptre",
        "allies_in_presence_attack_speed_+%",
        50.0,
    );
    let report = pack_eval(build.clone(), &[MinionDps, MinionAps]);
    assert_eq!(
        report.condition_sources[&HasAllyInPresence],
        pobr_core::ScenarioSource::Assumed
    );
    let mut near = build.clone();
    common::activate(&mut near, pobr_core::ConditionKey::CompanionInPresence);
    let inferred = pack_eval(near, &[MinionDps, MinionAps]);
    assert_eq!(
        inferred.condition_sources[&HasAllyInPresence],
        pobr_core::ScenarioSource::Derived
    );
    let remote = report.metrics;
    for metric in [MinionAps, MinionDps] {
        approx(remote[&metric], base[&metric]);
    }
    common::activate(&mut build, HasAllyInPresence);
    let boosted = pack_eval(build, &[MinionDps, MinionAps]).metrics;
    assert_eq!(boosted, inferred.metrics);
    approx(boosted[&MinionAps], base[&MinionAps] * 1.5);
    assert!(boosted[&MinionDps] > base[&MinionDps] * 1.4);
}

#[test]
fn wardbound_spends_available_ward_once_and_caps_the_new_group() {
    let mut b = monster_with_skill("Wardbound", 20, 1, "WardboundMinionsPlayer");
    let run = |b| checked(pack_eval(b, &[MinionDps, SkillDurationSec]));
    let base = run(b.clone());
    approx(base.skill_use["ward_cost"], 59.);
    approx(base.skill_use["wardbound_limit"], 24.);
    approx(base.skill_use["casts_per_wardbound"], 6.);
    assert!(base.metrics[&MinionDps] > 0.);
    b.skill_quality = 20;
    let temporary_mods = [
        ("temporary_minion_limit_+", 2.),
        ("base_ward_cost_efficiency_+%", 100.),
    ];
    add_passives(&mut b, "temporary", &temporary_mods);
    for (ward, count) in [(29., 0.), (30., 1.), (88., 1.), (89., 2.), (2400., 26.)] {
        let mut build = b.clone();
        add_stat(&mut build, "ward", "base_maximum_ward", ward * 2.);
        set_var(&mut build, pobr_core::ScenarioVar::MissingWardPct, 50.);
        let r = run(build);
        approx(r.skill_use["ward_cost"], 30.);
        approx(r.skill_use["wardbound_limit"], 26.);
        approx(r.skill_use["wardbound_summoned"], count);
        approx(
            r.skill_use["ward_spent"],
            if count > 0. { ward } else { 0. },
        );
        approx(r.skill_use["casts_per_wardbound"], 8.);
        approx(r.skill_use["wardbound_cast_limit"], count * 8.);
        approx(r.metrics[&MinionDps], base.metrics[&MinionDps]);
    }
}

#[test]
fn companion_procs_use_the_minions_eligible_hit_and_never_grant_player_buffs() {
    let mut b = BuildSpec {
        minion: Some(MinionSpec {
            damage_type: Some(pobr_core::DamageType::Physical),
            skill_types: vec!["Attack".into()],
            ..explicit_minion(100., 2.)
        }),
        ..physical(100.)
    };
    let minion_mods = [
        ("base_strength", 100.),
        ("companions_gain_your_strength", 1.),
        ("companion_movement_speed_%", 20.),
        ("minion_movement_speed_+%", 10.),
        ("minion_life_regeneration_rate_per_minute_%", 180.),
        ("minion_cast_speed_+%", -15.),
        ("minion_hit_damage_stun_multiplier_+%", 15.),
        (
            "minions_deal_%_of_physical_damage_as_additional_chaos_damage",
            20.,
        ),
        ("minion_physical_damage_%_to_gain_as_lightning", 15.),
        ("minions_have_%_chance_to_inflict_wither_on_hit", 10.),
        ("companion_chance_to_poison_on_hit_%", 15.),
        ("companion_onslaught_on_kill_%", 50.),
    ];
    add_passives(&mut b, "pet", &minion_mods);
    b.scenario.enemy_resists[4] = 50.;
    for (pet, cold) in [(false, false), (true, false), (true, true)] {
        let m = b.minion.as_mut().unwrap();
        m.base_life = 1000.;
        if pet && !cold {
            m.skill_types.push("Companion".into());
        }
        if cold {
            m.damage_type = Some(pobr_core::DamageType::Cold);
        }
        let life = if pet { 1200. } else { 1000. };
        let expected = [
            (MinionDps, if cold { 200. } else { 250. }),
            (MinionMaxLife, life),
            (MinionLifeRegen, life * 0.03),
            (CombinedDps, 100.),
            (PoisonChance, 0.),
        ];
        let r = assert_values(b.clone(), expected);
        approx(
            r.skill_use["minion_movement_speed_mult"],
            if pet { 130. } else { 110. },
        );
        approx(r.skill_use["minion_stun_buildup_mult"], 115.);
        let mut extra = b.clone();
        add_stat(&mut extra, "bonus", "companion_%_damage_as_cold", 25.);
        let gain = if pet { 50. } else { 0. };
        assert_values(extra, [(MinionDps, r.metrics[&MinionDps] + gain)]);
        approx(r.skill_use["minion_wither_on_hit_pct"], 10.);
        assert_eq!(
            r.skill_use.get("companion_onslaught_on_kill_pct").copied(),
            pet.then_some(50.)
        );
        assert_eq!(
            r.skill_use.get("minion_poison_on_hit_pct").copied(),
            (pet && !cold).then_some(15.)
        );
    }
}

#[test]
fn command_damage_and_cooldown_follow_the_selected_minion_skill() {
    let pack = load_pack();
    let mut djinn = monster_with_skill("WaterDjinn", 20, 2, "SummonWaterDjinnPlayer");
    let run = |b| eval_pack(&pack, b, &[MinionAvgHit, MinionAps]);
    let mut brute = monster("SkeletonBrutePlayerSummoned_", 1, 3);
    brute.scenario.apply_crit_average = true;
    let scale =
        pack.monster_level(2).unwrap().minion_damage / pack.monster_level(1).unwrap().minion_damage;
    let roar = checked(run(brute));
    approx(roar.metrics[&MinionAvgHit], 7.5 * scale * 1.12);
    approx(1. / roar.metrics[&MinionAps], 91. * 0.033);
    let base = run(djinn.clone());
    approx(1. / base.metrics[&MinionAps], 152. * 0.033);
    let per = "minion_commanded_skill_damage_+%_per_different_persistent_minion_in_presence";
    let bonus = passive_pkt(
        "commands",
        &[("minion_commanded_skill_damage_+%", 20.), (per, 10.)],
    );
    djinn.packets.push(bonus.clone());
    link_main_support(&mut djinn, "SupportBiddingPlayerThree");
    let missing = run(djinn.clone());
    assert_rejected_stat(
        &missing,
        "missing_scenario_input:persistent_minion_types_in_presence",
        per,
    );
    approx(
        missing.metrics[&MinionAvgHit],
        base.metrics[&MinionAvgHit] * 1.2,
    );
    approx(1. / missing.metrics[&MinionAps], 85. * 0.033);
    let count = pobr_core::ScenarioVar::PersistentMinionTypesInPresence;
    set_var(&mut djinn, count, 3.);
    let linked = run(djinn);
    assert_same_unsupported(&linked, &base);
    approx(
        linked.metrics[&MinionAvgHit],
        base.metrics[&MinionAvgHit] * 1.5,
    );

    let mut ordinary = monster(GORE_CHARGER, 20, 1);
    let before = run(ordinary.clone());
    set_var(&mut ordinary, count, 3.);
    ordinary.packets.push(bonus);
    assert_eq!(run(ordinary).metrics, before.metrics);
}

#[test]
fn water_djinn_chills_with_cold_and_freezes_with_the_linked_chaos_gain() {
    let mut b = monster_with_skill("WaterDjinn", 20, 2, "SummonWaterDjinnPlayer");
    let run = |b| pack_eval(b, &[MinionAvgHit, MainHandAvgHit]);
    let base = run(b.clone());
    let cold = base.metrics[&MinionAvgHit];
    assert!(cold > 0.);
    approx(base.skill_use["minion_chill_magnitude_hit"], cold * 3.);
    approx(base.skill_use["minion_freeze_buildup_hit"], cold * 3.);
    let mut ice = with_support(b.clone(), "SupportEncroachingGroundPlayer");
    let orphan = run(ice.clone());
    assert_reason(&orphan, "unexecuted_mod_key");
    assert!(
        !orphan
            .skill_use
            .contains_key("minion_ground_radius_growth_per_s_pct")
    );
    link_main_support(&mut ice, "SupportChillingIcePlayer");
    link_main_support(&mut ice, "SupportPersistentGroundPlayerTwo");
    let ground = run(ice);
    assert_same_unsupported(&ground, &base);
    approx(
        ground.skill_use["minion_chilled_ground_on_freeze_radius_m"],
        3.,
    );
    approx(
        ground.skill_use["minion_chilled_ground_on_freeze_seconds"],
        12.,
    );
    approx(
        ground.skill_use["minion_ground_radius_growth_per_s_pct"],
        10.,
    );
    approx(ground.skill_use["minion_ground_radius_growth_max_pct"], 50.);
    assert!(
        !ground
            .skill_use
            .contains_key("chilled_ground_on_freeze_radius_m")
    );

    let focused = run(with_support(b.clone(), "SupportElementalFocusPlayer"));
    assert_same_unsupported(&focused, &base);
    approx(focused.metrics[&MinionAvgHit], cold * 1.25);
    assert!(!focused.skill_use.contains_key("minion_chill_magnitude_hit"));
    assert!(!focused.skill_use.contains_key("minion_freeze_buildup_hit"));

    let mut execute = with_support(b.clone(), "SupportExecutePlayerThree");
    common::activate(&mut execute, pobr_core::ConditionKey::EnemyLowLife);
    let hit = run(execute);
    assert_same_unsupported(&hit, &base);
    approx(hit.metrics[&MinionAvgHit], cold * 1.3);
    approx(hit.skill_use["minion_chill_magnitude_hit"], cold * 1.3 * 3.);
    approx(hit.metrics[&MainHandAvgHit], 0.);

    link_main_support(&mut b, "SupportTulsStillnessPlayer");
    b.scenario.enemy_resists[4] = 50.;
    let r = run(b);
    // The summon also has unrelated utility stats. Every modifier on this link must execute.
    assert_same_unsupported(&r, &base);
    assert_no_unsupported_stat(&r, "active_skill_chill_as_though_damage_+%_final");
    approx(r.metrics[&MinionAvgHit], cold * 1.2);
    approx(r.skill_use["minion_chill_magnitude_hit"], cold * 3.);
    approx(
        r.skill_use["minion_freeze_buildup_hit"],
        cold * (1. + 0.4 * 0.5) * 3.,
    );
    approx(r.metrics[&MainHandAvgHit], 0.);
}

#[test]
fn revival_uses_a_native_grant_and_an_explicit_roster_condition() {
    let conditional = "minion_resummon_speed_+%_if_all_active_minions_are_companions";
    let mut b = BuildSpec {
        active_buffs: vec![level_20("WolfPackPlayer")],
        ..passive_build(
            "speed",
            &[("minion_resummon_speed_+%", 25.), (conditional, 35.)],
        )
    };
    for (all, speed) in [(false, 1.25), (true, 1.60)] {
        b.scenario.conditions = all
            .then_some(pobr_core::ConditionKey::AllMinionsAreCompanions)
            .into_iter()
            .collect();
        let r = checked(pack_eval(b.clone(), &[MinionDps]));
        approx(
            r.buff_stats["WolfPackPlayer"]["pack_first_revive"],
            8. / speed,
        );
        assert!(!r.skill_use.contains_key("minion_first_revive"));
    }
    b.active_buffs.clear();
    add_stat(&mut b, "forged", "is_resummoning_minion", 1.);
    let r = pack_eval(b, &[MinionDps]);
    assert_rejected_stat(&r, "unmapped_stat_id", "is_resummoning_minion");
    assert_rejected_stat(&r, "unexecuted_mod_key", conditional);
    assert!(!r.skill_use.contains_key("minion_first_revive"));
}

#[test]
fn shades_use_the_creating_skills_level_links_and_duration() {
    let owner = "ScapegoatPlayer";
    let trigger = "CreateShadeScapegoatPlayer";
    let mut b = BuildSpec {
        active_buffs: vec![level_20(owner)],
        minion: Some(MinionSpec {
            base_life: 800.,
            ..Default::default()
        }),
        ..passive_build(
            "life",
            &[("maximum_life_+%", 20.), ("minion_maximum_life_+%", 40.)],
        )
    };
    let run = |b| pack_eval(b, &[MaxLife, MinionMaxLife, FireRes]);
    let base = checked(run(b.clone()));
    approx(base.metrics[&MaxLife], 1200.);
    approx(base.metrics[&MinionMaxLife], 1120.);
    let stats = &base.buff_stats[trigger];
    approx(stats["shade_max_life"], 1747.);
    approx(stats["shade_duration_seconds"], 6.);
    approx(stats["shade_limit"], 3.);
    b.active_buff_qualities.push(level_20(owner));
    let shade_mods = [
        ("shade_maximum_life_+%", 25.),
        ("shade_duration_+%", 30.),
        ("skill_effect_duration_+%", 10.),
        ("base_number_of_shades_limit_+", 2.),
    ];
    add_passives(&mut b, "shades", &shade_mods);
    for support in [
        "SupportResilientShadesPlayerTwo",
        "SupportIncreaseLimitPlayerTwo",
    ] {
        link_buff(&mut b, owner, support);
    }
    let linked = checked(run(b.clone()));
    assert_eq!(linked.metrics, base.metrics);
    let stats = &linked.buff_stats[trigger];
    approx(stats["shade_max_life"], 1747. * 1.45 * 1.5);
    approx(stats["shade_duration_seconds"], 6. * 1.4 * 0.6);
    approx(stats["shade_limit"], 6.);
    approx(stats["shade_elemental_resist_bonus_pct"], 30.);
    assert!(!linked.skill_use.contains_key("shade_limit"));

    // The main skill creates its own Shades and must not inherit the trigger's links.
    b.skill_level = Some(level_20("ShadowExtractionPlayer"));
    let both = run(b.clone());
    assert_eq!(both.buff_stats[trigger], *stats);
    approx(both.skill_use["shade_max_life"], 1533. * 1.25);
    approx(both.skill_use["shade_duration_seconds"], 6. * 1.4);
    approx(both.skill_use["shade_limit"], 5.);
    assert!(
        !both
            .skill_use
            .contains_key("shade_elemental_resist_bonus_pct")
    );
    b.skill_level = None;
    b.active_buffs.clear();
    b.active_buff_qualities.clear();
    b.active_buff_supports.clear();
    let absent = run(b);
    for id in [
        "shade_maximum_life_+%",
        "shade_duration_+%",
        "base_number_of_shades_limit_+",
    ] {
        assert_rejected_stat(&absent, "unexecuted_mod_key", id);
    }
}

#[test]
fn companion_groups_keep_links_and_melee_windows_separate() {
    use pobr_core::{ConditionKey::PackCommanded, ScenarioVar as V, SlotKind};
    let wolf = "WerewolfPackPlayer";
    let mut b = BuildSpec {
        active_buffs: vec![level_20(wolf), level_20("WolfPackPlayer")],
        active_buff_qualities: vec![(wolf.into(), 20)],
        active_buff_supports: vec![(wolf.into(), "SupportElementalArmyPlayer".into())],
        packets: vec![
            common::item_pkt(
                "helm",
                SlotKind::Armour,
                &[("you_have_packleader_buff", 1., false)],
            ),
            passive_pkt(
                "res",
                &[
                    ("minion_elemental_resistance_%", 30.),
                    ("minion_resummon_speed_+%", 25.),
                ],
            ),
        ],
        ..Default::default()
    };
    for (recent, prior, command, n, mult) in [
        (0., 0., false, 0., 100.),
        (0., 1., false, 0., 106.),
        (0., 1., true, 5., 106.),
        (1., 4., false, 5., 130.),
        (6., 0., false, 5., 130.),
    ] {
        b.scenario.conditions = command.then_some(PackCommanded).into_iter().collect();
        b.scenario.vars = [
            (V::MeleeAttacksUsedRecently, recent),
            (V::PriorMeleeAttacks, prior),
        ]
        .into();
        let r = checked(pack_eval(b.clone(), &[MinionDps]));
        let row = &r.buff_stats[wolf];
        approx(row["pack_attackers"], n);
        approx(row["pack_damage_mult"], mult);
        approx(row["pack_summon_span"], 0.4);
        approx(row["pack_first_revive"], 6.4);
        // Two resistance rows. Cap each element before averaging.
        approx(row["minion_elem_resist"], (30. + 75. + 60.) / 3.);
        approx(r.buff_stats["WolfPackPlayer"]["minion_elem_resist"], 30.);
    }
    let mut ordinary = monster_with_skill(GORE_CHARGER, 12, 1, "SummonBeastPlayer");
    ordinary.packets.push(b.packets[0].clone());
    let blocked = pack_eval(ordinary, &[MinionDps, MinionMaxLife]);
    for metric in [MinionDps, MinionMaxLife] {
        assert_eq!(
            blocked.unavailable_metrics[&metric],
            "packleader_non_pack_companion"
        );
    }
    b.skill_level = Some(level_20(wolf));
    link_main_support(&mut b, "SupportRomirasRequitalPlayer");
    b.scenario.enemy_hit_damage = Some([1000., 0., 0., 0., 0.]);
    let share = |b: &BuildSpec| pack_eval(b.clone(), &[PhysMaxHit, LifeRegen]);
    let protected = checked(share(&b));
    let row = &protected.buff_stats[wolf];
    approx(row["companion_hit_taken"], 100.);
    approx(row["companion_life_recoup"], 200.);
    for missing in [99.99, 100.] {
        set_var(&mut b, V::MissingCompanionLifePct, missing);
        let hurt = share(&b);
        let cap = row["minion_max_life"] * row["pack_size"] * (1. - missing / 100.);
        approx(hurt.buff_stats[wolf]["companion_hit_taken"], cap);
        approx(
            hurt.metrics[&PhysMaxHit],
            protected.metrics[&PhysMaxHit] * 0.9 + cap,
        );
        approx(hurt.metrics[&LifeRegen], protected.metrics[&LifeRegen]);
    }
    link_buff(&mut b, "WolfPackPlayer", "SupportLoyaltyPlayer");
    assert!(!share(&b).complete);
    b.active_buff_supports.pop();
    b.active_minion = Some(("SkeletonArcherPlayerSummoned".into(), 20, 1));
    let r = pack_eval(b, &[MinionDps]);
    assert!(!r.complete);
    approx(r.metrics[&MinionDps], 0.);
}

#[test]
fn codex_minion_and_pack_validation_regressions() {
    use pobr_core::{GamePack, MonsterLevelRecord, MonsterVarietyRecord};

    const SKELETON_ARCHER: &str =
        "Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonArcherPlayerSummoned";
    const GOBLIN_GIANT: &str = "Metadata/Monsters/Goblins/GoblinGiantBoss/GoblinGiantBoss";
    const FORSAKEN_SON: &str = "Metadata/Monsters/Act2/ForsakenSon";
    const ANCHORITE_MOTHER: &str = "Metadata/Monsters/Anchorite/AnchoriteMother";

    // minion_attack_speed_+% requires ATTACK and must NOT boost a spell minion.
    let mut spell_minion = BuildSpec {
        minion: Some(MinionSpec {
            base_life: 1000.0,
            base_crit_pct: 0.0,
            damage_type: Some(pobr_core::DamageType::Fire),
            is_spell: true,
            ..explicit_minion(100.0, 1.0)
        }),
        ..passive_build("mas", &[("minion_attack_speed_+%", 50.0)])
    };
    assert_values(spell_minion.clone(), [(MinionAps, 1.0)]);
    let mut events = spell_minion.clone();
    let recent = [
        ("minions_are_gigantic_if_have_revived_recently", 1.),
        ("minion_movement_speed_+%_if_crit_recently", 20.),
        (
            "minion_life_regeneration_rate_per_minute_%_if_blocked_recently",
            180.,
        ),
    ];
    add_passives(&mut events, "events", &recent);
    use pobr_core::ConditionKey::{BlockedRecently, CritRecently, HitEnemyRecently};
    events.scenario.conditions = [BlockedRecently, CritRecently, HitEnemyRecently].into();
    add_stat(
        &mut events,
        "owner",
        "minion_damage_+%_if_enemy_hit_recently",
        30.,
    );
    let r = eval_build(events, &[MinionLifeRegen, MinionAvgHit]);
    for (id, _) in recent {
        assert_rejected_stat(&r, "complex_mechanic", id);
    }
    assert!(!r.skill_use.contains_key("minion_movement_speed_mult"));
    approx(r.metrics[&MinionLifeRegen], 0.);
    approx(r.metrics[&MinionAvgHit], 130.);
    let spell_mods = [
        ("minion_cast_speed_+%", -15.),
        ("minion_physical_damage_+%", 30.),
        ("minion_fire_damage_+%", 10.),
    ];
    add_passives(&mut spell_minion, "type", &spell_mods);
    assert_values(spell_minion, [(MinionAps, 0.85), (MinionAvgHit, 110.)]);

    // Packless active_minion fails closed.
    let packless = monster("NonExistentMinion", 20, 1);
    assert_reason(&eval_build(packless, &[MinionDps]), "missing_game_pack");

    // Unknown variety & out-of-bounds skill_idx fail closed;
    // Overflowing resists [i32::MAX, 1, 1, 0] rejected on JSON load AND never panics in-memory.
    const OVERFLOW: &str = "Metadata/Monsters/TestOverflow";
    let bad_pack = GamePack {
        monster_levels: vec![MonsterLevelRecord {
            level: 20,
            life: 1000,
            armour: 100,
            accuracy: 100,
            evasion: 100,
            damage: 10.0,
            ailment_threshold: 100,
            ally_life: 1000,
            minion_damage: 50.0,
            leech_resistance: [0; 2],
        }],
        monster_varieties: vec![MonsterVarietyRecord {
            experience_mult: None,
            id: OVERFLOW.into(),
            name: "Test".into(),
            life_mult: 100,
            damage_mult: 100,
            attack_speed_ms: 1500,
            base_damage_ignores_attack_speed: false,
            attack_crit_bp: 500,
            resists: [i32::MAX, 1, 1, 0],
            granted_effects: vec![],
        }],
        minion_level_scaling: vec![(20, 20)],
        ..common::empty_pack()
    };
    let bad_json = serde_json::to_vec(&bad_pack).unwrap();
    assert!(
        GamePack::from_json_slice(&bad_json).is_err_and(|e| e.contains(OVERFLOW)),
        "corrupt resists must be rejected at pack load time"
    );

    let arc_bad = std::sync::Arc::new(bad_pack);
    let metrics = [MinionElemResist, MinionAvgHit, MinionDps];
    let overflow = complete_metrics(eval_pack(&arc_bad, monster(OVERFLOW, 20, 1), &metrics));
    approx(overflow[&MinionAvgHit], 75.);
    approx(overflow[&MinionDps], 50.);
    assert!(overflow[&MinionElemResist].is_finite());

    for (m_id, sk_idx, want_reason) in [
        ("UnknownMonsterXYZ", 1, "unknown_minion_variety"),
        (OVERFLOW, 0, "unknown_minion_skill_index"),
        (OVERFLOW, 2, "unknown_minion_skill_index"),
    ] {
        let r = eval_pack(&arc_bad, monster(m_id, 20, sk_idx), &[MinionDps]);
        assert_reason(&r, want_reason);
    }

    // Real pack: RaiseZombiePlayer accepts SupportMeleePhysicalDamagePlayer & SupportBrutalityPlayerThree
    //    via MinionActiveSkillTypes (`Melee`, `Hit`).
    let pack = load_pack();
    let eval_minion = |build| eval_pack(&pack, build, &[MinionDps]);
    let eval_with_speed = |build| eval_pack(&pack, build, &[MinionDps, MinionAps]);
    let actors = [CombinedDps, MinionDps];
    let eval_actors = |build| eval_pack(&pack, build, &actors);
    let z_id = pack
        .monster_varieties
        .iter()
        .find(|v| v.id.contains("RaisedZombie"))
        .map_or(GORE_CHARGER, |v| v.id.as_str());
    let mut zombie = monster_with_skill(z_id, 20, 1, "RaiseZombiePlayer");
    let base = eval_with_speed(zombie.clone()).metrics;
    link_main_support(&mut zombie, "SupportMeleePhysicalDamagePlayer");
    let boosted = eval_with_speed(zombie.clone()).metrics;
    approx(boosted[&MinionAps], base[&MinionAps] * 0.90);
    assert!(boosted[&MinionDps] > base[&MinionDps] * 1.15);

    zombie.linked_supports = vec!["SupportBrutalityPlayerThree".into()];
    let brutality = eval_minion(zombie);
    approx(brutality.metrics[&MinionDps], base[&MinionDps] * 1.30);

    let spectre = |id, index| monster_with_skill(id, 20, index, "SummonSpectrePlayer");

    // Empty minion ID -> unknown_minion_variety; ambiguous prefix "Raised" -> ambiguous_minion_variety.
    for (mid, want) in [
        ("", "unknown_minion_variety"),
        ("Raised", "ambiguous_minion_variety"),
    ] {
        assert_reason(&eval_minion(spectre(mid, 1)), want);
    }

    // ForsakenSon skill 5 (MPWForsakenSonRubbleToss) has base_deal_no_damage -> 0 MinionDps.
    let rubble = eval_minion(spectre(FORSAKEN_SON, 5));
    approx(rubble.metrics[&MinionDps], 0.0);

    // ForsakenSon converts 40% of its physical damage to fire before mitigation.
    let summoned = checked(eval_minion(spectre(FORSAKEN_SON, 1)));
    approx(summoned.skill_use["minion_first_revive"], 8.);
    let mut player = physical(1000.);
    player.active_minion = Some((FORSAKEN_SON.into(), 20, 1));
    let native = complete_metrics(eval_minion(player.clone()))[&MinionDps];
    assert!(native > 0.);
    // Summon Spectre grants a separate 25% more minion damage modifier.
    approx(summoned.metrics[&MinionDps], 1.25 * native);
    player.scenario.enemy_resists = [0.0, 75.0, 0.0, 0.0, 0.0];
    let with_player = complete_metrics(eval_actors(player));
    approx(with_player[&CombinedDps], 1000.);
    approx(with_player[&MinionDps], 0.7 * native);

    // Explicit `minion` + `active_minion` conflict fails closed even for bad IDs.
    for mid in ["Missing", "", "Raised"] {
        let mut build = monster(mid, 20, 1);
        build.minion = Some(explicit_minion(100.0, 2.0));
        assert_reason(&eval_minion(build), "conflicting_minion_spec");
    }

    // A grant can be previewed even when the recipient is outside Presence.
    let mut archer = monster(SKELETON_ARCHER, 20, 1);
    let regen = "allies_in_presence_life_regeneration_rate_per_minute";
    add_stat(&mut archer, "share", regen, 600.);
    for (near, expected) in [(false, 0.), (true, 10.)] {
        let state = common::with_condition(&archer, HasAllyInPresence, near);
        let r = eval_pack(&pack, state, &[MinionLifeRegen]);
        assert_no_unsupported_stat(&r, regen);
        approx(r.skill_use["ally_life_regen"], 10.);
        approx(r.metrics[&MinionLifeRegen], expected);
    }
    // No recipient accuracy model. Never certify the minion hit calculation.
    let accuracy = "allies_in_presence_accuracy_rating";
    add_stat(&mut archer, "ally_unexec", accuracy, 600.);
    assert_rejected_stat(&eval_minion(archer), "unexecuted_mod_key", accuracy);

    // AnchoriteMother skill 4 + SupportControlledDestructionPlayer honors global_cannot_crit.
    let anchorite = |crit_avg| {
        let mut build = spectre(ANCHORITE_MOTHER, 4);
        link_main_support(&mut build, "SupportControlledDestructionPlayer");
        set_var(
            &mut build,
            pobr_core::ScenarioVar::CriticalWeaknessStacks,
            5.,
        );
        build.scenario.apply_crit_average = crit_avg;
        build
    };
    let no_crit = eval_minion(anchorite(false)).metrics[&MinionDps];
    let with_crit = eval_minion(anchorite(true)).metrics[&MinionDps];
    assert!(no_crit > 0.0);
    approx(with_crit, no_crit);

    // SkeletonArcherPlayerSummoned skill 1 + SupportProjectileDecelerationPlayer applies +10% projectile More
    //     while honestly flagging unexecuted projectile speed More.
    let with_archer = |skill| monster_with_skill(SKELETON_ARCHER, 20, 1, skill);
    let mut archer = with_archer("SummonSpectrePlayer");
    let base_dps = eval_minion(archer.clone()).metrics[&MinionDps];
    link_main_support(&mut archer, "SupportProjectileDecelerationPlayer");
    let slower = eval_minion(archer);
    approx(slower.metrics[&MinionDps], base_dps * 1.10);
    assert_reason(&slower, "unexecuted_mod_key");

    // Each eligible actor gains 20% of its own hit as chaos. A pure summoning
    // skill still deals no damage, and chaos resistance only reduces the gain.
    for sk in [
        "VerisiumManifestationPlayer",
        "SummonSpectrePlayer",
        "MeleePlayer",
    ] {
        let mut build = with_archer(sk);
        build.weapons = vec![main_hand(1000., 1., 0.)];
        let base = complete_metrics(eval_actors(build.clone()));
        assert_eq!(base[&CombinedDps] > 0., sk == "MeleePlayer");
        assert!(base[&MinionDps] > 0.);
        link_main_support(&mut build, "SupportAddedChaosDamagePlayer");
        for (res, factor) in [(0., 1.2), (50., 1.1)] {
            build.scenario.enemy_resists[4] = res;
            let linked = complete_metrics(eval_actors(build.clone()));
            for id in actors {
                approx(linked[&id], base[&id] * factor);
            }
        }
    }

    // Support matching ONLY minion (AnchoriteMother Spell) must NOT leak
    // global_cannot_crit onto non-Spell player skill (MeleePlayer).
    let mut melee = anchorite(true);
    melee.weapons = vec![main_hand(1000., 1., 100.0)];
    melee.skill_level = Some(level_20("MeleePlayer"));
    let metrics = [CritChance, CombinedDps, MinionDps];
    let player = complete_metrics(eval_pack(&pack, melee, &metrics));
    approx(player[&CritChance], 1.0);
    approx(player[&CombinedDps], 6240.0);

    // Multi-element minion spell (GoblinGiantBoss skill 8: Phys + Lightning,
    // 12500ms cooldown) responds to BOTH resists AND honors cooldown APS.
    let goblin = |res| {
        let mut build = monster(GOBLIN_GIANT, 20, 8);
        build.scenario.enemy_resists = res;
        build
    };
    let g0 = checked(eval_with_speed(goblin([0.0; 5])));
    approx(
        g0.active_skill_stats["minion:spell_maximum_action_distance_+%"].0,
        -50.0,
    );
    // 12500ms cooldown -> tick-quantized to ceil(12.5/0.033)*0.033 = 12.507s -> ~0.079955 APS.
    approx(g0.metrics[&MinionAps], 1.0 / 12.507);
    for res in [[0.0, 0.0, 0.0, 90.0, 0.0], [90.0, 0.0, 0.0, 0.0, 0.0]] {
        let resisted = complete_metrics(eval_with_speed(goblin(res)));
        assert!(
            resisted[&MinionDps] < g0.metrics[&MinionDps] * 0.65,
            "DPS at 90% resistance: {} vs {}",
            resisted[&MinionDps],
            g0.metrics[&MinionDps]
        );
    }

    // Out-of-range raw minion levels (0 and 999) must fail closed, never clamp.
    for bad_lvl in [0u16, 999] {
        let r_bad = eval_minion(monster(SKELETON_ARCHER, bad_lvl, 1));
        assert_reason(&r_bad, "unknown_minion_level_scaling");
    }

    // A modifier to the maximum roll still needs an actual minion damage range.
    let heft = with_support(with_archer("MeleePlayer"), "SupportHeftPlayer");
    assert_rejected_stat(
        &eval_actors(heft),
        "unexecuted_mod_key",
        "support_heft_maximum_physical_damage_+%_final",
    );

    // Minion elemental damage respects enemy_exposures identically to enemy_resists.
    let eval_exp = |res, exp| {
        let mut build = goblin(res);
        build.skill_level = Some(level_20("LightningBoltPlayer"));
        build.scenario.enemy_exposures = exp;
        complete_metrics(eval_actors(build))
    };
    let lightning = [0.0, 0.0, 0.0, -20.0, 0.0];
    let e_base = eval_exp([0.0; 5], [0.0; 5]);
    let e_res = eval_exp(lightning, [0.0; 5]);
    let e_exp = eval_exp([0.0; 5], lightning);
    for id in actors {
        approx(e_exp[&id], e_res[&id]);
    }
    assert!(e_exp[&MinionDps] > e_base[&MinionDps] * 1.05);

    let eval_mastery =
        |mut explicit: BuildSpec, id: &str, instance: &str, stat: &str, metrics: &[MetricId]| {
            let linked = with_support(explicit.clone(), id);
            explicit.supports.push(SupportSpec {
                id: id.into(),
                packet: skill_pkt(instance, id, &[(stat, 1.0)]),
            });
            [linked, explicit].map(|build| complete_metrics(eval_pack(&pack, build, metrics)))
        };

    // Lightning Mastery only affects the bolt. The archer's base damage is per hit.
    let [linked, explicit] = eval_mastery(
        with_archer("LightningBoltPlayer"),
        "SupportLightningMasteryPlayer",
        "sup:lm",
        "supported_lightning_skill_gem_level_+",
        &[CombinedDps, MinionAvgHit, MinionAps, MinionDps],
    );
    approx(linked[&CombinedDps], explicit[&CombinedDps]);
    assert!((linked[&CombinedDps] - 397.647_058_8).abs() < 1e-4);
    for values in [linked, explicit] {
        approx(values[&MinionAvgHit], 234.6);
        approx(1. / values[&MinionAps], 1.5);
        approx(values[&MinionDps], 156.4);
    }

    // Minion Mastery on the summoning gem raises the archer to level 21.
    let mut witch = with_archer("VerisiumManifestationPlayer");
    witch.level = 50;
    witch.class_name = "Witch".into();
    witch.scenario.apply_crit_average = true;
    for values in eval_mastery(
        witch,
        "SupportMinionMasteryPlayer",
        "sup:mm",
        "supported_minion_skill_gem_level_+",
        &[MinionAvgHit, MinionAps, MinionDps, MinionMaxLife],
    ) {
        approx(values[&MinionAvgHit], 277.725);
        approx(1. / values[&MinionAps], 1.5);
        approx(values[&MinionDps], 185.15);
        approx(values[&MinionMaxLife], 1489.4);
    }
}

#[test]
fn squire_companion_xml_import_and_equipment_calculation() {
    let pack = load_pack();
    let decoder = common::load_decoder();

    // 1. Real PoB2-style XML with Knight `SquireCompanionPlayer`, `Squire Weapon 1` (Holy Longsword),
    //    and `Squire Body Armour` (+100 Life, +40 Strength, +30% Fire Res) must calculate Squire DPS/Life/Res
    //    without polluting Player DPS!
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<PathOfBuilding2>
  <Build level="90" className="Duelist" ascendClassName="Knight" mainSocketGroup="1"/>
  <Skills activeSkillSet="1">
    <SkillSet id="1">
      <Skill enabled="true" mainActiveSkill="1">
        <Gem skillId="MeleePlayer" level="20" enabled="true"/>
      </Skill>
      <Skill enabled="true" mainActiveSkill="1">
        <Gem skillId="SquireCompanionPlayer" level="20" enabled="true"/>
      </Skill>
    </SkillSet>
  </Skills>
  <Items activeItemSet="1">
    <Item id="1">
Rarity: RARE
Player Blade
Holy Longsword
Quality: 20
Implicits: 0
100% increased Physical Damage
    </Item>
    <Item id="2">
Rarity: RARE
Squire Greatsword
Holy Longsword
Quality: 20
Implicits: 0
150% increased Physical Damage
20% increased Attack Speed
Adds 20 to 40 Physical Damage
    </Item>
    <Item id="3">
Rarity: RARE
Squire Plate
Vaal Cuirass
Armour: 800
Implicits: 0
+100 to maximum Life
+40 to Strength
+30% to all Elemental Resistances
    </Item>
    <ItemSet id="1" weaponSet="1">
      <Slot name="Weapon 1" itemId="1"/>
      <Slot name="Squire Weapon 1" itemId="2"/>
      <Slot name="Squire Body Armour" itemId="3"/>
    </ItemSet>
  </Items>
</PathOfBuilding2>"#;

    let code = pobr_core::build_export::encode_pob_xml(xml).unwrap();
    let imp = pobr_core::import_build_code(&code, Some(&pack), Some(decoder)).unwrap();
    assert!(
        imp.build.has_squire,
        "SquireCompanionPlayer + Squire slots must set has_squire"
    );
    assert_eq!(
        imp.build.squire_weapons.len(),
        1,
        "Squire Weapon 1 must populate squire_weapons"
    );

    let metrics = [
        CombinedDps,
        MinionDps,
        MinionMaxLife,
        MinionAps,
        MinionElemResist,
        MaxLife,
        MaxMana,
    ];
    let equipped = eval_pack(&pack, imp.build.clone(), &metrics);
    approx(equipped.skill_use["minion_first_revive"], 8.);
    let full = equipped.metrics;

    // Baseline without Squire gear: player DPS MUST stay identical; Squire DPS, Life, APS, Resist MUST all increase with gear!
    let mut no_gear = imp.build.clone();
    no_gear.squire_weapons.clear();
    no_gear
        .packets
        .retain(|p| !p.instance_id.0.starts_with("import_squire_"));
    let bare = eval_pack(&pack, no_gear, &metrics).metrics;

    approx(full[&CombinedDps], bare[&CombinedDps]);
    assert!(
        full[&MinionDps] > bare[&MinionDps] * 3.0,
        "Squire rare weapon must strongly boost Squire DPS: bare={} full={}",
        bare[&MinionDps],
        full[&MinionDps]
    );
    approx(bare[&MinionAps], 1.2);
    approx(full[&MinionAps], 1.5);
    // The equipment grants 100 Life. Its 40 Strength belongs to the Squire's attributes.
    approx(equipped.skill_use["squire_added_strength"], 40.);
    approx(full[&MinionMaxLife] - bare[&MinionMaxLife], 100.);
    approx(equipped.skill_use["minion_damage_taken_mult"], 20.);
    let mut tough = imp.build.clone();
    tough.level = 96;
    add_stat(&mut tough, "size", "minions_are_gigantic", 1.);
    for (inc, taken) in [(25., 16.), (-25., 25.)] {
        let mut b = tough.clone();
        add_stat(&mut b, "toughness", "companion_maximum_life_+%", inc);
        let r = eval_pack(&pack, b, &[MinionMaxLife]);
        // Level 95 ally life 15629, 10% base and 20% more life.
        approx(r.metrics[&MinionMaxLife], (1562. + 100.) * 1.2);
        approx(r.skill_use["minion_damage_taken_mult"], taken);
    }
    // Base 30% + 30% all elem res = 60% Squire elemental resist!
    approx(bare[&MinionElemResist], 30.0);
    approx(full[&MinionElemResist], 60.0);

    // Selecting `SquireCompanionPlayer` as main active skill must NOT leak its
    // `additional_all_attributes` (120 Str/Dex/Int for Squire gear reqs) into Player Life/Mana!
    let mut sq_main = imp.build;
    sq_main.skill_level = Some(level_20("SquireCompanionPlayer"));
    let after = eval_pack(&pack, sq_main, &[MaxLife, MaxMana]).metrics;
    approx(full[&MaxLife], after[&MaxLife]);
    approx(full[&MaxMana], after[&MaxMana]);
}

#[test]
fn wolf_pack_supports_route_damage_gain_splash_maim_cull_and_infernal_legion() {
    use pobr_core::{ConditionKey as C, ScenarioVar as V};
    let wolf = "WolfPackPlayer";
    let mut b = BuildSpec {
        active_buffs: vec![level_20(wolf)],
        ..Default::default()
    };
    for sup in [
        "SupportAddedFireDamagePlayer",
        "SupportMaimPlayer",
        "SupportMinionMeleeSplashPlayerTwo",
        "SupportCullingStrikePlayerTwo",
        "SupportInfernalLegionPlayerTwo",
    ] {
        link_buff(&mut b, wolf, sup);
    }
    b.scenario
        .conditions
        .extend([C::EnemyRare, C::EnemyRareOrUnique]);
    set_var(&mut b, V::SecondsSinceSupportedCull, 2.);
    let r = checked(pack_eval(b.clone(), &[MinionDps]));
    let row = &r.buff_stats[wolf];
    let max_life = row["minion_max_life"];
    assert!(max_life > 0.);
    // Base 100% phys + 25% gained as fire = 125%.
    approx(row["pack_damage_mult"], 125.);
    approx(row["minion_maim_on_hit_pct"], 100.);
    approx(row["minion_area_mult"], 120.);
    // floor(15 * sqrt(1.2)) / 10 = 1.6m; floor(20 * sqrt(1.2)) / 10 = 2.1m.
    approx(row["minion_splash_radius_m"], 1.6);
    approx(row["minion_cull_threshold_pct"], 10. * 1.2);
    // +20% fire resistance from Infernal Legion II -> 600%/min (10%/s) * (1 - 0.20) = 8%/s self fire degen.
    // Equivalent base Fire hit = 10% of max_life -> base Ignite DPS = 10% * 20%/s = 2%/s of max_life at 0% enemy Fire resist.
    approx(row["minion_elem_resist"], 20. / 3.);
    approx(row["minion_self_fire_degen"], max_life * 0.08);
    approx(row["infernal_legion_dps"], max_life * 0.02);
    approx(row["infernal_legion_radius_m"], 2.1);

    // 50% enemy Fire resistance halves Infernal Legion Ignite DPS; Searing Flame (+50% more Ignite effect)
    // and minion damaging ailment effect (+25% inc) scale Ignite DPS properly.
    let mut fire_res_50 = b.clone();
    fire_res_50.scenario.enemy_resists[1] = 50.;
    let r_res50 = checked(pack_eval(fire_res_50, &[MinionDps]));
    approx(
        r_res50.buff_stats[wolf]["infernal_legion_dps"],
        max_life * 0.01,
    );

    let mut scaled_legion = b.clone();
    link_buff(&mut scaled_legion, wolf, "SupportDeadlyIgnitesPlayer");
    add_stat(
        &mut scaled_legion,
        "passive",
        "minion_base_damaging_ailment_effect_+%",
        25.,
    );
    let r_scaled = checked(pack_eval(scaled_legion, &[MinionDps]));
    approx(
        r_scaled.buff_stats[wolf]["infernal_legion_dps"],
        max_life * 0.02 * 1.25 * 1.5,
    );
    approx(r_scaled.buff_stats[wolf]["pack_damage_mult"], 125. * 0.9);

    let mut empty = common::skill("ArcPlayer", 20);
    let effect = "minion_base_damaging_ailment_effect_+%";
    add_stat(&mut empty, "passive", effect, 25.);
    let r = checked(pack_eval(empty.clone(), &[MinionDps]));
    assert_eq!(r.coverage_gate.inactive[0].reason, "no_active_minion");
    empty.active_buffs.push(level_20(wolf));
    assert_rejected_stat(
        &pack_eval(empty, &[MinionDps]),
        "unexecuted_mod_key",
        effect,
    );

    // Without Infernal Legion, Searing Flame's Ignite effect on Wolf Pack fails closed.
    let mut no_legion = BuildSpec {
        active_buffs: vec![level_20(wolf)],
        ..Default::default()
    };
    link_buff(&mut no_legion, wolf, "SupportDeadlyIgnitesPlayer");
    assert_rejected_stat(
        &pack_eval(no_legion, &[MinionDps]),
        "unmodeled_buff_support",
        "support_stronger_ignites_ignite_effect_+%_final",
    );

    // Melee/attack damage & AoE modifiers scale the melee strike without contaminating Infernal Legion DPS or burn radius.
    let mut melee_boosted = b.clone();
    link_buff(&mut melee_boosted, wolf, "SupportMeleePhysicalDamagePlayer");
    let r_melee = checked(pack_eval(melee_boosted, &[MinionDps]));
    assert!(r_melee.buff_stats[wolf]["pack_damage_mult"] > row["pack_damage_mult"]);
    approx(
        r_melee.buff_stats[wolf]["infernal_legion_dps"],
        row["infernal_legion_dps"],
    );
    approx(
        r_melee.buff_stats[wolf]["infernal_legion_radius_m"],
        row["infernal_legion_radius_m"],
    );

    let mut active_legion = BuildSpec {
        minion: Some(MinionSpec {
            base_life: 2000.,
            skill_types: ["Attack", "Melee", "Strike", "Area"]
                .map(str::to_owned)
                .into(),
            ..explicit_minion(100., 1.)
        }),
        supports: vec![SupportSpec {
            id: "legion".into(),
            packet: skill_pkt(
                "legion",
                "legion",
                &[
                    ("support_minions_ignite_for_%_max_life", 10.),
                    ("infernal_legion_minion_burning_effect_radius", 20.),
                ],
            ),
        }],
        ..Default::default()
    };
    let base_active = checked(pack_eval(active_legion.clone(), &[MinionDps, MinionAvgHit]));
    approx(base_active.skill_use["infernal_legion_dps"], 2000. * 0.02);
    approx(base_active.skill_use["infernal_legion_radius_m"], 2.0);
    active_legion.supports.push(SupportSpec {
        id: "melee_only".into(),
        packet: skill_pkt(
            "melee_only",
            "melee_only",
            &[
                ("active_skill_melee_damage_+%_final", 80.),
                ("active_skill_melee_area_of_effect_+%_final", 100.),
                ("minion_melee_splash", 1.),
            ],
        ),
    });
    let boosted_active = checked(pack_eval(active_legion, &[MinionDps, MinionAvgHit]));
    approx(
        boosted_active.metrics[&MinionAvgHit],
        base_active.metrics[&MinionAvgHit] * 1.8,
    );
    // Splash radius reflects +100% melee AoE: floor(15 * sqrt(2.0)) / 10 = 2.1m, while Infernal Legion stays 2.0m & 40 DPS.
    approx(boosted_active.skill_use["minion_splash_radius_m"], 2.1);
    approx(
        boosted_active.skill_use["infernal_legion_dps"],
        2000. * 0.02,
    );
    approx(boosted_active.skill_use["infernal_legion_radius_m"], 2.0);

    // Non-Strike melee minion does NOT gain minion_splash_radius_m from global belt minion_melee_splash,
    // whereas non-minion main skill + WolfPackPlayer + global belt minion_melee_splash outputs 1.5m.
    let mut non_strike = BuildSpec {
        minion: Some(MinionSpec {
            base_life: 1000.,
            skill_types: ["Attack", "Melee", "Area"].map(str::to_owned).into(),
            ..explicit_minion(100., 1.)
        }),
        ..passive_build("belt", &[("minion_melee_splash", 1.)])
    };
    let r_non_strike = checked(pack_eval(non_strike.clone(), &[MinionDps]));
    assert!(
        !r_non_strike
            .skill_use
            .contains_key("minion_splash_radius_m")
    );
    non_strike
        .minion
        .as_mut()
        .unwrap()
        .skill_types
        .push("Strike".into());
    let r_strike = checked(pack_eval(non_strike, &[MinionDps]));
    approx(r_strike.skill_use["minion_splash_radius_m"], 1.5);

    let belt_pack = BuildSpec {
        skill_level: Some(level_20("CometPlayer")),
        active_buffs: vec![level_20(wolf)],
        ..passive_build("belt_splash", &[("minion_melee_splash", 1.)])
    };
    let r_belt_pack = checked(pack_eval(belt_pack, &[MainHandAvgHit]));
    approx(r_belt_pack.buff_stats[wolf]["minion_splash_radius_m"], 1.5);

    // Embitter converts fire gain to cold, which then takes -50% cold from Added Fire -> 100 + 25 * 0.5 = 112.5%.
    let mut cold = b.clone();
    link_buff(&mut cold, wolf, "SupportEmbitterPlayer");
    let r_cold = checked(pack_eval(cold, &[MinionDps]));
    approx(r_cold.buff_stats[wolf]["pack_damage_mult"], 112.5);

    // Ineligible non-minion buff rejects minion supports; Tecrod's Revenge is classified complex_mechanic.
    let mut bad = BuildSpec {
        active_buffs: vec![level_20("GhostDancePlayer")],
        ..Default::default()
    };
    link_buff(
        &mut bad,
        "GhostDancePlayer",
        "SupportMinionMeleeSplashPlayerTwo",
    );
    let r_bad = pack_eval(bad, &[MaxLife]);
    assert_rejected_stat(&r_bad, "unmodeled_buff_support", "minion_melee_splash");

    let mut tecrod = b;
    link_buff(&mut tecrod, wolf, "SupportTecrodsRevengePlayer");
    let r_tecrod = pack_eval(tecrod, &[MinionDps]);
    assert_rejected_stat(
        &r_tecrod,
        "complex_mechanic",
        "support_last_gasp_minion_soul_eater_while_undying",
    );
}

#[test]
fn track1c_minions_allies_and_presence_mechanics() {
    use pobr_core::MetricId::*;
    use pobr_core::{ConditionKey, SlotKind, WeaponSpec};
    const FORSAKEN_SON: &str = "Metadata/Monsters/Act2/ForsakenSon";
    let pack = load_pack();

    // 1. Local weapon Rally Aura: each hand contributes its own settled weapon damage.
    let mut rally = BuildSpec {
        weapons: vec![
            WeaponSpec {
                slot: SlotKind::WeaponMain,
                base_phys_min: 200.,
                base_phys_max: 200.,
                base_aps: 1.,
                ..Default::default()
            },
            WeaponSpec {
                slot: SlotKind::WeaponOff,
                base_phys_min: 100.,
                base_phys_max: 100.,
                base_aps: 1.,
                ..Default::default()
            },
        ],
        minion: Some(explicit_minion(100., 1.)),
        ..Default::default()
    };
    rally.packets.push(common::local_roll(
        "mh_rally",
        SlotKind::WeaponMain,
        "local_aura_grant_%_base_attack_damage_to_nearby_allies",
        12.,
    ));
    rally.packets.push(common::local_roll(
        "oh_rally",
        SlotKind::WeaponOff,
        "local_aura_grant_%_base_attack_damage_to_nearby_allies",
        10.,
    ));
    let near = checked(eval_pack(
        &pack,
        common::with_condition(&rally, ConditionKey::HasAllyInPresence, true),
        &[MinionAvgHit],
    ));
    // 100 base + 12% of 200 (24) + 10% of 100 (10) = 134.
    approx(near.metrics[&MinionAvgHit], 134.);
    // Ineligible: local weapon rally aura on a non-weapon fails closed.
    let bad_rally = passive_build(
        "bad_rally",
        &[(
            "local_aura_grant_%_base_attack_damage_to_nearby_allies",
            12.,
        )],
    );
    assert_rejected_stat(
        &eval_pack(&pack, bad_rally, &[MaxLife]),
        "unexecuted_mod_key",
        "local_aura_grant_%_base_attack_damage_to_nearby_allies",
    );

    // 2. Companion presence resist, minion life recovery rate, and ally armour/evasion sharing.
    let mut comp = BuildSpec {
        minion: Some(MinionSpec {
            base_life: 1000.,
            base_armour: 50.,
            base_evasion: 40.,
            base_elem_resist: 30.,
            skill_types: vec!["Companion".into(), "Attack".into()],
            ..Default::default()
        }),
        ..Default::default()
    };
    common::equip_armour(
        &mut comp,
        SlotKind::Armour,
        "Metadata/Items/Armours/BodyArmours/FourBodyStrDex1",
        [400., 200., 0., 0.],
    );
    comp.skip_base_implicits = true;
    add_passives(
        &mut comp,
        "comp_stats",
        &[
            ("companions_in_presence_base_resist_all_elements_%", -20.),
            ("minion_life_regeneration_rate_per_minute_%", 600.),
            ("minion_life_recovery_rate_+%", -10.),
            (
                "allies_in_your_presence_gain_armour_and_evasion_rating_equal_to_%_of_respective_stats_from_your_armour_items",
                25.,
            ),
        ],
    );
    let far_r = checked(eval_pack(
        &pack,
        comp.clone(),
        &[MinionElemResist, MinionLifeRegen],
    ));
    approx(far_r.metrics[&MinionElemResist], 30.);
    // 10% of 1000 = 100 * 0.90 = 90.
    approx(far_r.metrics[&MinionLifeRegen], 90.);
    approx(far_r.skill_use["minion_armour"], 50.);
    approx(far_r.skill_use["minion_evasion"], 40.);
    let near_r = checked(eval_pack(
        &pack,
        common::with_condition(&comp, ConditionKey::CompanionInPresence, true),
        &[MinionElemResist, MinionLifeRegen],
    ));
    approx(near_r.metrics[&MinionElemResist], 10.);
    // 50 + 25% of 400 = 150; 40 + 25% of 200 = 90.
    approx(near_r.skill_use["minion_armour"], 150.);
    approx(near_r.skill_use["minion_evasion"], 90.);

    // 3. Last Gasp, Meat Shield damage taken, and life recovery on minion revive.
    let mut spectre = monster_with_skill(FORSAKEN_SON, 20, 1, "SummonSpectrePlayer");
    spectre.base_life = 1000.;
    link_main_support(&mut spectre, "SupportLastGaspPlayer");
    link_main_support(&mut spectre, "SupportMeatShieldPlayerTwo");
    add_stat(
        &mut spectre,
        "revive",
        "you_gain_%_life_when_one_of_your_minions_is_revived",
        2.,
    );
    let sr = checked(eval_pack(&pack, spectre, &[MaxLife, MinionDps]));
    approx(sr.skill_use["minion_death_delay_seconds"], 4.);
    approx(sr.skill_use["minion_first_revive"], 12.);
    approx(sr.skill_use["minion_damage_taken_mult"], 60.);
    approx(sr.skill_use["life_on_minion_revive"], 20.);
    // Ineligible: revive life recovery without a reviving minion fails closed.
    let no_revive = passive_build(
        "no_rev",
        &[("you_gain_%_life_when_one_of_your_minions_is_revived", 2.)],
    );
    assert_rejected_stat(
        &eval_pack(&pack, no_revive, &[MaxLife]),
        "unexecuted_mod_key",
        "you_gain_%_life_when_one_of_your_minions_is_revived",
    );

    // 4. Wardbound Minions: base_minion_duration_+% and Feeding Frenzy II damage taken.
    let mut wardbound = BuildSpec {
        skill_level: Some(level_20("WardboundMinionsPlayer")),
        base_ward: 100.,
        minion: Some(explicit_minion(100., 1.)),
        ..Default::default()
    };
    link_main_support(&mut wardbound, "SupportFeedingFrenzyPlayerTwo");
    add_stat(&mut wardbound, "dur", "base_minion_duration_+%", 20.);
    let wr = checked(eval_pack(&pack, wardbound, &[MinionDps]));
    // 15s base * 1.20 = 18s; Feeding Frenzy II = +30% more damage taken -> 130%.
    approx(wr.skill_use["minion_duration_seconds"], 18.);
    approx(wr.skill_use["minion_damage_taken_mult"], 130.);

    // 5. Trusted Kinship (`keystone_2_companions`): 30% more companion efficiency, 20% less non-companion.
    let mut kinship = BuildSpec {
        skill_level: Some(level_20("WolfPackPlayer")),
        active_buffs: vec![level_20("HeraldOfAshPlayer")],
        ..Default::default()
    };
    let base_k = checked(eval_pack(&pack, kinship.clone(), &[ReservationEfficiency]));
    approx(base_k.metrics[&ReservationEfficiency], 100.);
    add_stat(&mut kinship, "kin", "keystone_2_companions", 1.);
    let with_k = checked(eval_pack(&pack, kinship.clone(), &[ReservationEfficiency]));
    approx(with_k.metrics[&ReservationEfficiency], 130.);
    kinship.skill_level = Some(level_20("HeraldOfAshPlayer"));
    let non_comp = checked(eval_pack(&pack, kinship, &[ReservationEfficiency]));
    approx(non_comp.metrics[&ReservationEfficiency], 80.);

    // 6. Deferred multi-actor / timeline stats classify honestly as complex_mechanic.
    for stat in [
        "keystone_emergency_aid",
        "totems_cannot_die_if_summoned_recently",
        "allies_in_your_presence_share_charges_with_you",
    ] {
        let b = passive_build("deferred", &[(stat, 1.)]);
        assert_rejected_stat(&eval_pack(&pack, b, &[MaxLife]), "complex_mechanic", stat);
    }

    // 7. Cross-actor isolation: SparkPlayer + secondary Squire must NOT inherit Spark's duration,
    //    must reject base_minion_duration_+% and main-skill Feeding Frenzy II, and UnearthPlayer
    //    with Prolonged Duration II + skill-source base_minion_duration_+% must apply each once.
    let mut spark_squire = BuildSpec {
        skill_level: Some(level_20("SparkPlayer")),
        has_squire: true,
        packets: vec![skill_pkt(
            "sup:ff2_direct",
            "SparkPlayer",
            &[("feeding_frenzy_minion_damage_taken_+%_final", 30.)],
        )],
        ..Default::default()
    };
    link_main_support(&mut spark_squire, "SupportFeedingFrenzyPlayerTwo");
    add_stat(&mut spark_squire, "m_dur", "base_minion_duration_+%", 20.);
    let ss_r = eval_pack(&pack, spark_squire, &[CombinedDps, MinionDps]);
    assert!(!ss_r.skill_use.contains_key("minion_duration_seconds"));
    approx(ss_r.skill_use["minion_damage_taken_mult"], 20.); // Only the Squire’s native mitigation.
    assert_rejected_stat(&ss_r, "unexecuted_mod_key", "base_minion_duration_+%");
    assert_rejected_stat(
        &ss_r,
        "unexecuted_mod_key",
        "feeding_frenzy_minion_damage_taken_+%_final",
    );
    assert_reason(&ss_r, "inapplicable_support");

    let mut unearth = BuildSpec {
        skill_level: Some(level_20("UnearthPlayer")),
        minion: Some(explicit_minion(100., 1.)),
        packets: vec![skill_pkt(
            "sup:mdur",
            "UnearthPlayer",
            &[("base_minion_duration_+%", 20.)],
        )],
        ..Default::default()
    };
    link_main_support(&mut unearth, "ProlongedDurationSupportPlayerTwo");
    let unearth_r = eval_pack(&pack, unearth, &[CombinedDps, MinionDps]);
    assert_no_unsupported_stat(&unearth_r, "base_minion_duration_+%");
    assert_no_unsupported_stat(
        &unearth_r,
        "support_more_duration_skill_effect_duration_+%_final",
    );
    // 15s base * (1 + 20% inc) * (1 + 35% more) = 24.3s (each applied exactly once).
    approx(unearth_r.skill_use["minion_duration_seconds"], 24.3);

    // 8. Global Audit #1 regressions:
    // (a) WolfPackPlayer in active_buffs with Loyalty + Last Gasp + Minion Mastery (+1 level -> higher life)
    //     keeps identical PhysMaxHit, Ehp, companion_hit_taken, pack_first_revive, minion_max_life, and complete
    //     when inspected as skill_level = WolfPackPlayer with active_minion (both with and without linked_supports).
    const WOLF_COMPANION: &str = "Metadata/Monsters/Wolves/WolfCompanionPlayerSummoned";
    let mut wolf_base = BuildSpec {
        base_life: 1000.,
        skill_level: Some(level_20("CometPlayer")),
        active_buffs: vec![level_20("WolfPackPlayer")],
        ..Default::default()
    };
    wolf_base.scenario.enemy_accuracy = Some(1000.);
    wolf_base.scenario.enemy_hit_damage = Some([500., 0., 0., 0., 0.]);
    for sup in [
        "SupportLoyaltyPlayer",
        "SupportLastGaspPlayer",
        "SupportMinionMasteryPlayer",
    ] {
        link_buff(&mut wolf_base, "WolfPackPlayer", sup);
    }
    let comet_r = checked(eval_pack(&pack, wolf_base.clone(), &[PhysMaxHit, Ehp]));
    let mut wolf_main_from_buff = wolf_base.clone();
    wolf_main_from_buff.skill_level = Some(level_20("WolfPackPlayer"));
    wolf_main_from_buff.active_minion = Some((WOLF_COMPANION.into(), 20, 1));
    let mut wolf_main_linked = wolf_main_from_buff.clone();
    for sup in [
        "SupportLoyaltyPlayer",
        "SupportLastGaspPlayer",
        "SupportMinionMasteryPlayer",
    ] {
        link_main_support(&mut wolf_main_linked, sup);
    }
    for candidate in [wolf_main_from_buff, wolf_main_linked] {
        let r = checked(eval_pack(
            &pack,
            candidate,
            &[PhysMaxHit, Ehp, MinionMaxLife],
        ));
        approx(r.metrics[&PhysMaxHit], comet_r.metrics[&PhysMaxHit]);
        approx(r.metrics[&Ehp], comet_r.metrics[&Ehp]);
        for key in [
            "companion_hit_taken",
            "pack_first_revive",
            "minion_max_life",
        ] {
            approx(
                r.buff_stats["WolfPackPlayer"][key],
                comet_r.buff_stats["WolfPackPlayer"][key],
            );
        }
        approx(
            r.metrics[&MinionMaxLife],
            comet_r.buff_stats["WolfPackPlayer"]["minion_max_life"],
        );
    }

    // (b) SparkPlayer + secondary Squire rejects main-skill minion_melee_splash & minion on-hit/on-kill/ailment
    //     chances, no-minion build rejects minion armour/evasion, and WolfPackPlayer reports minion_armour
    //     (including local_%_of_item_armour_granted_to_allies_in_presence) & minion_evasion.
    let spark_squire_mods = BuildSpec {
        skill_level: Some(level_20("SparkPlayer")),
        has_squire: true,
        packets: vec![skill_pkt(
            "sup:spark_minion_leak",
            "SparkPlayer",
            &[
                ("minion_melee_splash", 1.),
                ("minions_have_%_chance_to_inflict_wither_on_hit", 25.),
                ("companion_onslaught_on_kill_%", 20.),
                ("companion_chance_to_poison_on_hit_%", 15.),
            ],
        )],
        ..Default::default()
    };
    let ssm_r = eval_pack(&pack, spark_squire_mods, &[CombinedDps, MinionDps]);
    for stat in [
        "minion_melee_splash",
        "minions_have_%_chance_to_inflict_wither_on_hit",
        "companion_onslaught_on_kill_%",
        "companion_chance_to_poison_on_hit_%",
    ] {
        assert_rejected_stat(&ssm_r, "unexecuted_mod_key", stat);
    }

    let no_minion_def = BuildSpec {
        packets: vec![common::item_pkt(
            "import_squire_def",
            SlotKind::Armour,
            &[
                ("physical_damage_reduction_rating_+%", 30., false),
                ("evasion_rating_+%", 25., false),
            ],
        )],
        ..Default::default()
    };
    let nmd_r = eval_pack(&pack, no_minion_def, &[MaxLife]);
    assert_rejected_stat(
        &nmd_r,
        "unexecuted_mod_key",
        "physical_damage_reduction_rating_+%",
    );
    assert_rejected_stat(&nmd_r, "unexecuted_mod_key", "evasion_rating_+%");

    let chest_id = "Metadata/Items/Armours/BodyArmours/FourBodyStrDex1";
    let mut wolf_def = BuildSpec {
        active_buffs: vec![level_20("WolfPackPlayer")],
        skip_base_implicits: true,
        ..Default::default()
    };
    common::equip_armour(
        &mut wolf_def,
        SlotKind::Armour,
        chest_id,
        [400., 200., 0., 0.],
    );
    wolf_def.packets.push(common::entity_item_pkt(
        "chest_share",
        SlotKind::Armour,
        chest_id,
        true,
        &[(
            "local_%_of_item_armour_granted_to_allies_in_presence",
            50.,
            true,
        )],
    ));
    let wolf_far = checked(eval_pack(&pack, wolf_def.clone(), &[Armour]));
    let base_armour = wolf_far.buff_stats["WolfPackPlayer"]["minion_armour"];
    let base_evasion = wolf_far.buff_stats["WolfPackPlayer"]["minion_evasion"];
    assert!(base_armour > 0. && base_evasion > 0.);
    let wolf_near = checked(eval_pack(
        &pack,
        common::with_condition(&wolf_def, ConditionKey::CompanionInPresence, true),
        &[Armour],
    ));
    // 50% of 400 chest armour = +200 ally_armour granted in presence.
    approx(
        wolf_near.buff_stats["WolfPackPlayer"]["minion_armour"],
        base_armour + 200.,
    );
    approx(
        wolf_near.buff_stats["WolfPackPlayer"]["minion_evasion"],
        base_evasion,
    );

    // (c) WolfPackPlayer linked with SupportPoisonPlayer + passive companion_onslaught_on_kill_%:
    //     both CometPlayer main skill and WolfPackPlayer + active_minion return complete == true
    //     with identical buff_stats["WolfPackPlayer"] proc chances.
    let mut wolf_procs = BuildSpec {
        skill_level: Some(level_20("CometPlayer")),
        active_buffs: vec![level_20("WolfPackPlayer")],
        ..Default::default()
    };
    link_buff(&mut wolf_procs, "WolfPackPlayer", "SupportPoisonPlayer");
    add_stat(
        &mut wolf_procs,
        "onslaught",
        "companion_onslaught_on_kill_%",
        25.,
    );
    let comet_procs = checked(eval_pack(&pack, wolf_procs.clone(), &[CombinedDps]));
    approx(
        comet_procs.buff_stats["WolfPackPlayer"]["minion_poison_on_hit_pct"],
        40.,
    );
    approx(
        comet_procs.buff_stats["WolfPackPlayer"]["companion_onslaught_on_kill_pct"],
        25.,
    );

    let mut wolf_main_procs = wolf_procs;
    wolf_main_procs.skill_level = Some(level_20("WolfPackPlayer"));
    wolf_main_procs.active_minion = Some((WOLF_COMPANION.into(), 20, 1));
    let mut wolf_main_procs_linked = wolf_main_procs.clone();
    link_main_support(&mut wolf_main_procs_linked, "SupportPoisonPlayer");
    for candidate in [wolf_main_procs, wolf_main_procs_linked] {
        let r = checked(eval_pack(&pack, candidate, &[MinionDps]));
        for key in [
            "minion_poison_on_hit_pct",
            "companion_onslaught_on_kill_pct",
        ] {
            approx(
                r.buff_stats["WolfPackPlayer"][key],
                comet_procs.buff_stats["WolfPackPlayer"][key],
            );
            approx(
                r.skill_use[key],
                comet_procs.buff_stats["WolfPackPlayer"][key],
            );
        }
    }

    // (d) Build with no minion/pack carrying a PKT_MINION Squire packet with TargetSel::Player
    //     damage_taken_+% and maim_on_hit_% must reject both with unexecuted_mod_key.
    let no_minion_squire = BuildSpec {
        packets: vec![common::item_pkt(
            "import_squire_mods",
            SlotKind::Armour,
            &[
                ("damage_taken_+%", 15., false),
                ("maim_on_hit_%", 25., false),
            ],
        )],
        packet_targets: [("import_squire_mods".into(), 2)].into(),
        ..Default::default()
    };
    let nms_r = eval_pack(&pack, no_minion_squire, &[MaxLife]);
    assert!(!nms_r.complete);
    assert_rejected_stat(&nms_r, "unexecuted_mod_key", "damage_taken_+%");
    assert_rejected_stat(&nms_r, "unexecuted_mod_key", "maim_on_hit_%");

    // (e) GA2 #3: WolfPackPlayer settles ally presence chaos explosion and PuppetMaster minion
    //     movement speed in `buff_stats["WolfPackPlayer"]`, while a no-damage minion rejects
    //     minion/Squire `ExplodeOnKill` fail-closed.
    let mut wolf_boom = BuildSpec {
        skill_level: Some(level_20("CometPlayer")),
        active_buffs: vec![level_20("WolfPackPlayer")],
        ..Default::default()
    };
    wolf_boom.packets.push(passive_pkt(
        "wolf_boom_pm",
        &[
            (
                "allies_in_presence_have_explode_cursed_enemies_for_25%_life_as_chaos_on_kill_chance_%",
                33.,
            ),
            (
                "surpassing_chance_%_to_gain_1_puppeteer_stack_on_using_command_skill",
                100.,
            ),
            ("max_puppet_master_stacks_+", 2.),
            ("puppet_master_effect_+%", 50.),
        ],
    ));
    wolf_boom
        .scenario
        .conditions
        .extend([ConditionKey::HasAllyInPresence, ConditionKey::EnemyCursed]);
    wolf_boom
        .scenario
        .vars
        .insert(pobr_core::ScenarioVar::PuppetMasterStacks, 7.);
    let r_wolf_boom = checked(eval_pack(&pack, wolf_boom, &[CombinedDps]));
    let ws = &r_wolf_boom.buff_stats["WolfPackPlayer"];
    approx(ws["minion_explode_on_kill_pct"], 33.);
    approx(ws["minion_explode_enemy_life_pct"], 8.25);
    // 7 stacks * 2% * 1.5 PuppetMaster effect = +21% movement speed -> 121%.
    approx(ws["minion_movement_speed_mult"], 121.);

    let squire_no_dmg = BuildSpec {
        minion: Some(MinionSpec {
            deals_no_damage: true,
            ..Default::default()
        }),
        packets: vec![common::item_pkt(
            "squire_explode",
            SlotKind::WeaponMain,
            &[(
                "explode_enemies_for_10%_life_as_physical_on_kill_chance_%",
                20.,
                false,
            )],
        )],
        packet_targets: [("squire_explode".into(), 2)].into(),
        ..Default::default()
    };
    let r_no_dmg = eval_pack(&pack, squire_no_dmg, &[MaxLife]);
    assert!(!r_no_dmg.complete);
    assert_rejected_stat(
        &r_no_dmg,
        "unexecuted_mod_key",
        "explode_enemies_for_10%_life_as_physical_on_kill_chance_%",
    );

    // (f) Background WolfPackPlayer settles minion chaos resistance and life regen/recovery rate
    //     identically to main-skill WolfPackPlayer + active_minion (`246.51` and `25.`).
    let mut wolf_sustain = BuildSpec {
        skill_level: Some(level_20("CometPlayer")),
        active_buffs: vec![level_20("WolfPackPlayer")],
        packets: vec![passive_pkt(
            "wolf_sustain_mods",
            &[
                ("minion_life_regeneration_rate_per_minute_%", 600.),
                ("minion_life_recovery_rate_+%", -10.),
                ("minion_chaos_resistance_%", 25.),
            ],
        )],
        ..Default::default()
    };
    let r_bg_wolf = checked(eval_pack(&pack, wolf_sustain.clone(), &[CombinedDps]));
    approx(
        r_bg_wolf.buff_stats["WolfPackPlayer"]["minion_life_regen"],
        246.51,
    );
    approx(
        r_bg_wolf.buff_stats["WolfPackPlayer"]["minion_chaos_resist"],
        25.,
    );

    wolf_sustain.skill_level = Some(level_20("WolfPackPlayer"));
    wolf_sustain.active_minion = Some((WOLF_COMPANION.into(), 20, 1));
    let r_main_wolf = checked(eval_pack(
        &pack,
        wolf_sustain.clone(),
        &[MinionLifeRegen, MinionChaosResist],
    ));
    approx(r_main_wolf.metrics[&MinionLifeRegen], 246.51);
    approx(r_main_wolf.metrics[&MinionChaosResist], 25.);
    approx(
        r_main_wolf.buff_stats["WolfPackPlayer"]["minion_life_regen"],
        r_main_wolf.metrics[&MinionLifeRegen],
    );
    approx(
        r_main_wolf.buff_stats["WolfPackPlayer"]["minion_chaos_resist"],
        r_main_wolf.metrics[&MinionChaosResist],
    );

    let mut custom_pack = (*pack).clone();
    let sup = custom_pack
        .skill_sets
        .iter_mut()
        .find(|s| s.effect_id == "SupportElementalArmyPlayer")
        .expect("SupportElementalArmyPlayer in game-pack");
    sup.constant_stats = vec![
        ("minion_chaos_resistance_%".into(), 5.),
        ("minion_life_regeneration_rate_per_minute_%".into(), 300.),
        ("minion_life_recovery_rate_+%".into(), 20.),
    ];
    let custom_pack = std::sync::Arc::new(custom_pack);
    let mut wolf_neg_chaos = BuildSpec {
        skill_level: Some(level_20("CometPlayer")),
        active_buffs: vec![level_20("WolfPackPlayer")],
        packets: vec![passive_pkt(
            "neg_chaos_pres",
            &[(
                "companions_in_presence_base_chaos_damage_resistance_%",
                -20.,
            )],
        )],
        ..Default::default()
    };
    link_buff(
        &mut wolf_neg_chaos,
        "WolfPackPlayer",
        "SupportElementalArmyPlayer",
    );
    wolf_neg_chaos
        .scenario
        .conditions
        .insert(ConditionKey::CompanionInPresence);
    let r_neg = checked(eval_pack(&custom_pack, wolf_neg_chaos, &[CombinedDps]));
    approx(
        r_neg.buff_stats["WolfPackPlayer"]["minion_chaos_resist"],
        -15.,
    );
    // 2739 * 5% * 1.20 = 164.34.
    approx(
        r_neg.buff_stats["WolfPackPlayer"]["minion_life_regen"],
        2739. * 0.05 * 1.2,
    );
}

#[test]
fn offerings_scale_duration_life_effect_area_and_two_different_offerings() {
    let pack = load_pack();
    let ml20 = pack
        .monster_level(
            pack.minion_level_scaling
                .iter()
                .find_map(|&(g, m)| (g == 20).then_some(m))
                .unwrap(),
        )
        .unwrap();
    let spike_life = |pct: f64| f64::from(ml20.ally_life) * pct / 100.;
    let spell_base = Some(common::spell(&[pobr_core::DamageType::Fire], 100.));
    let minion = Some(explicit_minion(100., 1.));

    // Off-build offering modifiers stay incomplete when no Offering buff is active.
    for stat in [
        "offering_duration_+%",
        "offering_life_+%",
        "offering_spells_effect_+%",
        "offering_area_of_effect_+%",
        "minion_damage_+%_while_you_have_at_least_two_different_active_offerings",
    ] {
        let mut b = BuildSpec {
            spell_base: spell_base.clone(),
            minion: minion.clone(),
            ..Default::default()
        };
        add_stat(&mut b, "off_build", stat, 20.);
        assert_rejected_stat(
            &eval_pack(&pack, b, &[MainHandAvgHit, MinionAvgHit]),
            "unexecuted_mod_key",
            stat,
        );
    }

    let mut off = common::skill("ArcPlayer", 20);
    add_passives(
        &mut off,
        "passives",
        &[
            ("offering_duration_+%", 20.),
            ("offering_spells_effect_+%", 10.),
        ],
    );
    let off = checked(eval_pack(&pack, off, &[SkillDuration]));
    assert_eq!(off.coverage_gate.inactive.len(), 2);
    approx(off.metrics[&SkillDuration], 100.);

    // Soul Offering alone: scales spell damage, spike life, duration, and effect,
    // grants 0% from two-different-offerings, and rejects offering_area_of_effect_+%.
    let mut soul = BuildSpec {
        spell_base: spell_base.clone(),
        minion: minion.clone(),
        active_buffs: vec![level_20("SoulOfferingPlayer")],
        packets: vec![passive_pkt(
            "offerings",
            &[
                ("offering_duration_+%", 25.),
                ("offering_life_+%", 30.),
                ("offering_spells_effect_+%", 20.),
                (
                    "minion_damage_+%_while_you_have_at_least_two_different_active_offerings",
                    50.,
                ),
            ],
        )],
        ..Default::default()
    };
    let r_soul = checked(eval_pack(
        &pack,
        soul.clone(),
        &[MainHandAvgHit, MinionAvgHit],
    ));
    // Level 20 Soul Offering = +77% spell damage; * 1.20 truncated = +92%.
    approx(r_soul.metrics[&MainHandAvgHit], 192.);
    approx(r_soul.metrics[&MinionAvgHit], 100.);
    let soul_row = &r_soul.buff_stats["SoulOfferingPlayer"];
    approx(soul_row["duration_seconds"], 7.5);
    approx(soul_row["offering_max_life"], spike_life(18.) * 1.3);
    approx(soul_row["offering_effect_mult"], 120.);

    // A selected skill's unconsumed grant must not silently disappear into another Offering.
    let mut isolated = soul.clone();
    isolated.packets.push(skill_pkt(
        "unrelated",
        "ArcPlayer",
        &[("offering_spells_effect_+%", 20.)],
    ));
    isolated.packet_targets.insert("unrelated".into(), 5);
    let rejected = eval_pack(&pack, isolated, &[MainHandAvgHit]);
    assert_rejected_stat(&rejected, "unexecuted_mod_key", "offering_spells_effect_+%");
    approx(rejected.metrics[&MainHandAvgHit], 192.);

    let mut soul_area = soul.clone();
    add_stat(&mut soul_area, "area", "offering_area_of_effect_+%", 44.);
    assert_rejected_stat(
        &eval_pack(&pack, soul_area, &[MainHandAvgHit]),
        "unexecuted_mod_key",
        "offering_area_of_effect_+%",
    );

    // Pain Offering + Bone Offering + Area modifier: two different active offerings activate +50% minion damage.
    soul.active_buffs = vec![
        level_20("PainOfferingPlayer"),
        level_20("BoneOfferingPlayer"),
    ];
    add_stat(&mut soul, "area", "offering_area_of_effect_+%", 44.);
    let r_two = checked(eval_pack(&pack, soul, &[MinionAvgHit, MinionAps]));
    // Pain Offering lv20: trunc(58 * 1.2) = 69% minion dmg, trunc(29 * 1.2) = 34% speed;
    // plus +50% from two different active offerings -> 100 * (1 + 0.69 + 0.50) = 219.
    approx(r_two.metrics[&MinionAvgHit], 219.);
    approx(r_two.metrics[&MinionAps], 1.34);
    // Bone Offering lv20: trunc(-25 * 1.2) = -30% more minion damage taken -> 70%.
    approx(r_two.skill_use["minion_damage_taken_mult"], 70.);
    let pain_row = &r_two.buff_stats["PainOfferingPlayer"];
    approx(pain_row["duration_seconds"], 7.5);
    approx(pain_row["radius_m"], 7.2);
    approx(pain_row["offering_max_life"], spike_life(18.) * 1.3);
    let bone_row = &r_two.buff_stats["BoneOfferingPlayer"];
    approx(bone_row["duration_seconds"], 10.0);
    approx(bone_row["offering_linger_seconds"], 3.75);
    approx(bone_row["offering_hit_threshold_pct"], 5.0);
    approx(bone_row["offering_damage_taken_more_pct"], -30.0);
    approx(bone_row["offering_linger_damage_taken_pct"], -30.);
    approx(bone_row["radius_m"], 2.8);
    approx(bone_row["offering_max_life"], spike_life(35.) * 1.3);

    // Bone Offering without another minion still settles its own spike and buff parameters.
    let bone_solo = BuildSpec {
        spell_base,
        active_buffs: vec![level_20("BoneOfferingPlayer")],
        ..Default::default()
    };
    let r_solo = checked(eval_pack(&pack, bone_solo, &[MainHandAvgHit]));
    approx(
        r_solo.buff_stats["BoneOfferingPlayer"]["offering_damage_taken_more_pct"],
        -25.0,
    );
}

#[test]
fn wolf_pack_instability_heft_boundary_and_squire_tankiness_redirect_guard() {
    let pack = load_pack();
    let wolf = "WolfPackPlayer";
    let mut b = BuildSpec {
        active_buffs: vec![level_20(wolf)],
        ..Default::default()
    };
    link_buff(&mut b, wolf, "SupportMinionInstabilityPlayer");
    let r_base = checked(eval_pack(&pack, b.clone(), &[MaxLife]));
    let row = &r_base.buff_stats[wolf];
    let life = row["minion_max_life"];
    approx(row["minion_instability_life_pct"], 15.);
    approx(row["minion_instability_hit"], life * 0.15);

    // Feeding Frenzy II (+35% more minion damage) scales the Fire explosion hit; 50% enemy Fire resist halves it.
    let mut scaled = b.clone();
    link_buff(&mut scaled, wolf, "SupportFeedingFrenzyPlayerTwo");
    scaled.scenario.enemy_resists = [0., 50., 0., 0., 0.];
    let r_scaled = checked(eval_pack(&pack, scaled, &[MaxLife]));
    approx(
        r_scaled.buff_stats[wolf]["minion_instability_hit"],
        life * 0.15 * 1.35 * 0.5,
    );

    // Brutality II grants +30% extra Phys and -50% less Elemental: 0.50 Fire + 0.30 Phys = 0.80x.
    let mut brutal = b.clone();
    link_buff(&mut brutal, wolf, "SupportBrutalityPlayerTwo");
    let r_brutal = checked(eval_pack(&pack, brutal, &[MaxLife]));
    approx(
        r_brutal.buff_stats[wolf]["minion_instability_hit"],
        life * 0.15 * 0.8,
    );

    // Active damageable minion executes Minion Instability; undamageable minion fails closed.
    let mut active = BuildSpec {
        minion: Some(MinionSpec {
            base_life: 2000.,
            ..explicit_minion(100., 1.)
        }),
        ..Default::default()
    };
    add_stat(
        &mut active,
        "instability",
        "explode_on_low_life_%_maximum_life_to_deal",
        15.,
    );
    let r_active = checked(eval_pack(&pack, active.clone(), &[MinionMaxLife]));
    approx(r_active.skill_use["minion_instability_life_pct"], 15.);
    approx(r_active.skill_use["minion_instability_hit"], 300.);

    active
        .active_skill_types
        .push("MinionsAreUndamagable".into());
    assert_rejected_stat(
        &eval_pack(&pack, active, &[MinionMaxLife]),
        "unexecuted_mod_key",
        "explode_on_low_life_%_maximum_life_to_deal",
    );

    // WolfPack + Heft stays unmodeled until MonsterTypes.DamageSpread is exported in the locked pack.
    let mut heft = BuildSpec {
        active_buffs: vec![level_20(wolf)],
        ..Default::default()
    };
    link_buff(&mut heft, wolf, "SupportHeftPlayer");
    assert_rejected_stat(
        &eval_pack(&pack, heft, &[MaxLife]),
        "unmodeled_buff_support",
        "support_heft_maximum_physical_damage_+%_final",
    );

    // Squire diverts combined_life_+% to monster_difficulty_tankiness_+%, so companion redirect stays incomplete.
    let mut squire = BuildSpec {
        has_squire: true,
        level: 80,
        ..Default::default()
    };
    squire.scenario.enemy_hit_damage = Some([1000., 0., 0., 0., 0.]);
    add_stat(
        &mut squire,
        "captivating",
        "companion_takes_%_damage_before_you",
        5.,
    );
    let r_sq = eval_pack(&pack, squire, &[PhysMaxHit, MinionMaxLife]);
    assert_rejected_stat(
        &r_sq,
        "unmodeled_companion_redirect",
        "companion_takes_%_damage_before_you",
    );
    assert!(!r_sq.skill_use.contains_key("companion_hit_taken"));
}

#[test]
fn water_djinn_mana_wave_sacrifice_and_grim_feast() {
    let pack = load_pack();
    // 1. Water Djinn Mana Wave: reports native wave parameters without inflating passive ManaRegen.
    let mut djinn = monster_with_skill("WaterDjinn", 20, 2, "SummonWaterDjinnPlayer");
    let r_djinn = checked(eval_pack(&pack, djinn.clone(), &[MinionAvgHit, ManaRegen]));
    approx(r_djinn.skill_use["mana_wave_mana_regen_rate_pct"], 67.);
    approx(r_djinn.skill_use["mana_wave_radius_m"], 2.5);
    approx(r_djinn.skill_use["mana_wave_duration_seconds"], 4.0);

    let mut djinn_scaled = djinn.clone();
    add_passives(
        &mut djinn_scaled,
        "wave_scale",
        &[
            ("minion_skill_area_of_effect_+%", 44.),
            ("base_minion_duration_+%", 25.),
        ],
    );
    let r_djinn_scaled = checked(eval_pack(&pack, djinn_scaled, &[MinionAvgHit, ManaRegen]));
    approx(r_djinn_scaled.skill_use["mana_wave_radius_m"], 3.0);
    approx(r_djinn_scaled.skill_use["mana_wave_duration_seconds"], 5.0);
    approx(
        r_djinn_scaled.metrics[&ManaRegen],
        r_djinn.metrics[&ManaRegen],
    );

    let mut standalone = monster("WaterDjinn", 20, 2);
    add_stat(
        &mut standalone,
        "wave_duration",
        "base_minion_duration_+%",
        25.,
    );
    let wave = checked(eval_pack(&pack, standalone, &[MinionAvgHit]));
    assert!(!wave.skill_use.contains_key("mana_wave_mana_regen_rate_pct"));
    approx(wave.skill_use["mana_wave_duration_seconds"], 5.);

    // Non-WaterDjinn build rejects water_djinn_mana_wave_mana_regeneration_rate_+%.
    djinn.active_minion = None;
    assert_rejected_stat(
        &eval_pack(&pack, djinn, &[ManaRegen]),
        "unexecuted_mod_key",
        "water_djinn_mana_wave_mana_regeneration_rate_+%",
    );

    // 2. SacrificePlayer slows minion revival when a reviving minion exists, and fails closed without one.
    let mut sac = BuildSpec {
        active_buffs: vec![level_20("WolfPackPlayer"), level_20("SacrificePlayer")],
        ..Default::default()
    };
    let r_sac = checked(eval_pack(&pack, sac.clone(), &[MaxLife]));
    approx(
        r_sac.buff_stats["WolfPackPlayer"]["pack_first_revive"],
        8. / 0.6,
    );
    sac.active_buffs = vec![level_20("SacrificePlayer")];
    assert_rejected_stat(
        &eval_pack(&pack, sac, &[MaxLife]),
        "unexecuted_mod_key",
        "harvester_minion_resummon_speed_+%_final",
    );

    // 3. GrimFeastPlayer settles drop rate, stored life %, cap, remnant lifetime, and delayed payout.
    let mut grim = BuildSpec {
        active_buffs: vec![level_20("GrimFeastPlayer")],
        active_buff_qualities: vec![("GrimFeastPlayer".into(), 20)],
        ..Default::default()
    };
    link_buff(&mut grim, "GrimFeastPlayer", "SupportInterludePlayerTwo");
    let r_wait = checked(eval_pack(&pack, grim.clone(), &[MaxLife]));
    let wrow = &r_wait.buff_stats["GrimFeastPlayer"];
    approx(wrow["remnants_per_minion_death"], 1.0);
    approx(wrow["remnant_lifetime_seconds"], 8.0);
    approx(wrow["grim_remnant_max_life_stored"], 66124.0);
    approx(wrow["remnant_wait_seconds"], 5.0);
    approx(wrow["grim_remnant_life_stored_pct"], 0.0);

    set_var(
        &mut grim,
        pobr_core::ScenarioVar::SecondsSinceRemnantPickup,
        5.0,
    );
    let r_grim = checked(eval_pack(&pack, grim, &[MaxLife]));
    let grow = &r_grim.buff_stats["GrimFeastPlayer"];
    approx(grow["grim_remnant_life_stored_pct"], 40.0 * 1.4);
}

#[test]
fn minion_and_buff_melee_rage_and_armour_break_respect_recipient_and_scope() {
    let pack = load_pack();

    // 1. RavenousSwarmPlayer + SupportRagePlayerThree + SupportUruksSmeltingPlayer:
    //    minion gains 5 Rage on melee hit (not the player) and breaks Armour using
    //    RavenousSwarmAttack's effective gem-level row (lv1: 1, lv18: 112, lv20: 127) * 1.7.
    //    SupportFeedingFrenzyPlayerTwo stays inapplicable because RavenousSwarm has MinionsAreUndamagable.
    let mut swarm = monster_with_skill("RavenousSwarm", 18, 1, "RavenousSwarmPlayer");
    link_main_support(&mut swarm, "SupportRagePlayerThree");
    link_main_support(&mut swarm, "SupportUruksSmeltingPlayer");
    let r_swarm = eval_pack(&pack, swarm.clone(), &[MinionAvgHit, RageOnHit]);
    assert_no_unsupported_stat(&r_swarm, "gain_x_rage_on_melee_hit");
    assert_no_unsupported_stat(&r_swarm, "apply_X_armour_break_on_hit");
    assert_no_unsupported_stat(
        &r_swarm,
        "support_increased_armour_break_armour_break_amount_+%_final",
    );
    assert_rejected_stat(
        &r_swarm,
        "complex_mechanic",
        "support_demolisher_physical_damage_taken_+%_on_fully_armour_breaking_up_to_20%",
    );
    approx(r_swarm.metrics[&RageOnHit], 0.);
    approx(r_swarm.skill_use["minion_rage_on_hit"], 5.);
    approx(r_swarm.skill_use["minion_armour_break_mult"], 170.);
    approx(r_swarm.skill_use["minion_armour_break_on_hit"], 112. * 1.7);

    let mut swarm_lv1 = swarm.clone();
    swarm_lv1.skill_level = Some(("RavenousSwarmPlayer".into(), 1));
    swarm_lv1.active_minion = Some(("RavenousSwarm".into(), 1, 1));
    approx(
        eval_pack(&pack, swarm_lv1, &[MinionAvgHit]).skill_use["minion_armour_break_on_hit"],
        1.7,
    );
    let mut swarm_lv20 = swarm.clone();
    add_stat(&mut swarm_lv20, "lv", "minion_skill_gem_level_+", 2.);
    approx(
        eval_pack(&pack, swarm_lv20, &[MinionAvgHit]).skill_use["minion_armour_break_on_hit"],
        127. * 1.7,
    );

    let mut swarm_frenzy = swarm;
    link_main_support(&mut swarm_frenzy, "SupportFeedingFrenzyPlayerTwo");
    assert_rejected_stat(
        &eval_pack(&pack, swarm_frenzy, &[MinionAvgHit]),
        "inapplicable_support",
        "SupportFeedingFrenzyPlayerTwo",
    );

    // 2. WildProtectorPlayer with resolved CompanionBearPlayerSummoned (skill 1: CompanionBearMaul):
    //    executes melee Rage-on-hit, native 5% + passive 20% physical Armour Break * 1.7, and 5% redirect.
    const BEAR: &str = "Metadata/Monsters/CompanionBear/CompanionBearPlayerSummoned";
    let mut bear = monster_with_skill(BEAR, 20, 1, "WildProtectorPlayer");
    bear.base_life = 2000.;
    bear.scenario.enemy_hit_damage = Some([1000., 0., 0., 0., 0.]);
    link_main_support(&mut bear, "SupportRagePlayerThree");
    link_main_support(&mut bear, "SupportUruksSmeltingPlayer");
    add_passives(
        &mut bear,
        "bear_mods",
        &[
            ("companion_takes_%_damage_before_you", 5.),
            (
                "minion_armour_break_physical_damage_%_dealt_as_armour_break",
                20.,
            ),
        ],
    );
    let r_bear = eval_pack(&pack, bear.clone(), &[MinionAvgHit, PhysMaxHit, RageOnHit]);
    assert_no_unsupported_stat(&r_bear, "gain_x_rage_on_melee_hit");
    assert_no_unsupported_stat(&r_bear, "armour_break_damage_%_dealt_as_armour_break");
    assert_no_unsupported_stat(
        &r_bear,
        "minion_armour_break_physical_damage_%_dealt_as_armour_break",
    );
    assert_no_unsupported_stat(&r_bear, "companion_takes_%_damage_before_you");
    assert_rejected_stat(
        &r_bear,
        "complex_mechanic",
        "support_demolisher_physical_damage_taken_+%_on_fully_armour_breaking_up_to_20%",
    );
    approx(r_bear.metrics[&RageOnHit], 0.);
    approx(r_bear.skill_use["minion_rage_on_hit"], 5.);
    approx(r_bear.skill_use["minion_armour_break_mult"], 170.);
    approx(
        r_bear.skill_use["minion_armour_break_on_hit"],
        r_bear.metrics[&MinionAvgHit] * 0.25 * 1.7,
    );
    approx(r_bear.skill_use["companion_hit_taken"], 50.);

    // Ineligible bear actions (skill 3 Warcry deals_no_damage; skill 4 Leap is non-Melee Spell)
    // and unresolved active_minion ("BearCompanion") must fail closed.
    for (mid, skill_idx) in [(BEAR, 3), (BEAR, 4), ("BearCompanion", 1)] {
        let mut bad = monster_with_skill(mid, 20, skill_idx, "WildProtectorPlayer");
        link_main_support(&mut bad, "SupportRagePlayerThree");
        let r_bad = eval_pack(&pack, bad, &[MinionAvgHit, RageOnHit]);
        assert_rejected_stat(&r_bad, "unexecuted_mod_key", "gain_x_rage_on_melee_hit");
        assert!(!r_bad.skill_use.contains_key("minion_rage_on_hit"));
    }

    // 3. CompanionPack (WolfPackPlayer) as active buff AND as main skill with unresolved WolfMinion:
    //    executes melee Rage-on-hit and Armour Break multiplier, while rejecting physical-% Armour Break.
    let mut wolf_buff = BuildSpec {
        skill_level: Some(level_20("SparkPlayer")),
        active_buffs: vec![level_20("WolfPackPlayer")],
        ..Default::default()
    };
    link_buff(&mut wolf_buff, "WolfPackPlayer", "SupportRagePlayerThree");
    let r_wb = checked(eval_pack(&pack, wolf_buff.clone(), &[RageOnHit]));
    approx(r_wb.metrics[&RageOnHit], 0.);
    approx(r_wb.buff_stats["WolfPackPlayer"]["minion_rage_on_hit"], 5.);

    add_stat(
        &mut wolf_buff,
        "pack_break_from_dmg",
        "minion_armour_break_physical_damage_%_dealt_as_armour_break",
        20.,
    );
    assert_rejected_stat(
        &eval_pack(&pack, wolf_buff, &[RageOnHit]),
        "unexecuted_mod_key",
        "minion_armour_break_physical_damage_%_dealt_as_armour_break",
    );

    let mut wolf_main = monster_with_skill("WolfMinion", 20, 1, "WolfPackPlayer");
    wolf_main.active_buffs.push(level_20("WolfPackPlayer"));
    link_main_support(&mut wolf_main, "SupportRagePlayerThree");
    link_main_support(&mut wolf_main, "SupportUruksSmeltingPlayer");
    let r_wm = eval_pack(&pack, wolf_main, &[RageOnHit]);
    assert_no_unsupported_stat(&r_wm, "gain_x_rage_on_melee_hit");
    assert_no_unsupported_stat(
        &r_wm,
        "support_increased_armour_break_armour_break_amount_+%_final",
    );
    approx(r_wm.buff_stats["WolfPackPlayer"]["minion_rage_on_hit"], 5.);
    approx(
        r_wm.buff_stats["WolfPackPlayer"]["minion_armour_break_mult"],
        170.,
    );

    // 4. Player granted Melee buff hit (MagmaBarrierPlayer -> MagmaSprayPlayer) + SupportRagePlayerTwo:
    //    reports rage_on_hit = 5 on the granted hit without polluting an unrelated main skill,
    //    and fails closed without a shield or on a non-Melee buff hit.
    let shield_id = "Metadata/Items/Armours/Shields/FourShieldStr1";
    let mut magma = BuildSpec {
        skill_level: Some(level_20("SparkPlayer")),
        active_buffs: vec![level_20("MagmaBarrierPlayer")],
        ..Default::default()
    };
    common::equip_armour(
        &mut magma,
        pobr_core::SlotKind::Shield,
        shield_id,
        [150., 0., 0., 25.],
    );
    link_buff(&mut magma, "MagmaBarrierPlayer", "SupportRagePlayerTwo");
    let r_magma = checked(eval_pack(&pack, magma.clone(), &[RageOnHit]));
    approx(r_magma.metrics[&RageOnHit], 0.);
    approx(r_magma.buff_stats["MagmaSprayPlayer"]["rage_on_hit"], 5.);

    magma.equipped_bases.clear();
    magma.item_armour_overrides.clear();
    assert_rejected_stat(
        &eval_pack(&pack, magma, &[RageOnHit]),
        "unmodeled_buff_support",
        "gain_x_rage_on_melee_hit",
    );

    let mut ice = physical(100.);
    ice.active_buffs.push(level_20("HeraldOfIcePlayer"));
    link_buff(&mut ice, "HeraldOfIcePlayer", "SupportRagePlayerTwo");
    let r_ice = eval_pack(&pack, ice, &[RageOnHit]);
    assert_rejected_stat(&r_ice, "unmodeled_buff_support", "gain_x_rage_on_melee_hit");
    assert!(!r_ice.buff_stats["HeraldOfIcePlayer"].contains_key("rage_on_hit"));

    // 5. Tamed melee companion (QuadrillaBossMinion2 skill 1) + SupportRagePlayerThree:
    //    executes minion_rage_on_hit = 5 without leaking onto the player.
    let mut zekoa = monster_with_skill(
        "Metadata/Monsters/Quadrilla/QuadrillaBossMinion2",
        20,
        1,
        "TameBeastPlayer",
    );
    link_main_support(&mut zekoa, "SupportRagePlayerThree");
    let r_zekoa = eval_pack(&pack, zekoa, &[MinionAvgHit, RageOnHit]);
    assert_no_unsupported_stat(&r_zekoa, "gain_x_rage_on_melee_hit");
    approx(r_zekoa.metrics[&RageOnHit], 0.);
    approx(r_zekoa.skill_use["minion_rage_on_hit"], 5.);
}

#[test]
fn minion_maximum_damage_scales_only_the_upper_end_of_nearby_attack_grants() {
    // Synthetic attack with known endpoints. An average-only native attack
    // must still reject maximum damage modifiers.
    let mut b = BuildSpec {
        minion: Some(MinionSpec {
            native_damage_range: Some([[100., 0., 0., 0., 0.], [200., 0., 0., 0., 0.]]),
            ..explicit_minion(150., 1.)
        }),
        ..physical(50.)
    };
    add_passives(
        &mut b,
        "nearby",
        &[
            (
                "allies_in_presence_attack_minimum_added_physical_damage",
                10.,
            ),
            (
                "allies_in_presence_attack_maximum_added_physical_damage",
                30.,
            ),
        ],
    );
    let check = |b: BuildSpec, expected| {
        let weapon = &b.weapons[0];
        let player = (weapon.base_phys_min + weapon.base_phys_max) / 2.;
        let r = checked(eval_build(
            b,
            &[MainHandAvgHit, MinionAvgHit, AllyInPresenceBonusDamage],
        ));
        approx(r.metrics[&MainHandAvgHit], player);
        approx(r.metrics[&AllyInPresenceBonusDamage], 20.);
        approx(r.metrics[&MinionAvgHit], expected);
    };
    let mut linked = b.clone();
    linked.packets.push(skill_pkt(
        "max",
        "SupportHeftPlayer",
        &[("support_heft_maximum_physical_damage_+%_final", 30.)],
    ));
    linked.packet_targets.insert("max".into(), 6); // Minion skill only.
    check(linked.clone(), (100. + 200. * 1.3) / 2.);
    b.scenario.conditions.insert(HasAllyInPresence);
    check(b, (110. + 230.) / 2.);
    linked.scenario.conditions.insert(HasAllyInPresence);
    check(linked.clone(), (110. + 230. * 1.3) / 2.);
    linked.minion.as_mut().unwrap().is_spell = true;
    check(linked.clone(), (100. + 200. * 1.3) / 2.);

    // Both a settled local aura and a main-hand share grant 25% of 40–120.
    linked.minion.as_mut().unwrap().is_spell = false;
    linked.weapons[0].base_phys_min = 40.;
    linked.weapons[0].base_phys_max = 120.;
    linked.packets.remove(0);
    for grant in [
        common::local_roll(
            "local",
            pobr_core::SlotKind::WeaponMain,
            "local_aura_grant_%_base_attack_damage_to_nearby_allies",
            25.,
        ),
        passive_pkt(
            "share",
            &[(
                "rally_allies_in_presence_gain_%_of_main_hand_weapon_damage",
                25.,
            )],
        ),
    ] {
        let mut weapon = linked.clone();
        weapon.packets.push(grant);
        check(weapon, (110. + 230. * 1.3) / 2.);
    }
}

#[test]
fn selected_minion_grants_use_native_damage_level_and_timing() {
    use pobr_core::{
        GamePack, MonsterLevelRecord, MonsterVarietyRecord, SkillLevelRecord, SkillStatSetRecord,
    };

    let pack = load_pack();
    let eval = |b| eval_pack(&pack, b, &[MinionDps, MinionAvgHit, MinionAps]);

    // 1. Selected attack speed multiplier: CompanionBearMaul (+20%) on 800ms base -> 1.25 * 1.20 = 1.50 APS.
    let bear = eval(monster_with_skill(
        "Metadata/Monsters/CompanionBear/CompanionBearPlayerSummoned",
        20,
        1,
        "WildProtectorPlayer",
    ));
    approx(bear.metrics[&MinionAps], 1.5);
    assert!(bear.metrics[&MinionDps] > 0.);

    // 2. Per-gem-level minion spell grant (BeetleSwarmExplode, 40 rows) uses effective gem row directly
    //    without double-scaling by MonsterLevel.minion_damage, while 2-row FireRuneFireDjinn stays on row 1.
    let beetle_lv20 = eval(monster(
        "Metadata/Monsters/Monsters/BeetleSwarmBeetlePlayerSummoned",
        20,
        1,
    ));
    approx(beetle_lv20.metrics[&MinionAvgHit], (245. + 489.) * 0.5);
    approx(beetle_lv20.skill_use["minion_armour_break_on_hit"], 2459.);
    let swarm = monster_with_skill(
        "Metadata/Monsters/Monsters/BeetleSwarmBeetlePlayerSummoned",
        20,
        1,
        "RavenousSwarmPlayer",
    );
    let heft = eval(with_support(swarm, "SupportHeftPlayer"));
    assert_no_unsupported_stat(&heft, "support_heft_maximum_physical_damage_+%_final");
    approx(heft.metrics[&MinionAvgHit], (245. + 489. * 1.3) * 0.5);
    let beetle_lv1 = eval(monster(
        "Metadata/Monsters/Monsters/BeetleSwarmBeetlePlayerSummoned",
        1,
        1,
    ));
    approx(beetle_lv1.metrics[&MinionAvgHit], (6. + 12.) * 0.5);
    let fire_djinn = eval(monster(
        "Metadata/Monsters/MarakethTimeDjinn/FireDjinn",
        20,
        2,
    ));
    assert!(
        fire_djinn.metrics[&MinionAvgHit] > 0.,
        "2-row FireRuneFireDjinn must keep level 1 damage row instead of jumping to empty row 2"
    );

    // 3. Non-Attack minion grants without spell/secondary BaseRange deal zero damage, while
    //    non-Attack grants with BaseRange (DeathStormSkeletonStormMageMinion) still deal damage.
    for (variety, skill_idx) in [
        (
            "Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonClericPlayerSummoned_",
            1,
        ),
        (
            "Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonClericPlayerSummoned_",
            3,
        ),
        (
            "Metadata/Monsters/CompanionBear/CompanionBearPlayerSummoned",
            4,
        ),
        (
            "Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonFrostMagePlayerSummoned",
            2,
        ),
    ] {
        let r = eval(monster(variety, 20, skill_idx));
        approx(r.metrics[&MinionAvgHit], 0.);
        approx(r.metrics[&MinionDps], 0.);
    }
    let storm = eval(monster(
        "Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonStormMagePlayerSummoned_",
        20,
        2,
    ));
    assert!(storm.metrics[&MinionAvgHit] > 0.);

    // 4. Synthetic attack_time_ms, added_attack_time_ms (unscaled by increased speed), and attack_crit_chance.
    let mut synth = std::sync::Arc::new(GamePack {
        monster_levels: vec![MonsterLevelRecord {
            level: 2,
            life: 100,
            armour: 0,
            accuracy: 0,
            evasion: 0,
            damage: 10.,
            ailment_threshold: 100,
            ally_life: 100,
            minion_damage: 100.,
            leech_resistance: [0; 2],
        }],
        monster_varieties: vec![MonsterVarietyRecord {
            experience_mult: None,
            id: "Metadata/Monsters/Test/AttackTimings".into(),
            name: "Test".into(),
            life_mult: 100,
            damage_mult: 100,
            attack_speed_ms: 800,
            base_damage_ignores_attack_speed: true,
            attack_crit_bp: 500,
            resists: [0; 4],
            granted_effects: vec!["TestMinionStrike".into()],
        }],
        minion_level_scaling: vec![(1, 2)],
        skill_sets: vec![SkillStatSetRecord {
            effect_id: "TestMinionStrike".into(),
            set_id: "TestMinionStrike".into(),
            is_primary: true,
            skill_types: vec!["Attack".into(), "Melee".into(), "Hit".into()],
            ..Default::default()
        }],
        skill_levels: vec![SkillLevelRecord {
            effect_id: "TestMinionStrike".into(),
            set_index: 0,
            level: 1,
            attack_speed_multiplier: 25,
            attack_time_ms: 500,
            added_attack_time_ms: 200,
            cast_time_ms: 1000,
            cooldown_ms: 0,
            stored_uses: 0,
            cost_multiplier: 100,
            base_mana_cost: 0,
            other_costs: vec![],
            spirit_reservation: 0,
            reservation_multiplier: 100,
            base_multiplier: Some(5000),
            attack_crit_chance: Some(1000),
            spell_crit_chance: None,
            level_stats: vec![],
        }],
        ..common::empty_pack()
    });
    let explicit = MinionSpec {
        added_attack_time_ms: 200.,
        ..explicit_minion(100., 2.)
    };
    let encoded = serde_json::to_string(&explicit).unwrap();
    assert_eq!(
        serde_json::from_str::<MinionSpec>(&encoded).unwrap(),
        explicit
    );
    let mut b = monster("Metadata/Monsters/Test/AttackTimings", 1, 1);
    b.scenario.apply_crit_average = true;
    add_stat(&mut b, "spd", "minion_attack_and_cast_speed_+%", 100.);
    // The monster supplies either a hit or DPS at its native 800 ms period.
    // The skill then multiplies damage by 1.5 and overrides the action period.
    for (ignores_speed, base_hit) in [(true, 100.), (false, 80.)] {
        std::sync::Arc::make_mut(&mut synth).monster_varieties[0]
            .base_damage_ignores_attack_speed = ignores_speed;
        let r = complete_metrics(eval_pack(
            &synth,
            b.clone(),
            &[MinionAvgHit, MinionAps, MinionDps],
        ));
        // 500 ms / 1.25 / 2 + 200 ms unscaled = 400 ms.
        approx(r[&MinionAps], 2.5);
        let hit = base_hit * 1.5 * 1.1; // 10% critical chance, double damage.
        approx(r[&MinionAvgHit], hit);
        approx(r[&MinionDps], hit * 2.5);
    }
}

#[test]
fn minion_short_keys_preserve_export_and_bind_only_known_pairs() {
    let pack = load_pack();
    let eval = |b| eval_pack(&pack, b, &[MinionDps]);
    let decoder = common::load_decoder();
    let import_gem = |skill_id: &str, skill_minion: &str| {
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<PathOfBuilding2>
  <Build level="90" className="Witch" mainSocketGroup="1"/>
  <Skills activeSkillSet="1"><SkillSet id="1">
    <Skill enabled="true" mainActiveSkill="1">
      <Gem skillId="{skill_id}" level="20" skillMinion="{skill_minion}" skillMinionSkill="1" enabled="true"/>
    </Skill>
  </SkillSet></Skills>
</PathOfBuilding2>"#
        );
        let code = pobr_core::build_export::encode_pob_xml(&xml).unwrap();
        pobr_core::import_build_code(&code, Some(&pack), Some(decoder)).unwrap()
    };
    for (skill_id, pob_key, want_id) in [
        (
            "WolfPackPlayer",
            "WolfMinion",
            "Metadata/Monsters/Wolves/WolfCompanionPlayerSummoned",
        ),
        (
            "WildProtectorPlayer",
            "BearCompanion",
            "Metadata/Monsters/CompanionBear/CompanionBearPlayerSummoned",
        ),
        (
            "RaiseZombiePlayer",
            "RaisedZombie",
            "Metadata/Monsters/Zombies/PlayerSummoned/PlayerSummonedZombie_",
        ),
        (
            "UnearthPlayer",
            "UnearthBoneConstruct",
            "Metadata/Monsters/SkeletalConstruct/BoneConstructPlayerSummoned",
        ),
    ] {
        let imp = import_gem(skill_id, pob_key);
        let gem = &imp.meta.as_ref().unwrap().skill_groups[0].gems[0];
        assert_eq!(gem.skill_minion.as_deref(), Some(want_id));
        assert_eq!(gem.pob_minion_key.as_deref(), Some(pob_key));
        let code = pobr_core::export_build_code(
            pobr_core::BuildDocument {
                build: imp.build.clone(),
                meta: imp.meta.unwrap(),
            },
            &pack,
            None,
            decoder,
        )
        .unwrap();
        let exported = pobr_core::import_build_code(&code, Some(&pack), Some(decoder)).unwrap();
        assert_eq!(exported.build.active_minion, imp.build.active_minion);
        assert_eq!(
            exported.meta.unwrap().skill_groups[0].gems[0]
                .pob_minion_key
                .as_deref(),
            Some(pob_key)
        );
        assert_eq!(
            imp.build.active_minion.as_ref().map(|m| m.0.as_str()),
            Some(want_id)
        );
        let r = eval(imp.build);
        assert!(
            r.metrics[&MinionDps] > 0.,
            "{skill_id}/{pob_key} must resolve"
        );
    }
    for (skill, key) in [
        ("SummonSkeletalArsonistsPlayer", "RaisedSkeletonArsonist"),
        ("SummonSkeletalBrutesPlayer", "RaisedSkeletonBrute"),
        ("SummonSkeletalFrostMagesPlayer", "RaisedSkeletonFrostMage"),
        ("SummonSkeletalStormMagesPlayer", "RaisedSkeletonStormMage"),
        ("RagingSpiritsPlayer", "SummonedRagingSpirit"),
        ("SummonInfernalHoundPlayer", "SummonedHellhound"),
        ("SummonAzmerianWolfPlayer", "AzmerianWolf"),
        ("AncestralSpiritsPlayer", "AncestralSpiritTurtle"),
        ("AncestralSpiritsPlayer", "AncestralSpiritHulk"),
        ("AncestralSpiritsPlayer", "AncestralSpiritWarhorn"),
        ("SupportingFirePlayer", "TacticianMinion"),
    ] {
        let actor = import_gem(skill, key).build.active_minion.unwrap();
        assert!(pack.primary_skill_set(skill).is_some(), "{skill}");
        assert!(
            pack.monster_varieties.iter().any(|v| v.id == actor.0),
            "{key}"
        );
    }
    assert_reason(
        &eval(import_gem("WildProtectorPlayer", "RaisedZombie").build),
        "unknown_minion_variety",
    );
    assert_reason(
        &eval(import_gem("WerewolfPackPlayer", "SkeletonArcherPlayerSummoned").build),
        "mismatched_pack_member",
    );
}

#[test]
fn companion_attack_bonuses_use_main_hand_damage_and_mark_state() {
    use pobr_core::{ConditionKey::EnemyMarked, SlotKind, WeaponSpec};

    let mut comp = BuildSpec {
        weapons: vec![WeaponSpec {
            base_phys_max: 200.,
            ..main_hand(100., 1.2, 0.)
        }],
        minion: Some(MinionSpec {
            skill_types: vec!["Attack".into(), "Companion".into()],
            damage_type: Some(pobr_core::DamageType::Physical),
            ..explicit_minion(100., 1.)
        }),
        ..Default::default()
    };
    comp.packets.push(common::item_pkt(
        "mh_fire",
        SlotKind::WeaponMain,
        &[
            ("local_minimum_added_fire_damage", 40., true),
            ("local_maximum_added_fire_damage", 60., true),
        ],
    ));
    comp.allocated_passives.push(765); // The Mórrigan's Balance
    add_stat(
        &mut comp,
        "mark",
        "companions_you_control_gain_damage_+%_against_enemies_marked_by_you",
        100.,
    );
    // The main hand contributes 60% of 150 physical and 50 fire to the companion.
    assert_pack(comp.clone(), [(MinionAvgHit, 220.), (CombinedDps, 240.)]);
    comp.scenario.conditions.insert(EnemyMarked);
    assert_pack(
        comp.clone(),
        [(MinionAvgHit, 440.), (MinionDps, 440.), (CombinedDps, 240.)],
    );

    let mut resisted = comp.clone();
    resisted.scenario.enemy_resists = [0., 50., 0., 0., 0.];
    assert_pack(resisted, [(MinionAvgHit, 410.)]);

    let mut off_only = comp.clone();
    off_only.weapons[0].slot = SlotKind::WeaponOff;
    off_only.packets.retain(|p| p.instance_id.0 != "mh_fire");
    assert_pack(off_only, [(MinionAvgHit, 200.)]);

    let mut ordinary = comp.clone();
    ordinary.minion.as_mut().unwrap().skill_types = vec!["Attack".into()];
    assert_pack(ordinary, [(MinionAvgHit, 100.)]);

    // The mark also applies to spells, but the weapon share does not.
    let spell = comp.minion.as_mut().unwrap();
    spell.is_spell = true;
    spell.skill_types = vec!["Spell".into(), "Companion".into()];
    assert_pack(comp, [(MinionAvgHit, 200.)]);
}

#[test]
fn minion_area_modifiers_follow_the_granted_hits_implicit_flag() {
    let pack = load_pack();
    let eval = |b| eval_pack(&pack, b, &[MinionAvgHit]);
    let wb = monster_with_skill(
        "Metadata/Monsters/LeagueExpeditionNew/PlayerSummoned/WardboundMinionPlayerSummoned",
        20,
        1,
        "WardboundMinionsPlayer",
    );
    let r_wb_base = checked(eval(wb.clone()));
    // A host-only support must respect the native ignore_minion_types flag.
    let host_only = checked(eval(with_support(
        wb.clone(),
        "SupportConsideredCastingPlayer",
    )));
    assert_eq!(host_only.metrics, r_wb_base.metrics);
    let r_wb_conc = checked(eval(with_support(wb, "SupportConcentratedAreaPlayer")));
    approx(
        r_wb_conc.metrics[&MinionAvgHit],
        r_wb_base.metrics[&MinionAvgHit] * 1.3,
    );
    approx(r_wb_conc.skill_use["minion_area_mult"], 50.);

    let mut boar = monster_with_skill(GORE_CHARGER, 20, 1, "SummonBeastPlayer");
    let r_boar_base = checked(eval(boar.clone()));
    add_stat(&mut boar, "area_only", "area_damage_+%", 100.);
    let r_boar_area = checked(eval(boar));
    approx(
        r_boar_area.metrics[&MinionAvgHit],
        r_boar_base.metrics[&MinionAvgHit],
    );
}

#[test]
fn minion_hit_rewards_and_armour_break_stay_on_the_attacking_actor() {
    let pack = load_pack();
    let eval = |b| eval_pack(&pack, b, &[MinionAvgHit, RageOnHit]);
    let support = |mut b: BuildSpec| {
        link_main_support(&mut b, "SupportRagePlayerThree");
        link_main_support(&mut b, "SupportUruksSmeltingPlayer");
        b
    };
    let swarm = eval(support(monster_with_skill(
        "RavenousSwarm",
        18,
        1,
        "RavenousSwarmPlayer",
    )));
    approx(swarm.metrics[&RageOnHit], 0.);
    approx(swarm.skill_use["minion_rage_on_hit"], 5.);
    approx(swarm.skill_use["minion_armour_break_mult"], 170.);
    // RavenousSwarmAttack grants 112 flat Armour Break at gem level 18.
    approx(swarm.skill_use["minion_armour_break_on_hit"], 112. * 1.7);

    let bear = |idx| {
        monster_with_skill(
            "Metadata/Monsters/CompanionBear/CompanionBearPlayerSummoned",
            20,
            idx,
            "WildProtectorPlayer",
        )
    };
    let mut maul = support(bear(1));
    add_stat(
        &mut maul,
        "minion_break",
        "minion_armour_break_physical_damage_%_dealt_as_armour_break",
        20.,
    );
    let r = eval(maul);
    approx(
        r.skill_use["minion_armour_break_on_hit"],
        r.metrics[&MinionAvgHit] * 0.25 * 1.7,
    );
    approx(r.skill_use["minion_rage_on_hit"], 5.);
    approx(r.metrics[&RageOnHit], 0.);
    for idx in [3, 4] {
        let r = eval(support(bear(idx)));
        assert!(!r.skill_use.contains_key("minion_rage_on_hit"));
        assert_rejected_stat(&r, "unexecuted_mod_key", "gain_x_rage_on_melee_hit");
    }
    let mut pack_buff = BuildSpec {
        skill_level: Some(level_20("SparkPlayer")),
        active_buffs: vec![level_20("WolfPackPlayer")],
        ..Default::default()
    };
    link_buff(&mut pack_buff, "WolfPackPlayer", "SupportRagePlayerThree");
    let pack = eval(pack_buff);
    approx(pack.metrics[&RageOnHit], 0.);
    approx(pack.buff_stats["WolfPackPlayer"]["minion_rage_on_hit"], 5.);
}

#[test]
fn muster_counts_distinct_reviving_undead_and_requires_a_known_roster() {
    use pobr_core::ScenarioVar::{PersistentMinionTypesInPresence, RevivingUndeadMinionTypes};
    let pack = load_pack();
    let eval = |b| eval_pack(&pack, b, &[MinionAvgHit]);
    let zombie = monster_with_skill(
        "Metadata/Monsters/Zombies/PlayerSummoned/PlayerSummonedZombie_",
        20,
        1,
        "RaiseZombiePlayer",
    );
    let baseline = eval(zombie.clone()).metrics[&MinionAvgHit];
    assert!(baseline > 0.);
    let mut b = with_support(zombie, "SupportMusterPlayer");
    set_var(&mut b, PersistentMinionTypesInPresence, 5.);
    for count in [None, Some(-1.), Some(1.5)] {
        if let Some(value) = count {
            set_var(&mut b, RevivingUndeadMinionTypes, value);
        }
        let r = eval(b.clone());
        assert_reason(&r, "missing_scenario_input:reviving_undead_minion_types");
        approx(r.metrics[&MinionAvgHit], baseline);
    }
    for count in [0., 3.] {
        set_var(&mut b, RevivingUndeadMinionTypes, count);
        let r = eval(b.clone());
        assert_no_unsupported_stat(
            &r,
            "support_undead_minion_damage_+%_final_per_different_persistent_undead_minion",
        );
        approx(r.metrics[&MinionAvgHit], baseline * (1. + 0.07 * count));
    }
    // Apply the bonus before armour. A larger physical hit loses a smaller fraction.
    b.scenario.enemy_armour = Some(5000.);
    let boosted = baseline * 1.21;
    approx(
        eval(b).metrics[&MinionAvgHit],
        boosted * boosted / (boosted + 500.),
    );
}

#[test]
fn minion_crit_uses_enemy_weakness_after_increases_and_damage_transfer_is_one_way() {
    let mut b = physical(100.);
    b.minion = Some(MinionSpec {
        base_crit_pct: 10.,
        ..explicit_minion(100., 1.)
    });
    b.scenario.apply_crit_average = true;
    set_var(&mut b, pobr_core::ScenarioVar::CriticalWeaknessStacks, 4.);
    add_passives(
        &mut b,
        "minion",
        &[
            ("minion_critical_strike_chance_+%", 100.),
            ("minion_damage_+%", 50.),
            ("active_skill_minion_damage_+%_final", 20.),
            (
                "minion_damage_increases_and_reductions_also_affects_you",
                1.,
            ),
        ],
    );
    assert_pack(b.clone(), [(MinionAvgHit, 100. * 1.5 * 1.2 * 1.24)]);
    b.scenario.apply_crit_average = false;
    assert_pack(b, [(MinionAvgHit, 180.), (MainHandAvgHit, 150.)]);
}

#[test]
fn track3_minion_pdr_extra_es_and_surpassing_projectile_chance() {
    let run = |b| pack_eval(b, &[MinionAvgHit]);
    let mut b = BuildSpec {
        minion: Some(MinionSpec {
            base_life: 1000.,
            skill_types: vec!["Attack".into(), "Projectile".into(), "Hit".into()],
            ..explicit_minion(100., 1.)
        }),
        ..physical(100.)
    };
    add_passives(
        &mut b,
        "minion_track3",
        &[
            ("minion_additional_physical_damage_reduction_%", 15.),
            (
                "minion_maximum_life_%_to_gain_as_maximum_energy_shield",
                25.,
            ),
            (
                "minion_chance_to_fire_1_additional_projectile_%_with_rollover",
                140.,
            ),
        ],
    );
    let r = checked(run(b.clone()));
    approx(r.skill_use["minion_phys_damage_reduction_pct"], 15.);
    approx(r.skill_use["minion_max_es"], 250.);
    approx(r.skill_use["minion_extra_projectiles"], 1.4);

    // PDR caps at 90%.
    add_passives(
        &mut b,
        "minion_pdr_cap",
        &[("minion_additional_physical_damage_reduction_%", 100.)],
    );
    let capped = checked(run(b.clone()));
    approx(capped.skill_use["minion_phys_damage_reduction_pct"], 90.);

    // Melee-only minion rejects synthetic projectile chance and never emits `minion_extra_projectiles`.
    let mut melee = b.clone();
    melee.minion.as_mut().unwrap().skill_types =
        vec!["Attack".into(), "Melee".into(), "Hit".into()];
    let r_melee = run(melee);
    assert!(!r_melee.skill_use.contains_key("minion_extra_projectiles"));
    assert_rejected_stat(
        &r_melee,
        "unexecuted_mod_key",
        "minion_chance_to_fire_1_additional_projectile_%_with_rollover",
    );

    // Melee CompanionPack (`WolfPackPlayer`) consumes PDR and extra ES, while rejecting synthetic
    // projectile chance and deactivating resolved global projectile chance as `no_projectile_minion`.
    let mut wolf_synth = BuildSpec {
        active_buffs: vec![level_20("WolfPackPlayer")],
        ..Default::default()
    };
    add_passives(
        &mut wolf_synth,
        "wolf_proj",
        &[
            ("minion_additional_physical_damage_reduction_%", 15.),
            (
                "minion_maximum_life_%_to_gain_as_maximum_energy_shield",
                25.,
            ),
            (
                "minion_chance_to_fire_1_additional_projectile_%_with_rollover",
                140.,
            ),
        ],
    );
    let r_wolf_synth = run(wolf_synth);
    approx(
        r_wolf_synth.buff_stats["WolfPackPlayer"]["minion_phys_damage_reduction_pct"],
        15.,
    );
    assert!(r_wolf_synth.buff_stats["WolfPackPlayer"]["minion_max_es"] > 0.);
    assert_rejected_stat(
        &r_wolf_synth,
        "unexecuted_mod_key",
        "minion_chance_to_fire_1_additional_projectile_%_with_rollover",
    );

    let mut wolf_resolved = BuildSpec {
        skill_level: Some(level_20("ArcPlayer")),
        active_buffs: vec![level_20("WolfPackPlayer")],
        ..Default::default()
    };
    add_passives(
        &mut wolf_resolved,
        "wolf_proj",
        &[
            ("minion_additional_physical_damage_reduction_%", 15.),
            (
                "minion_maximum_life_%_to_gain_as_maximum_energy_shield",
                25.,
            ),
            (
                "minion_chance_to_fire_1_additional_projectile_%_with_rollover",
                140.,
            ),
        ],
    );
    let r_wolf = checked(run(wolf_resolved));
    approx(
        r_wolf.buff_stats["WolfPackPlayer"]["minion_phys_damage_reduction_pct"],
        15.,
    );
    assert!(r_wolf.buff_stats["WolfPackPlayer"]["minion_max_es"] > 0.);
    assert!(
        r_wolf.coverage_gate.inactive.iter().any(|u| {
            u.stat_id == "minion_chance_to_fire_1_additional_projectile_%_with_rollover"
                && u.reason == "no_projectile_minion"
        }),
        "expected no_projectile_minion inactive entry: {:?}",
        r_wolf.coverage_gate.inactive
    );

    // Without any active minion on a resolved build, all three deactivate cleanly as `no_active_minion`
    // (never silently inflating `modeled_slots`).
    let mut no_minion_resolved = BuildSpec {
        skill_level: Some(level_20("ArcPlayer")),
        ..Default::default()
    };
    let arc_base_slots = checked(run(no_minion_resolved.clone()))
        .coverage_gate
        .modeled_slots;
    add_passives(
        &mut no_minion_resolved,
        "no_m",
        &[
            ("minion_additional_physical_damage_reduction_%", 15.),
            (
                "minion_maximum_life_%_to_gain_as_maximum_energy_shield",
                25.,
            ),
            (
                "minion_chance_to_fire_1_additional_projectile_%_with_rollover",
                140.,
            ),
        ],
    );
    let no_minion = checked(run(no_minion_resolved));
    assert_eq!(no_minion.coverage_gate.modeled_slots, arc_base_slots);
    assert!(
        !no_minion
            .skill_use
            .contains_key("minion_phys_damage_reduction_pct")
    );
    assert!(!no_minion.skill_use.contains_key("minion_max_es"));
    assert!(!no_minion.skill_use.contains_key("minion_extra_projectiles"));
    for stat in [
        "minion_additional_physical_damage_reduction_%",
        "minion_maximum_life_%_to_gain_as_maximum_energy_shield",
        "minion_chance_to_fire_1_additional_projectile_%_with_rollover",
    ] {
        assert!(
            no_minion
                .coverage_gate
                .inactive
                .iter()
                .any(|u| u.stat_id == stat && u.reason == "no_active_minion"),
            "expected no_active_minion inactive entry for {stat}: {:?}",
            no_minion.coverage_gate.inactive
        );
    }

    // Wave 4: `RaiseZombiePlayer` executes `temporary_minion_limit_+`, non-minion/non-storm skills
    // deactivate global minion/storm limits cleanly (`no_matching_limit`), `initial_revival_source`
    // detects reviving persistent minions/companions even alongside a non-reviving active minion,
    // and `WolfPackPlayer` + `SupportEssenceHarvestPlayer` executes `recoup_mana_%_on_minion_death`.
    let mut zombie = BuildSpec {
        skill_level: Some(level_20("RaiseZombiePlayer")),
        active_buffs: vec![("BoneOfferingPlayer".into(), 20)],
        ..Default::default()
    };
    let z_base = run(zombie.clone()).skill_use["skill_limit"];
    add_passives(&mut zombie, "z_lim", &[("temporary_minion_limit_+", 2.)]);
    let r_z = run(zombie);
    assert!(
        !r_z.coverage_gate
            .unsupported
            .iter()
            .any(|u| u.stat_id == "temporary_minion_limit_+")
    );
    approx(r_z.skill_use["skill_limit"], z_base + 2.);
    approx(r_z.buff_stats["BoneOfferingPlayer"]["skill_limit"], 1.);

    let mut srs_buff = BuildSpec {
        skill_level: Some(level_20("ArcPlayer")),
        active_buffs: vec![("RagingSpiritsPlayer".into(), 20)],
        ..Default::default()
    };
    let srs_base = run(srs_buff.clone()).buff_stats["RagingSpiritsPlayer"]["skill_limit"];
    add_passives(
        &mut srs_buff,
        "srs_lim",
        &[("temporary_minion_limit_+", 2.)],
    );
    let r_srs = run(srs_buff);
    assert!(
        !r_srs
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.stat_id == "temporary_minion_limit_+")
    );
    approx(
        r_srs.buff_stats["RagingSpiritsPlayer"]["skill_limit"],
        srs_base + 2.,
    );

    let mut non_lim = BuildSpec {
        skill_level: Some(level_20("ArcPlayer")),
        active_buffs: vec![("WolfPackPlayer".into(), 20)],
        ..Default::default()
    };
    add_passives(
        &mut non_lim,
        "lim_inactive",
        &[
            ("temporary_minion_limit_+", 2.),
            ("storm_skill_limit_+", 1.),
        ],
    );
    let r_non_lim = checked(run(non_lim));
    for stat in ["temporary_minion_limit_+", "storm_skill_limit_+"] {
        assert!(
            r_non_lim
                .coverage_gate
                .inactive
                .iter()
                .any(|u| u.stat_id == stat && u.reason == "no_matching_limit"),
            "expected no_matching_limit for {stat}: {:?}",
            r_non_lim.coverage_gate.inactive
        );
    }

    // Player-only `ImmobiliseThreshold` must never leak onto minion buildups.
    let mut minion_poise = BuildSpec {
        minion: Some(explicit_minion(100., 1.)),
        ..Default::default()
    };
    add_passives(
        &mut minion_poise,
        "poise50",
        &[(
            "crowd_control_effects_are_triggered_at_%_poise_threshold_instead",
            50.,
        )],
    );
    let r_mpoise = checked(run(minion_poise));
    for k in [
        "minion_stun_buildup_mult",
        "minion_pin_buildup_mult",
        "minion_freeze_buildup_mult",
        "minion_electrocute_buildup_mult",
    ] {
        assert!(!r_mpoise.skill_use.contains_key(k), "leaked {k}");
    }

    // `SupportEssenceHarvestPlayer` requires the supported skill itself to revive (not `has_squire`).
    let mut non_rev_main = BuildSpec {
        skill_level: Some(level_20("SummonBloodboundCourtesanPlayer")),
        has_squire: true,
        ..Default::default()
    };
    link_main_support(&mut non_rev_main, "SupportEssenceHarvestPlayer");
    assert_rejected_stat(
        &run(non_rev_main),
        "unexecuted_mod_key",
        "recoup_mana_%_on_minion_death",
    );

    let mut unearth_rev = BuildSpec {
        skill_level: Some(level_20("UnearthPlayer")),
        socketed_skills: vec!["SummonSpectrePlayer".into()],
        ..Default::default()
    };
    add_passives(
        &mut unearth_rev,
        "rev",
        &[("minion_resummon_speed_+%", 25.)],
    );
    let r_unearth = run(unearth_rev);
    assert!(
        !r_unearth
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.stat_id == "minion_resummon_speed_+%")
    );
    approx(r_unearth.skill_use["minion_first_revive"], 8. / 1.25);

    let mut swarm_squire = BuildSpec {
        skill_level: Some(level_20("RavenousSwarmPlayer")),
        has_squire: true,
        ..Default::default()
    };
    add_passives(
        &mut swarm_squire,
        "rev",
        &[("minion_resummon_speed_+%", 60.)],
    );
    let r_swarm = run(swarm_squire);
    assert!(
        !r_swarm
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.stat_id == "minion_resummon_speed_+%")
    );
    approx(r_swarm.skill_use["minion_first_revive"], 5.);

    let mut wolf_mana = BuildSpec {
        skill_level: Some(level_20("ArcPlayer")),
        active_buffs: vec![("WolfPackPlayer".into(), 20)],
        active_buff_supports: vec![(
            "WolfPackPlayer".into(),
            "SupportEssenceHarvestPlayer".into(),
        )],
        ..Default::default()
    };
    approx(
        checked(run(wolf_mana.clone())).buff_stats["WolfPackPlayer"]["mana_recoup_on_minion_death_pct"],
        8.,
    );
    wolf_mana.active_buff_supports.clear();
    assert!(
        !checked(run(wolf_mana)).buff_stats["WolfPackPlayer"]
            .contains_key("mana_recoup_on_minion_death_pct")
    );
}
