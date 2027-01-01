//! Focused survival tests: PoE2 evasion vs explicit/pack accuracy, physical overwhelm floor,
//! block chance & PoE2 50% inherent cap, life/mana regen, explicit-scenario EHP, and honesty
//! about absent inputs.

pub mod common;
use common::{
    activate, add_passives, add_stat, approx, approx_eps, assert_complete, assert_only_reason,
    assert_pack, assert_pack_values, assert_reason, assert_values, assert_values_eps, checked,
    complete_metrics, equip_armour, eval_build, eval_pack, link_buff, load_pack, pack_eval,
    passive_build, passive_pkt, set_var, spell, with_condition,
};

use pobr_core::{BuildSpec, ConditionKey, DamageType, EvalReport, MetricId::*, SlotKind};

const BODY_ARMOUR: &str = "Metadata/Items/Armours/BodyArmours/FourBodyStrDex1";

fn stun_effect(report: &EvalReport, field: &str) -> Option<f64> {
    report.self_effects.get("stun")?.get(field).copied()
}

fn set_physical_hit(b: &mut BuildSpec, damage: f64) {
    b.scenario.enemy_hit_damage = Some([damage, 0., 0., 0., 0.]);
}

fn evasion_build(base_evasion: f64, accuracy: Option<f64>) -> BuildSpec {
    let mut build = BuildSpec {
        base_evasion,
        ..Default::default()
    };
    build.scenario.enemy_accuracy = accuracy;
    build
}

#[test]
fn recoup_separates_damage_taken_prevented_and_recovery_speed() {
    let recoup = [
        ("damage_taken_goes_to_life_mana_es_over_4_seconds_%", 3.),
        ("damage_taken_goes_to_life_over_4_seconds_%", 12.),
        ("recoup_speed_+%", 7.),
        ("elemental_damage_taken_%_recouped_as_life", 10.),
        ("fire_damage_taken_goes_to_life_over_4_seconds_%", 5.),
        ("physical_damage_prevented_recouped_as_life_%", 8.),
        ("recoup_%_physical_damage_as_energy_shield", 10.),
        ("deflected_hit_damage_taken_%_recouped_as_life", 20.),
    ];
    let b = passive_build("recoup", &recoup);
    let r = assert_values(b, [(LifeRecoup, 15.), (ManaRecoup, 3.)]);
    let life = &r.self_effects["life_recoup"];
    approx(r.self_effects["recoup"]["recovery_mult"], 107.);
    approx(life["cold_taken_pct"], 25.);
    approx(life["fire_taken_pct"], 30.);
    approx(life["physical_prevented_pct"], 8.);
    approx(life["deflected_bonus_pct"], 20.);
    assert!(!life.contains_key("physical_taken_pct"));
    approx(r.self_effects["es_recoup"]["physical_taken_pct"], 13.);
    approx(r.self_effects["es_recoup"]["any_taken_pct"], 3.);

    let mut b = passive_build(
        "scale",
        &[("aura_effect_+%", 25.), ("ailment_threshold_+%", 30.)],
    );
    b.base_life = 1000.;
    b.active_buffs = ["WarmthPlayer", "DreadBannerPlayer"]
        .map(common::level_20)
        .into();
    b.active_buff_qualities
        .push(common::level_20("WarmthPlayer"));
    activate(&mut b, ConditionKey::BannerPlanted);
    let expected = [
        (LifeRecoup, 37.),
        (ManaRecoup, 18.),
        (LifeRegen, 50.),
        (AilmentThreshold, 500. * 1.3 * 1.75),
    ];
    let r = assert_pack(b, expected);
    approx(r.self_effects["recoup"]["recovery_mult"], 175.);
}

#[test]
fn defensive_auras_round_each_grant_and_share_resistance_with_nearby_companions() {
    let mut b = passive_build(
        "auras",
        &[
            ("aura_effect_+%", 20.),
            ("banner_aura_effect_+%", 15.),
            ("base_banner_resist_all_elements_%_to_apply", 25.),
            ("base_fire_damage_resistance_%", 80.),
            ("companion_chaos_resistance_%", 30.),
        ],
    );
    b.base_life = 1000.;
    b.has_squire = true;
    let banner = "DreadBannerPlayer";
    b.active_buffs = vec![(banner.into(), 19), ("PurityOfLightningPlayer".into(), 18)];
    b.meta_links.insert(
        banner.into(),
        ("EnduringLegacyReservationPlayer".into(), 18),
    );
    // 135% * 48% gives 2.592 maximum resistance and 38.88% more threshold.
    // The separate lightning aura gives 39 * 120% = 46.8.
    let player = [
        (FireRes, 78.),
        (ColdRes, 16.),
        (LightningRes, 63.),
        (AilmentThreshold, 695.),
    ];
    assert_pack(b.clone(), player);
    assert_pack(
        b.clone(),
        [(MinionElemResist, 30.), (MinionChaosResist, 30.)],
    );
    activate(&mut b, ConditionKey::CompanionInPresence);
    assert_pack(
        b.clone(),
        [
            (MinionElemResist, (46. + 46. + 78.) / 3.),
            (MinionChaosResist, 30.),
        ],
    );
    assert_pack(b, player);
}

#[test]
fn resistance_modifiers_transfer_before_penalties_and_individual_caps() {
    for (fire, expected) in [
        (-20., [-70., -60., -60., 0.]),
        (160., [77., 30., 30., 0.]),
        (300., [77., 77., 77., 0.]),
    ] {
        let resists = [
            ("base_fire_damage_resistance_%", fire),
            ("base_maximum_fire_damage_resistance_%", 2.),
            ("base_resist_all_elements_%", 10.),
            ("minion_fire_damage_resistance_%", 20.),
        ];
        let mut b = passive_build("resists", &resists);
        b.scenario.base_resistance_penalty = -60.;
        b.allocated_passives = vec![57959, 48537];
        let keys = [FireRes, ColdRes, LightningRes, ChaosRes];
        let m = complete_metrics(pack_eval(b, &keys));
        assert_eq!(keys.map(|k| m[&k]), expected);
    }

    // Uncapped resistance scaling uses post-transfer pre-cap totals, clamps negative uncapped
    // resists at zero, and keeps Chaos Inoculation immunity distinct from uncapped chaos resist.
    let uncapped_mods = [
        ("armour_increased_by_uncapped_fire_resistance", 1.),
        ("energy_shield_increased_by_uncapped_cold_resistance", 1.),
        (
            "evasion_rating_increased_by_uncapped_lightning_resistance",
            1.,
        ),
        (
            "ailment_threshold_increased_by_uncapped_chaos_resistance",
            1.,
        ),
    ];
    let make = |fire, cold, chaos, ci| {
        let mut b = passive_build("uncapped", &uncapped_mods);
        b.base_life = 1000.;
        b.base_armour = 100.;
        b.base_es = 100.;
        b.base_evasion = 100.;
        b.scenario.base_resistance_penalty = -60.;
        b.allocated_passives = vec![57959, 48537];
        add_passives(
            &mut b,
            "res",
            &[
                ("base_fire_damage_resistance_%", fire),
                ("base_cold_damage_resistance_%", cold),
                ("base_resist_all_elements_%", 10.),
                ("base_chaos_damage_resistance_%", chaos),
                ("keystone_chaos_inoculation", f64::from(u8::from(ci))),
            ],
        );
        b
    };
    // Coal Stoker transfers 50% of Fire (+150%) to Cold/Lightning: uncapped [250, 120, 100, 40].
    assert_pack(
        make(300., 20., 40., false),
        [
            (Armour, 350.),
            (MaxEs, 220.),
            (Evasion, 200.),
            (AilmentThreshold, 700.),
        ],
    );
    // Negative uncapped elemental resists clamp at 0%; CI immunity does not add 100% uncapped chaos.
    assert_pack(
        make(0., 0., 0., true),
        [
            (ChaosRes, 100.),
            (Armour, 100.),
            (MaxEs, 100.),
            (Evasion, 100.),
            (AilmentThreshold, 500.),
        ],
    );
}

#[test]
fn armour_shares_apply_only_to_their_damage_type() {
    let mut b = passive_build("shares", &[("base_armour_%_applies_to_chaos_damage", 50.)]);
    b.base_armour = 10_000.;
    b.scenario.enemy_hit_damage = Some([0., 0., 0., 0., 1000.]);
    for (full, armour) in [(0., 5000.), (1., 15_000.)] {
        let mut state = b.clone();
        add_stat(
            &mut state,
            "full",
            "base_armour_applies_to_chaos_damage",
            full,
        );
        let max_hit = (1000. + (1e6_f64 + 400. * armour).sqrt()) / 2.;
        let expected = [
            (FireMaxHit, 1000.),
            (ChaosMaxHit, max_hit),
            (Ehp, 1000. + armour / 10.),
        ];
        assert_values(state, expected);
    }
}

#[test]
fn low_resistance_and_life_conversion_use_the_character_resistance() {
    let resists = [
        ("base_resist_all_elements_%", 50.),
        ("lightning_resistance_does_not_apply_to_lighting_damage", 1.),
        (
            "x%_of_armour_applies_to_elemental_damage_per_elemental_resistance_below_50%",
            20.,
        ),
        ("base_chaos_damage_resistance_%", 50.),
        ("you_are_cursed_with_despair", 1.),
        (
            "maximum_life_%_to_convert_to_twice_as_much_armour_per_1%_chaos_resistance",
            1.,
        ),
    ];
    let mut b = passive_build("resists", &resists);
    b.base_armour = 10_000.;
    // Despair leaves 20% chaos resistance. Ignoring lightning mitigation keeps the panel stat.
    let expected = [
        (MaxLife, 800.),
        (Armour, 10_400.),
        (LightningRes, 50.),
        (ChaosRes, 20.),
        (FireMaxHit, 1600.),
        (LightningMaxHit, 800.),
    ];
    assert_values(b.clone(), expected);
    // Player panel resistance floors at -200% even when raw negative sources go lower.
    let mut neg = passive_build(
        "doryani_floor",
        &[
            ("base_lightning_damage_resistance_%", -190.),
            ("lightning_resistance_does_not_apply_to_lighting_damage", 1.),
        ],
    );
    neg.scenario.base_resistance_penalty = -60.;
    assert_values(neg, [(LightningRes, -200.), (LightningMaxHit, 1000.)]);
    // Convert 20% to double Armour and share the same 1000 base Life with ES.
    let es = "maximum_life_%_to_convert_to_maximum_energy_shield";
    let scaling = [
        ("maximum_life_+%", 50.),
        ("physical_damage_reduction_rating_+%", 25.),
    ];
    add_passives(&mut b, "scale", &scaling);
    for (pct, life, armour, shield) in [(30., 750., 13_000., 300.), (105., 1., 12_900., 840.)] {
        let mut state = b.clone();
        add_stat(&mut state, "split", es, pct);
        assert_values(state, [(MaxLife, life), (Armour, armour), (MaxEs, shield)]);
    }
}

#[test]
fn no_resistance_and_max_resistance_override_follow_element_scopes() {
    // Veil of the Night zeroes elemental panel + mitigation resistances without touching Chaos.
    let mut veil = passive_build(
        "veil",
        &[
            ("base_resist_all_elements_%", 80.),
            ("base_chaos_damage_resistance_%", 25.),
            ("your_elemental_resistances_do_not_exist", 1.),
            (
                "support_seraphs_heart_enemy_hits_%_chance_to_treat_all_resistances_as_90%",
                100.,
            ),
            ("enemies_in_presence_lightning_resist_equal_to_yours", 1.),
        ],
    );
    veil.spell_base = Some(spell(&[DamageType::Lightning], 100.));
    veil.scenario.base_resistance_penalty = -60.;
    veil.scenario.enemy_resists = [0., 0., 0., 50., 0.];
    assert_values(
        veil,
        [
            (FireRes, 0.),
            (ColdRes, 0.),
            (LightningRes, 0.),
            (ChaosRes, 25.),
            (FireMaxHit, 1000.),
            (ChaosMaxHit, 10_000.),
            (MainHandAvgHit, 100.), // enemy lightning res matches 0%
        ],
    );

    // Sibling lightning-only no-resistance zeroes only Lightning.
    let mut no_lit = passive_build(
        "no_lit",
        &[
            ("base_resist_all_elements_%", 50.),
            ("your_lightning_resistance_does_not_exist", 1.),
        ],
    );
    no_lit.scenario.base_resistance_penalty = 0.;
    assert_values(no_lit, [(FireRes, 50.), (ColdRes, 50.), (LightningRes, 0.)]);

    // Loreweave overrides max resistances to 63% across Fire/Cold/Lightning/Chaos while CI keeps 100%.
    let mut loreweave = passive_build(
        "loreweave",
        &[
            ("base_resist_all_elements_%", 160.),
            ("base_chaos_damage_resistance_%", 80.),
            ("additional_maximum_all_elemental_resistances_%", 5.),
            ("override_maximum_damage_resistance_%", 63.),
        ],
    );
    loreweave.scenario.base_resistance_penalty = -60.;
    let ordinary = assert_values(
        loreweave.clone(),
        [
            (FireRes, 63.),
            (ColdRes, 63.),
            (LightningRes, 63.),
            (ChaosRes, 63.),
        ],
    );
    let sheet = "chaos_resistance_before_immunity_pct";
    assert!(!ordinary.skill_use.contains_key(sheet));
    add_stat(&mut loreweave, "ci", "keystone_chaos_inoculation", 1.);
    let immune = assert_values(loreweave, [(FireRes, 63.), (ChaosRes, 100.)]);
    approx(immune.skill_use[sheet], 63.);
    for chaos in [-5., 0., 21.] {
        let b = passive_build(
            "ci",
            &[
                ("base_chaos_damage_resistance_%", chaos),
                ("keystone_chaos_inoculation", 1.),
            ],
        );
        let report = assert_values(b, [(ChaosRes, 100.), (MaxLife, 1.)]);
        approx(report.skill_use[sheet], chaos);
    }
}

#[test]
fn spirit_from_body_armour_rounds_each_defence_and_keeps_non_equipment_grants() {
    let ev = "+1_spirit_per_X_evasion_rating_on_body_armour";
    let es = "+1_spirit_per_X_energy_shield_on_body_armour";
    let mut b = passive_build(
        "base",
        &[
            ("base_spirit", 100.),
            (ev, 20.),
            (es, 8.),
            ("global_armour_evasion_energy_shield_+%", 100.),
        ],
    );
    b.skip_base_implicits = true;
    equip_armour(&mut b, SlotKind::Armour, BODY_ARMOUR, [0., 219., 103., 0.]);
    b.packets.push(common::jewellery(
        "amulet",
        &[("base_spirit", 30.), ("spirit_+%", 20.)],
    ));
    b.packets.push(common::item_pkt(
        "jewel",
        SlotKind::Jewel,
        &[("base_spirit", 5., false)],
    ));
    b.packets
        .push(common::jewellery("ring", &[("base_spirit", -10.)]));
    // 10 from Evasion and 12 from ES, before global defence multipliers.
    assert_pack(b.clone(), [(Spirit, 147. * 1.2)]);
    add_stat(
        &mut b,
        "restricted",
        "cannot_gain_spirit_from_equipment",
        1.,
    );
    assert_pack(b.clone(), [(Spirit, 117.)]);
    add_stat(&mut b, "invalid", ev, 0.);
    common::assert_rejected_stat(&pack_eval(b, &[Spirit]), "unexecuted_mod_key", ev);
}

#[test]
fn armour_grants_use_equipped_totals_before_character_multipliers() {
    let shield = "Metadata/Items/Armours/Shields/FourShieldStr1";
    let gear = [
        (
            "allies_in_your_presence_gain_armour_and_evasion_rating_equal_to_%_of_respective_stats_from_your_armour_items",
            25.,
        ),
        (
            "base_body_armour_permyriad_to_gain_as_physical_thorns_damage",
            500.,
        ),
        ("thorns_damage_+%", 20.),
        ("add_%_base_armour_on_equipment_to_stun_threshold", 25.),
        ("evasion_rating_%_to_gain_as_ailment_threshold", 25.),
        ("ward_+_per_armour_and_evasion_rating_on_body_armour", 1.),
        ("ward_+_per_maximum_energy_shield_on_body_armour", 2.),
        (
            "gain_%_of_armour_on_equipped_items_as_guard_for_8_seconds_every_8_seconds",
            10.,
        ),
        ("global_armour_evasion_energy_shield_+%", 50.),
        ("vivisection_armour_evasion_energy_shield_+%_final", -20.),
        ("vivisection_spirit_+%_final", -15.),
        ("base_spirit", 100.),
        (
            "recover_%_of_evasion_rating_on_equipped_items_as_life_over_4_seconds_when_you_deflect",
            2.,
        ),
        ("double_evasion_rating_while_sprinting", 1.),
        (
            "energy_shield_recharge_delay_+_ms_if_all_equipped_armour_items_grant_energy_shield",
            -300.,
        ),
        (
            "movement_speed_+%_if_all_equipped_armour_items_grant_evasion",
            5.,
        ),
    ];
    let mut b = passive_build("gear", &gear);
    b.base_armour = 100.;
    b.skip_base_implicits = true;
    assert_values(b.clone(), [(MovementSpeed, 100.), (EsRechargeDelay, 4.)]);
    equip_armour(
        &mut b,
        SlotKind::Armour,
        BODY_ARMOUR,
        [400., 200., 100., 0.],
    );
    // Each row compares the chest alone with the shield and sprinting active.
    let cases = [
        (Armour, 600., 744.),
        (Evasion, 240., 480.),
        (StunThreshold, 1100., 1130.),
        (AilmentThreshold, 560., 620.),
        (GuardPool, 40., 52.),
        (EsRechargeDelay, 3.7, 4.),
        (MovementSpeed, 96. * 1.05, 93. * 1.5),
        (MaxEs, 120., 120.),
        (MaxWard, 160., 160.),
        (ThornsDamage, 24., 24.),
        (Spirit, 85., 85.),
    ];
    let run = |b| checked(pack_eval(b, &cases.map(|(metric, ..)| metric)));
    let solo = run(b.clone());
    // Spiked Plates adds 100% to the existing 20% increased Thorns only.
    let mut plates = b.clone();
    plates.allocated_passives.push(20195);
    assert_pack(plates, [(CombinedDps, 225.), (ThornsDamage, 44.)]);
    let grants = [
        (
            "allies_in_your_presence_gain_armour_equal_to_%_of_the_total_armour_on_your_equipped_armour_items",
            5.,
        ),
        (
            "allies_in_your_presence_gain_evasion_rating_equal_to_%_of_the_total_evasion_rating_on_your_equipped_armour_items",
            10.,
        ),
    ];
    add_passives(&mut b, "separate", &grants);
    activate(&mut b, ConditionKey::Sprinting);
    equip_armour(&mut b, SlotKind::Shield, shield, [120., 0., 0., 0.]);
    let held = run(b);
    for r in [&solo, &held] {
        approx(r.skill_use["base_life_over_4s_on_deflect"], 4.);
    }
    for (metric, chest, both) in cases {
        approx(solo.metrics[&metric], chest);
        approx(held.metrics[&metric], both);
    }
    for (key, chest, both) in [("ally_armour", 100., 156.), ("ally_evasion", 50., 70.)] {
        approx(solo.skill_use[key], chest);
        approx(held.skill_use[key], both);
    }
}

#[test]
fn prior_hit_history_never_becomes_guard_or_armour_on_the_current_hit() {
    use pobr_core::ScenarioVar as V;
    let id = "BarkskinPlayer";
    let mut b = BuildSpec {
        base_armour: 100.,
        base_es: 1000.,
        skip_base_implicits: true,
        allocated_passives: vec![60095],
        active_buffs: vec![common::level_20(id)],
        ..passive_build("armour", &[("global_armour_evasion_energy_shield_+%", 50.)])
    };
    equip_armour(&mut b, SlotKind::Armour, BODY_ARMOUR, [400., 0., 0., 0.]);
    link_buff(&mut b, id, "ProlongedDurationSupportPlayerTwo");
    set_physical_hit(&mut b, 600.);
    let run = |b: &BuildSpec| pack_eval(b.clone(), &[Armour, GuardPool]);
    let before = checked(run(&b));
    approx(before.metrics[&Armour], 750.);
    approx(before.metrics[&GuardPool], 0.);
    approx(before.buff_stats[id]["duration_seconds"], 8.1);
    approx(before.buff_stats[id]["barkskin_armour_cap"], 400.);
    approx(before.buff_stats[id]["barkskin_armour_gained"], 0.);
    // Neither current missing ES nor having blocked recently proves a previous loss amount.
    activate(&mut b, ConditionKey::BlockedRecently);
    set_var(&mut b, V::MissingEnergyShieldPct, 50.);
    b.active_buff_qualities.push(common::level_20(id));
    let after = checked(run(&b));
    assert_eq!(after.metrics, before.metrics);
    approx(after.buff_stats[id]["barkskin_armour_gained"], 0.);
}

#[test]
fn a_single_barrier_covers_only_eligible_hit_damage() {
    let id = "SorceryWardPlayer";
    let mut b = BuildSpec {
        active_buffs: vec![common::level_20(id)],
        base_armour: 1000.,
        ..Default::default()
    };
    b.scenario.incoming_chaos_hit = 600.;
    for (all, fire, ehp) in [
        (0., 500., 1300.),
        (0., 100., 1000. / 0.9),
        (1., 100., 1300.),
    ] {
        let mut state = b.clone();
        add_stat(
            &mut state,
            "types",
            "sorcery_ward_applies_to_physical_chaos",
            all,
        );
        state.scenario.enemy_hit_damage = Some([0., fire, 0., 0., 1000. - fire]);
        let expected = [
            (FireMaxHit, 1300.),
            (ChaosMaxHit, 1000. + all * 300.),
            (ChaosLifeTaken, 600. - all * 300.),
            (Ehp, ehp),
            (GuardPool, 0.),
        ];
        let r = assert_pack(state, expected);
        approx(r.buff_stats[id]["barrier_recharge_seconds"], 6.1);
    }

    // Elemental barrier with zero remaining life/ES pool must stay finite (never NaN -> 0 -> INF).
    let mut zero_pool = b.clone();
    set_var(&mut zero_pool, pobr_core::ScenarioVar::MissingLifePct, 100.);
    zero_pool.scenario.enemy_hit_damage = Some([0., 100., 0., 0., 0.]);
    let r_elem = assert_pack(
        zero_pool.clone(),
        [(FireMaxHit, 300.), (PhysMaxHit, 0.), (Ehp, 300.)],
    );
    assert!(r_elem.metrics.values().all(|v| v.is_finite()));
    zero_pool.scenario.enemy_hit_damage = Some([100., 100., 0., 0., 0.]);
    let r_phys = assert_pack(zero_pool, [(Ehp, 0.), (FireMaxHit, 300.), (PhysMaxHit, 0.)]);
    assert!(r_phys.metrics.values().all(|v| v.is_finite()));
}

#[test]
fn the_strongest_guard_only_protects_while_active() {
    let stun_mods = [
        ("gain_X_guard_on_stun", 66.),
        ("gain_X_guard_on_heavy_stun", 300.),
    ];
    let mut b = passive_build("stun", &stun_mods);
    set_physical_hit(&mut b, 600.);
    let run = |b| complete_metrics(eval_build(b, &[GuardPool, PhysMaxHit]));
    activate(&mut b, ConditionKey::HeavyStunnedEnemyRecently);
    let pending = run(b.clone());
    approx(pending[&GuardPool], 300.);
    approx(pending[&PhysMaxHit], 1000.);
    activate(&mut b, ConditionKey::GuardActive);
    approx(run(b)[&PhysMaxHit], 1300.);
}

#[test]
fn nightguard_reserves_mitigated_damage_once_before_energy_shield_and_life() {
    let pools = [
        ("base_spirit", 100.),
        ("maximum_darkness", 5.),
        ("base_fire_damage_resistance_%", 50.),
    ];
    let mut b = passive_build("pools", &pools);
    b.allocated_passives.push(14793);
    b.level = 99;
    b.base_es = 200.;
    b.base_ward = 100.;
    b.scenario.enemy_hit_damage = Some([0., 500., 0., 0., 50.]);
    b.scenario.incoming_chaos_hit = 1200.;
    let metrics = [
        Spirit,
        PhysMaxHit,
        FireMaxHit,
        ChaosMaxHit,
        ChaosEsAbsorbed,
        ChaosLifeTaken,
        GuardPool,
        Ehp,
    ];
    let run = |b| checked(pack_eval(b, &metrics));
    let r = run(b.clone());
    approx(r.metrics[&Spirit], 0.);
    approx(r.metrics[&GuardPool], 0.);
    approx(r.skill_use["max_darkness"], 35.);
    approx(r.skill_use["max_nightguard"], 1090.);
    approx(r.skill_use["nightguard_before_hit"], 1090.);
    approx(r.skill_use["nightguard_reservation_seconds"], 5.);
    approx(r.skill_use["nightguard_reserved_by_hit"], 300.);
    approx(r.metrics[&PhysMaxHit], 2390.);
    approx(r.metrics[&FireMaxHit], 4780.);
    approx(r.metrics[&ChaosMaxHit], 2290.);
    approx(r.metrics[&ChaosEsAbsorbed], 100.);
    approx(r.metrics[&ChaosLifeTaken], 10.);
    b.level = 10;
    add_stat(&mut b, "repeat", "keystone_darkness", 1.);
    b.scenario.chaos_no_double_es_loss = true;
    set_physical_hit(&mut b, 500.);
    let r = run(b);
    approx(r.skill_use["max_nightguard"], 200.);
    approx(r.skill_use["nightguard_reserved_by_hit"], 200.);
    approx(r.metrics[&Ehp], 1500.);
    approx(r.metrics[&ChaosEsAbsorbed], 200.);
    approx(r.metrics[&ChaosLifeTaken], 800.);
}

#[test]
fn nightguard_uses_the_current_reserved_amount_and_active_guard() {
    use pobr_core::ScenarioVar::ReservedNightguard;
    let mut b = passive_build(
        "night",
        &[("keystone_darkness", 1.), ("gain_X_guard_on_stun", 50.)],
    );
    b.level = 20;
    b.scenario.conditions.extend([
        ConditionKey::StunnedEnemyRecently,
        ConditionKey::GuardActive,
    ]);
    b.scenario.incoming_chaos_hit = 400.;
    set_physical_hit(&mut b, 150.);
    let run = |b: &BuildSpec| eval_build(b.clone(), &[PhysMaxHit, ChaosLifeTaken, Spirit]);
    for (reserved, available) in [(300., 0.), (250., 50.), (150., 150.), (0., 300.)] {
        set_var(&mut b, ReservedNightguard, reserved);
        let r = checked(run(&b));
        approx(r.skill_use["nightguard_before_hit"], available);
        approx(
            r.skill_use["nightguard_reserved_by_hit"],
            available.min(100.),
        );
        approx(r.metrics[&PhysMaxHit], 1050. + available);
        approx(r.metrics[&ChaosLifeTaken], 350. - available);
    }
    b.scenario.conditions.remove(&ConditionKey::GuardActive);
    approx(run(&b).skill_use["nightguard_reserved_by_hit"], 150.);
    for amount in [-1., 301.] {
        set_var(&mut b, ReservedNightguard, amount);
        let r = run(&b);
        assert_reason(&r, "invalid_event_input");
        approx(r.metrics[&PhysMaxHit], 1000.);
    }
    b.scenario.vars.remove(&ReservedNightguard);
    approx(run(&b).skill_use["nightguard_before_hit"], 300.);
    add_stat(&mut b, "mana", "keystone_mana_shield", 1.);
    let r = run(&b);
    assert_reason(&r, "unmodeled_nightguard_mana_order");
    assert!(!r.skill_use.contains_key("nightguard_reserved_by_hit"));
    approx(r.metrics[&PhysMaxHit], 1300.);
    b.packets = vec![passive_pkt(
        "other",
        &[("spirit_does_not_exist", 1.), ("base_spirit", 100.)],
    )];
    let r = checked(run(&b));
    assert!(!r.skill_use.contains_key("max_nightguard"));
    approx(r.metrics[&Spirit], 0.);
    approx(r.metrics[&PhysMaxHit], 1000.);
}

#[test]
fn ailment_and_freeze_thresholds_keep_their_own_pools() {
    let thresholds = [
        ("add_%_maximum_energy_shield_to_stun_threshold", 50.),
        ("add_%_maximum_energy_shield_to_ailment_threshold", 25.),
        ("add_%_maximum_energy_shield_to_freeze_threshold", 10.),
        ("ailment_threshold_+%", 20.),
        ("freeze_threshold_+%", 50.),
    ];
    let mut b = passive_build("thresholds", &thresholds);
    b.base_life = 2000.;
    b.base_es = 400.;
    b.base_mana = 800.;
    let mut mana = b.clone();
    add_stat(
        &mut mana,
        "will",
        "keystone_add_mana_to_thresholds_instead_of_energy_shield",
        1.,
    );
    for (state, stun, ailment) in [(b, 2200., 1320.), (mana, 2400., 1440.)] {
        let expected = [
            (StunThreshold, stun),
            (AilmentThreshold, ailment),
            (FreezeThreshold, (ailment + 40.) * 1.5),
        ];
        assert_values(state, expected);
    }
}

#[test]
fn unwavering_stance_changes_stun_rules_and_only_the_inherent_sprint_bonus() {
    let mut b = evasion_build(4000., Some(1000.));
    add_stat(&mut b, "boots", "base_movement_velocity_+%", 20.);
    add_stat(&mut b, "sprint", "sprint_movement_speed_+%", 10.);
    for (stance, sprint, speed) in [
        (false, false, 120.),
        (false, true, 180.),
        (true, false, 120.),
        (true, true, 155.),
    ] {
        let mut state = with_condition(&b, ConditionKey::Sprinting, sprint);
        if stance {
            state.allocated_passives.push(14540);
        }
        let expected = [
            (EvadeChance, 47.5),
            (StunThreshold, 1000.),
            (MovementSpeed, speed),
        ];
        let r = assert_pack(state, expected);
        assert_eq!(
            stun_effect(&r, "light_stun_chance_mult"),
            stance.then_some(0.)
        );
        assert_eq!(
            stun_effect(&r, "heavy_stun_buildup_mult"),
            (stance && sprint).then_some(35.)
        );
    }
}

#[test]
fn ailment_immunities_count_distinct_kinds_and_keep_other_protections_separate() {
    let protections = [
        ("base_cannot_be_chilled_or_frozen", 1.),
        ("base_cannot_be_ignited", 0.),
        ("immune_to_hinder", 1.),
        ("cannot_be_inflicted_by_corrupted_blood", 1.),
        ("elemental_resistance_cannot_be_lowered_by_curses", 1.),
    ];
    let mut b = passive_build("protection", &protections);
    b.allocated_passives = vec![64770, 34617, 58894, 56388, 56112, 42347];
    add_stat(&mut b, "overlap", "base_cannot_be_frozen", 1.);
    activate(&mut b, ConditionKey::BannerPlanted);
    let r = assert_pack(b.clone(), [(SelfImmunityCount, 3.)]);
    approx(
        r.self_effects["curse"]["elemental_resistance_penalty_mult"],
        0.,
    );
    for kind in [
        "chill",
        "freeze",
        "electrocute",
        "blind",
        "corrupted_blood",
        "hinder",
        "exposure",
    ] {
        approx(r.self_effects[kind]["immune"], 1.);
    }
    for kind in ["ignite", "bleed", "poison"] {
        let row = &r.self_effects[kind];
        assert!(!row.contains_key("immune"));
        approx(row["removed_on_banner_placement"], 1.);
        assert_eq!(row.contains_key("removed_on_warcry"), kind == "ignite");
    }
    activate(&mut b, ConditionKey::Shapeshifted);
    let r = assert_pack(b, [(SelfImmunityCount, 4.)]);
    approx(r.self_effects["maim"]["immune"], 1.);
    approx(r.self_effects["bleed"]["immune"], 1.);
}

#[test]
fn overlapping_immunities_keep_their_own_conditions() {
    use ConditionKey::*;
    let immunities = [
        ("base_cannot_be_chilled_or_frozen", 1.),
        ("cannot_be_shocked_or_ignited_while_moving", 1.),
        (
            "immune_to_elemental_ailments_while_you_have_arcane_surge",
            1.,
        ),
        ("cannot_be_poisoned_while_bleeding", 1.),
    ];
    let mut b = passive_build("gear", &immunities);
    for (state, count) in [
        (DodgeRolledRecently, 2.),
        (Sprinting, 4.),
        (ArcaneSurge, 5.),
        (WhileBleeding, 6.),
    ] {
        activate(&mut b, state);
        assert_values(b.clone(), [(SelfImmunityCount, count)]);
    }
    let unknown = "immune_to_bleeding_while_unknown";
    add_stat(&mut b, "unknown", unknown, 1.);
    let r = eval_build(b, &[SelfImmunityCount]);
    common::assert_rejected_stat(&r, "unmapped_stat_id", unknown);
    approx(r.metrics[&SelfImmunityCount], 6.);
}

#[test]
fn reflected_blind_expires_and_respects_full_life_immunity() {
    use pobr_core::ScenarioVar::SecondsSinceBlindingTarget;
    let mut b = common::physical(100.);
    b.allocated_passives = vec![25619, 29527, 58426];
    b.base_evasion = 100.;
    b.scenario.enemy_evasion = Some(5000.);
    add_stat(&mut b, "accuracy", "accuracy_rating", 466.);
    add_stat(&mut b, "presence", "enemies_in_presence_are_blinded", 1.);
    // Both ratings lose 30% on reflection. Presence alone lowers only the enemy's.
    for (age, full, missing, hit, evasion) in [
        (4., false, None, 61., 100.),
        (3.99, false, None, 50., 70.),
        (3.99, true, None, 61., 100.),
        (3.99, false, Some(0.), 61., 100.),
        (3.99, true, Some(1.), 50., 70.),
    ] {
        let mut b = with_condition(&b, ConditionKey::OnFullLife, full);
        set_var(&mut b, SecondsSinceBlindingTarget, age);
        if let Some(pct) = missing {
            set_var(&mut b, pobr_core::ScenarioVar::MissingLifePct, pct);
        }
        let r = assert_pack(b, [(MainHandAvgHit, hit), (Evasion, evasion)]);
        assert_eq!(
            r.self_effects.contains_key("blind"),
            missing.map_or(full, |v| v == 0.)
        );
    }
}

#[test]
fn self_blind_and_inverted_blind_scale_evasion_and_accuracy() {
    use pobr_core::ScenarioVar::SecondsSinceBlindingTarget;
    let mut base = common::physical(100.);
    base.base_evasion = 1000.;
    base.scenario.enemy_evasion = Some(5000.);
    add_stat(&mut base, "accuracy", "accuracy_rating", 466.);
    add_stat(&mut base, "gain", "evasion_rating_%_to_gain_as_armour", 25.);
    // Blind modifies both ratings after base Evasion has granted Armour.
    for (blind, invert, immune, hit, evasion) in [
        (false, false, false, 50., 1000.),
        (false, true, false, 50., 1000.),
        (true, false, false, 43., 800.),
        (true, true, false, 56., 1200.),
        (true, true, true, 50., 1000.),
    ] {
        let mut b = base.clone();
        if blind {
            add_stat(
                &mut b,
                "blind",
                "blind_from_sightless_conviction_unique",
                1.,
            );
        }
        if invert {
            add_stat(&mut b, "invert", "effects_from_blinded_are_inverted", 1.);
        }
        if immune {
            add_stat(&mut b, "immune", "cannot_be_blinded", 1.);
        }
        assert_values(
            b,
            [(MainHandAvgHit, hit), (Evasion, evasion), (Armour, 250.)],
        );
    }

    // Stronger reflected Blind expires after four seconds. Full-life immunity suppresses both.
    let mut combined = base;
    add_passives(
        &mut combined,
        "inverted",
        &[
            ("blind_from_sightless_conviction_unique", 1.),
            ("effects_from_blinded_are_inverted", 1.),
        ],
    );
    combined.allocated_passives = vec![25619, 29527, 58426];
    for (age, full, hit, evasion) in [
        (3.99, false, 69., 1300.),
        (4., false, 56., 1200.),
        (3.99, true, 61., 1000.),
    ] {
        let mut b = with_condition(&combined, ConditionKey::OnFullLife, full);
        set_var(&mut b, SecondsSinceBlindingTarget, age);
        assert_pack(
            b,
            [(MainHandAvgHit, hit), (Evasion, evasion), (Armour, 250.)],
        );
    }
}

#[test]
fn blind_flags_require_the_player_and_blind_context() {
    use pobr_core::{AggMode, FlagId, ModKey, TagMask, TargetSel};
    for flag in [
        FlagId::ReflectBlind,
        FlagId::SelfBlind,
        FlagId::InvertSelfBlind,
    ] {
        let key = ModKey::Flag(flag);
        assert!(key.is_executed_on(TargetSel::Player, AggMode::Flag, TagMask::BLIND));
        assert!(!key.is_executed_on(TargetSel::Player, AggMode::Flag, TagMask::NONE));
        assert!(!key.is_executed_on(TargetSel::Player, AggMode::Base, TagMask::BLIND));
        for target in [
            TargetSel::Minion,
            TargetSel::Enemy,
            TargetSel::SelfItem,
            TargetSel::BuffOwner,
            TargetSel::AlliesInPresence,
        ] {
            assert!(!key.is_executed_on(target, AggMode::Flag, TagMask::BLIND));
        }
    }
}

#[test]
fn being_unaffected_suppresses_only_matching_effects_during_the_action() {
    let mut b = BuildSpec {
        allocated_passives: vec![23362, 10169],
        base_armour: 100.,
        ..Default::default()
    };
    activate(&mut b, ConditionKey::DodgeRolledRecently);
    activate(&mut b, ConditionKey::WhileBleeding);
    let r = checked(pack_eval(b.clone(), &[SelfImmunityCount, Armour]));
    approx(r.metrics[&Armour], 150.);
    approx(r.self_effects["bleed"]["effect_mult"], 0.);
    approx(r.self_effects["chill"]["effect_mult"], 75.);
    assert!(!r.self_effects.contains_key("poison"));
    add_stat(&mut b, "protection", "unaffected_by_damaging_ailments", 1.);
    activate(&mut b, ConditionKey::DodgeRolling);
    let r = assert_pack(b, [(SelfImmunityCount, 0.)]);
    for kind in ["chill", "ignite", "bleed", "poison"] {
        approx(r.self_effects[kind]["effect_mult"], 0.);
    }
    assert!(!r.self_effects.contains_key("freeze"));
}

#[test]
fn light_stun_prevention_checks_the_event_and_is_not_ailment_immunity() {
    use ConditionKey::*;
    let stun_mods = [
        (
            "cannot_be_light_stunned_if_you_have_been_stunned_recently",
            1.,
        ),
        ("cannot_be_light_stunned_while_attacking", 1.),
        ("cannot_be_light_stunned_while_channelling", 1.),
    ];
    let sprint = passive_build("sprint", &[("cannot_be_heavy_stunned_while_sprinting", 1.)]);
    for on in [false, true] {
        let r = assert_values(
            with_condition(&sprint, Sprinting, on),
            [(SelfImmunityCount, 0.)],
        );
        assert_eq!(stun_effect(&r, "heavy_stun_immune"), on.then_some(1.));
        assert_eq!(stun_effect(&r, "light_stun_chance_mult"), None);
    }
    let b = passive_build("stun", &stun_mods);
    for event in [
        BeenHitRecently,
        StunnedRecently,
        HeavyStunnedRecently,
        Attacking,
        Channelling,
    ] {
        let r = assert_values(with_condition(&b, event, true), [(SelfImmunityCount, 0.)]);
        assert_eq!(
            stun_effect(&r, "light_stun_chance_mult"),
            (event != BeenHitRecently).then_some(0.)
        );
    }
}

#[test]
fn avoiding_stuns_does_not_change_the_damage_threshold() {
    let avoidance = [
        ("base_avoid_stun_%", 20.),
        ("avoid_stun_%_while_channelling", 50.),
        ("avoid_stun_%_for_4_seconds_on_kill", 40.),
        ("stun_threshold_+%_while_channelling", 25.),
    ];
    let b = passive_build("avoid", &avoidance);
    for (channel, age, avoid, threshold) in [
        (false, 5., 20., 1000.),
        (true, 4., 70., 1250.),
        (true, 3.9, 100., 1250.),
    ] {
        let mut state = with_condition(&b, ConditionKey::Channelling, channel);
        set_var(&mut state, pobr_core::ScenarioVar::SecondsSinceKill, age);
        let r = assert_values(
            state,
            [(StunThreshold, threshold), (SelfAilmentAvoidance, 0.)],
        );
        approx(r.self_effects["stun"]["avoidance_pct"], avoid);
    }
}

#[test]
fn flat_hit_adjustments_follow_the_mitigated_type_and_hit_kind() {
    let taken = [
        ("base_cold_damage_resistance_%", 50.),
        ("damage_taken_+%", 25.),
        ("physical_attack_damage_taken_+", -5.),
        ("physical_ranged_attack_damage_taken_+", -10.),
    ];
    let mut b = passive_build("taken", &taken);
    b.base_mana = 1000.;
    b.active_buffs.push(common::level_20("SirensScalesPlayer"));
    b.scenario.enemy_hit_damage = Some([300., 0., 400., 0., 0.]);
    // The buff removes 61 from each eligible channel. Cold resistance applies first.
    for (projectile, extra) in [(false, 0.), (true, 15.)] {
        let hit = with_condition(&b, ConditionKey::IncomingProjectileAttack, projectile);
        let expected = [
            (Ehp, 700_000. / ((239. - extra + 139.) * 1.25)),
            (PhysMaxHit, 861. + extra),
            (ColdMaxHit, 1722.),
            (FireMaxHit, 800.),
            (ManaRegen, 40. - 1023. / 60.),
        ];
        assert_pack(hit, expected);
    }
}

#[test]
fn incoming_hit_kind_selects_armour_separately_from_critical_damage() {
    use pobr_core::ScenarioVar::IncomingCritBonus;
    let armour_mods = [
        ("defend_with_%_armour_against_critical_strikes", 200.),
        ("defend_with_%_armour_against_ranged_attacks", 120.),
        ("base_self_critical_strike_multiplier_-%", 50.),
        ("base_enemy_critical_strike_chance_+%_against_self", 30.),
    ];
    let mut b = passive_build("armour", &armour_mods);
    b.base_armour = 10_000.;
    set_physical_hit(&mut b, 1000.);
    let run = |b| eval_build(b, &[Armour, CritDamageReduction, Ehp, FireMaxHit]);
    for (projectile, bonus, armour, multiplier) in [
        (false, None, 10_000., 1.),
        (true, None, 12_000., 1.),
        (false, Some(0.), 20_000., 1.),
        (false, Some(100.), 20_000., 1.5),
    ] {
        let mut state = with_condition(&b, ConditionKey::IncomingProjectileAttack, projectile);
        if let Some(value) = bonus {
            set_var(&mut state, IncomingCritBonus, value);
        }
        let r = checked(run(state));
        approx(r.metrics[&Armour], armour);
        assert_eq!(
            r.skill_use.get("armour_before_hit_modifiers").copied(),
            (armour != 10_000.).then_some(10_000.)
        );
        approx(r.metrics[&CritDamageReduction], 50.);
        approx(r.skill_use["enemy_crit_chance_mult"], 130.);
        approx(r.metrics[&FireMaxHit], 1000. / multiplier);
        let hit = 1000. * multiplier;
        approx(
            r.metrics[&Ehp],
            1000. * (1. + armour / (10. * hit)) / multiplier,
        );
    }
    set_var(&mut b, IncomingCritBonus, -1.);
    assert_reason(&run(b.clone()), "invalid_event_input");
    set_var(&mut b, IncomingCritBonus, 100.);
    let mut both = b.clone();
    activate(&mut both, ConditionKey::IncomingProjectileAttack);
    for _ in 0..2 {
        let r = run(both.clone());
        assert_reason(&r, "unverified_armour_overlap");
        approx(r.metrics[&Armour], 20_000.);
        both.packets[0].slots.reverse();
    }
    add_stat(
        &mut b,
        "safe",
        "self_take_no_extra_damage_from_critical_strikes",
        1.,
    );
    let r = checked(run(b));
    approx(r.metrics[&CritDamageReduction], 100.);
    approx(r.metrics[&Ehp], 3000.);
}

#[test]
fn primary_attributes_settle_once_before_pools_and_accuracy() {
    let mut ranger = passive_build("attributes", &[("additional_intelligence", 5.)]);
    ranger.class_name = "Ranger".into();
    assert_values(
        ranger,
        [(Strength, 7.), (Dexterity, 15.), (Intelligence, 12.)],
    );

    // At 13% increased, 49/50/51 points become 55.37/56.50/57.63.
    for (base, points, hit) in [(49., 55., 76.), (50., 57., 77.), (51., 58., 78.)] {
        let mut b = common::physical(100.);
        b.level = 1;
        b.scenario.enemy_evasion = Some(700.);
        let stats = [
            ("additional_all_attributes", base),
            ("all_attributes_+%", 13.),
        ];
        add_passives(&mut b, "attributes", &stats);
        assert_values(
            b,
            [
                (Strength, points),
                (Dexterity, points),
                (Intelligence, points),
                (MaxLife, 1000. + 2. * points),
                (MaxMana, 300. + 2. * points),
                (MainHandAvgHit, hit),
            ],
        );
    }
}

#[test]
fn defence_conditions_use_current_es_and_the_final_life_pool() {
    let shield_mods = [
        ("additional_strength", 50.),
        ("stun_threshold_+_per_strength", 3.),
        ("recover_%_of_maximum_life_on_block", 4.),
        ("defend_with_%_armour_while_you_have_energy_shield", 180.),
    ];
    let mut b = passive_build("shield", &shield_mods);
    b.base_es = 100.;
    b.base_armour = 1000.;
    for (missing, armour) in [(99., 1800.), (100., 1000.)] {
        set_var(
            &mut b,
            pobr_core::ScenarioVar::MissingEnergyShieldPct,
            missing,
        );
        assert_values(
            b.clone(),
            [(StunThreshold, 1250.), (LifeOnBlock, 44.), (Armour, armour)],
        );
    }
}

#[test]
fn evasion_absent_accuracy_is_honest_and_exact_with_explicit_accuracy() {
    // Missing enemy_accuracy with evasion > 0 must NOT guess; EvadeChance fails honestly.
    let no_acc = evasion_build(5000.0, None);
    let rep = eval_build(no_acc.clone(), &[EvadeChance]);
    assert_reason(&rep, "missing_enemy_accuracy");

    // Unrelated metric on the same build stays complete.
    assert_complete(&eval_build(no_acc, &[MaxLife]));

    let mut glancing = evasion_build(4000., Some(1000.));
    add_passives(
        &mut glancing,
        "luck",
        &[
            ("keystone_glancing_blows", 1.),
            ("base_deflection_rating_%_of_evasion_rating", 100.),
            ("maximum_chance_to_evade_is_40%", 1.),
        ],
    );
    let r = assert_values(glancing, [(EvadeChance, 16.)]);
    let first = 18. / 37.;
    approx(
        r.self_effects["deflection"]["deflect_chance_pct"],
        100. * first * (2. - first),
    );

    // Zero evasion requires no accuracy. A player with evasion has a 95% cap.
    for (evasion, accuracy, expected) in [
        (0., None, 0.),
        (5000., Some(2821.), 95. * 5000. / (5000. + 4. * 2821.)),
        (5000., Some(0.), 95.),
    ] {
        assert_values_eps(
            evasion_build(evasion, accuracy),
            [(EvadeChance, expected, 1e-9)],
        );
    }
}

#[test]
fn evasion_uses_pack_monster_level_accuracy_and_respects_explicit_override() {
    let pack = load_pack();
    let m90 = pack
        .monster_levels
        .iter()
        .find(|m| m.level == 90)
        .expect("level 90 monster row");

    // Explicit enemy_accuracy wins over enemy_level pack lookup.
    for (accuracy, effective) in [(None, f64::from(m90.accuracy)), (Some(1000.), 1000.)] {
        let mut build = evasion_build(5000.0, accuracy);
        build.scenario.enemy_level = Some(90);
        let evade = 95. * 5000. / (5000. + 4. * effective);
        assert_pack_values(&pack, build, [(EvadeChance, evade)]);
    }
}

#[test]
fn enemy_penetration_affects_only_matching_hits_after_the_resistance_cap() {
    use pobr_core::ScenarioVar as V;
    let mut b = passive_build(
        "res",
        &[
            ("base_fire_damage_resistance_%", 120.),
            ("base_cold_damage_resistance_%", 1.),
            ("base_lightning_damage_resistance_%", -10.),
        ],
    );
    b.base_life = 1100.;
    b.scenario.enemy_hit_damage = Some([0., 100., 0., 0., 0.]);
    for var in [
        V::EnemyFirePenetration,
        V::EnemyColdPenetration,
        V::EnemyLightningPenetration,
    ] {
        set_var(&mut b, var, 3.);
    }
    assert_values(
        b.clone(),
        [
            (FireRes, 75.),
            (ColdRes, 1.),
            (LightningRes, -10.),
            (FireMaxHit, 1100. / 0.28),
            (ColdMaxHit, 1100.),
            (LightningMaxHit, 1000.),
            (ChaosMaxHit, 1100.),
            (Ehp, 1100. / 0.28),
        ],
    );
    add_stat(
        &mut b,
        "seraph",
        "support_seraphs_heart_enemy_hits_%_chance_to_treat_all_resistances_as_90%",
        100.,
    );
    assert_values(
        b,
        [
            (FireMaxHit, 1100. / 0.13),
            (Ehp, 1100. / 0.13),
            (FireRes, 75.),
        ],
    );
}

#[test]
fn defence_caps_bound_the_roll_before_overwhelm_and_leave_other_damage_unchanged() {
    let mut b = evasion_build(10_000., Some(0.));
    b.base_armour = 1e9;
    b.scenario.enemy_phys_overwhelm = 15.;
    add_stat(
        &mut b,
        "elemental",
        "x%_of_armour_applies_to_elemental_damage",
        100.,
    );
    set_physical_hit(&mut b, 1000.);
    for (cap, evade, reduction) in [(50, 50., 0.35), (40, 40., 0.25), (10, 10., 0.)] {
        let mut state = b.clone();
        for stat in ["chance_to_evade", "physical_damage_reduction"] {
            add_stat(&mut state, stat, &format!("maximum_{stat}_is_{cap}%"), 1.);
        }
        let max_hit = 1000. / (1. - reduction);
        let ehp = max_hit / (1. - evade / 100.);
        let expected = [
            (EvadeChance, evade),
            (PhysMaxHit, max_hit),
            (Ehp, ehp),
            (FireMaxHit, 10_000.),
        ];
        assert_values(state, expected);
    }
}

#[test]
fn physical_overwhelm_floors_effective_pdr_at_zero() {
    let eval_phys = |armour: f64, overwhelm: f64| -> f64 {
        let mut build = BuildSpec {
            base_life: 1000.0,
            base_armour: armour,
            ..Default::default()
        };
        build.scenario.enemy_phys_overwhelm = overwhelm;
        complete_metrics(eval_build(build, &[PhysMaxHit]))[&PhysMaxHit]
    };

    for (armour, overwhelm) in [
        // Counterexample 1: no armour + 15% overwhelm must stay 1000 (not 1000/1.15 = 869.56).
        (0.0, 15.0),
        // Counterexample 2: low armour (1000) + 50% overwhelm hits 0% floor (not 716).
        (1000.0, 50.0),
        // Counterexample 3: 90% DR cap + 95% overwhelm hits 0% floor.
        (1e9, 95.0),
    ] {
        approx_eps(eval_phys(armour, overwhelm), 1000.0, 1e-9);
    }
    // Cap regime: 90% DR cap + 15% overwhelm -> 75% DR -> 4000.
    approx(eval_phys(1e9, 15.0), 4000.0);
    // Interior regime: 10000 armour + 15% overwhelm -> self-consistent H = 1372.632346...
    let h = eval_phys(10_000.0, 15.0);
    let armour_dr = 10_000.0 / (10_000.0 + 10.0 * h);
    let taken = 1.0 - (armour_dr.min(0.90) - 0.15).max(0.0);
    approx(h * taken, 1000.0);
}

#[test]
fn block_chance_respects_base_poe2_50_cap_and_surrounded_binding() {
    // Base 25% + 5% additional = 30%, * (1 + 20% inc) = 36%.
    let block_mods = [
        ("additional_block_%", 5.0),
        ("block_chance_+%", 20.0),
        ("block_chance_+%_while_surrounded", 50.0),
    ];
    let mut b = passive_build("blk", &block_mods);
    b.base_block_chance = 25.0;
    assert_values_eps(b.clone(), [(BlockChance, 36.0, 1e-9)]);

    // Activating WhileSurrounded adds +50% inc -> 30 * 1.7 = 51%, capped at PoE2 inherent 50%.
    activate(&mut b, ConditionKey::WhileSurrounded);
    assert_values_eps(b, [(BlockChance, 50.0, 1e-9)]);
}

#[test]
fn life_and_mana_regen_scaling() {
    // Life: (600/min = 10/s flat + 1000 * 120%/min = 20/s) * (1 + 50% inc) = 45/s.
    // Mana: inherent 4%/s * 1000 = 40/s * (1 + 25% inc) = 50/s.
    let regen_mods = [
        ("base_life_regeneration_rate_per_minute", 600.0),
        ("life_regeneration_rate_per_minute_%", 120.0),
        ("life_regeneration_rate_+%", 50.0),
        ("mana_regeneration_rate_+%", 25.0),
    ];
    let mut build = passive_build("regen", &regen_mods);
    build.base_life = 1000.0;
    build.base_mana = 1000.0;
    assert_values(build.clone(), [(LifeRegen, 45.0), (ManaRegen, 50.0)]);

    let flows = [
        ("life_regeneration_per_minute_%_while_frozen", 360.),
        ("mana_regeneration_rate_per_minute_%_per_power_charge", 60.),
        ("life_recovery_rate_+%", 100.),
        ("life_lost_%_per_minute_nonlethal", 120.),
        ("skill_mana_degeneration_per_minute", 162.),
        (
            "total_base_life_regeneration_rate_per_minute_%_granted_to_allies_in_your_presence",
            50.,
        ),
    ];
    add_passives(&mut build, "flows", &flows);
    // Share half the base. PoE2 recovery rate stacks additively with regeneration rate
    // (50% inc regen + 100% inc recovery = 2.5x), then lose 20 life and 2.7 mana.
    for (frozen, base) in [(false, 30.), (true, 90.)] {
        let mut b = with_condition(&build, ConditionKey::WhileFrozen, frozen);
        for (charges, mana) in [(0., 47.3), (2., 72.3)] {
            set_var(&mut b, pobr_core::ScenarioVar::PowerCharges, charges);
            let r = assert_values(
                b.clone(),
                [(LifeRegen, base * 2.5 - 20.), (ManaRegen, mana)],
            );
            approx(r.skill_use["ally_life_regen"], base / 2.);
            assert!(!r.skill_use.contains_key("ally_life_regen_pct"));
        }
    }

    // Mana recovery rate stacks additively with mana regeneration rate, while more/less
    // multipliers (Arcane Surge, Mind Over Matter, Zerip's Serape) multiply separately.
    let mut additive_mana = passive_build(
        "additive_recovery",
        &[
            ("mana_regeneration_rate_+%", 100.),
            ("mana_recovery_rate_+%", 50.),
            ("base_life_regeneration_rate_per_minute", 600.),
            ("life_regeneration_rate_+%", 50.),
            ("life_recovery_rate_+%", 50.),
            ("life_regeneration_rate_+%_final_from_zerips_serape", 20.),
        ],
    );
    additive_mana.base_mana = 1000.;
    // Mana: 40 * (1 + 1.0 + 0.5) = 100.
    // Life: 10 * (1 + 0.5 + 0.5) * 1.2 = 24.
    assert_values(additive_mana.clone(), [(ManaRegen, 100.), (LifeRegen, 24.)]);
    activate(&mut additive_mana, ConditionKey::ArcaneSurge);
    add_stat(&mut additive_mana, "mom", "keystone_mana_shield", 1.);
    // Arcane Surge (+20% more) and Mind Over Matter (50% less) still multiply: 100 * 1.2 * 0.5 = 60.
    assert_values(additive_mana, [(ManaRegen, 60.), (LifeRegen, 24.)]);
}

#[test]
fn recovery_needs_a_life_state_and_separates_rate_from_instant_events() {
    use pobr_core::ScenarioVar::*;
    let recovery = [
        ("base_life_regeneration_rate_per_minute", 600.),
        ("life_recovery_rate_+%_per_5%_missing_life", 3.),
        ("missing_life_%_gained_as_life_before_hit", 25.),
        (
            "recover_%_maximum_life_over_10_seconds_on_reaching_low_life_once_per_30_seconds",
            100.,
        ),
    ];
    let mut b = passive_build("recovery", &recovery);
    let metrics = [LifeRegen, LifeBeforeHit, PhysMaxHit, LifeOnReachingLowLife];
    let run = |b: &BuildSpec| eval_build(b.clone(), &metrics);
    assert_eq!(run(&b).coverage_gate.unsupported.len(), 2);
    for (pct, age, regen, life, recovered) in [
        (0., 30., 10., 1000., 1000.),
        (24., 29.9, 11.2, 820., 0.),
        (25., 0., 11.5, 812.5, 0.),
    ] {
        b.scenario
            .vars
            .extend([(MissingLifePct, pct), (SecondsSinceLowLifeRecovery, age)]);
        let values = complete_metrics(run(&b));
        approx(values[&LifeRegen], regen);
        approx(values[&LifeBeforeHit], life);
        approx(values[&PhysMaxHit], life);
        approx(values[&LifeOnReachingLowLife], recovered);
    }
}

#[test]
fn timed_defences_use_hit_and_dot_phases_and_separate_recharge_from_delay() {
    use pobr_core::ScenarioVar::*;
    let defences = [
        ("has_alternating_damage_taken_+%_final", 1.),
        ("chaos_damage_taken_over_time_+%", 20.),
        ("energy_shield_recharge_rate_+%", 50.),
        (
            "energy_shield_recharge_rate_+%_per_5%_missing_energy_shield",
            3.,
        ),
        ("energy_shield_delay_-%", 50.),
        ("energy_shield_recharge_starts_X_ms_sooner", 1000.),
        ("dodge_roll_travel_distance_+_while_surrounded", 6.),
        ("consecrated_ground_while_stationary_radius", 25.),
        ("charm_create_consecrated_ground_when_used", 1.),
    ];
    let mut b = passive_build("defences", &defences);
    b.scenario
        .vars
        .extend([(MissingEnergyShieldPct, 14.), (NearbyEnemies, 5.)]);
    activate(&mut b, ConditionKey::CharmActive);
    for (time, hit, dot) in [
        (None, 90., 90.),
        (Some(0.), 60., 90.),
        (Some(10.), 90., 60.),
        (Some(15.), 75., 75.),
        (Some(20.), 60., 90.),
    ] {
        let mut b = b.clone();
        if let Some(t) = time {
            set_var(&mut b, SecondsSinceRunicInflux, t);
        }
        let expected = [
            (PhysMaxHit, 100000. / hit),
            (FireMaxHit, 100000. / hit),
            (ChaosMaxHit, 100000. / hit),
            (HitDamageTakenMult, hit),
            (DotDamageTakenMult, dot),
            (ChaosDotDamageTakenMult, 1.2 * dot),
            (EsRechargeDelay, 2.),
            (EsRechargeRateMult, 156.),
            (DodgeRollDistanceBonus, 6.),
            (LifeRegen, 50.),
            (CurseEffectOnSelf, 50.),
        ];
        assert_values(b, expected);
    }
}

#[test]
fn delayed_loss_protects_life_for_one_hit_but_does_not_remove_the_debt() {
    use pobr_core::ScenarioVar::Rage;
    let mut b = passive_build("cap", &[("maximum_rage", 100.)]);
    b.allocated_passives = vec![56162, 60964];
    b.base_es = 200.;
    b.scenario.incoming_chaos_hit = 500.;
    set_physical_hit(&mut b, 500.);
    for (rage, pct) in [(0., 25.), (30., 40.), (110., 75.)] {
        set_var(&mut b, Rage, rage);
        let expected = [
            (PhysMaxHit, 200. + 1000. / (1. - pct / 100.)),
            (Ehp, 1200.),
            (ChaosLifeTaken, 400. - 4. * pct),
        ];
        let r = assert_pack(b.clone(), expected);
        approx(r.skill_use["chaos_hit_life_loss_per_second"], pct);
        approx(
            r.skill_use["ehp_before_delayed_damage"],
            r.metrics[&PhysMaxHit],
        );
    }
    add_stat(&mut b, "ward", "base_maximum_ward", 200.);
    for (hit, loss) in [(4600., 999.), (4900., 1000.)] {
        b.scenario.incoming_chaos_hit = hit;
        let values = complete_metrics(pack_eval(b.clone(), &[ChaosMaxHit, ChaosLifeTaken]));
        approx(values[&ChaosLifeTaken], loss);
        approx(values[&ChaosMaxHit], 4900.);
    }
}

#[test]
fn mountain_teachings_check_the_whole_mitigated_hit_before_damage_taken() {
    use pobr_core::ScenarioVar::*;
    let stats = [
        ("base_fire_damage_resistance_%", 50.),
        ("damage_taken_+%", 50.),
    ];
    let mut b = passive_build("resist", &stats);
    b.allocated_passives.push(51546);
    set_var(&mut b, MountainTeachings, 35.);
    for (cold, age, stacks, taken) in [
        (100., 19., 30., 180.),
        (101., 19., 30., 301.),
        (100., 20., 0., 300.),
    ] {
        set_var(&mut b, SecondsSinceMountainTeaching, age);
        b.scenario.enemy_hit_damage = Some([0., 400., cold, 0., 0.]);
        let metrics = &[PhysMaxHit, Ehp, MainHandAvgHit, DotDamageTakenMult];
        let r = checked(pack_eval(b.clone(), metrics));
        let active = stacks > 0.;
        let hit = if active { 172.5 } else { 150. };
        approx(r.metrics[&PhysMaxHit], 1000. / 1.5);
        approx(r.metrics[&Ehp], (400. + cold) * 1000. / (taken * 1.5));
        approx(r.metrics[&MainHandAvgHit], hit);
        approx(r.metrics[&DotDamageTakenMult], 150.);
        approx(r.skill_use["mountain_teachings"], stacks);
        approx(r.skill_use["teachings_per_power"], f64::from(!active));
    }
}

#[test]
fn ehp_requires_explicit_inputs_and_matches_closed_form() {
    // Absent enemy_hit_damage fails honestly for Ehp, while WorstMaxHit stays complete.
    let with_es = BuildSpec {
        base_life: 1000.0,
        base_es: 200.0,
        ..Default::default()
    };
    let mut no_hit = with_es.clone();
    no_hit.scenario.base_resistance_penalty = -60.0;
    let r_miss = eval_build(no_hit, &[Ehp, WorstMaxHit]);
    assert_reason(&r_miss, "missing_enemy_hit_damage");
    // Elemental pool = 1200 at -60% res -> 1200 / 1.6 = 750.0 (Chaos has 0% campaign penalty -> 1100).
    approx(r_miss.metrics[&WorstMaxHit], 750.0);

    let incoming_hit = |damage, evasion, accuracy| {
        let mut b = evasion_build(evasion, accuracy);
        b.base_life = 1000.0;
        set_physical_hit(&mut b, damage);
        b
    };
    // enemy_hit_damage present but evasion > 0 with missing enemy_accuracy fails honestly.
    let eva_no_acc = incoming_hit(500.0, 1000.0, None);
    let r_ea = eval_build(eva_no_acc, &[Ehp]);
    assert_reason(&r_ea, "missing_enemy_accuracy");

    // Closed-form EHP check:
    // Life 1000, ES 0, Armour 10000, Block 20%, Evasion 4000 vs acc 1000 -> evade = 47.5%.
    // Pure phys hit of 1000 -> armour DR = 0.5 -> taken = 500 -> raw_ehp = 2000.
    // hit_through = (1 - 0.475) * (1 - 0.20) = 0.525 * 0.80 = 0.42.
    // EHP = 2000 / 0.42 = 4761.9047619...
    let mut phys_ehp = incoming_hit(1000.0, 4000.0, Some(1000.0));
    phys_ehp.base_armour = 10_000.0;
    phys_ehp.base_block_chance = 20.0;
    let base = complete_metrics(eval_build(phys_ehp.clone(), &[Ehp, PhysMaxHit]));
    approx(base[&Ehp], 2000.0 / 0.42);

    // Double armour on 30% of hits means 70% x 500 + 30% x 333.33... = 450.
    add_stat(
        &mut phys_ehp,
        "defend",
        "chance_to_double_armour_effect_on_hit_%",
        30.,
    );
    assert_values(
        phys_ehp,
        [(Ehp, 1000. / 0.45 / 0.42), (PhysMaxHit, base[&PhysMaxHit])],
    );

    // Mixed fire + chaos with chaos pool ES half-effectiveness:
    // Life 1000, ES 200 -> full_pool 1200, chaos_pool 1100.
    // Hit [0, 600, 0, 0, 550] at 0% res -> drain = 600/1200 + 550/1100 = 1.0 -> raw EHP = 1150.
    let mut mixed_ehp = with_es;
    mixed_ehp.scenario.enemy_hit_damage = Some([0.0, 600.0, 0.0, 0.0, 550.0]);
    assert_values(mixed_ehp, [(Ehp, 1150.0)]);

    // Invalid negative scenario inputs fail honestly.
    let bad = incoming_hit(-1.0, 0., Some(-5.0));
    let rb = eval_build(bad, &[Ehp]);
    assert_reason(&rb, "invalid_enemy_accuracy");
    assert_reason(&rb, "invalid_enemy_hit_damage");
}

#[test]
fn flask_recovery_rate_is_independent_of_amount_and_resource() {
    let rates = [
        ("flask_mana_recovery_rate_+%", 20.0),
        ("flask_recovery_speed_+%", 10.0),
        ("flask_life_to_recover_+%", 35.0),
    ];
    let build = passive_build("rates", &rates);
    let expected = [
        (FlaskRecoveryMult, 135.0, 1e-9),
        (FlaskManaRecoveryMult, 100.0, 1e-9),
        (FlaskLifeRecoveryRateMult, 110.0, 1e-9),
        (FlaskManaRecoveryRateMult, 130.0, 1e-9),
    ];
    assert_values_eps(build, expected);
}

#[test]
fn conditional_defence_consecrated_ground_sprint_and_full_life_on_low_life() {
    use pobr_core::ScenarioVar::{IncomingCritBonus, MissingLifePct};

    // Sprint evasion (`Agile Sprinter`, +100% evasion while sprinting) applies only while sprinting.
    let mut sprint = BuildSpec {
        base_evasion: 500.,
        allocated_passives: vec![8896],
        ..Default::default()
    };
    assert_pack(sprint.clone(), [(Evasion, 500.)]);
    activate(&mut sprint, ConditionKey::Sprinting);
    assert_pack(sprint, [(Evasion, 1000.)]);

    // Consecrated ground crit-bonus immunity activates via explicit condition or derived ground.
    let mut cg = passive_build(
        "cg",
        &[
            (
                "self_take_no_extra_damage_from_critical_strikes_while_on_consecrated_ground",
                1.,
            ),
            ("gifts_from_above_consecrated_ground_while_stationary", 1.),
        ],
    );
    set_var(&mut cg, IncomingCritBonus, 100.);
    let stationary = assert_values(
        cg.clone(),
        [
            (CritDamageReduction, 100.),
            (PhysMaxHit, 1000.),
            (LifeRegen, 50.),
            (CurseEffectOnSelf, 50.),
        ],
    );
    assert!(
        stationary
            .derived_conditions
            .contains(&ConditionKey::OnConsecratedGround)
    );
    let moving = with_condition(&cg, ConditionKey::WhileMoving, true);
    assert_values(
        moving,
        [
            (CritDamageReduction, 0.),
            (PhysMaxHit, 500.),
            (LifeRegen, 0.),
            (CurseEffectOnSelf, 100.),
        ],
    );

    // Full-life-while-on-low-life grants OnFullLife only on Low Life, never at mid life.
    let mut fl = common::physical(100.);
    add_passives(
        &mut fl,
        "fl",
        &[
            ("you_count_as_full_life_while_on_low_life", 1.),
            ("damage_+%_when_on_full_life", 50.),
        ],
    );
    set_var(&mut fl, MissingLifePct, 70.);
    let on_low = assert_values(fl.clone(), [(MainHandAvgHit, 150.)]);
    assert!(on_low.derived_conditions.contains(&ConditionKey::OnLowLife));
    assert!(
        on_low
            .derived_conditions
            .contains(&ConditionKey::OnFullLife)
    );
    set_var(&mut fl, MissingLifePct, 40.);
    let mid_life = assert_values(fl, [(MainHandAvgHit, 100.)]);
    assert!(
        !mid_life
            .derived_conditions
            .contains(&ConditionKey::OnFullLife)
    );
}

#[test]
fn self_and_deflected_hit_immunities_keep_distinct_scopes() {
    let mut b = passive_build(
        "imm",
        &[
            ("you_cannot_be_hindered", 1.),
            ("cannot_gain_flammability", 1.),
        ],
    );
    // Staunch Deflection: deflected hits cannot inflict bleeding or maim on self (+8% evasion as deflection).
    b.allocated_passives.push(34908);
    b.base_evasion = 1000.;
    let r = assert_pack(b, [(SelfImmunityCount, 0.)]);
    approx(r.self_effects["deflection"]["deflection_rating"], 80.);
    approx(r.self_effects["hinder"]["immune"], 1.);
    approx(r.self_effects["flammability"]["immune"], 1.);
    // Flammability immunity must never be reported as unconditional Ignite immunity.
    assert!(
        !r.self_effects
            .get("ignite")
            .is_some_and(|m| m.contains_key("immune"))
    );
    // Phantom `immune_to_flammability` must not be registered.
    common::assert_rejected_stat(
        &eval_build(
            passive_build("phantom", &[("immune_to_flammability", 1.)]),
            &[SelfImmunityCount],
        ),
        "unmapped_stat_id",
        "immune_to_flammability",
    );
    // Deflected-hit immunities must never be reported as unconditional bleed/maim immunity.
    for kind in ["bleed", "maim"] {
        let row = &r.self_effects[kind];
        approx(row["deflected_hit_immune"], 1.);
        assert!(!row.contains_key("immune"));
    }
}

#[test]
fn slot_multipliers_preserve_other_sources_and_use_the_global_increases_once() {
    let mut b = passive_build(
        "slot",
        &[
            ("double_evasion_rating_from_gloves_helmets_boots", 1.),
            ("halve_evasion_rating_from_body", 1.),
            ("body_armour_evasion_rating_+%", 20.),
            ("global_armour_evasion_energy_shield_+%", 50.),
            (
                "armour_from_equipped_boots_+%_final_while_totem_active",
                50.,
            ),
            ("extra_damage_taken_from_crit_+%_while_totem_active", -50.),
        ],
    );
    b.base_life = 1200.;
    b.base_evasion = 100.;
    b.skip_base_implicits = true;
    for (id, armour, evasion) in [
        (BODY_ARMOUR, 100., 400.),
        (
            "Metadata/Items/Armours/Helmets/FourHelmetStrDex1",
            100.,
            100.,
        ),
        ("Metadata/Items/Armours/Boots/FourBootsStrDex1", 200., 200.),
        (
            "Metadata/Items/Armours/Gloves/FourGlovesStrDex1",
            100.,
            300.,
        ),
    ] {
        equip_armour(&mut b, SlotKind::Armour, id, [armour, evasion, 0., 0.]);
    }
    let ev = 100. * 1.5 + 400. * 1.7 * 0.5 + 600. * 1.5 * 2.;
    set_var(&mut b, pobr_core::ScenarioVar::IncomingCritBonus, 100.);
    let idle = assert_pack(
        b.clone(),
        [(Evasion, ev), (Armour, 750.), (FireMaxHit, 600.)],
    );
    assert!(
        idle.relevant_conditions
            .contains(&ConditionKey::TotemActive)
    );
    activate(&mut b, ConditionKey::TotemActive);
    assert_pack(b, [(Evasion, ev), (Armour, 900.), (FireMaxHit, 800.)]);

    // Stone Skin scales Body Armour's slot increase, and Iron Reflexes carries converted piece
    // evasion into slot armour modifiers while dropping source-stat evasion multipliers.
    let mut ir = passive_build(
        "stone_skin_ir",
        &[
            ("physical_damage_reduction_rating_+%", 50.),
            ("body_armour_+%", 80.),
            (
                "ascendancy_titan_damage_reduction_rating_from_body_armour_+%_final",
                50.,
            ),
            ("body_armour_evasion_rating_+%", 100.),
        ],
    );
    ir.skip_base_implicits = true;
    equip_armour(&mut ir, SlotKind::Armour, BODY_ARMOUR, [200., 100., 0., 0.]);
    equip_armour(
        &mut ir,
        SlotKind::Armour,
        "Metadata/Items/Armours/Helmets/FourHelmetStrDex1",
        [100., 50., 0., 0.],
    );
    assert_pack(ir.clone(), [(Armour, 840.), (Evasion, 250.)]);
    add_passives(&mut ir, "ir", &[("keystone_iron_reflexes", 1.)]);
    assert_pack(ir, [(Armour, 1260.), (Evasion, 0.)]);
}

#[test]
fn helmet_and_boots_lowest_armour_evasion_grant_exact_thresholds() {
    const HELM: &str = "Metadata/Items/Armours/Helmets/FourHelmetStrDex1";
    const BOOTS: &str = "Metadata/Items/Armours/Boots/FourBootsStrDex1";

    // Strong Chin (10998) & Insulated Treads both store raw passive value 2 with 1x lowest semantics.
    let mut hybrid = passive_build(
        "treads",
        &[(
            "ailment_threshold_+_from_lowest_of_base_boots_evasion_rating_and_armour",
            2.,
        )],
    );
    hybrid.allocated_passives.push(10998);
    equip_armour(&mut hybrid, SlotKind::Armour, HELM, [300., 180., 0., 0.]);
    equip_armour(&mut hybrid, SlotKind::Armour, BOOTS, [120., 250., 0., 0.]);
    assert_pack(hybrid, [(StunThreshold, 1180.), (AilmentThreshold, 620.)]);

    // Pure-armour helmet and pure-evasion boots have lowest = 0 and grant zero bonus.
    const PURE_HELM: &str = "Metadata/Items/Armours/Helmets/FourHelmetStr1";
    const PURE_BOOTS: &str = "Metadata/Items/Armours/Boots/FourBootsDex1";
    let mut pure = passive_build(
        "treads",
        &[(
            "ailment_threshold_+_from_lowest_of_base_boots_evasion_rating_and_armour",
            2.,
        )],
    );
    pure.allocated_passives.push(10998);
    equip_armour(&mut pure, SlotKind::Armour, PURE_HELM, [300., 0., 0., 0.]);
    equip_armour(&mut pure, SlotKind::Armour, PURE_BOOTS, [0., 250., 0., 0.]);
    assert_pack(pure, [(StunThreshold, 1000.), (AilmentThreshold, 500.)]);
}

#[test]
fn ascendancy_defences_varashta_oracle_lich_shaman_and_warbringer() {
    use pobr_core::ScenarioVar::{JadeStacks, MissingEnergyShieldPct};

    // Disciple of Varashta — Sacred Rituals (60% current ES added to Armour for phys PDR only)
    // & The Fourth Teaching (40% more ES recharge rate on Low ES).
    let mut djinn = BuildSpec {
        base_life: 1000.,
        base_es: 2000.,
        allocated_passives: vec![56857, 46091],
        ..Default::default()
    };
    // Budget 3000 with 60% of 2000 ES = 1200 phys armour: h = (3000 + sqrt(9e6 + 1.44e6)) / 2.
    let expected_full = (3000. + (9_000_000_f64 + 1_440_000.).sqrt()) / 2.;
    let full = assert_pack(
        djinn.clone(),
        [
            (Armour, 0.),
            (FireMaxHit, 3000.),
            (PhysMaxHit, expected_full),
            (EsRechargeRateMult, 100.),
            (EsRechargeDelay, 3.),
        ],
    );
    assert!(full.relevant_vars.contains(&MissingEnergyShieldPct));

    // At 65% missing ES (35% current ES = 700), pool budget is 1000 + 700 = 1700,
    // Low ES activates (+40% more recharge) and phys armour = 420.
    set_var(&mut djinn, MissingEnergyShieldPct, 65.);
    let expected_low = (1700. + (1700.0_f64.powi(2) + 4. * 42. * 1700.).sqrt()) / 2.;
    let low = assert_pack(
        djinn.clone(),
        [
            (Armour, 0.),
            (FireMaxHit, 1700.),
            (PhysMaxHit, expected_low),
            (EsRechargeRateMult, 140.),
        ],
    );
    assert!(low.derived_conditions.contains(&ConditionKey::OnLowEs));

    // Sacred Rituals interacts with defend-with-%-armour, double-armour-chance, and armour_applies_to_elem.
    let mut sr = BuildSpec {
        base_life: 1000.,
        base_es: 2000.,
        base_armour: 800.,
        allocated_passives: vec![56857],
        ..Default::default()
    };
    add_stat(
        &mut sr,
        "defend",
        "defend_with_%_armour_while_you_have_energy_shield",
        150.,
    );
    // (800 + 1200) * 1.5 = 3000 phys armour, budget = 3000.
    let expected_def = (3000. + (9_000_000_f64 + 4. * 300. * 3000.).sqrt()) / 2.;
    assert_pack(sr.clone(), [(Armour, 1200.), (PhysMaxHit, expected_def)]);
    let mut sr_dbl = BuildSpec {
        base_life: 1000.,
        base_es: 2000.,
        base_armour: 800.,
        allocated_passives: vec![56857],
        ..Default::default()
    };
    add_stat(
        &mut sr_dbl,
        "dbl",
        "chance_to_double_armour_effect_on_hit_%",
        50.,
    );
    set_physical_hit(&mut sr_dbl, 2000.);
    sr_dbl.scenario.enemy_accuracy = Some(1000.);
    // Normal hit with 2000 armour: 2000 * (1 - 2000 / 22000) = 2000 * 10/11.
    // Doubled hit with 4000 armour: 2000 * (1 - 4000 / 24000) = 2000 * 5/6.
    // EHP = 2000 / (avg_taken / 3000) = 3000 * 2 / (10/11 + 5/6).
    let expected_ehp = 6000. / (10. / 11. + 5. / 6.);
    assert_pack(sr_dbl.clone(), [(Ehp, expected_ehp)]);
    sr_dbl.scenario.armour_applies_to_elem = true;
    assert_pack(sr_dbl, [(PhysMaxHit, 3000.)]);

    // OnFullEs and OnLowEs are mutually exclusive when both checkboxes are set without MissingEnergyShieldPct.
    let mut es_conds = passive_build(
        "es_c",
        &[
            ("evasion_rating_+%_while_es_full", 50.),
            (
                "djinn_ascendancy_energy_shield_recharge_rate_+%_final_on_low_energy_shield",
                40.,
            ),
        ],
    );
    es_conds.base_es = 1000.;
    es_conds.base_evasion = 200.;
    activate(&mut es_conds, ConditionKey::OnFullEs);
    assert_values(
        es_conds.clone(),
        [(Evasion, 300.), (EsRechargeRateMult, 100.)],
    );
    activate(&mut es_conds, ConditionKey::OnLowEs);
    let r_low_box = eval_build(es_conds, &[Evasion, EsRechargeRateMult]);
    approx(r_low_box.metrics[&Evasion], 200.);
    approx(r_low_box.metrics[&EsRechargeRateMult], 140.);
    assert_only_reason(
        &r_low_box,
        "missing_scenario_input:missing_energy_shield_pct",
        1,
    );

    // At 0 max ES, OnLowEs is ineligible and phys armour bonus is 0.
    let mut no_es = djinn;
    no_es.base_es = 0.;
    assert_pack(no_es, [(PhysMaxHit, 1000.), (EsRechargeRateMult, 100.)]);

    // Oracle — The Lesser Harm (unlucky enemy hit damage and unlucky enemy crit chance).
    let oracle = BuildSpec {
        allocated_passives: vec![34313],
        ..Default::default()
    };
    let ro = assert_pack(oracle, [(EnemyUnluckyDamageChance, 100.)]);
    approx(ro.skill_use["enemy_crit_chance_unlucky"], 1.);

    // Lich — Eternal Life (life cannot change while you have ES; Soulless Form 10% ES bypass negated).
    let mut lich = passive_build(
        "lich",
        &[
            ("base_all_damage_bypass_energy_shield_%", 10.),
            ("life_regeneration_rate_per_minute_%", 300.),
        ],
    );
    lich.base_es = 900.;
    // Without Eternal Life: min(1000 + 900, 1000 / 0.1) = 1900; chaos 500 -> 450 ES, 50 life.
    lich.scenario.incoming_chaos_hit = 500.;
    assert_values(
        lich.clone(),
        [
            (PhysMaxHit, 1900.),
            (ChaosEsAbsorbed, 450.),
            (ChaosLifeTaken, 50.),
        ],
    );
    // CI (1 life) + 900 ES + 10% bypass: 10 without Eternal Life vs 1001 with Eternal Life.
    let mut ci_bypass = passive_build(
        "ci_b",
        &[
            ("keystone_chaos_inoculation", 1.),
            ("base_all_damage_bypass_energy_shield_%", 10.),
        ],
    );
    ci_bypass.base_es = 900.;
    assert_values(ci_bypass.clone(), [(PhysMaxHit, 10.)]);
    ci_bypass.allocated_passives.push(28431);
    assert_pack(ci_bypass, [(PhysMaxHit, 1001.)]);

    // With Eternal Life: 0% missing ES -> 1000 + 900/0.9 = 2000; chaos 500 -> 450 ES, 0 life.
    lich.allocated_passives.push(28431);
    let locked = assert_pack(
        lich.clone(),
        [
            (PhysMaxHit, 2000.),
            (LifeRegen, 0.),
            (ChaosEsAbsorbed, 450.),
            (ChaosLifeTaken, 0.),
        ],
    );
    approx(locked.self_effects["eternal_life"]["locked_by_es"], 1.);
    assert!(!locked.self_effects.contains_key("life"));
    // Chaos 600 exceeds 450 / 0.9 = 500 covered by ES, so 100 spills to life.
    let mut lich_600 = lich.clone();
    lich_600.scenario.incoming_chaos_hit = 600.;
    assert_pack(lich_600, [(ChaosEsAbsorbed, 450.), (ChaosLifeTaken, 100.)]);
    // At 99% missing ES (9 ES left), Eternal Life is still active: 1000 + 9/0.9 = 1010.
    set_var(&mut lich, MissingEnergyShieldPct, 99.);
    let almost_empty = assert_pack(lich.clone(), [(PhysMaxHit, 1010.), (LifeRegen, 0.)]);
    approx(
        almost_empty.self_effects["eternal_life"]["locked_by_es"],
        1.,
    );
    // Once ES is depleted (100% missing ES, 0 ES left), Eternal Life turns off and normal regen applies.
    set_var(&mut lich, MissingEnergyShieldPct, 100.);
    let unlocked = assert_pack(lich, [(PhysMaxHit, 1000.), (LifeRegen, 50.)]);
    assert!(!unlocked.self_effects.contains_key("eternal_life"));

    // Eternal Life inhibits active skills with a life cost while ES > 0, and unblocks at 100% missing ES.
    let mut lifetap = BuildSpec {
        base_life: 2000.,
        base_es: 500.,
        allocated_passives: vec![28431],
        skill_level: Some(("ArcPlayer".into(), 20)),
        linked_supports: vec!["SupportBloodMagicPlayer".into()],
        ..Default::default()
    };
    let inhibited = pack_eval(lifetap.clone(), &[CombinedDps]);
    common::assert_rejected_stat(&inhibited, "inhibited_life_cost", "life_cost");
    approx(inhibited.metrics[&CombinedDps], 0.);
    set_var(&mut lifetap, MissingEnergyShieldPct, 100.);
    let unblocked = checked(pack_eval(lifetap, &[CombinedDps]));
    assert!(unblocked.metrics[&CombinedDps] > 0.);

    // Shaman — Reactive Growth + Avatar of Evolution (Adaptation family fully modeled).
    let mut shaman = BuildSpec {
        allocated_passives: vec![58646, 61983],
        ..Default::default()
    };
    let rs = checked(pack_eval(
        shaman.clone(),
        &[FireMaxHit, ColdMaxHit, LightningMaxHit],
    ));
    approx(rs.metrics[&FireMaxHit], 1000. / 0.9);
    approx(rs.metrics[&ColdMaxHit], 1000. / 0.9);
    approx(rs.metrics[&LightningMaxHit], 1000. / 0.9);
    approx(rs.skill_use["max_adaptations"], 3.);
    approx(rs.skill_use["adaptation_effect_mult"], 200.);
    approx(rs.skill_use["adaptation_duration_seconds"], 5.);
    set_var(&mut shaman, pobr_core::ScenarioVar::FireAdaptations, 3.);
    let rs_fire = checked(pack_eval(shaman, &[FireMaxHit, ColdMaxHit]));
    approx(rs_fire.metrics[&FireMaxHit], 1000. / (0.9 * 0.4));
    approx(rs_fire.metrics[&ColdMaxHit], 1000. / 0.9);

    // Warbringer — Jade Heritage (1% PDR per stack, capped at max_jade_stacks = 10).
    let mut jade = BuildSpec {
        allocated_passives: vec![6127],
        ..Default::default()
    };
    let r0 = assert_pack(jade.clone(), [(PhysMaxHit, 1000.)]);
    assert!(r0.relevant_vars.contains(&JadeStacks));
    approx(r0.skill_use["max_jade_stacks"], 10.);
    approx(r0.skill_use["jade_buildup_seconds"], 1.);
    set_var(&mut jade, JadeStacks, 6.);
    assert_pack(jade.clone(), [(PhysMaxHit, 1000. / 0.94)]);
    set_var(&mut jade, JadeStacks, 15.);
    let rmax = assert_pack(jade, [(PhysMaxHit, 1000. / 0.90)]);
    approx(rmax.skill_use["jade_stacks"], 10.);

    // Lone Jade stat without its coupled bundle fails closed.
    let lone = passive_build(
        "lone",
        &[("additional_physical_damage_reduction_%_per_jade", 1.)],
    );
    common::assert_rejected_stat(
        &eval_build(lone, &[PhysMaxHit]),
        "unmapped_stat_id",
        "additional_physical_damage_reduction_%_per_jade",
    );
}

#[test]
fn shade_and_companion_redirects_respect_caps_and_isolation() {
    use pobr_core::ScenarioVar;

    // Shade hit redirect (Perfect Crime: 20% of hit damage taken from nearest Shade's life).
    let mut shade = BuildSpec {
        allocated_passives: vec![1226],
        active_buffs: vec![("ScapegoatPlayer".into(), 20)],
        ..Default::default()
    };
    set_physical_hit(&mut shade, 1000.);
    let r_shade = assert_pack(shade.clone(), [(PhysMaxHit, 1250.)]);
    approx(r_shade.skill_use["shade_hit_taken"], 200.);
    // Huge life pool saturates the Shade's 1747 life cap.
    let mut capped = shade.clone();
    capped.base_life = 10_000.;
    assert_pack(capped, [(PhysMaxHit, 11_747.)]);
    // Without a Shade source, redirect fails closed honestly.
    shade.active_buffs.clear();
    common::assert_rejected_stat(
        &pack_eval(shade, &[PhysMaxHit]),
        "missing_shade_source",
        "shade_takes_%_damage_before_you",
    );

    // Companion hit redirect (Captivating Companionship: 5% of hit damage taken from companion pack).
    let mut comp = BuildSpec {
        allocated_passives: vec![32799],
        active_buffs: vec![("WolfPackPlayer".into(), 20)],
        ..Default::default()
    };
    set_physical_hit(&mut comp, 1000.);
    let r_comp = assert_pack(comp.clone(), [(PhysMaxHit, 1000. / 0.95)]);
    approx(
        r_comp.buff_stats["WolfPackPlayer"]["companion_hit_taken"],
        50.,
    );
    assert!(
        r_comp
            .relevant_vars
            .contains(&ScenarioVar::MissingCompanionLifePct)
    );
    // Stacks with Loyalty (10% + 5% = 15%).
    link_buff(&mut comp, "WolfPackPlayer", "SupportLoyaltyPlayer");
    let r_both = assert_pack(comp.clone(), [(PhysMaxHit, 1000. / 0.85)]);
    approx(
        r_both.buff_stats["WolfPackPlayer"]["companion_hit_taken"],
        150.,
    );
    // Romira's Requital (10% share, 200% recoup) + passive 32799 (5%): recoup uses only the link's 10/15 share = 200.
    let mut romira = BuildSpec {
        allocated_passives: vec![32799],
        active_buffs: vec![("WolfPackPlayer".into(), 20)],
        ..Default::default()
    };
    set_physical_hit(&mut romira, 1000.);
    link_buff(
        &mut romira,
        "WolfPackPlayer",
        "SupportRomirasRequitalPlayer",
    );
    let r_romira = assert_pack(romira, [(PhysMaxHit, 1000. / 0.85)]);
    approx(
        r_romira.buff_stats["WolfPackPlayer"]["companion_hit_taken"],
        150.,
    );
    approx(
        r_romira.buff_stats["WolfPackPlayer"]["companion_life_recoup"],
        200.,
    );
    // Two packs with Loyalty only on WolfPack + passive 32799: passive is ambiguous, Loyalty stays isolated to WolfPack.
    let mut two_packs = BuildSpec {
        allocated_passives: vec![32799],
        active_buffs: vec![
            ("WolfPackPlayer".into(), 20),
            ("WerewolfPackPlayer".into(), 20),
        ],
        ..Default::default()
    };
    set_physical_hit(&mut two_packs, 1000.);
    link_buff(&mut two_packs, "WolfPackPlayer", "SupportLoyaltyPlayer");
    let r_two = pack_eval(two_packs, &[PhysMaxHit]);
    common::assert_rejected_stat(
        &r_two,
        "ambiguous_companion_redirect",
        "companion_takes_%_damage_before_you",
    );
    approx(r_two.metrics[&PhysMaxHit], 1000. / 0.9);
    approx(
        r_two.buff_stats["WolfPackPlayer"]["companion_hit_taken"],
        100.,
    );
    assert!(
        !r_two.buff_stats["WerewolfPackPlayer"].contains_key("companion_hit_taken"),
        "unlinked pack must not inherit companion_hit_taken"
    );
    // WolfPack + non-pack companion (RhoaMountPlayer) + passive 32799 must be ambiguous, never routed to WolfPack.
    let mut mixed_comp = BuildSpec {
        allocated_passives: vec![32799],
        active_buffs: vec![
            ("WolfPackPlayer".into(), 20),
            ("RhoaMountPlayer".into(), 20),
        ],
        ..Default::default()
    };
    set_physical_hit(&mut mixed_comp, 1000.);
    let r_mixed = pack_eval(mixed_comp, &[PhysMaxHit]);
    common::assert_rejected_stat(
        &r_mixed,
        "ambiguous_companion_redirect",
        "companion_takes_%_damage_before_you",
    );
    approx(r_mixed.metrics[&PhysMaxHit], 1000.);
    assert!(!r_mixed.buff_stats["WolfPackPlayer"].contains_key("companion_hit_taken"));
    // Non-pack companion (RhoaMountPlayer) alone + passive 32799 fails closed as unmodeled_companion_redirect.
    let mut rhoa_only = BuildSpec {
        allocated_passives: vec![32799],
        active_buffs: vec![("RhoaMountPlayer".into(), 20)],
        ..Default::default()
    };
    let r_rhoa = pack_eval(rhoa_only.clone(), &[PhysMaxHit]);
    common::assert_rejected_stat(
        &r_rhoa,
        "unmodeled_companion_redirect",
        "companion_takes_%_damage_before_you",
    );
    approx(r_rhoa.metrics[&PhysMaxHit], 1000.);
    // Same when RhoaMountPlayer is the selected main skill instead of in active_buffs.
    rhoa_only.active_buffs.clear();
    rhoa_only.skill_level = Some(("RhoaMountPlayer".into(), 20));
    common::assert_rejected_stat(
        &pack_eval(rhoa_only, &[PhysMaxHit]),
        "unmodeled_companion_redirect",
        "companion_takes_%_damage_before_you",
    );

    comp.active_buffs.clear();
    comp.active_buff_supports.clear();
    common::assert_rejected_stat(
        &pack_eval(comp, &[PhysMaxHit]),
        "missing_companion_source",
        "companion_takes_%_damage_before_you",
    );
}

#[test]
fn block_corrupted_blood_guard_and_es_recharge_triggers_settle_defences() {
    // Block recovery, heavy stun poise decay, blocked-hit knockback, corrupted blood & ES on block.
    let mut blk = passive_build(
        "blk",
        &[
            ("block_recovery_+%", 40.),
            ("heavy_stun_poise_decay_rate_+%", 50.),
            ("notable_knockback_distance_+%_final_for_blocked_hits", -80.),
            ("extra_life_loss_+%_from_corrupted_blood", -30.),
            ("corrupted_blood_%_max_life_removal_per_minute", 120.),
            (
                "recover_energy_shield_equal_to_%_of_armour_rating_over_4_seconds_on_block",
                2.,
            ),
            (
                "gain_guard_%_of_maximum_life_for_4_seconds_on_taking_savage_hit",
                10.,
            ),
        ],
    );
    blk.base_life = 2000.;
    blk.base_armour = 5000.;
    let r_blk = assert_values(
        blk.clone(),
        [
            (EsOnBlock, 100.),
            (KnockbackDistanceMult, 100.),
            (GuardPool, 0.),
        ],
    );
    assert!(
        r_blk
            .relevant_conditions
            .contains(&ConditionKey::GuardActive)
    );
    approx(r_blk.self_effects["block"]["recovery_mult"], 140.);
    approx(r_blk.self_effects["block"]["knockback_distance_mult"], 20.);
    approx(
        r_blk.self_effects["stun"]["heavy_stun_decay_rate_mult"],
        150.,
    );
    approx(r_blk.self_effects["corrupted_blood"]["effect_mult"], 70.);
    approx(
        r_blk.self_effects["corrupted_blood"]["removed_per_second"],
        40.,
    );
    activate(&mut blk, ConditionKey::TakenSavageHitRecently);
    let r_sav = assert_values(blk.clone(), [(GuardPool, 200.), (FireMaxHit, 2000.)]);
    assert!(
        r_sav
            .derived_conditions
            .contains(&ConditionKey::BeenHitRecently)
    );
    activate(&mut blk, ConditionKey::GuardActive);
    assert_values(blk, [(GuardPool, 200.), (FireMaxHit, 2200.)]);

    // SupportVanguardPlayerTwo produces zero unsupported entries (including guard_on_stun_guard_duration_ms).
    let mut vanguard = BuildSpec {
        skill_level: Some(("ShieldChargePlayer".into(), 20)),
        linked_supports: vec!["SupportVanguardPlayerTwo".into()],
        ..Default::default()
    };
    activate(&mut vanguard, ConditionKey::StunnedEnemyRecently);
    let rv = pack_eval(vanguard, &[GuardPool]);
    assert!(
        rv.coverage_gate
            .unsupported
            .iter()
            .all(|u| !u.instance_id.0.contains("SupportVanguardPlayerTwo")),
        "unexpected unsupported SupportVanguardPlayerTwo stats: {:?}",
        rv.coverage_gate.unsupported
    );
    approx(rv.metrics[&GuardPool], 66.);
    approx(rv.skill_use["guard_duration_seconds"], 4.);

    // Cumulative mana-spent ES recharge trigger is honestly complex_mechanic.
    let recharge = passive_build(
        "gloves",
        &[(
            "energy_shield_recharge_starts_after_spending_2000_mana_every_2_seconds",
            1.,
        )],
    );
    common::assert_rejected_stat(
        &eval_build(recharge, &[EsRechargeDelay]),
        "complex_mechanic",
        "energy_shield_recharge_starts_after_spending_2000_mana_every_2_seconds",
    );
}

#[test]
fn on_use_resource_loss_and_eternal_life_suppression_isolate_pools() {
    use pobr_core::ScenarioVar;

    // Event Horizon (lose 3% max life & ES on chaos skill use) & Extraction (sacrifice 10% life on use).
    let mut chaos = passive_build(
        "eh",
        &[(
            "lose_%_of_life_and_energy_shield_when_you_use_a_chaos_skill",
            3.,
        )],
    );
    chaos.base_life = 2000.;
    chaos.base_es = 1000.;
    chaos.active_skill_types = vec!["Spell".into(), "Chaos".into()];
    let r_chaos = checked(eval_build(chaos.clone(), &[MaxLife]));
    approx(r_chaos.skill_use["life_lost_on_use"], 60.);
    approx(r_chaos.skill_use["es_lost_on_use"], 30.);
    // Triggered or proxy chaos skills are not used directly and report no on-use loss.
    for indirect in ["Triggered", "UsedByProxy"] {
        let mut ind = chaos.clone();
        ind.active_skill_types.push(indirect.into());
        let r_ind = checked(eval_build(ind, &[MaxLife]));
        assert!(!r_ind.skill_use.contains_key("life_lost_on_use"));
        assert!(!r_ind.skill_use.contains_key("es_lost_on_use"));
    }
    chaos.active_skill_types = vec!["Spell".into(), "Fire".into()];
    let r_fire = checked(eval_build(chaos, &[MaxLife]));
    assert!(!r_fire.skill_use.contains_key("life_lost_on_use"));
    assert!(!r_fire.skill_use.contains_key("es_lost_on_use"));

    let mut ext = BuildSpec {
        base_life: 2000.,
        base_es: 500.,
        skill_level: Some(("ArcPlayer".into(), 20)),
        linked_supports: vec!["SupportExtractionPlayer".into()],
        ..Default::default()
    };
    let r_ext = checked(pack_eval(ext.clone(), &[MaxLife]));
    approx(r_ext.skill_use["life_lost_on_use"], 200.);
    // Eternal Life locks life while ES > 0, preventing life sacrifice.
    ext.allocated_passives.push(28431);
    let r_ext_locked = checked(pack_eval(ext.clone(), &[MaxLife]));
    assert!(!r_ext_locked.skill_use.contains_key("life_lost_on_use"));
    // CI (1 max life) rounds 10% sacrifice down to 0.
    ext.allocated_passives.clear();
    add_stat(&mut ext, "ci", "keystone_chaos_inoculation", 1.);
    let r_ext_ci = checked(pack_eval(ext, &[MaxLife]));
    assert!(!r_ext_ci.skill_use.contains_key("life_lost_on_use"));

    // Event Horizon (3% Chaos life & ES) + Atziri's Impatience (25% life, mana & ES) combine into
    // unified `*_lost_on_use` keys, and Eternal Life zeroes only life loss while ES > 0.
    let mut combo_loss = BuildSpec {
        base_life: 2000.,
        base_mana: 400.,
        base_es: 1000.,
        active_skill_types: vec!["Spell".into(), "Chaos".into(), "Cooldown".into()],
        linked_supports: vec!["SupportAtzirisImpatiencePlayer".into()],
        active_buffs: vec![("WhispersOfTheDamnedPlayer".into(), 20)],
        ..passive_build(
            "eh",
            &[(
                "lose_%_of_life_and_energy_shield_when_you_use_a_chaos_skill",
                3.,
            )],
        )
    };
    link_buff(
        &mut combo_loss,
        "WhispersOfTheDamnedPlayer",
        "SupportAtzirisImpatiencePlayer",
    );
    let r_combo = checked(pack_eval(combo_loss.clone(), &[MaxLife]));
    approx(r_combo.skill_use["life_lost_on_use"], 560.);
    approx(r_combo.skill_use["es_lost_on_use"], 280.);
    approx(r_combo.skill_use["mana_lost_on_use"], 100.);
    approx(
        r_combo.buff_stats["WhispersOfTheDamnedPlayer"]["life_lost_on_use"],
        560.,
    );
    approx(
        r_combo.buff_stats["WhispersOfTheDamnedPlayer"]["es_lost_on_use"],
        280.,
    );
    approx(
        r_combo.buff_stats["WhispersOfTheDamnedPlayer"]["mana_lost_on_use"],
        100.,
    );
    combo_loss.allocated_passives.push(28431); // Eternal Life
    let r_combo_el = checked(pack_eval(combo_loss, &[MaxLife]));
    assert!(!r_combo_el.skill_use.contains_key("life_lost_on_use"));
    approx(r_combo_el.skill_use["es_lost_on_use"], 280.);
    approx(r_combo_el.skill_use["mana_lost_on_use"], 100.);
    assert!(!r_combo_el.buff_stats["WhispersOfTheDamnedPlayer"].contains_key("life_lost_on_use"));
    approx(
        r_combo_el.buff_stats["WhispersOfTheDamnedPlayer"]["es_lost_on_use"],
        280.,
    );
    approx(
        r_combo_el.buff_stats["WhispersOfTheDamnedPlayer"]["mana_lost_on_use"],
        100.,
    );

    // Eternal Life suppresses Demon Form life loss while ES > 0 (MissingEnergyShieldPct = 0),
    // and resumes full life degen once ES is depleted (MissingEnergyShieldPct = 100).
    let mut demon_el = BuildSpec {
        base_life: 1000.,
        base_es: 500.,
        allocated_passives: vec![28431],
        active_buffs: vec![("DemonFormPlayer".into(), 20)],
        ..Default::default()
    };
    set_var(&mut demon_el, ScenarioVar::DemonFlameStacks, 10.);
    set_var(&mut demon_el, ScenarioVar::MissingEnergyShieldPct, 0.);
    let r_demon_es = checked(pack_eval(demon_el.clone(), &[LifeRegen]));
    approx(r_demon_es.metrics[&LifeRegen], 0.);
    approx(
        r_demon_es.buff_stats["DemonFormPlayer"]["life_loss_per_second"],
        0.,
    );
    approx(
        r_demon_es.buff_stats["DemonFormPlayer"]["net_life_per_second"],
        0.,
    );
    set_var(&mut demon_el, ScenarioVar::MissingEnergyShieldPct, 100.);
    let r_demon_no_es = checked(pack_eval(demon_el, &[LifeRegen]));
    let loss_ps = r_demon_no_es.buff_stats["DemonFormPlayer"]["life_loss_per_second"];
    assert!(loss_ps > 0.);
    approx(
        r_demon_no_es.buff_stats["DemonFormPlayer"]["net_life_per_second"],
        -loss_ps,
    );
    approx(r_demon_no_es.metrics[&LifeRegen], 0.);

    // Eternal Life + Blood Magic inhibits a skill with a cost and must suppress Ambrosia consumption/gain.
    let mut amb_el = BuildSpec {
        base_life: 1000.,
        base_es: 500.,
        weapons: vec![common::main_hand(100., 1., 0.)],
        equipped_bases: vec![(
            pobr_core::SlotKind::Flask,
            "Metadata/Items/Flasks/FourFlaskMana1".into(),
        )],
        allocated_passives: vec![28431],
        skill_level: Some(("MaceStrikePlayer".into(), 20)),
        linked_supports: vec!["SupportAmbrosiaPlayer".into()],
        ..passive_build("bm", &[("keystone_blood_magic", 1.)])
    };
    // Give the skill an upfront mana cost so Blood Magic converts it to life cost.
    amb_el.skill_level = Some(("ArcPlayer".into(), 20));
    let r_amb_el = pack_eval(amb_el, &[MainHandAvgHit, CombinedDps]);
    assert!(!r_amb_el.complete);
    common::assert_reason(&r_amb_el, "inhibited_life_cost");
    assert!(!r_amb_el.skill_use.contains_key("ambrosia_charges_consumed"));
    assert!(
        !r_amb_el
            .skill_use
            .contains_key("ambrosia_extra_lightning_pct")
    );
    approx(r_amb_el.metrics[&CombinedDps], 0.);
}

#[test]
fn survival_config_roundtrip_preserves_conditions_and_jade_stacks() {
    use pobr_core::{BuildDocument, ScenarioVar, export_build_code, import_build_code};

    // Build-code config round-trip preserves new conditions and JadeStacks.
    let pack = load_pack();
    let decoder = common::load_decoder();
    let mut cfg = BuildSpec {
        class_name: "Warrior".into(),
        ..Default::default()
    };
    cfg.scenario.conditions.extend([
        ConditionKey::OnConsecratedGround,
        ConditionKey::OnLowEs,
        ConditionKey::TakenSavageHitRecently,
    ]);
    set_var(&mut cfg, ScenarioVar::JadeStacks, 7.);
    let code = export_build_code(
        BuildDocument {
            build: cfg,
            meta: Default::default(),
        },
        &pack,
        None,
        decoder,
    )
    .expect("export build code");
    let decoded =
        import_build_code(&code, Some(&pack), Some(decoder)).expect("round-trip build code");
    assert!(decoded.build.import_unsupported.is_empty());
    for c in [
        ConditionKey::OnConsecratedGround,
        ConditionKey::OnLowEs,
        ConditionKey::TakenSavageHitRecently,
    ] {
        assert!(decoded.build.scenario.conditions.contains(&c));
    }
    approx(decoded.build.scenario.vars[&ScenarioVar::JadeStacks], 7.);

    // Raw PoB2 XML uses `conditionBeenSavageHitRecently` (verified against PoB2 ConfigOptions.lua).
    let raw_xml = r#"<PathOfBuilding2>
  <Build level="90" className="Warrior"/>
  <Config activeConfigSet="1">
    <ConfigSet id="1">
      <Input name="conditionBeenSavageHitRecently" boolean="true"/>
    </ConfigSet>
  </Config>
</PathOfBuilding2>"#;
    let raw_code = pobr_core::build_export::encode_pob_xml(raw_xml).expect("encode raw xml");
    let raw_decoded =
        import_build_code(&raw_code, Some(&pack), Some(decoder)).expect("import raw PoB2 xml");
    assert!(raw_decoded.build.import_unsupported.is_empty());
    assert!(
        raw_decoded
            .build
            .scenario
            .conditions
            .contains(&ConditionKey::TakenSavageHitRecently)
    );
}

#[test]
fn seraphs_heart_and_grim_bargain_settle_expected_mitigation_and_darkness_rates() {
    use common::{assert_rejected_stat, level_20};
    use pobr_core::ConditionKey;
    let mut b = BuildSpec {
        base_life: 1000.,
        active_buffs: vec![level_20("GhostDancePlayer")],
        ..Default::default()
    };
    b.scenario.base_resistance_penalty = 0.;
    b.scenario.enemy_hit_damage = Some([0., 1000., 0., 0., 0.]);
    let base = checked(pack_eval(b.clone(), &[Ehp, FireMaxHit]));
    approx(base.metrics[&FireMaxHit], 1000.);
    approx(base.metrics[&Ehp], 1000.);

    // Seraph's Heart on a persistent buff: 20% of hits treat resistances as 90% -> expected hit = 0.8*1000 + 0.2*100 = 820.
    // Guaranteed FireMaxHit remains 1000.
    let mut seraph = b;
    common::link_buff(&mut seraph, "GhostDancePlayer", "SupportSeraphsHeartPlayer");
    let r_seraph = checked(pack_eval(seraph, &[Ehp, FireMaxHit]));
    approx(r_seraph.skill_use["resist_90_hit_chance_pct"], 20.);
    approx(r_seraph.metrics[&FireMaxHit], 1000.);
    approx(r_seraph.metrics[&Ehp], 1000. * 1000. / 820.);

    // Chaos Inoculation preserves 100% Chaos immunity (0 damage taken -> infinite Ehp/ChaosMaxHit)
    // and pure Physical hit mitigation under Seraph's Heart.
    let mut ci_base = BuildSpec {
        base_life: 1000.,
        base_es: 500.,
        active_buffs: vec![level_20("GhostDancePlayer")],
        ..passive_build("ci", &[("keystone_chaos_inoculation", 1.)])
    };
    ci_base.scenario.base_resistance_penalty = 0.;
    ci_base.scenario.enemy_hit_damage = Some([0., 0., 0., 0., 1000.]);
    let r_ci_chaos_plain = pack_eval(ci_base.clone(), &[Ehp, ChaosMaxHit, ChaosRes]);
    let mut ci_seraph_chaos = ci_base.clone();
    common::link_buff(
        &mut ci_seraph_chaos,
        "GhostDancePlayer",
        "SupportSeraphsHeartPlayer",
    );
    let r_ci_chaos = pack_eval(ci_seraph_chaos.clone(), &[Ehp, ChaosMaxHit, ChaosRes]);
    approx(r_ci_chaos.metrics[&ChaosRes], 100.);
    approx(
        r_ci_chaos.metrics[&ChaosMaxHit],
        r_ci_chaos_plain.metrics[&ChaosMaxHit],
    );
    assert_only_reason(&r_ci_chaos, "non_finite_metric", 1);
    assert_eq!(
        r_ci_chaos.coverage_gate.unsupported,
        r_ci_chaos_plain.coverage_gate.unsupported
    );
    assert_eq!(r_ci_chaos.metrics, r_ci_chaos_plain.metrics);

    // Even at 100% TreatResistsAs90Chance, CI keeps ChaosMaxHit at 100% immunity ceiling (never 90%).
    add_stat(
        &mut ci_seraph_chaos,
        "cap",
        "support_seraphs_heart_enemy_hits_%_chance_to_treat_all_resistances_as_90%",
        80.,
    );
    let r_ci_chaos_100 = pack_eval(ci_seraph_chaos, &[Ehp, ChaosMaxHit]);
    assert_only_reason(&r_ci_chaos_100, "non_finite_metric", 1);
    approx(
        r_ci_chaos_100.metrics[&ChaosMaxHit],
        r_ci_chaos_plain.metrics[&ChaosMaxHit],
    );

    // Mixed phys + chaos hit under CI + Seraph's Heart takes 0 chaos damage (finite Ehp = 501 * 1100 / 100).
    let mut ci_mixed = ci_base.clone();
    ci_mixed.scenario.enemy_hit_damage = Some([100., 0., 0., 0., 1000.]);
    common::link_buff(
        &mut ci_mixed,
        "GhostDancePlayer",
        "SupportSeraphsHeartPlayer",
    );
    let r_ci_mixed = checked(pack_eval(ci_mixed, &[Ehp]));
    approx(r_ci_mixed.metrics[&Ehp], 501. * 1100. / 100.);

    ci_base.scenario.enemy_hit_damage = Some([200., 0., 0., 0., 0.]);
    let r_ci_phys_plain = checked(pack_eval(ci_base.clone(), &[Ehp, PhysMaxHit]));
    let mut ci_seraph_phys = ci_base;
    common::link_buff(
        &mut ci_seraph_phys,
        "GhostDancePlayer",
        "SupportSeraphsHeartPlayer",
    );
    let r_ci_phys = checked(pack_eval(ci_seraph_phys, &[Ehp, PhysMaxHit]));
    approx(r_ci_phys.metrics[&PhysMaxHit], 501.);
    approx(r_ci_phys.metrics[&Ehp], 501.);
    approx(
        r_ci_phys.metrics[&PhysMaxHit],
        r_ci_phys_plain.metrics[&PhysMaxHit],
    );
    approx(r_ci_phys.metrics[&Ehp], r_ci_phys_plain.metrics[&Ehp]);

    // Also works when socketed on a Blasphemy curse host, and fails closed on a manual non-persistent curse.
    let mut curse_host = BuildSpec {
        base_life: 1000.,
        active_buffs: vec![level_20("TemporalChainsPlayer")],
        ..Default::default()
    };
    curse_host.scenario.base_resistance_penalty = 0.;
    curse_host.scenario.enemy_hit_damage = Some([0., 1000., 0., 0., 0.]);
    common::link_buff(
        &mut curse_host,
        "TemporalChainsPlayer",
        "SupportSeraphsHeartPlayer",
    );
    let r_manual = pack_eval(curse_host.clone(), &[Ehp]);
    assert_rejected_stat(
        &r_manual,
        "unmodeled_buff_support",
        "support_seraphs_heart_enemy_hits_%_chance_to_treat_all_resistances_as_90%",
    );
    approx(r_manual.metrics[&Ehp], 1000.);
    curse_host
        .meta_links
        .insert("TemporalChainsPlayer".into(), level_20("BlasphemyPlayer"));
    let r_aura = checked(pack_eval(curse_host, &[Ehp]));
    approx(r_aura.metrics[&Ehp], 1000. * 1000. / 820.);

    // Grim Bargain (lv20 = +22% consumed, 20% quality = +5% -> +27% inc; 180/min = 3/s Darkness regen if CritRecently)
    // combined with +15 flat maximum Darkness and -30% more Darkness consumed.
    let mut grim = BuildSpec {
        active_buffs: vec![level_20("GrimBargainPlayer")],
        active_buff_qualities: vec![("GrimBargainPlayer".into(), 20)],
        ..passive_build(
            "dark",
            &[
                ("maximum_darkness", 15.),
                ("skill_count_as_consuming_darkness_amount_+%_final", -30.),
            ],
        )
    };
    let r_idle = checked(pack_eval(grim.clone(), &[MaxLife]));
    approx(r_idle.skill_use["max_darkness"], 45.);
    assert!(!r_idle.skill_use.contains_key("darkness_per_second"));
    approx(r_idle.skill_use["darkness_consumed_mult"], 127. * 0.7);
    assert!(
        r_idle
            .relevant_conditions
            .contains(&ConditionKey::CritRecently)
    );
    activate(&mut grim, ConditionKey::CritRecently);
    let r_crit = checked(pack_eval(grim, &[MaxLife]));
    approx(r_crit.skill_use["darkness_per_second"], 3.);
}

#[test]
fn low_es_and_not_on_low_es_defences_are_mutually_exclusive_across_inputs() {
    use pobr_core::ScenarioVar::MissingEnergyShieldPct;
    let phys_max_hit = |budget: f64, armour: f64| {
        if armour <= 0. {
            budget
        } else {
            (budget + (budget * budget + 0.4 * armour * budget).sqrt()) / 2.
        }
    };
    let make_raw = |base_es: f64, missing: Option<f64>, low_box: bool, full_box: bool| {
        let mut b = passive_build(
            "es_mutex",
            &[
                (
                    "defend_with_%_of_armour_while_not_on_low_energy_shield",
                    120.,
                ),
                (
                    "djinn_ascendancy_energy_shield_recharge_rate_+%_final_on_low_energy_shield",
                    40.,
                ),
                ("evasion_rating_+%_while_es_full", 50.),
            ],
        );
        b.base_life = 1000.;
        b.base_es = base_es;
        b.base_armour = 5000.;
        b.base_evasion = 200.;
        if let Some(pct) = missing {
            set_var(&mut b, MissingEnergyShieldPct, pct);
        }
        if low_box {
            activate(&mut b, ConditionKey::OnLowEs);
        }
        if full_box {
            activate(&mut b, ConditionKey::OnFullEs);
        }
        eval_build(b, &[Armour, Evasion, EsRechargeRateMult, PhysMaxHit])
    };
    let make = |base_es: f64, missing: Option<f64>, low_box: bool, full_box: bool| {
        checked(make_raw(base_es, missing, low_box, full_box))
    };

    // 1. Only `on_low_es` checkbox (no missing_energy_shield_pct): boolean metrics stay mutually
    //    exclusive (140% recharge, 100% armour = 5000, 200 evasion), while continuous ES hit pools
    //    refuse to assume 100% MaxEs and report `missing_scenario_input:missing_energy_shield_pct`.
    let r_box = make_raw(1000., None, true, true);
    approx(r_box.metrics[&EsRechargeRateMult], 140.);
    approx(r_box.metrics[&Armour], 5000.);
    approx(r_box.metrics[&Evasion], 200.);
    approx(r_box.metrics[&PhysMaxHit], phys_max_hit(1000., 5000.));
    assert_only_reason(
        &r_box,
        "missing_scenario_input:missing_energy_shield_pct",
        1,
    );
    assert!(r_box.relevant_vars.contains(&MissingEnergyShieldPct));

    // 2. Explicit 0% missing ES overrides `on_low_es` checkbox -> not on low ES (120% armour = 6000).
    let r_zero = make(1000., Some(0.), true, true);
    assert!(!r_zero.derived_conditions.contains(&ConditionKey::OnLowEs));
    approx(r_zero.metrics[&EsRechargeRateMult], 100.);
    approx(r_zero.metrics[&Armour], 6000.);
    approx(r_zero.metrics[&Evasion], 300.);
    approx(r_zero.metrics[&PhysMaxHit], phys_max_hit(2000., 6000.));

    // 3. Explicit 64% missing ES (36% current ES > 35%) -> not on low ES, not full ES.
    let r_64 = make(1000., Some(64.), true, true);
    assert!(!r_64.derived_conditions.contains(&ConditionKey::OnLowEs));
    approx(r_64.metrics[&EsRechargeRateMult], 100.);
    approx(r_64.metrics[&Armour], 6000.);
    approx(r_64.metrics[&Evasion], 200.);
    approx(r_64.metrics[&PhysMaxHit], phys_max_hit(1360., 6000.));

    // 4. Explicit 65% missing ES (35% current ES <= 35%) -> on low ES.
    let r_65 = make(1000., Some(65.), false, true);
    assert!(r_65.derived_conditions.contains(&ConditionKey::OnLowEs));
    approx(r_65.metrics[&EsRechargeRateMult], 140.);
    approx(r_65.metrics[&Armour], 5000.);
    approx(r_65.metrics[&Evasion], 200.);
    approx(r_65.metrics[&PhysMaxHit], phys_max_hit(1350., 5000.));

    // 5. Explicit 100% missing ES (0% current ES) -> on low ES, 0 ES pool.
    let r_100 = make(1000., Some(100.), false, true);
    assert!(r_100.derived_conditions.contains(&ConditionKey::OnLowEs));
    approx(r_100.metrics[&EsRechargeRateMult], 140.);
    approx(r_100.metrics[&Armour], 5000.);
    approx(r_100.metrics[&Evasion], 200.);
    approx(r_100.metrics[&PhysMaxHit], phys_max_hit(1000., 5000.));

    // 6. Zero max ES -> neither OnLowEs, OnFullEs, nor not_on_low_es triggers.
    for (missing, low_box) in [(None, false), (None, true), (Some(0.), false)] {
        let r_no_es = make(0., missing, low_box, true);
        assert!(!r_no_es.derived_conditions.contains(&ConditionKey::OnLowEs));
        approx(r_no_es.metrics[&EsRechargeRateMult], 100.);
        approx(r_no_es.metrics[&Armour], 5000.);
        approx(r_no_es.metrics[&Evasion], 200.);
        approx(r_no_es.metrics[&PhysMaxHit], phys_max_hit(1000., 5000.));
    }

    // 7. Disciple of Varashta (nodes 56857 + 46091): toggling only `OnLowEs` must never combine
    //    low-ES recharge with 100%-ES phys armour/pool; supplying `MissingEnergyShieldPct = 65`
    //    restores complete, exact settlement.
    let pack = load_pack();
    let mut djinn = BuildSpec {
        base_life: 1000.,
        base_es: 2000.,
        allocated_passives: vec![56857, 46091],
        ..Default::default()
    };
    activate(&mut djinn, ConditionKey::OnLowEs);
    let r_djinn_ambig = eval_pack(
        &pack,
        djinn.clone(),
        &[Armour, FireMaxHit, PhysMaxHit, EsRechargeRateMult],
    );
    assert_only_reason(
        &r_djinn_ambig,
        "missing_scenario_input:missing_energy_shield_pct",
        1,
    );
    approx(r_djinn_ambig.metrics[&EsRechargeRateMult], 140.);
    approx(r_djinn_ambig.metrics[&Armour], 0.);
    approx(r_djinn_ambig.metrics[&FireMaxHit], 1000.);
    approx(r_djinn_ambig.metrics[&PhysMaxHit], 1000.);

    // Even when HitPools bypasses 100% of ES, node 56857 reading CurrentEs still fails closed.
    let mut djinn_bypass = djinn.clone();
    add_stat(
        &mut djinn_bypass,
        "bypass",
        "base_all_damage_bypass_energy_shield_%",
        100.,
    );
    let r_djinn_bypass = eval_pack(&pack, djinn_bypass, &[PhysMaxHit, EsRechargeRateMult]);
    assert_only_reason(
        &r_djinn_bypass,
        "missing_scenario_input:missing_energy_shield_pct",
        1,
    );
    approx(r_djinn_bypass.metrics[&PhysMaxHit], 1000.);
    approx(r_djinn_bypass.metrics[&EsRechargeRateMult], 140.);

    set_var(&mut djinn, MissingEnergyShieldPct, 65.);
    let expected_low = phys_max_hit(1700., 420.);
    assert_pack_values(
        &pack,
        djinn,
        [
            (Armour, 0.),
            (FireMaxHit, 1700.),
            (PhysMaxHit, expected_low),
            (EsRechargeRateMult, 140.),
        ],
    );

    // 8. `ModTag::PerVar` / `VarThresh` reading `ScenarioVar::MissingEnergyShieldPct` directly
    //    (e.g. `energy_shield_recharge_rate_+%_per_5%_missing_energy_shield = 3` with 1000 ES,
    //    `OnLowEs`, and 100% ES bypass) also fails closed until `MissingEnergyShieldPct` is set.
    let mut per_missing_es = passive_build(
        "per_missing_es",
        &[
            ("base_all_damage_bypass_energy_shield_%", 100.),
            (
                "energy_shield_recharge_rate_+%_per_5%_missing_energy_shield",
                3.,
            ),
        ],
    );
    per_missing_es.base_life = 1000.;
    per_missing_es.base_es = 1000.;
    activate(&mut per_missing_es, ConditionKey::OnLowEs);
    let r_per_ambig = eval_build(per_missing_es.clone(), &[PhysMaxHit, EsRechargeRateMult]);
    assert!(!r_per_ambig.complete);
    assert_only_reason(
        &r_per_ambig,
        "missing_scenario_input:missing_energy_shield_pct",
        1,
    );
    approx(r_per_ambig.metrics[&EsRechargeRateMult], 100.);

    set_var(&mut per_missing_es, MissingEnergyShieldPct, 65.);
    let r_per_65 = checked(eval_build(
        per_missing_es,
        &[PhysMaxHit, EsRechargeRateMult],
    ));
    approx(r_per_65.metrics[&EsRechargeRateMult], 139.);
}

#[test]
fn local_flask_spirit_and_charm_slot_mods_require_owning_slot_and_count_as_modeled() {
    use common::{assert_rejected_stat, entity_item_pkt, item_pkt};

    let pack = load_pack();
    let life_a = "Metadata/Items/Flasks/FourFlaskLife7";
    let life_b = "Metadata/Items/Flasks/FourFlaskLife6";
    let mana_a = "Metadata/Items/Flasks/FourFlaskMana7";
    let charm_id = "Metadata/Items/Flasks/FourCharm1";

    // 1. Local flask recovery mods scale ONLY their owning flask, never another flask or global mult.
    let base_flasks = BuildSpec {
        equipped_bases: vec![
            (SlotKind::Flask, life_a.into()),
            (SlotKind::Flask, life_b.into()),
            (SlotKind::Flask, mana_a.into()),
        ],
        ..Default::default()
    };
    let r_base = checked(eval_pack(
        &pack,
        base_flasks.clone(),
        &[FlaskRecoveryMult, FlaskManaRecoveryMult, ChaosRes],
    ));
    let mut owned = base_flasks.clone();
    owned.packets.push(entity_item_pkt(
        "life_a_mods",
        SlotKind::Flask,
        life_a,
        true,
        &[
            ("local_flask_life_to_recover_+%", 20., true),
            ("local_flask_life_to_recover_+%_final", 25., true),
            ("local_flask_always_drinking", 1., true),
        ],
    ));
    owned.packets.push(entity_item_pkt(
        "mana_a_mods",
        SlotKind::Flask,
        mana_a,
        true,
        &[("local_flask_mana_to_recover_+%", 15., true)],
    ));
    add_stat(
        &mut owned,
        "during",
        "chaos_resistance_+_while_using_flask",
        20.,
    );
    let r_owned = checked(eval_pack(
        &pack,
        owned,
        &[FlaskRecoveryMult, FlaskManaRecoveryMult, ChaosRes],
    ));
    approx(r_owned.metrics[&FlaskRecoveryMult], 100.);
    approx(r_owned.metrics[&FlaskManaRecoveryMult], 100.);
    approx(r_owned.metrics[&ChaosRes], 20.);
    assert!(
        r_owned
            .derived_conditions
            .contains(&ConditionKey::DuringFlask)
    );
    approx(r_owned.flasks[0].life, r_base.flasks[0].life * 1.20 * 1.25);
    approx(r_owned.flasks[1].life, r_base.flasks[1].life);
    approx(r_owned.flasks[2].mana, r_base.flasks[2].mana * 1.15);

    // Mismatched flask resource, armour carrying local_flask_always_drinking, charm, and orphan flask fail closed.
    let mut wrong_mana = base_flasks.clone();
    wrong_mana.packets.push(entity_item_pkt(
        "mana_with_life_mod",
        SlotKind::Flask,
        mana_a,
        true,
        &[("local_flask_life_to_recover_+%", 50., true)],
    ));
    let r_wm = eval_pack(&pack, wrong_mana, &[FlaskRecoveryMult]);
    assert_rejected_stat(&r_wm, "unmapped_stat_id", "local_flask_life_to_recover_+%");
    approx(r_wm.flasks[0].life, r_base.flasks[0].life);

    let mut armour_drink = BuildSpec {
        packets: vec![
            item_pkt(
                "chest",
                SlotKind::Armour,
                &[("local_flask_always_drinking", 1., true)],
            ),
            passive_pkt("during", &[("chaos_resistance_+_while_using_flask", 20.)]),
        ],
        ..Default::default()
    };
    let r_ad = eval_pack(&pack, armour_drink.clone(), &[ChaosRes]);
    assert_rejected_stat(&r_ad, "unmapped_stat_id", "local_flask_always_drinking");
    approx(r_ad.metrics[&ChaosRes], 0.);
    assert!(!r_ad.derived_conditions.contains(&ConditionKey::DuringFlask));

    armour_drink
        .equipped_bases
        .push((SlotKind::Charm, charm_id.into()));
    armour_drink.packets = vec![entity_item_pkt(
        "charm_drink",
        SlotKind::Charm,
        charm_id,
        true,
        &[("local_flask_always_drinking", 1., true)],
    )];
    assert_rejected_stat(
        &eval_pack(&pack, armour_drink, &[MaxLife]),
        "unmapped_stat_id",
        "local_flask_always_drinking",
    );

    let orphan_flask = BuildSpec {
        packets: vec![item_pkt(
            "orphan_flask",
            SlotKind::Flask,
            &[("local_flask_life_to_recover_+%_final", 25., true)],
        )],
        ..Default::default()
    };
    assert_rejected_stat(
        &eval_build(orphan_flask, &[FlaskRecoveryMult]),
        "unmapped_stat_id",
        "local_flask_life_to_recover_+%_final",
    );

    // `local_%_chance_to_gain_flask_charge_on_kill` (Domain 2 shared Flask/Charm mod) binds
    // strictly to its owning equipped flask or charm (`FlaskReport::on_use["charge_on_kill_pct"]`),
    // keeping global `FlaskChargeOnKillChance == 0.`, and failing closed with `unmapped_stat_id`
    // on passives, armour, orphan charms, and orphan flasks.
    let charm_other_id = "Metadata/Items/Flasks/FourCharm10";
    let mut kill_flasks = base_flasks.clone();
    kill_flasks
        .equipped_bases
        .push((SlotKind::Charm, charm_id.into()));
    kill_flasks
        .equipped_bases
        .push((SlotKind::Charm, charm_other_id.into()));
    kill_flasks.packets.push(entity_item_pkt(
        "life_a_kill",
        SlotKind::Flask,
        life_a,
        true,
        &[("local_%_chance_to_gain_flask_charge_on_kill", 20., true)],
    ));
    kill_flasks.packets.push(entity_item_pkt(
        "mana_a_kill",
        SlotKind::Flask,
        mana_a,
        true,
        &[("local_%_chance_to_gain_flask_charge_on_kill", 30., true)],
    ));
    kill_flasks.packets.push(entity_item_pkt(
        "charm_kill",
        SlotKind::Charm,
        charm_id,
        true,
        &[("local_%_chance_to_gain_flask_charge_on_kill", 34., true)],
    ));
    let r_kill_ok = checked(eval_pack(&pack, kill_flasks, &[FlaskChargeOnKillChance]));
    approx(r_kill_ok.flasks[0].on_use["charge_on_kill_pct"], 20.);
    assert!(
        !r_kill_ok.flasks[1]
            .on_use
            .contains_key("charge_on_kill_pct")
    );
    approx(r_kill_ok.flasks[2].on_use["charge_on_kill_pct"], 30.);
    approx(r_kill_ok.flasks[3].on_use["charge_on_kill_pct"], 34.);
    assert!(
        !r_kill_ok.flasks[4]
            .on_use
            .contains_key("charge_on_kill_pct")
    );
    approx(r_kill_ok.metrics[&FlaskChargeOnKillChance], 0.);

    for bad_kill_src in [
        passive_build(
            "passive_flask_kill",
            &[("local_%_chance_to_gain_flask_charge_on_kill", 30.)],
        ),
        BuildSpec {
            packets: vec![item_pkt(
                "chest_flask_kill",
                SlotKind::Armour,
                &[("local_%_chance_to_gain_flask_charge_on_kill", 30., true)],
            )],
            ..Default::default()
        },
        BuildSpec {
            packets: vec![entity_item_pkt(
                "orphan_charm_entity_kill",
                SlotKind::Charm,
                charm_id,
                true,
                &[("local_%_chance_to_gain_flask_charge_on_kill", 34., true)],
            )],
            ..Default::default()
        },
        BuildSpec {
            packets: vec![item_pkt(
                "orphan_charm_kill",
                SlotKind::Charm,
                &[("local_%_chance_to_gain_flask_charge_on_kill", 30., true)],
            )],
            ..Default::default()
        },
        BuildSpec {
            packets: vec![item_pkt(
                "orphan_flask_kill",
                SlotKind::Flask,
                &[("local_%_chance_to_gain_flask_charge_on_kill", 30., true)],
            )],
            ..Default::default()
        },
    ] {
        let r_bad_kill = eval_pack(&pack, bad_kill_src, &[FlaskChargeOnKillChance]);
        assert_rejected_stat(
            &r_bad_kill,
            "unmapped_stat_id",
            "local_%_chance_to_gain_flask_charge_on_kill",
        );
        approx(r_bad_kill.metrics[&FlaskChargeOnKillChance], 0.);
    }

    // 2. Local spirit mods only resolve on an owning sceptre; armour/passive sources fail closed.
    let sceptre_id = "Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre1";
    let sceptre_ok = BuildSpec {
        equipped_bases: vec![(SlotKind::WeaponMain, sceptre_id.into())],
        skip_base_implicits: true,
        packets: vec![entity_item_pkt(
            "sceptre",
            SlotKind::WeaponMain,
            sceptre_id,
            false,
            &[
                ("base_spirit", 184., false),
                ("local_spirit", 20., true),
                ("local_spirit_+%", 15., true),
            ],
        )],
        ..Default::default()
    };
    assert_pack_values(&pack, sceptre_ok.clone(), [(Spirit, 184.)]);
    let mut restricted = sceptre_ok;
    add_stat(
        &mut restricted,
        "restricted",
        "cannot_gain_spirit_from_equipment",
        1.,
    );
    assert_pack_values(&pack, restricted, [(Spirit, 0.)]);

    for (id, stat, val) in [
        ("armour_flat_spirit", "local_spirit", 50.),
        ("armour_pct_spirit", "local_spirit_+%", 30.),
    ] {
        let bad_armour = BuildSpec {
            packets: vec![
                item_pkt(id, SlotKind::Armour, &[(stat, val, true)]),
                passive_pkt("base", &[("base_spirit", 100.)]),
            ],
            ..Default::default()
        };
        let r_bad = eval_pack(&pack, bad_armour, &[Spirit]);
        assert_rejected_stat(&r_bad, "unexecuted_mod_key", stat);
        approx(r_bad.metrics[&Spirit], 100.);
    }

    // 3. Charm slot stats are combat-modeled (never NoCombatEffect), and non-belt local slots fail closed.
    let belt_id = "Metadata/Items/Belts/FourBelt1";
    let mut charm_b = BuildSpec {
        packets: vec![
            entity_item_pkt(
                "belt",
                SlotKind::Jewellery,
                belt_id,
                true,
                &[("local_charm_slots", 1., true)],
            ),
            passive_pkt("eff", &[("charm_effect_+%_per_empty_charm_slot", 10.)]),
        ],
        ..Default::default()
    };
    let r1 = checked(eval_pack(&pack, charm_b.clone(), &[CharmUtilityMult]));
    approx(r1.metrics[&CharmUtilityMult], 110.);
    assert_eq!(r1.coverage_gate.modeled_slots, 2);
    assert_eq!(r1.coverage_gate.no_combat_slots, 0);

    charm_b.packets[0].slots.push(pobr_core::StatSlot {
        stat_id: "local_additional_charm_slots".into(),
        value: 2.,
        is_local: true,
    });
    let mut with_spirit = charm_b.clone();
    add_stat(
        &mut with_spirit,
        "empty",
        "spirit_+_per_empty_charm_slot",
        40.,
    );
    assert_pack(with_spirit, [(Spirit, 120.)]);
    let r2 = checked(eval_pack(&pack, charm_b.clone(), &[CharmUtilityMult]));
    approx(r2.metrics[&CharmUtilityMult], 130.);
    assert_eq!(r2.coverage_gate.modeled_slots, 3);
    assert_eq!(r2.coverage_gate.no_combat_slots, 0);

    add_stat(&mut charm_b, "passive_charm", "num_charm_slots", 2.);
    let r3 = checked(eval_pack(&pack, charm_b.clone(), &[CharmUtilityMult]));
    approx(r3.metrics[&CharmUtilityMult], 150.);
    assert_eq!(r3.coverage_gate.modeled_slots, 4);
    assert_eq!(r3.coverage_gate.no_combat_slots, 0);

    // Non-belt equipment, unknown-base Amulet / WeGame Chakra, and pack-backed orphan empty
    // entity_id Jewellery packets carrying local_additional_charm_slots all fail closed.
    for (name, slot, entity) in [
        (
            "helmet_bad",
            SlotKind::Armour,
            "Metadata/Items/Armours/Helmets/FourHelmetInt1",
        ),
        ("chest_bad", SlotKind::Armour, BODY_ARMOUR),
        (
            "ring_bad",
            SlotKind::Jewellery,
            "Metadata/Items/Rings/FourRing1",
        ),
        ("orphan_jewellery_empty", SlotKind::Jewellery, ""),
        ("wg_item:0:Amulet:local", SlotKind::Jewellery, ""),
        ("wg_item:1:Chakra:local", SlotKind::Jewellery, ""),
        ("ui_slot:amulet", SlotKind::Jewellery, ""),
        ("ui_slot:amulet_spoof", SlotKind::Jewellery, "belt"),
    ] {
        let mut bad = charm_b.clone();
        bad.packets.push(entity_item_pkt(
            name,
            slot,
            entity,
            true,
            &[("local_additional_charm_slots", 2., true)],
        ));
        let r_bad = eval_pack(&pack, bad, &[CharmUtilityMult]);
        assert_rejected_stat(&r_bad, "unmapped_stat_id", "local_additional_charm_slots");
        approx(r_bad.metrics[&CharmUtilityMult], 150.);
    }

    // Custom `"belt"` entity_id works in both pack-backed and packless synthetic builds.
    let custom_belt = BuildSpec {
        packets: vec![
            entity_item_pkt(
                "ui_slot:belt",
                SlotKind::Jewellery,
                "belt",
                true,
                &[
                    ("local_charm_slots", 1., true),
                    ("local_additional_charm_slots", 1., true),
                ],
            ),
            passive_pkt("eff", &[("charm_effect_+%_per_empty_charm_slot", 10.)]),
        ],
        ..Default::default()
    };
    assert_pack_values(&pack, custom_belt.clone(), [(CharmUtilityMult, 120.)]);
    assert_values(custom_belt, [(CharmUtilityMult, 120.)]);
}

#[test]
fn overwhelming_strike_scales_stun_buildup_by_current_hit_crit_chance_not_crit_recently() {
    use pobr_core::WeaponSpec;

    // 1. Cross-matrix: {0%, 50%, 100%} crit chance x {CritRecently off, on} on passive node 57388.
    let pack = load_pack();
    for (base_crit, expected_stun) in [(0., 100.), (50., 115.), (100., 130.)] {
        for crit_recently in [false, true] {
            let mut b = BuildSpec {
                weapons: vec![common::main_hand(100., 1., base_crit)],
                allocated_passives: vec![57388],
                ..Default::default()
            };
            if crit_recently {
                activate(&mut b, ConditionKey::CritRecently);
            }
            let r = checked(eval_pack(&pack, b, &[StunBuildup]));
            approx(r.metrics[&StunBuildup], expected_stun);
        }
    }

    // 2. Conditional crit chance is NOT multiplied by hit_chance (< 100% accuracy still yields 130% at 100% crit).
    let mut low_hit = BuildSpec {
        weapons: vec![common::main_hand(100., 1., 100.)],
        allocated_passives: vec![57388],
        ..Default::default()
    };
    low_hit.scenario.enemy_evasion = Some(5000.);
    let r_hit = checked(eval_pack(&pack, low_hit, &[CritChance, StunBuildup]));
    assert!(r_hit.metrics[&CritChance] < 100.);
    approx(r_hit.metrics[&StunBuildup], 130.);

    // 3. Dual-wield preserves per-hand crit weighting (MH 100% crit = 130, OH 0% crit = 100 -> mean 115).
    let dw = BuildSpec {
        weapons: vec![
            common::main_hand(100., 1., 100.),
            WeaponSpec {
                slot: SlotKind::WeaponOff,
                base_phys_min: 100.,
                base_phys_max: 100.,
                base_aps: 1.,
                base_crit_pct: 0.,
                ..Default::default()
            },
        ],
        allocated_passives: vec![57388],
        ..Default::default()
    };
    assert_pack_values(&pack, dw, [(StunBuildup, 115.)]);
}

#[test]
fn shaman_adaptation_family_mitigation_siblings_and_invalid_stacks() {
    use pobr_core::ScenarioVar::{ColdAdaptations, FireAdaptations, LightningAdaptations};

    let pack = load_pack();
    let base_build = |passives: &[u32]| {
        let mut b = BuildSpec {
            base_life: 1000.,
            weapons: vec![common::main_hand(100., 1., 10.)],
            allocated_passives: passives.to_vec(),
            ..Default::default()
        };
        b.scenario.base_resistance_penalty = 0.;
        b.scenario.apply_crit_average = false;
        b
    };

    // 1. Reactive Growth (58646) untimed: base -10% less elemental damage taken + -10% per matching stack.
    let mut rg = base_build(&[58646]);
    let r0 = checked(eval_pack(
        &pack,
        rg.clone(),
        &[FireMaxHit, ColdMaxHit, LightningMaxHit],
    ));
    approx(r0.skill_use["max_adaptations"], 3.);
    approx(r0.skill_use["adaptation_effect_mult"], 100.);
    assert!(!r0.skill_use.contains_key("adaptation_duration_seconds"));
    assert!(!r0.skill_use.contains_key("fire_adaptations"));
    for var in [FireAdaptations, ColdAdaptations, LightningAdaptations] {
        assert!(r0.relevant_vars.contains(&var));
    }
    approx(r0.metrics[&FireMaxHit], 1000. / 0.90);
    approx(r0.metrics[&ColdMaxHit], 1000. / 0.90);
    approx(r0.metrics[&LightningMaxHit], 1000. / 0.90);

    set_var(&mut rg, FireAdaptations, 2.);
    set_var(&mut rg, ColdAdaptations, 1.);
    let r_split = checked(eval_pack(
        &pack,
        rg,
        &[FireMaxHit, ColdMaxHit, LightningMaxHit],
    ));
    approx(r_split.metrics[&FireMaxHit], 1000. / (0.90 * 0.80));
    approx(r_split.metrics[&ColdMaxHit], 1000. / (0.90 * 0.90));
    approx(r_split.metrics[&LightningMaxHit], 1000. / 0.90);
    approx(r_split.skill_use["fire_adaptations"], 2.);
    approx(r_split.skill_use["cold_adaptations"], 1.);
    assert!(!r_split.skill_use.contains_key("lightning_adaptations"));

    // 2. Reactive Growth (58646) + Avatar of Evolution (61983): 2x effect, 5s duration scaled by adaptation_duration_+%.
    let mut evo = base_build(&[58646, 61983]);
    add_stat(&mut evo, "dur_inc", "adaptation_duration_+%", 40.);
    set_var(&mut evo, FireAdaptations, 3.);
    let r_evo = checked(eval_pack(&pack, evo, &[FireMaxHit, ColdMaxHit]));
    approx(r_evo.metrics[&FireMaxHit], 1000. / (0.90 * 0.40));
    approx(r_evo.metrics[&ColdMaxHit], 1000. / 0.90);
    approx(r_evo.skill_use["adaptation_effect_mult"], 200.);
    approx(r_evo.skill_use["adaptation_duration_seconds"], 7.);
    approx(r_evo.skill_use["fire_adaptations"], 3.);

    // 3. Sibling stats: max_adaptations_+, per-element offensive bonuses (attack + spell), and -100% floor clamp.
    let sibling_stats = [
        ("max_adaptations_+", 3.),
        ("damage_+%_per_fire_adaptation", 15.),
        ("attack_and_cast_speed_+%_per_cold_adaptation", 5.),
        ("critical_strike_chance_+%_per_lightning_adaptation", 20.),
    ];
    let mut sib = base_build(&[58646]);
    add_passives(&mut sib, "sib", &sibling_stats);
    set_var(&mut sib, FireAdaptations, 2.);
    set_var(&mut sib, ColdAdaptations, 1.);
    set_var(&mut sib, LightningAdaptations, 1.);
    let r_sib = checked(eval_pack(
        &pack,
        sib,
        &[MainHandAvgHit, CombinedAps, CritChance, FireMaxHit],
    ));
    approx(r_sib.skill_use["max_adaptations"], 6.);
    approx(r_sib.skill_use["adaptation_fire_damage_pct"], 30.);
    approx(r_sib.skill_use["adaptation_cold_speed_pct"], 5.);
    approx(r_sib.skill_use["adaptation_lightning_crit_pct"], 20.);
    approx(r_sib.metrics[&MainHandAvgHit], 130.);
    approx(r_sib.metrics[&CombinedAps], 1.05);
    approx(r_sib.metrics[&CritChance], 0.12);
    approx(r_sib.metrics[&FireMaxHit], 1000. / (0.90 * 0.80));

    // Verify Cold adaptation speed also applies to spells.
    let mut spell_sib = BuildSpec {
        spell_base: Some(common::spell(&[pobr_core::DamageType::Fire], 100.)),
        allocated_passives: vec![58646],
        ..Default::default()
    };
    add_passives(&mut spell_sib, "sib", &sibling_stats);
    set_var(&mut spell_sib, ColdAdaptations, 2.);
    approx(
        checked(eval_pack(&pack, spell_sib, &[CombinedAps])).metrics[&CombinedAps],
        1.10,
    );

    // 6 stacks x -20% = -120% clamps cleanly at -100% (incoming_mult floored to 1e-9, never negative/NaN).
    let mut floor = base_build(&[58646, 61983]);
    add_stat(&mut floor, "extra_cap", "max_adaptations_+", 3.);
    set_var(&mut floor, FireAdaptations, 6.);
    let r_floor = checked(eval_pack(&pack, floor, &[FireMaxHit]));
    assert!(r_floor.metrics[&FireMaxHit].is_finite() && r_floor.metrics[&FireMaxHit] >= 1e11);

    // 4. Fail-closed validation: over-cap, negative, fractional, and sourceless stacks reject with `invalid_event_input`.
    for (label, vars) in [
        (
            "over_cap",
            &[(FireAdaptations, 2.), (ColdAdaptations, 2.)][..],
        ),
        ("fractional", &[(FireAdaptations, 1.5)][..]),
        ("negative", &[(ColdAdaptations, -1.)][..]),
    ] {
        let mut bad = base_build(&[58646]);
        for &(var, val) in vars {
            set_var(&mut bad, var, val);
        }
        let r_bad = eval_pack(&pack, bad, &[FireMaxHit, ColdMaxHit]);
        assert_only_reason(&r_bad, "invalid_event_input", 1);
        approx(r_bad.metrics[&FireMaxHit], 1000. / 0.90);
        approx(r_bad.metrics[&ColdMaxHit], 1000. / 0.90);
        assert!(
            !r_bad.skill_use.contains_key("fire_adaptations"),
            "{label} must not emit active counts"
        );
    }

    // Without an adaptation gain source, standalone modifiers expose no ghost state and positive stacks fail closed.
    let mut no_src = base_build(&[61983]);
    add_passives(&mut no_src, "sib", &sibling_stats);
    let r_no_src_zero = checked(eval_pack(&pack, no_src.clone(), &[MainHandAvgHit]));
    approx(r_no_src_zero.metrics[&MainHandAvgHit], 100.);
    assert!(!r_no_src_zero.skill_use.contains_key("max_adaptations"));
    assert!(!r_no_src_zero.relevant_vars.contains(&FireAdaptations));

    set_var(&mut no_src, FireAdaptations, 1.);
    let r_no_src_bad = eval_pack(&pack, no_src, &[MainHandAvgHit]);
    assert_only_reason(&r_no_src_bad, "invalid_event_input", 1);
    approx(r_no_src_bad.metrics[&MainHandAvgHit], 100.);

    // 5. Default cap = 3 when `base_max_adaptations` is absent (e.g. clipboard Prospero's Coin),
    // and multiple `base_max_adaptations = 3` sources do not stack while `max_adaptations_+` adds.
    let mut coin = base_build(&[]);
    coin.packets.push(common::item_pkt(
        "prosperos_coin",
        SlotKind::Jewellery,
        &[
            (
                "gain_X_adaptation_matching_type_when_hit_by_elemental_damage",
                1.,
                false,
            ),
            (
                "ascendancy_druid_shaman_elemental_damage_taken_+%_final_per_matching_adaptation",
                -5.,
                false,
            ),
        ],
    ));
    set_var(&mut coin, FireAdaptations, 3.);
    let r_coin = checked(eval_pack(&pack, coin.clone(), &[FireMaxHit, ColdMaxHit]));
    approx(r_coin.skill_use["max_adaptations"], 3.);
    approx(r_coin.skill_use["fire_adaptations"], 3.);
    approx(r_coin.metrics[&FireMaxHit], 1000. / 0.85);
    approx(r_coin.metrics[&ColdMaxHit], 1000.);

    set_var(&mut coin, ColdAdaptations, 1.);
    let r_coin_over = eval_pack(&pack, coin, &[FireMaxHit]);
    assert_only_reason(&r_coin_over, "invalid_event_input", 1);

    let mut two_base = base_build(&[58646]);
    add_passives(
        &mut two_base,
        "second_base_and_extra",
        &[("base_max_adaptations", 3.), ("max_adaptations_+", 2.)],
    );
    set_var(&mut two_base, FireAdaptations, 5.);
    let r_two_base = checked(eval_pack(&pack, two_base.clone(), &[FireMaxHit]));
    approx(r_two_base.skill_use["max_adaptations"], 5.);
    approx(r_two_base.skill_use["fire_adaptations"], 5.);
    approx(r_two_base.metrics[&FireMaxHit], 1000. / (0.90 * 0.50));

    set_var(&mut two_base, ColdAdaptations, 1.);
    let r_two_base_over = eval_pack(&pack, two_base, &[FireMaxHit]);
    assert_only_reason(&r_two_base_over, "invalid_event_input", 1);
}

#[test]
fn recent_deflections_and_charge_consumption_gate_defences() {
    use pobr_core::ScenarioVar::SecondsSincePowerChargeConsumed;

    let mut b = passive_build(
        "recent",
        &[
            ("evasion_rating_+_if_you_have_deflected_a_hit_recently", 40.),
            ("evasion_rating_+%_if_have_not_been_hit_recently", 50.),
            ("energy_shield_+%_if_consumed_power_charge_recently", 30.),
        ],
    );
    b.base_evasion = 100.;
    b.base_es = 100.;
    activate(&mut b, ConditionKey::NotHitRecently);
    let r = assert_values(b.clone(), [(Evasion, 150.), (MaxEs, 100.)]);
    assert!(
        r.relevant_conditions
            .contains(&ConditionKey::DeflectedHitRecently)
    );
    assert!(r.relevant_vars.contains(&SecondsSincePowerChargeConsumed));

    activate(&mut b, ConditionKey::DeflectedHitRecently);
    set_var(&mut b, SecondsSincePowerChargeConsumed, 3.9);
    assert_values(b.clone(), [(Evasion, 140.), (MaxEs, 130.)]);
    set_var(&mut b, SecondsSincePowerChargeConsumed, 4.);
    assert_values(b, [(Evasion, 140.), (MaxEs, 100.)]);
}

#[test]
fn adaptive_skin_grants_max_resist_per_recent_elemental_hit() {
    use ConditionKey::{HitByColdRecently, HitByFireRecently, HitByLightningRecently};

    let pack = load_pack();
    let mut base = BuildSpec {
        allocated_passives: vec![43250], // shaman12: Adaptive Skin (+2% max res per recent hit element)
        ..Default::default()
    };
    base.scenario.base_resistance_penalty = 0.;
    add_stat(&mut base, "res", "base_resist_all_elements_%", 100.);

    // Unchecked: 75/75/75 and all three recent elemental hit conditions surface as relevant.
    let r0 = checked(eval_pack(
        &pack,
        base.clone(),
        &[FireRes, ColdRes, LightningRes],
    ));
    approx(r0.metrics[&FireRes], 75.);
    approx(r0.metrics[&ColdRes], 75.);
    approx(r0.metrics[&LightningRes], 75.);
    for cond in [HitByFireRecently, HitByColdRecently, HitByLightningRecently] {
        assert!(r0.relevant_conditions.contains(&cond));
    }

    // Selective activation raises only the matching element caps.
    let mut partial = base.clone();
    activate(&mut partial, HitByFireRecently);
    activate(&mut partial, HitByLightningRecently);
    assert_pack_values(
        &pack,
        partial,
        [(FireRes, 77.), (ColdRes, 75.), (LightningRes, 77.)],
    );

    // Each specific elemental recent-hit condition derives parent `BeenHitRecently` and
    // suppresses `NotHitRecently`-gated modifiers.
    let mut not_hit = base.clone();
    not_hit.base_evasion = 100.;
    add_stat(
        &mut not_hit,
        "not_hit_ev",
        "evasion_rating_+%_if_have_not_been_hit_recently",
        50.,
    );
    activate(&mut not_hit, ConditionKey::NotHitRecently);
    let r_unhit = checked(eval_pack(&pack, not_hit.clone(), &[Evasion]));
    assert!(
        !r_unhit
            .derived_conditions
            .contains(&ConditionKey::BeenHitRecently)
    );
    approx(r_unhit.metrics[&Evasion], 150.);

    for cond in [HitByFireRecently, HitByColdRecently, HitByLightningRecently] {
        let mut hit = not_hit.clone();
        activate(&mut hit, cond);
        let r_hit = checked(eval_pack(&pack, hit, &[Evasion]));
        assert!(
            r_hit
                .derived_conditions
                .contains(&ConditionKey::BeenHitRecently),
            "{cond:?} must derive BeenHitRecently"
        );
        approx(r_hit.metrics[&Evasion], 100.);
    }

    // Derived `BeenHitRecently` (from `HitByFireRecently` alone) activates >= 4s `SecondsSinceHitTaken`
    // windows (`4000ms`), while shorter `< 4s` windows (`3000ms`) remain unproven.
    for (duration_ms, expected_speed, expects_onslaught) in
        [(4000., 110., true), (3000., 100., false)]
    {
        let mut onslaught_on_hit = passive_build(
            "hit_onslaught",
            &[("unique_gain_onslaught_when_hit_duration_ms", duration_ms)],
        );
        activate(&mut onslaught_on_hit, HitByFireRecently);
        let r_onslaught = checked(eval_pack(&pack, onslaught_on_hit, &[MovementSpeed]));
        assert_eq!(
            r_onslaught
                .derived_conditions
                .contains(&ConditionKey::Onslaught),
            expects_onslaught
        );
        approx(r_onslaught.metrics[&MovementSpeed], expected_speed);
    }

    // Respects the 90% hard maximum resistance cap.
    let mut capped = base;
    add_stat(
        &mut capped,
        "max_all",
        "additional_maximum_all_resistances_%",
        14.,
    );
    for cond in [HitByFireRecently, HitByColdRecently, HitByLightningRecently] {
        activate(&mut capped, cond);
    }
    assert_pack_values(
        &pack,
        capped,
        [(FireRes, 90.), (ColdRes, 90.), (LightningRes, 90.)],
    );
}

#[test]
fn pob_config_decodes_recent_elemental_hits_and_current_life_percentage() {
    use ConditionKey::{
        HitByColdRecently, HitByFireRecently, HitByLightningRecently, OnFullLife, OnLowLife,
    };
    use pobr_core::{
        BuildDocument, ScenarioVar::MissingLifePct, export_build_code, import_build_code,
    };

    let pack = load_pack();
    let decoder = common::load_decoder();
    let import_xml = |inputs: &str| {
        let xml = format!(
            r#"<PathOfBuilding2><Build targetVersion="0_1" level="90" className="Druid"/><Config activeConfigSet="1"><ConfigSet id="1">{inputs}</ConfigSet></Config></PathOfBuilding2>"#
        );
        let code = pobr_core::build_export::encode_pob_xml(&xml).expect("encode xml");
        import_build_code(&code, Some(&pack), Some(decoder))
            .expect("import xml")
            .build
    };
    let roundtrip = |build: BuildSpec| {
        let code = export_build_code(
            BuildDocument {
                build,
                meta: Default::default(),
            },
            &pack,
            None,
            decoder,
        )
        .expect("export build code");
        import_build_code(&code, Some(&pack), Some(decoder)).expect("round-trip build code")
    };

    // 1. Export & re-import round-trip for HitBy*Recently and MissingLifePct combinations.
    let mut cfg = BuildSpec {
        class_name: "Druid".into(),
        ..Default::default()
    };
    cfg.scenario
        .conditions
        .extend([HitByFireRecently, HitByColdRecently, HitByLightningRecently]);
    let rt = roundtrip(cfg);
    assert!(rt.build.import_unsupported.is_empty());
    for c in [HitByFireRecently, HitByColdRecently, HitByLightningRecently] {
        assert!(rt.build.scenario.conditions.contains(&c));
    }

    let pob_base = import_xml("");
    let mut mid_life = pob_base.clone();
    mid_life.scenario.vars.insert(MissingLifePct, 27.5);
    let mid_rt = roundtrip(mid_life.clone());
    assert!(!mid_rt.meta.expect("meta").has_native_inputs);
    assert!(mid_rt.build.import_unsupported.is_empty());
    assert_eq!(mid_rt.build.scenario.vars[&MissingLifePct], 27.5);

    let mut stale_flags = mid_life;
    stale_flags
        .scenario
        .conditions
        .extend([OnFullLife, OnLowLife]);
    let stale_rt = roundtrip(stale_flags);
    assert!(stale_rt.build.import_unsupported.is_empty());
    assert_eq!(stale_rt.build.scenario.vars[&MissingLifePct], 27.5);

    let mut low_rt_cfg = pob_base.clone();
    low_rt_cfg.scenario.vars.insert(MissingLifePct, 70.);
    low_rt_cfg.scenario.conditions.insert(OnLowLife);
    let low_rt = roundtrip(low_rt_cfg);
    assert!(!low_rt.meta.expect("meta").has_native_inputs);
    assert!(low_rt.build.import_unsupported.is_empty());
    assert_eq!(low_rt.build.scenario.vars[&MissingLifePct], 70.);
    assert!(low_rt.build.scenario.conditions.contains(&OnLowLife));

    let mut full_rt_cfg = pob_base;
    full_rt_cfg.scenario.vars.insert(MissingLifePct, 0.);
    full_rt_cfg.scenario.conditions.insert(OnFullLife);
    let full_rt = roundtrip(full_rt_cfg);
    assert!(!full_rt.meta.expect("meta").has_native_inputs);
    assert!(full_rt.build.import_unsupported.is_empty());
    assert_eq!(full_rt.build.scenario.vars[&MissingLifePct], 0.);
    assert!(full_rt.build.scenario.conditions.contains(&OnFullLife));

    // 2. Raw PoB2 XML: recent elemental hits + valid current life percentages.

    let ok = import_xml(
        r#"<Input name="conditionHitByFireDamageRecently" boolean="true"/>
           <Input name="conditionHitByLightningDamageRecently" boolean="true"/>
           <Input name="multiplierCurrentLifePercentage" number="72.5"/>"#,
    );
    assert!(ok.import_unsupported.is_empty());
    assert!(ok.scenario.conditions.contains(&HitByFireRecently));
    assert!(!ok.scenario.conditions.contains(&HitByColdRecently));
    assert!(ok.scenario.conditions.contains(&HitByLightningRecently));
    assert!(
        !ok.scenario
            .conditions
            .contains(&ConditionKey::NotHitRecently)
    );
    approx(ok.scenario.vars[&MissingLifePct], 27.5);

    // Boundary combinations matching Low Life (<= 35%) and Full Life (== 100%).
    let low_ok = import_xml(
        r#"<Input name="conditionLowLife" boolean="true"/>
           <Input name="multiplierCurrentLifePercentage" number="35"/>"#,
    );
    assert!(low_ok.import_unsupported.is_empty());
    assert!(low_ok.scenario.conditions.contains(&OnLowLife));
    assert!(!low_ok.scenario.conditions.contains(&OnFullLife));
    approx(low_ok.scenario.vars[&MissingLifePct], 65.);

    let full_ok = import_xml(
        r#"<Input name="conditionFullLife" boolean="true"/>
           <Input name="multiplierCurrentLifePercentage" number="100"/>"#,
    );
    assert!(full_ok.import_unsupported.is_empty());
    assert!(full_ok.scenario.conditions.contains(&OnFullLife));
    assert!(!full_ok.scenario.conditions.contains(&OnLowLife));
    approx(full_ok.scenario.vars[&MissingLifePct], 0.);

    let full_only = import_xml(r#"<Input name="conditionFullLife" boolean="true"/>"#);
    assert!(full_only.import_unsupported.is_empty());
    assert!(full_only.scenario.conditions.contains(&OnFullLife));
    assert!(!full_only.scenario.vars.contains_key(&MissingLifePct));

    // 3. Contradictory, out-of-range, and duplicate current life inputs fail closed and strip
    // conflicting `OnFullLife` / `OnLowLife` flags.
    for (inputs, reason) in [
        (
            r#"<Input name="conditionLowLife" boolean="true"/><Input name="multiplierCurrentLifePercentage" number="36"/>"#,
            "invalid_config_input",
        ),
        (
            r#"<Input name="conditionFullLife" boolean="true"/><Input name="multiplierCurrentLifePercentage" number="99"/>"#,
            "invalid_config_input",
        ),
        (
            r#"<Input name="conditionFullLife" boolean="true"/><Input name="multiplierCurrentLifePercentage" number="101"/>"#,
            "invalid_config_input",
        ),
        (
            r#"<Input name="conditionLowLife" boolean="true"/><Input name="multiplierCurrentLifePercentage" number="-1"/>"#,
            "invalid_config_input",
        ),
        (
            r#"<Input name="conditionFullLife" boolean="true"/><Input name="conditionLowLife" boolean="true"/><Input name="multiplierCurrentLifePercentage" number="100"/>"#,
            "invalid_config_input",
        ),
        (
            r#"<Input name="conditionFullLife" boolean="true"/><Input name="multiplierCurrentLifePercentage" number="50"/><Input name="multiplierCurrentLifePercentage" number="60"/>"#,
            "duplicate_config_input",
        ),
    ] {
        let bad = import_xml(inputs);
        assert!(
            bad.import_unsupported.iter().any(|u| u.reason == reason),
            "expected {reason} for {inputs}, got {:?}",
            bad.import_unsupported
        );
        assert!(!bad.scenario.vars.contains_key(&MissingLifePct));
        assert!(!bad.scenario.conditions.contains(&OnFullLife));
        assert!(!bad.scenario.conditions.contains(&OnLowLife));
    }
}

fn charm_pkt(id: &str, base: &str, slot: u8, trigger_stat: &str) -> pobr_core::SourcePacket {
    let mut pkt =
        common::entity_item_pkt(id, SlotKind::Charm, base, true, &[(trigger_stat, 1., true)]);
    pkt.provenance.charm = Some(pobr_core::types::CharmSource {
        slot,
        quality: 0,
        unique: None,
    });
    pkt
}

fn life_mana_charm_bases() -> Vec<(SlotKind, String)> {
    vec![
        (
            SlotKind::Flask,
            "Metadata/Items/Flasks/FourFlaskLife7".into(),
        ),
        (
            SlotKind::Flask,
            "Metadata/Items/Flasks/FourFlaskMana7".into(),
        ),
        (SlotKind::Charm, "Metadata/Items/Flasks/FourCharm1".into()),
    ]
}

#[test]
fn olroths_resolve_ward_expiry_guard() {
    use common::{assert_rejected_stat, entity_item_pkt, item_pkt};
    use pobr_core::ScenarioVar::{MissingWardPct, SecondsSinceLifeFlaskUse};
    use pobr_core::StatSlot;

    let pack = load_pack();
    let olroth_id = "Metadata/Items/Flasks/FourFlaskLife9";
    let mana_id = "Metadata/Items/Flasks/FourFlaskMana7";
    let olroth_tuple = [
        (
            "local_unique_flask_lose_%_of_current_ward_when_flask_effect_ends",
            50.,
            true,
        ),
        (
            "local_unique_flask_gain_%_of_lost_ward_as_guard_when_flask_effect_ends",
            200.,
            true,
        ),
        (
            "local_unique_flask_lost_ward_gained_as_guard_duration_ms_when_flask_effect_ends",
            10_000.,
            true,
        ),
    ];

    // 800 max Ward at 25% missing -> 600 current Ward -> 300 lost -> 600 Guard for 10s after 3s flask duration.
    let mut b = BuildSpec {
        base_life: 1000.,
        base_mana: 500.,
        base_ward: 800.,
        skip_base_implicits: true,
        equipped_bases: vec![
            (SlotKind::Flask, olroth_id.into()),
            (SlotKind::Flask, mana_id.into()),
        ],
        packets: vec![entity_item_pkt(
            "olroth",
            SlotKind::Flask,
            olroth_id,
            true,
            &olroth_tuple,
        )],
        ..Default::default()
    };
    set_var(&mut b, MissingWardPct, 25.);

    let r0 = checked(eval_pack(
        &pack,
        b.clone(),
        &[GuardPool, MaxWard, PhysMaxHit],
    ));
    approx(r0.metrics[&MaxWard], 800.);
    approx(r0.skill_use["ward_before_hit"], 600.);
    approx(r0.metrics[&GuardPool], 0.);
    // 1000 life + 600 current ward = 1600 one-shot threshold before Guard activates.
    approx(r0.metrics[&PhysMaxHit], 1600.);
    assert!(r0.relevant_conditions.contains(&ConditionKey::GuardActive));
    assert!(r0.relevant_vars.contains(&MissingWardPct));
    assert!(r0.relevant_vars.contains(&SecondsSinceLifeFlaskUse));

    let life_flask = &r0.flasks[0];
    approx(life_flask.duration_seconds, 3.);
    approx(life_flask.on_use["ward_lost_on_expiry"], 300.);
    approx(life_flask.on_use["guard_on_expiry"], 600.);
    approx(life_flask.on_use["guard_duration_seconds"], 10.);

    // Without explicit clock, `GuardActive` activates the post-expiry snapshot: 300 Ward consumed
    // to grant 600 Guard -> 1000 life + 300 remaining ward + 600 guard = 1900 PhysMaxHit.
    let mut b_toggle = b.clone();
    activate(&mut b_toggle, ConditionKey::GuardActive);
    let r_toggle = checked(eval_pack(
        &pack,
        b_toggle,
        &[GuardPool, MaxWard, PhysMaxHit],
    ));
    approx(r_toggle.metrics[&MaxWard], 800.);
    approx(r_toggle.skill_use["ward_before_hit"], 300.);
    approx(r_toggle.metrics[&GuardPool], 600.);
    approx(r_toggle.metrics[&PhysMaxHit], 1900.);

    // Explicit `SecondsSinceLifeFlaskUse` window is `[3.0, 13.0)`: before expiry (`2.9s`) and after (`13.0s`)
    // keep 600 Ward and grant 0 Guard even if `GuardActive` is forced on; inside the window, 300 Ward is
    // deducted and converted to 600 Guard (`1000 + 300 + 600 = 1900`).
    for (t, expected_ward, expected_guard, expected_hit) in [
        (0., 600., 0., 1600.),
        (2.9, 600., 0., 1600.),
        (3.0, 300., 600., 1900.),
        (12.9, 300., 600., 1900.),
        (13.0, 600., 0., 1600.),
    ] {
        let mut timed = b.clone();
        set_var(&mut timed, SecondsSinceLifeFlaskUse, t);
        if expected_guard == 0. {
            activate(&mut timed, ConditionKey::GuardActive);
        }
        let rt = checked(eval_pack(&pack, timed, &[GuardPool, MaxWard, PhysMaxHit]));
        approx(rt.metrics[&MaxWard], 800.);
        approx(rt.skill_use["ward_before_hit"], expected_ward);
        approx(rt.metrics[&GuardPool], expected_guard);
        approx(rt.metrics[&PhysMaxHit], expected_hit);
    }

    // 0 max Ward (BD#8 case) and >100% lose_pct clamp settle cleanly.
    let mut zero_ward = b.clone();
    zero_ward.base_ward = 0.;
    let r_zw = checked(eval_pack(&pack, zero_ward, &[GuardPool, MaxWard]));
    approx(r_zw.metrics[&GuardPool], 0.);
    approx(r_zw.flasks[0].on_use["ward_lost_on_expiry"], 0.);
    approx(r_zw.flasks[0].on_use["guard_on_expiry"], 0.);
    approx(r_zw.flasks[0].on_use["guard_duration_seconds"], 10.);

    let mut clamp_lose = b.clone();
    clamp_lose.packets[0].slots[0].value = 150.;
    let r_cl = checked(eval_pack(&pack, clamp_lose, &[MaxWard]));
    approx(r_cl.flasks[0].on_use["ward_lost_on_expiry"], 600.);
    approx(r_cl.flasks[0].on_use["guard_on_expiry"], 1200.);

    // Fail-closed validation: partial Olroth tuple, duplicate slot, multi-life-flask ambiguity,
    // non-life-flask / passive / orphan sources, and non-positive rolls.
    for keep in 1..=2 {
        let mut partial = b.clone();
        partial.packets[0].slots.truncate(keep);
        let rp = eval_pack(&pack, partial, &[GuardPool]);
        assert_eq!(rp.coverage_gate.unsupported.len(), keep);
        for s in &olroth_tuple[..keep] {
            assert_rejected_stat(&rp, "invalid_flask_parameters", s.0);
        }
        assert!(!rp.flasks[0].on_use.contains_key("guard_on_expiry"));
    }

    let mut dup = b.clone();
    dup.packets[0].slots.push(StatSlot {
        stat_id: olroth_tuple[2].0.into(),
        value: 10_000.,
        is_local: true,
    });
    let r_dup = eval_pack(&pack, dup, &[GuardPool]);
    assert_rejected_stat(&r_dup, "complex_mechanic", olroth_tuple[2].0);
    approx(r_dup.flasks[0].on_use["guard_on_expiry"], 600.);

    let mut two_life = b;
    two_life.equipped_bases.push((
        SlotKind::Flask,
        "Metadata/Items/Flasks/FourFlaskLife7".into(),
    ));
    let r_amb = eval_pack(&pack, two_life, &[GuardPool]);
    for s in &olroth_tuple {
        assert_rejected_stat(&r_amb, "ambiguous_flask_base", s.0);
    }
    approx(r_amb.metrics[&GuardPool], 0.);

    for bad_src in [
        passive_build("passive_olroth", &[(olroth_tuple[0].0, 50.)]),
        BuildSpec {
            equipped_bases: vec![(SlotKind::Flask, mana_id.into())],
            packets: vec![entity_item_pkt(
                "mana_olroth",
                SlotKind::Flask,
                mana_id,
                true,
                &[olroth_tuple[0]],
            )],
            ..Default::default()
        },
        BuildSpec {
            packets: vec![item_pkt(
                "orphan_olroth",
                SlotKind::Flask,
                &[olroth_tuple[0]],
            )],
            ..Default::default()
        },
        BuildSpec {
            equipped_bases: vec![(SlotKind::Flask, olroth_id.into())],
            packets: vec![entity_item_pkt(
                "neg_olroth",
                SlotKind::Flask,
                olroth_id,
                true,
                &[(olroth_tuple[0].0, -10., true)],
            )],
            ..Default::default()
        },
    ] {
        let rb = eval_pack(&pack, bad_src, &[GuardPool]);
        assert_rejected_stat(&rb, "complex_mechanic", olroth_tuple[0].0);
    }

    for (bad_ward_v, bad_reason) in [
        (0., "complex_mechanic"),
        (-10., "complex_mechanic"),
        (f64::NAN, "non_finite_value"),
        (f64::INFINITY, "non_finite_value"),
    ] {
        let mut bad_tuple = olroth_tuple;
        bad_tuple[1].1 = bad_ward_v;
        let bad_olroth = BuildSpec {
            base_ward: 800.,
            skip_base_implicits: true,
            equipped_bases: vec![(SlotKind::Flask, olroth_id.into())],
            packets: vec![entity_item_pkt(
                "bad_ward_guard",
                SlotKind::Flask,
                olroth_id,
                true,
                &bad_tuple,
            )],
            ..Default::default()
        };
        let r_bw = eval_pack(&pack, bad_olroth, &[GuardPool]);
        assert_rejected_stat(&r_bw, bad_reason, olroth_tuple[1].0);
        assert_rejected_stat(&r_bw, "invalid_flask_parameters", olroth_tuple[0].0);
        assert_rejected_stat(&r_bw, "invalid_flask_parameters", olroth_tuple[2].0);
        assert_eq!(r_bw.coverage_gate.issue_count(), 3);
        assert_eq!(r_bw.coverage_gate.modeled_slots, 0);
        assert!(!r_bw.flasks[0].on_use.contains_key("guard_on_expiry"));
    }
}

#[test]
fn mind_phylacteries_charm_mana_drain() {
    let pack = load_pack();
    let mana_id = "Metadata/Items/Flasks/FourFlaskMana7";
    let charm_a = "Metadata/Items/Flasks/FourCharm1";
    let charm_b = "Metadata/Items/Flasks/FourCharm10";

    // Mind Phylacteries (18280): 20% of settled MaxMana drained per usable charm.
    let b = BuildSpec {
        base_life: 1000.,
        base_mana: 500.,
        skip_base_implicits: true,
        allocated_passives: vec![18280],
        equipped_bases: vec![
            (SlotKind::Flask, mana_id.into()),
            (SlotKind::Charm, charm_a.into()),
            (SlotKind::Charm, charm_b.into()),
        ],
        packets: vec![
            charm_pkt(
                "charm_a",
                charm_a,
                1,
                "local_flask_use_on_affected_by_freeze",
            ),
            charm_pkt(
                "charm_b",
                charm_b,
                2,
                "local_flask_use_on_affected_by_ignite",
            ),
        ],
        ..Default::default()
    };

    let r0 = checked(eval_pack(&pack, b.clone(), &[MaxMana]));
    assert!(!r0.flasks[0].on_use.contains_key("expended_mana_cost"));
    let expected_charm_mana = r0.metrics[&MaxMana] * 0.20;
    approx(
        r0.flasks[1].on_use["expended_mana_cost"],
        expected_charm_mana,
    );
    approx(
        r0.flasks[2].on_use["expended_mana_cost"],
        expected_charm_mana,
    );

    // CannotUseCharms (Oasis), Blood Magic (0 MaxMana), and 0 equipped charms model Mind Phylacteries
    // cleanly without emitting bogus charm mana costs, while Blood Magic keeps full-charge charm previews.
    let mut oasis = b.clone();
    add_stat(&mut oasis, "oasis", "cannot_use_charms", 1.);
    let r_oasis = checked(eval_pack(&pack, oasis, &[MaxMana]));
    assert!(r_oasis.flasks[1].on_use.is_empty());
    assert!(r_oasis.flasks[2].on_use.is_empty());

    let mut blood_magic = b;
    add_stat(&mut blood_magic, "bm", "keystone_blood_magic", 1.);
    blood_magic.scenario.charm_event = Some(pobr_core::CharmEvent::Freeze);
    let r_bm = checked(eval_pack(&pack, blood_magic, &[MaxMana]));
    approx(r_bm.metrics[&MaxMana], 0.);
    assert!(!r_bm.flasks[1].on_use.contains_key("expended_mana_cost"));
    assert!(!r_bm.flasks[2].on_use.contains_key("expended_mana_cost"));
    assert!(r_bm.flasks[1].uses_from_full > 0 && r_bm.flasks[1].duration_seconds > 0.);
    assert!(r_bm.flasks[1].triggered && !r_bm.flasks[2].triggered);

    let no_charms = BuildSpec {
        base_mana: 400.,
        allocated_passives: vec![18280],
        ..Default::default()
    };
    let _ = checked(eval_pack(&pack, no_charms, &[MaxMana]));

    let drain_stat = "drain_%_max_mana_to_activate_expended_charms";
    for (bad_v, reason) in [
        (0., "invalid_flask_parameters"),
        (-20., "invalid_flask_parameters"),
        (f64::NAN, "non_finite_value"),
        (f64::INFINITY, "non_finite_value"),
    ] {
        let r_bd = eval_pack(
            &pack,
            passive_build("bad_drain", &[(drain_stat, bad_v)]),
            &[MaxMana],
        );
        assert_only_reason(&r_bd, reason, 1);
        assert_eq!(r_bd.coverage_gate.modeled_slots, 0);
    }
    let two_neg_drain = passive_build("two_neg_drain", &[(drain_stat, -10.), (drain_stat, -10.)]);
    let r_tnd = eval_pack(&pack, two_neg_drain, &[MaxMana]);
    assert_only_reason(&r_tnd, "invalid_flask_parameters", 2);
    assert_eq!(r_tnd.coverage_gate.modeled_slots, 0);

    let mixed_drain = BuildSpec {
        base_mana: 500.,
        skip_base_implicits: true,
        equipped_bases: vec![(SlotKind::Charm, charm_a.into())],
        packets: vec![
            passive_pkt("mixed_drain", &[(drain_stat, 20.), (drain_stat, -5.)]),
            charm_pkt(
                "charm_one",
                charm_a,
                1,
                "local_flask_use_on_affected_by_freeze",
            ),
        ],
        ..Default::default()
    };
    let r_md = eval_pack(&pack, mixed_drain, &[MaxMana]);
    assert_only_reason(&r_md, "invalid_flask_parameters", 1);
    approx(r_md.coverage_gate.unsupported[0].value, -5.);
    assert_eq!(r_md.coverage_gate.modeled_slots, 2);
    approx(
        r_md.flasks[0].on_use["expended_mana_cost"],
        r_md.metrics[&MaxMana] * 0.20,
    );

    // Conditional charm mana drain does not false-flag `invalid_flask_parameters` when inactive.
    let cond_drain_stat = "drain_%_max_mana_to_activate_expended_charms_while_moving";
    let mut cond_drain = BuildSpec {
        base_mana: 500.,
        skip_base_implicits: true,
        equipped_bases: vec![(SlotKind::Charm, charm_a.into())],
        packets: vec![
            passive_pkt("cond_drain", &[(cond_drain_stat, 20.)]),
            charm_pkt(
                "charm_cond",
                charm_a,
                1,
                "local_flask_use_on_affected_by_freeze",
            ),
        ],
        ..Default::default()
    };
    let r_cd_off = checked(eval_pack(&pack, cond_drain.clone(), &[MaxMana]));
    assert!(!r_cd_off.flasks[0].on_use.contains_key("expended_mana_cost"));
    activate(&mut cond_drain, ConditionKey::WhileMoving);
    let r_cd_on = checked(eval_pack(&pack, cond_drain, &[MaxMana]));
    approx(
        r_cd_on.flasks[0].on_use["expended_mana_cost"],
        r_cd_on.metrics[&MaxMana] * 0.20,
    );
}

#[test]
fn knight_damage_reduction_requires_exactly_one_nearby_rare_or_unique() {
    let mut b = passive_build(
        "knight",
        &[(
            "knight_damage_taken_+%_final_when_there_is_exactly_one_rare_or_unique_enemy_in_your_presence",
            -15.,
        )],
    );
    b.base_life = 850.;
    for (count, hit) in [(0., 850.), (1., 1000.), (2., 850.)] {
        set_var(
            &mut b,
            pobr_core::ScenarioVar::NearbyRareOrUniqueEnemies,
            count,
        );
        assert_values(b.clone(), [(PhysMaxHit, hit)]);
    }
}

#[test]
fn honourbound_valour_in_presence() {
    use pobr_core::ScenarioVar::ValourStacks;

    let pack = load_pack();

    // Honourbound (39210) & standalone presence Valour rate: enables +1% more Armour/Evasion per Valour
    // and reports `valour_per_second_in_presence = val / 2` gated on Rare/Unique in Presence.
    let mut valour_b = BuildSpec {
        base_armour: 1000.,
        base_evasion: 2000.,
        skip_base_implicits: true,
        ..passive_build(
            "honour",
            &[(
                "gain_X_valour_every_2_seconds_while_rare_unique_monster_in_presence",
                4.,
            )],
        )
    };
    set_var(&mut valour_b, ValourStacks, 25.);
    let r_val = checked(eval_pack(&pack, valour_b.clone(), &[Armour, Evasion]));
    approx(r_val.metrics[&Armour], 1250.);
    approx(r_val.metrics[&Evasion], 2500.);
    approx(r_val.skill_use["valour_stacks"], 25.);
    approx(r_val.skill_use["max_valour_stacks"], 40.);
    assert!(
        !r_val
            .skill_use
            .contains_key("valour_per_second_in_presence")
    );
    assert!(r_val.relevant_vars.contains(&ValourStacks));
    assert!(
        r_val
            .relevant_conditions
            .contains(&ConditionKey::EnemyRareOrUnique)
    );

    activate(&mut valour_b, ConditionKey::EnemyRareOrUnique);
    let r_val_pres = checked(eval_pack(&pack, valour_b.clone(), &[Armour]));
    approx(r_val_pres.skill_use["valour_per_second_in_presence"], 2.);

    valour_b.scenario.enemy_distance = Some(100.);
    let r_val_far = checked(eval_pack(&pack, valour_b, &[Armour]));
    assert!(
        !r_val_far
            .skill_use
            .contains_key("valour_per_second_in_presence")
    );

    let mut node_honour = BuildSpec {
        base_armour: 1000.,
        skip_base_implicits: true,
        allocated_passives: vec![39210],
        ..Default::default()
    };
    activate(&mut node_honour, ConditionKey::EnemyRareOrUnique);
    set_var(&mut node_honour, ValourStacks, 50.);
    let r_node_h = checked(eval_pack(&pack, node_honour, &[Armour]));
    approx(r_node_h.metrics[&Armour], 1400.);
    approx(r_node_h.skill_use["valour_per_10_glory"], 4.);
    approx(r_node_h.skill_use["valour_per_second_in_presence"], 2.);

    let valour_interval_stat =
        "gain_X_valour_every_2_seconds_while_rare_unique_monster_in_presence";
    for (bad_val, reason) in [
        (0., "complex_mechanic"),
        (-4., "complex_mechanic"),
        (f64::NAN, "non_finite_value"),
        (f64::INFINITY, "non_finite_value"),
    ] {
        let mut bad_h = BuildSpec {
            base_armour: 1000.,
            base_evasion: 2000.,
            skip_base_implicits: true,
            ..passive_build("bad_honour", &[(valour_interval_stat, bad_val)])
        };
        activate(&mut bad_h, ConditionKey::EnemyRareOrUnique);
        set_var(&mut bad_h, ValourStacks, 25.);
        let r_bh = eval_pack(&pack, bad_h, &[Armour, Evasion]);
        assert_only_reason(&r_bh, reason, 1);
        assert_eq!(r_bh.coverage_gate.modeled_slots, 0);
        assert!(!r_bh.relevant_vars.contains(&ValourStacks));
        assert!(
            !r_bh
                .relevant_conditions
                .contains(&ConditionKey::EnemyRareOrUnique)
        );
        approx(r_bh.metrics[&Armour], 1000.);
        approx(r_bh.metrics[&Evasion], 2000.);
        assert!(!r_bh.skill_use.contains_key("valour_stacks"));
        assert!(!r_bh.skill_use.contains_key("valour_per_second_in_presence"));
    }
    let mut stacked_honour = BuildSpec {
        base_armour: 1000.,
        base_evasion: 2000.,
        skip_base_implicits: true,
        ..passive_build(
            "stacked_honour",
            &[(valour_interval_stat, 4.), (valour_interval_stat, -4.)],
        )
    };
    activate(&mut stacked_honour, ConditionKey::EnemyRareOrUnique);
    set_var(&mut stacked_honour, ValourStacks, 25.);
    let r_sh = eval_pack(&pack, stacked_honour, &[Armour, Evasion]);
    assert_only_reason(&r_sh, "complex_mechanic", 1);
    approx(r_sh.coverage_gate.excluded[0].value, -4.);
    assert_eq!(r_sh.coverage_gate.modeled_slots, 1);
    assert!(r_sh.relevant_vars.contains(&ValourStacks));
    approx(r_sh.metrics[&Armour], 1250.);
    approx(r_sh.metrics[&Evasion], 2500.);
    approx(r_sh.skill_use["valour_per_second_in_presence"], 2.);
}

#[test]
fn righteous_bastion_guard_on_block() {
    use common::assert_rejected_stat;

    let pack = load_pack();

    // Righteous Bastion (60095): fails closed without `enemy_hit_damage` or on non-positive roll;
    // grants post-mitigation `blocked_dmg * pct` Guard gated on `BlockedRecently` & `GuardActive`.
    let mut bastion = BuildSpec {
        base_life: 1000.,
        base_block_chance: 30.,
        skip_base_implicits: true,
        allocated_passives: vec![60095],
        ..passive_build("res", &[("base_fire_damage_resistance_%", 60.)])
    };
    bastion.scenario.base_resistance_penalty = 0.;
    assert_rejected_stat(
        &eval_pack(&pack, bastion.clone(), &[GuardPool]),
        "missing_scenario_input:enemy_hit_damage",
        "gain_guard_equal_to_%_of_damage_blocked_on_block",
    );
    for (bad_guard, reason) in [
        (0., "complex_mechanic"),
        (-10., "complex_mechanic"),
        (f64::NAN, "non_finite_value"),
        (f64::INFINITY, "non_finite_value"),
    ] {
        let mut bad_bastion = passive_build(
            "bad_b",
            &[(
                "gain_guard_equal_to_%_of_damage_blocked_on_block",
                bad_guard,
            )],
        );
        set_physical_hit(&mut bad_bastion, 500.);
        let r_bb = eval_pack(&pack, bad_bastion, &[GuardPool]);
        assert_only_reason(&r_bb, reason, 1);
        assert_eq!(r_bb.coverage_gate.modeled_slots, 0);
        approx(r_bb.metrics[&GuardPool], 0.);
        assert!(!r_bb.skill_use.contains_key("guard_on_block"));
    }

    // 1000 incoming Fire hit at 60% Fire Res -> 400 mitigated hit -> 25% of 400 = 100 Guard on Block.
    bastion.scenario.enemy_hit_damage = Some([0., 1000., 0., 0., 0.]);
    let r_b0 = checked(eval_pack(&pack, bastion.clone(), &[GuardPool, FireMaxHit]));
    approx(r_b0.skill_use["guard_on_block"], 100.);
    approx(r_b0.metrics[&GuardPool], 0.);
    approx(r_b0.metrics[&FireMaxHit], 2500.);
    assert!(
        r_b0.relevant_conditions
            .contains(&ConditionKey::BlockedRecently)
    );
    assert!(
        r_b0.relevant_conditions
            .contains(&ConditionKey::GuardActive)
    );

    activate(&mut bastion, ConditionKey::BlockedRecently);
    let r_b1 = checked(eval_pack(&pack, bastion.clone(), &[GuardPool, FireMaxHit]));
    approx(r_b1.metrics[&GuardPool], 100.);
    approx(r_b1.metrics[&FireMaxHit], 2500.);

    activate(&mut bastion, ConditionKey::GuardActive);
    let r_b2 = checked(eval_pack(&pack, bastion.clone(), &[GuardPool, FireMaxHit]));
    approx(r_b2.metrics[&GuardPool], 100.);
    // (1000 life + 100 guard) / 0.40 = 2750 FireMaxHit.
    approx(r_b2.metrics[&FireMaxHit], 2750.);

    // Taking 20% of blocked damage reduces prevented damage to 80% -> 400 * 0.80 * 0.25 = 80 Guard.
    let mut partial_blk = bastion.clone();
    add_stat(
        &mut partial_blk,
        "glancing",
        "base_block_%_damage_taken",
        20.,
    );
    let r_pb = checked(eval_pack(&pack, partial_blk, &[GuardPool]));
    approx(r_pb.skill_use["guard_on_block"], 80.);
    approx(r_pb.metrics[&GuardPool], 80.);

    // Strongest Guard wins via `.max()` when paired with stun Guard.
    add_stat(&mut bastion, "stun_g", "gain_X_guard_on_stun", 160.);
    activate(&mut bastion, ConditionKey::StunnedEnemyRecently);
    approx(
        checked(eval_pack(&pack, bastion, &[GuardPool])).metrics[&GuardPool],
        160.,
    );
}

#[test]
fn chronomancer_phased_form_delayed_hit_ehp() {
    let pack = load_pack();

    // Chronomancer Phased Form (28153): 0.70 H immediate (one-shot MaxHit = 1000 / 0.70),
    // + 0.30 * 0.70 H = 0.21 H after 4s -> 0.91 H sustained drain (EHP = 1000 / 0.91).
    let mut chrono = BuildSpec {
        base_life: 1000.,
        skip_base_implicits: true,
        allocated_passives: vec![28153],
        ..Default::default()
    };
    let r_no_hit = checked(eval_pack(&pack, chrono.clone(), &[PhysMaxHit]));
    approx(r_no_hit.metrics[&PhysMaxHit], 1000. / 0.70);
    approx(r_no_hit.skill_use["delayed_hit_damage_pct"], 30.);
    approx(r_no_hit.skill_use["delayed_hit_delay_seconds"], 4.);
    assert!(!r_no_hit.skill_use.contains_key("delayed_hit_damage"));
    assert!(!r_no_hit.skill_use.contains_key("ehp_before_delayed_damage"));

    chrono.scenario.enemy_accuracy = Some(1000.);
    set_physical_hit(&mut chrono, 1000.);
    let r_chrono = checked(eval_pack(&pack, chrono, &[PhysMaxHit, Ehp]));
    approx(r_chrono.metrics[&PhysMaxHit], 1000. / 0.70);
    approx(r_chrono.metrics[&Ehp], 1000. / 0.91);
    approx(
        r_chrono.skill_use["ehp_before_delayed_damage"],
        1000. / 0.70,
    );
    approx(r_chrono.skill_use["delayed_hit_damage"], 210.);

    // Standalone delayed-hit stat without -30% less damage taken deals 1.00 H now + 0.30 H after 4s.
    let delayed_stat = "chronomancer_take_%_of_hit_damage_4_seconds_after_being_hit";
    let mut standalone_delayed = BuildSpec {
        base_life: 1000.,
        base_block_chance: 20.,
        skip_base_implicits: true,
        ..passive_build("delayed_only", &[(delayed_stat, 30.)])
    };
    standalone_delayed.scenario.enemy_accuracy = Some(1000.);
    set_physical_hit(&mut standalone_delayed, 1000.);
    let r_sd = checked(eval_pack(&pack, standalone_delayed, &[PhysMaxHit, Ehp]));
    approx(r_sd.metrics[&PhysMaxHit], 1000.);
    approx(r_sd.metrics[&Ehp], 1000. / 1.30 / 0.8);
    approx(r_sd.skill_use["ehp_before_delayed_damage"], 1000. / 0.8);
    approx(r_sd.skill_use["delayed_hit_damage"], 300.);

    // Conditional delayed-hit mod must not false-flag `invalid_delayed_hit_damage` when inactive,
    // and applies normally once its condition is active.
    let cond_delayed_stat =
        "chronomancer_take_%_of_hit_damage_4_seconds_after_being_hit_while_moving";
    let mut cond_delayed = BuildSpec {
        base_life: 1000.,
        skip_base_implicits: true,
        ..passive_build("cond_delayed", &[(cond_delayed_stat, 30.)])
    };
    cond_delayed.scenario.enemy_accuracy = Some(1000.);
    set_physical_hit(&mut cond_delayed, 1000.);
    let r_cd_off = checked(eval_pack(&pack, cond_delayed.clone(), &[PhysMaxHit, Ehp]));
    approx(r_cd_off.metrics[&PhysMaxHit], 1000.);
    approx(r_cd_off.metrics[&Ehp], 1000.);
    assert!(!r_cd_off.skill_use.contains_key("delayed_hit_damage_pct"));
    assert!(!r_cd_off.skill_use.contains_key("delayed_hit_damage"));
    assert!(!r_cd_off.skill_use.contains_key("ehp_before_delayed_damage"));

    activate(&mut cond_delayed, ConditionKey::WhileMoving);
    let r_cd_on = checked(eval_pack(&pack, cond_delayed, &[PhysMaxHit, Ehp]));
    approx(r_cd_on.metrics[&PhysMaxHit], 1000.);
    approx(r_cd_on.metrics[&Ehp], 1000. / 1.30);
    approx(r_cd_on.skill_use["delayed_hit_damage_pct"], 30.);
    approx(r_cd_on.skill_use["delayed_hit_damage"], 300.);

    for (bad_delayed, reason) in [
        (0., "invalid_delayed_hit_damage"),
        (-30., "invalid_delayed_hit_damage"),
        (f64::NAN, "non_finite_value"),
        (f64::INFINITY, "non_finite_value"),
    ] {
        let mut bad_chrono = BuildSpec {
            base_life: 1000.,
            skip_base_implicits: true,
            ..passive_build("bad_chrono", &[(delayed_stat, bad_delayed)])
        };
        bad_chrono.scenario.enemy_accuracy = Some(1000.);
        set_physical_hit(&mut bad_chrono, 1000.);
        let r_bc = eval_pack(&pack, bad_chrono, &[PhysMaxHit, Ehp]);
        assert_only_reason(&r_bc, reason, 1);
        assert_eq!(r_bc.coverage_gate.modeled_slots, 0);
        approx(r_bc.metrics[&PhysMaxHit], 1000.);
        approx(r_bc.metrics[&Ehp], 1000.);
        assert!(!r_bc.skill_use.contains_key("delayed_hit_damage_pct"));
        assert!(!r_bc.skill_use.contains_key("delayed_hit_damage"));
    }
    let mut two_neg_chrono = BuildSpec {
        base_life: 1000.,
        skip_base_implicits: true,
        ..passive_build(
            "two_neg_chrono",
            &[(delayed_stat, -10.), (delayed_stat, -20.)],
        )
    };
    two_neg_chrono.scenario.enemy_accuracy = Some(1000.);
    set_physical_hit(&mut two_neg_chrono, 1000.);
    let r_tnc = eval_pack(&pack, two_neg_chrono, &[PhysMaxHit, Ehp]);
    assert_only_reason(&r_tnc, "invalid_delayed_hit_damage", 2);
    assert_eq!(r_tnc.coverage_gate.modeled_slots, 0);
    approx(r_tnc.metrics[&Ehp], 1000.);

    let mut mixed_chrono = BuildSpec {
        base_life: 1000.,
        skip_base_implicits: true,
        ..passive_build("mixed_chrono", &[(delayed_stat, 30.), (delayed_stat, -10.)])
    };
    mixed_chrono.scenario.enemy_accuracy = Some(1000.);
    set_physical_hit(&mut mixed_chrono, 1000.);
    let r_mc = eval_pack(&pack, mixed_chrono, &[PhysMaxHit, Ehp]);
    assert_only_reason(&r_mc, "invalid_delayed_hit_damage", 1);
    approx(r_mc.coverage_gate.unsupported[0].value, -10.);
    assert_eq!(r_mc.coverage_gate.modeled_slots, 1);
    approx(r_mc.skill_use["delayed_hit_damage_pct"], 30.);
    approx(r_mc.skill_use["delayed_hit_damage"], 300.);
    approx(r_mc.metrics[&Ehp], 1000. / 1.30);
}

#[test]
fn wave3_barkskin_armour_from_es_lost() {
    use pobr_core::ScenarioVar as V;

    let pack = load_pack();

    // BarkskinPlayer (Lv20 = 62%, Q20 = 77%): base Armour capped at equipped_armour.
    let bark = "BarkskinPlayer";
    let mut b = BuildSpec {
        base_armour: 100.,
        base_es: 1000.,
        skip_base_implicits: true,
        active_buffs: vec![common::level_20(bark)],
        ..passive_build("armour", &[("global_armour_evasion_energy_shield_+%", 50.)])
    };
    equip_armour(&mut b, SlotKind::Armour, BODY_ARMOUR, [400., 0., 0., 0.]);
    let r0 = checked(eval_pack(&pack, b.clone(), &[Armour]));
    assert!(r0.relevant_vars.contains(&V::EsLostToHitsRecently));
    approx(r0.metrics[&Armour], 750.);
    approx(r0.buff_stats[bark]["barkskin_armour_cap"], 400.);
    approx(r0.buff_stats[bark]["barkskin_armour_gained"], 0.);
    approx(r0.buff_stats[bark]["duration_seconds"], 6.);

    // Uncapped gain: 500 * 62% = 310 -> (100 + 400 + 310) * 1.5 = 1215.
    let mut b_mid = b.clone();
    set_var(&mut b_mid, V::EsLostToHitsRecently, 500.);
    let r_mid = checked(eval_pack(&pack, b_mid, &[Armour]));
    approx(r_mid.buff_stats[bark]["barkskin_armour_gained"], 310.);
    approx(r_mid.metrics[&Armour], 1215.);

    // Capped at equipped_armour = 400: 1000 * 62% = 620 -> min(620, 400) = 400 -> (500 + 400) * 1.5 = 1350.
    let mut b_cap = b.clone();
    set_var(&mut b_cap, V::EsLostToHitsRecently, 1000.);
    let r_cap = checked(eval_pack(&pack, b_cap, &[Armour]));
    approx(r_cap.buff_stats[bark]["barkskin_armour_gained"], 400.);
    approx(r_cap.metrics[&Armour], 1350.);

    // Q20 adds +15% (62% -> 77%): 400 * 77% = 308 -> (500 + 308) * 1.5 = 1212.
    let mut b_q20 = b;
    b_q20.active_buff_qualities.push(common::level_20(bark));
    set_var(&mut b_q20, V::EsLostToHitsRecently, 400.);
    let r_q20 = checked(eval_pack(&pack, b_q20, &[Armour]));
    approx(r_q20.buff_stats[bark]["barkskin_armour_gained"], 308.);
    approx(r_q20.metrics[&Armour], 1212.);

    // Zero equipped armour -> cap = 0, gained = 0.
    let mut b_naked = BuildSpec {
        base_armour: 100.,
        active_buffs: vec![common::level_20(bark)],
        ..Default::default()
    };
    set_var(&mut b_naked, V::EsLostToHitsRecently, 1000.);
    let r_naked = checked(eval_pack(&pack, b_naked, &[Armour]));
    approx(r_naked.buff_stats[bark]["barkskin_armour_cap"], 0.);
    approx(r_naked.buff_stats[bark]["barkskin_armour_gained"], 0.);
    approx(r_naked.metrics[&Armour], 100.);

    // Numeric hit-taken observations (`EsLostToHitsRecently`, `EnemyHitsTakenRecently`, and `< 4s`
    // `SecondsSinceEnemyHitYou`) derive `BeenHitRecently` and suppress `NotHitRecently`, whereas an
    // expired `SecondsSinceHitTaken >= 4s` does not.
    let mut bark_not_hit = BuildSpec {
        base_evasion: 100.,
        base_es: 1000.,
        active_buffs: vec![common::level_20(bark)],
        ..passive_build(
            "not_hit_ev",
            &[("evasion_rating_+%_if_have_not_been_hit_recently", 50.)],
        )
    };
    activate(&mut bark_not_hit, ConditionKey::NotHitRecently);
    for (var, val, expects_hit, expected_ev) in [
        (V::EsLostToHitsRecently, 500., true, 100.),
        (V::EnemyHitsTakenRecently, 1., true, 100.),
        (V::SecondsSinceEnemyHitYou, 2., true, 100.),
        (V::SecondsSinceHitTaken, 5., false, 150.),
    ] {
        let mut case = bark_not_hit.clone();
        set_var(&mut case, var, val);
        let r_case = checked(eval_pack(&pack, case, &[Evasion]));
        assert_eq!(
            r_case
                .derived_conditions
                .contains(&ConditionKey::BeenHitRecently),
            expects_hit,
            "unexpected BeenHitRecently derivation for ({var:?}, {val})"
        );
        approx(r_case.metrics[&Evasion], expected_ev);
    }
}

#[test]
fn wave3_overflowing_chalice_flask_buff_and_duration() {
    use pobr_core::ScenarioVar as V;

    let pack = load_pack();

    // 1. SupportUhtredsRitePlayer / OverflowingChalice on main cooldown skill (`FrostBombPlayer`, cd=6s).
    let flask_metrics = [
        MainHandAvgHit,
        FlaskRecoveryMult,
        FlaskManaRecoveryMult,
        LifeFlaskChargesPerMin,
        ManaFlaskChargesPerMin,
        CharmChargesPerMin,
    ];
    let mut main_cd = BuildSpec {
        skill_level: Some(common::level_20("FrostBombPlayer")),
        equipped_bases: life_mana_charm_bases(),
        ..Default::default()
    };
    common::link_main_support(&mut main_cd, "SupportUhtredsRitePlayer");
    let r_off = checked(eval_pack(&pack, main_cd.clone(), &flask_metrics));
    assert!(
        r_off
            .relevant_conditions
            .contains(&ConditionKey::OverflowingChalice)
    );
    assert!(r_off.relevant_vars.contains(&V::SecondsSinceLifeFlaskUse));
    assert!(r_off.relevant_vars.contains(&V::SecondsSinceManaFlaskUse));
    approx(r_off.skill_use["overflowing_chalice_duration_seconds"], 6.);
    approx(r_off.metrics[&FlaskRecoveryMult], 100.);
    approx(r_off.metrics[&FlaskManaRecoveryMult], 100.);
    approx(r_off.metrics[&LifeFlaskChargesPerMin], 0.);
    approx(r_off.metrics[&ManaFlaskChargesPerMin], 0.);
    approx(r_off.metrics[&CharmChargesPerMin], 0.);

    // OverflowingChalice ON: Life & Mana flasks gain +120/min and +30% recovery; Charm stays at 0.
    // Exact 8s Life Flask window: 6.0s (> 4s recent, < 8s) activates +20% more damage; 8.0s does not.
    let mut main_on = main_cd.clone();
    activate(&mut main_on, ConditionKey::OverflowingChalice);
    set_var(&mut main_on, V::SecondsSinceLifeFlaskUse, 6.0);
    add_stat(&mut main_on, "dur", "skill_effect_duration_+%", 50.);
    let r_on = checked(eval_pack(&pack, main_on, &flask_metrics));
    approx(r_on.skill_use["overflowing_chalice_duration_seconds"], 9.);
    approx(
        r_on.metrics[&MainHandAvgHit],
        r_off.metrics[&MainHandAvgHit] * 1.20,
    );
    approx(r_on.metrics[&FlaskRecoveryMult], 130.);
    approx(r_on.metrics[&FlaskManaRecoveryMult], 130.);
    approx(r_on.metrics[&LifeFlaskChargesPerMin], 120.);
    approx(r_on.metrics[&ManaFlaskChargesPerMin], 120.);
    approx(r_on.metrics[&CharmChargesPerMin], 0.);
    for flask in &r_on.flasks {
        if flask.base_id.contains("Charm") {
            approx(flask.charges_per_minute, 0.);
        } else {
            approx(flask.charges_per_minute, 120.);
        }
    }

    let mut main_expired = main_cd;
    set_var(&mut main_expired, V::SecondsSinceLifeFlaskUse, 8.0);
    let r_exp = checked(eval_pack(&pack, main_expired, &[MainHandAvgHit]));
    approx(
        r_exp.metrics[&MainHandAvgHit],
        r_off.metrics[&MainHandAvgHit],
    );

    // 2. Without any OverflowingChalice source, toggling ConditionKey::OverflowingChalice is stripped.
    let mut no_source = BuildSpec {
        equipped_bases: life_mana_charm_bases(),
        ..Default::default()
    };
    activate(&mut no_source, ConditionKey::OverflowingChalice);
    let r_none = checked(eval_pack(&pack, no_source, &flask_metrics));
    approx(r_none.metrics[&FlaskRecoveryMult], 100.);
    approx(r_none.metrics[&LifeFlaskChargesPerMin], 0.);

    // 3. Non-cooldown main skill rejects NamedBuffDuration(OverflowingChalice) fail-closed.
    let mut no_cd = BuildSpec {
        skill_level: Some(common::level_20("ArcPlayer")),
        ..Default::default()
    };
    no_cd.packets.push(common::skill_pkt(
        "sup:chalice",
        "SupportUhtredsRitePlayer",
        &[(
            "support_uhtreds_chalice_buff_on_skill_use_duration_ms_per_1000_ms_cooldown",
            1000.,
        )],
    ));
    let r_no_cd = eval_pack(&pack, no_cd, &flask_metrics);
    assert_reason(&r_no_cd, "unexecuted_mod_key");

    // 4. Buff skill with cooldown (`ManaTempestPlayer`, cd=1s + `SupportUhtredsRitePlayer`, BD#28):
    //    reports `overflowing_chalice_duration_seconds` and grants OverflowingChalice to flasks.
    let mut mt = BuildSpec {
        active_buffs: vec![common::level_20("ManaTempestPlayer")],
        equipped_bases: life_mana_charm_bases(),
        ..Default::default()
    };
    link_buff(&mut mt, "ManaTempestPlayer", "SupportUhtredsRitePlayer");
    activate(&mut mt, ConditionKey::OverflowingChalice);
    add_stat(&mut mt, "dur", "skill_effect_duration_+%", 50.);
    let r_mt = checked(eval_pack(&pack, mt.clone(), &flask_metrics));
    assert!(
        r_mt.relevant_conditions
            .contains(&ConditionKey::OverflowingChalice)
    );
    approx(
        r_mt.buff_stats["ManaTempestPlayer"]["overflowing_chalice_duration_seconds"],
        1.5,
    );
    approx(r_mt.metrics[&FlaskRecoveryMult], 130.);
    approx(r_mt.metrics[&FlaskManaRecoveryMult], 130.);
    approx(r_mt.metrics[&LifeFlaskChargesPerMin], 120.);
    approx(r_mt.metrics[&ManaFlaskChargesPerMin], 120.);
    approx(r_mt.metrics[&CharmChargesPerMin], 0.);

    // 5. SupportUhtredsRitePlayer adds `Duration` to a cooldown buff without native `Duration`,
    //    so sibling `ProlongedDurationSupportPlayerTwo` scales `overflowing_chalice_duration_seconds`
    //    (1.0 * 1.5 * 1.35 = 2.025) regardless of BTreeMap visit order, and ManaTempest absorbs
    //    the inert companion damage multiplier as a non-damaging buff.
    link_buff(
        &mut mt,
        "ManaTempestPlayer",
        "ProlongedDurationSupportPlayerTwo",
    );
    let r_mt_dur = checked(eval_pack(&pack, mt, &flask_metrics));
    approx(
        r_mt_dur.buff_stats["ManaTempestPlayer"]["duration_mult"],
        202.5,
    );
    approx(
        r_mt_dur.buff_stats["ManaTempestPlayer"]["overflowing_chalice_duration_seconds"],
        2.025,
    );

    // 6. FreeWarcry (`warcries_bypass_cooldown`) removes a warcry's cooldown, so warcry skills
    //    (`SeismicCryPlayer` as a main skill, and `InfernalCryPlayer` as a projected/active buff)
    //    linked with `SupportUhtredsRitePlayer` must NOT activate ghost OverflowingChalice flask
    //    buffs, while a non-warcry cooldown buff (`ManaTempestPlayer`) still activates it.
    let mut seismic_main = BuildSpec {
        skill_level: Some(common::level_20("SeismicCryPlayer")),
        equipped_bases: life_mana_charm_bases(),
        ..Default::default()
    };
    common::link_main_support(&mut seismic_main, "SupportUhtredsRitePlayer");
    activate(&mut seismic_main, ConditionKey::OverflowingChalice);

    let r_seismic_cd = eval_pack(&pack, seismic_main.clone(), &flask_metrics);
    approx(
        r_seismic_cd.skill_use["overflowing_chalice_duration_seconds"],
        8.,
    );
    approx(r_seismic_cd.metrics[&FlaskRecoveryMult], 130.);
    approx(r_seismic_cd.metrics[&FlaskManaRecoveryMult], 130.);
    approx(r_seismic_cd.metrics[&LifeFlaskChargesPerMin], 120.);
    approx(r_seismic_cd.metrics[&ManaFlaskChargesPerMin], 120.);

    let mut seismic_free = seismic_main.clone();
    add_stat(
        &mut seismic_free,
        "free_cry",
        "warcries_bypass_cooldown",
        1.,
    );
    let r_seismic_free = eval_pack(&pack, seismic_free.clone(), &flask_metrics);
    assert!(
        !r_seismic_free
            .skill_use
            .contains_key("overflowing_chalice_duration_seconds")
    );
    approx(r_seismic_free.metrics[&FlaskRecoveryMult], 100.);
    approx(r_seismic_free.metrics[&FlaskManaRecoveryMult], 100.);
    approx(r_seismic_free.metrics[&LifeFlaskChargesPerMin], 0.);
    approx(r_seismic_free.metrics[&ManaFlaskChargesPerMin], 0.);
    approx(r_seismic_free.metrics[&CharmChargesPerMin], 0.);

    // Conditional FreeWarcry suppresses main-skill OverflowingChalice only while active.
    let mut seismic_cond_free = seismic_main;
    add_stat(
        &mut seismic_cond_free,
        "cond_free_cry",
        "warcries_bypass_cooldown_while_moving",
        1.,
    );
    let r_seismic_cond_off = eval_pack(&pack, seismic_cond_free.clone(), &flask_metrics);
    approx(
        r_seismic_cond_off.skill_use["overflowing_chalice_duration_seconds"],
        8.,
    );
    approx(r_seismic_cond_off.metrics[&FlaskRecoveryMult], 130.);
    approx(r_seismic_cond_off.metrics[&LifeFlaskChargesPerMin], 120.);
    activate(&mut seismic_cond_free, ConditionKey::WhileMoving);
    let r_seismic_cond_on = eval_pack(&pack, seismic_cond_free, &flask_metrics);
    assert!(
        !r_seismic_cond_on
            .skill_use
            .contains_key("overflowing_chalice_duration_seconds")
    );
    approx(r_seismic_cond_on.metrics[&FlaskRecoveryMult], 100.);
    approx(r_seismic_cond_on.metrics[&LifeFlaskChargesPerMin], 0.);

    // Main warcry bypassed by FreeWarcry + non-warcry cooldown buff still grants OverflowingChalice.
    let mut seismic_free_with_mt = seismic_free;
    seismic_free_with_mt
        .active_buffs
        .push(common::level_20("ManaTempestPlayer"));
    link_buff(
        &mut seismic_free_with_mt,
        "ManaTempestPlayer",
        "SupportUhtredsRitePlayer",
    );
    let r_seismic_mt = eval_pack(&pack, seismic_free_with_mt, &flask_metrics);
    assert!(
        !r_seismic_mt
            .skill_use
            .contains_key("overflowing_chalice_duration_seconds")
    );
    approx(
        r_seismic_mt.buff_stats["ManaTempestPlayer"]["overflowing_chalice_duration_seconds"],
        1.,
    );
    approx(r_seismic_mt.metrics[&FlaskRecoveryMult], 130.);
    approx(r_seismic_mt.metrics[&FlaskManaRecoveryMult], 130.);
    approx(r_seismic_mt.metrics[&LifeFlaskChargesPerMin], 120.);
    approx(r_seismic_mt.metrics[&ManaFlaskChargesPerMin], 120.);

    // `InfernalCryPlayer` (projected buff warcry as main skill or explicit `active_buffs`) with
    // `SupportUhtredsRitePlayer` is likewise suppressed by `FreeWarcry`.
    let mut infernal_main = BuildSpec {
        skill_level: Some(common::level_20("InfernalCryPlayer")),
        equipped_bases: life_mana_charm_bases(),
        ..Default::default()
    };
    common::link_main_support(&mut infernal_main, "SupportUhtredsRitePlayer");
    activate(&mut infernal_main, ConditionKey::OverflowingChalice);
    let r_inf_cd = eval_pack(&pack, infernal_main.clone(), &flask_metrics);
    approx(
        r_inf_cd.buff_stats["InfernalCryPlayer"]["overflowing_chalice_duration_seconds"],
        8.,
    );
    approx(r_inf_cd.metrics[&FlaskRecoveryMult], 130.);
    approx(r_inf_cd.metrics[&LifeFlaskChargesPerMin], 120.);

    add_stat(
        &mut infernal_main,
        "free_cry",
        "warcries_bypass_cooldown",
        1.,
    );
    let r_inf_free = eval_pack(&pack, infernal_main.clone(), &flask_metrics);
    assert!(
        !r_inf_free
            .skill_use
            .contains_key("overflowing_chalice_duration_seconds")
    );
    assert!(
        !r_inf_free.buff_stats["InfernalCryPlayer"]
            .contains_key("overflowing_chalice_duration_seconds")
    );
    approx(r_inf_free.metrics[&FlaskRecoveryMult], 100.);
    approx(r_inf_free.metrics[&FlaskManaRecoveryMult], 100.);
    approx(r_inf_free.metrics[&LifeFlaskChargesPerMin], 0.);
    approx(r_inf_free.metrics[&ManaFlaskChargesPerMin], 0.);

    let mut infernal_free_with_mt = infernal_main;
    infernal_free_with_mt
        .active_buffs
        .push(common::level_20("ManaTempestPlayer"));
    link_buff(
        &mut infernal_free_with_mt,
        "ManaTempestPlayer",
        "SupportUhtredsRitePlayer",
    );
    let r_inf_mt = eval_pack(&pack, infernal_free_with_mt, &flask_metrics);
    assert!(
        !r_inf_mt.buff_stats["InfernalCryPlayer"]
            .contains_key("overflowing_chalice_duration_seconds")
    );
    approx(
        r_inf_mt.buff_stats["ManaTempestPlayer"]["overflowing_chalice_duration_seconds"],
        1.,
    );
    approx(r_inf_mt.metrics[&FlaskRecoveryMult], 130.);
    approx(r_inf_mt.metrics[&LifeFlaskChargesPerMin], 120.);

    // 7. Stage 3 settlement order: Stage 2 derived `OnLowLife` (`MissingLifePct = 70.`) activates
    //    `warcries_bypass_cooldown_while_on_low_life` and suppresses ghost `OverflowingChalice`,
    //    whereas `keystone_blood_magic` zeroes `max_mana` in Stage 1 so toggled `OnLowMana` does
    //    NOT falsely trigger `warcries_bypass_cooldown_while_on_low_mana`.
    let mut seismic_low_life = BuildSpec {
        skill_level: Some(common::level_20("SeismicCryPlayer")),
        equipped_bases: life_mana_charm_bases(),
        ..Default::default()
    };
    common::link_main_support(&mut seismic_low_life, "SupportUhtredsRitePlayer");
    activate(&mut seismic_low_life, ConditionKey::OverflowingChalice);
    set_var(&mut seismic_low_life, V::MissingLifePct, 70.);
    add_stat(
        &mut seismic_low_life,
        "ll_free_cry",
        "warcries_bypass_cooldown_while_on_low_life",
        1.,
    );
    let r_seismic_ll = eval_pack(&pack, seismic_low_life, &flask_metrics);
    assert!(
        !r_seismic_ll
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.instance_id.0.contains("SupportUhtredsRitePlayer"))
    );
    assert!(
        !r_seismic_ll
            .skill_use
            .contains_key("overflowing_chalice_duration_seconds")
    );
    approx(r_seismic_ll.metrics[&FlaskRecoveryMult], 100.);
    approx(r_seismic_ll.metrics[&FlaskManaRecoveryMult], 100.);
    approx(r_seismic_ll.metrics[&LifeFlaskChargesPerMin], 0.);
    approx(r_seismic_ll.metrics[&ManaFlaskChargesPerMin], 0.);

    let mut seismic_bm_low_mana = BuildSpec {
        skill_level: Some(common::level_20("SeismicCryPlayer")),
        equipped_bases: life_mana_charm_bases(),
        ..Default::default()
    };
    common::link_main_support(&mut seismic_bm_low_mana, "SupportUhtredsRitePlayer");
    activate(&mut seismic_bm_low_mana, ConditionKey::OverflowingChalice);
    activate(&mut seismic_bm_low_mana, ConditionKey::OnLowMana);
    add_stat(&mut seismic_bm_low_mana, "bm", "keystone_blood_magic", 1.);
    add_stat(
        &mut seismic_bm_low_mana,
        "lm_free_cry",
        "warcries_bypass_cooldown_while_on_low_mana",
        1.,
    );
    let r_seismic_bm = eval_pack(&pack, seismic_bm_low_mana, &flask_metrics);
    assert!(
        !r_seismic_bm
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.instance_id.0.contains("SupportUhtredsRitePlayer"))
    );
    approx(
        r_seismic_bm.skill_use["overflowing_chalice_duration_seconds"],
        8.,
    );
    approx(r_seismic_bm.metrics[&FlaskRecoveryMult], 130.);
    approx(r_seismic_bm.metrics[&FlaskManaRecoveryMult], 130.);
    approx(r_seismic_bm.metrics[&LifeFlaskChargesPerMin], 120.);
    approx(r_seismic_bm.metrics[&ManaFlaskChargesPerMin], 120.);

    // 8. Per-resolved-level cooldown + `single_grant` routing + Triggered/UsedByProxy rejection:
    //    Lv20 `TriggeredElementalDischargePlayer` (`cooldown_ms == 0` at Lv20, `Triggered`) fails closed.
    let mut discharge = BuildSpec {
        active_buffs: vec![common::level_20("TriggeredElementalDischargePlayer")],
        equipped_bases: life_mana_charm_bases(),
        ..Default::default()
    };
    link_buff(
        &mut discharge,
        "TriggeredElementalDischargePlayer",
        "SupportUhtredsRitePlayer",
    );
    activate(&mut discharge, ConditionKey::OverflowingChalice);
    let r_discharge = eval_pack(&pack, discharge, &flask_metrics);
    common::assert_rejected_stat(
        &r_discharge,
        "unmodeled_buff_support",
        "support_uhtreds_chalice_buff_on_skill_use_duration_ms_per_1000_ms_cooldown",
    );
    assert!(
        !r_discharge
            .relevant_conditions
            .contains(&ConditionKey::OverflowingChalice)
    );
    approx(r_discharge.metrics[&FlaskRecoveryMult], 100.);
    approx(r_discharge.metrics[&LifeFlaskChargesPerMin], 0.);

    // `ConvalescencePlayer` routes `SupportUhtredsRitePlayer` to its `single_grant`
    // (`ConvalescenceActivePlayer`, Lv20 `cooldown_ms = 30000` * `1000ms / 1000ms` = `30.0s`).
    let mut conv = BuildSpec {
        active_buffs: vec![common::level_20("ConvalescencePlayer")],
        equipped_bases: life_mana_charm_bases(),
        ..Default::default()
    };
    link_buff(&mut conv, "ConvalescencePlayer", "SupportUhtredsRitePlayer");
    activate(&mut conv, ConditionKey::OverflowingChalice);
    let r_conv = checked(eval_pack(&pack, conv, &flask_metrics));
    assert!(
        r_conv
            .relevant_conditions
            .contains(&ConditionKey::OverflowingChalice)
    );
    approx(
        r_conv.buff_stats["ConvalescenceActivePlayer"]["overflowing_chalice_duration_seconds"],
        30.,
    );
    approx(r_conv.metrics[&FlaskRecoveryMult], 130.);
    approx(r_conv.metrics[&FlaskManaRecoveryMult], 130.);
    approx(r_conv.metrics[&LifeFlaskChargesPerMin], 120.);
    approx(r_conv.metrics[&ManaFlaskChargesPerMin], 120.);

    // Triggered cooldown main skill (`MetaCastOnFreezePlayer` + `FrostBombPlayer`) and
    // `UsedByProxy` cooldown buff (`MirageArcherSpawnPlayer`) reject `OverflowingChalice`
    // and never unlock `ConditionKey::OverflowingChalice`.
    let mut triggered_fb = BuildSpec {
        skill_level: Some(common::level_20("FrostBombPlayer")),
        trigger_group: Some(pobr_core::TriggerGroup {
            owner: common::level_20("MetaCastOnFreezePlayer"),
            quality: 0,
            others: vec![],
        }),
        equipped_bases: life_mana_charm_bases(),
        ..Default::default()
    };
    common::link_main_support(&mut triggered_fb, "SupportUhtredsRitePlayer");
    activate(&mut triggered_fb, ConditionKey::OverflowingChalice);
    let r_trig_fb = eval_pack(&pack, triggered_fb, &flask_metrics);
    common::assert_rejected_stat(
        &r_trig_fb,
        "unexecuted_mod_key",
        "support_uhtreds_chalice_buff_on_skill_use_duration_ms_per_1000_ms_cooldown",
    );
    assert!(
        !r_trig_fb
            .relevant_conditions
            .contains(&ConditionKey::OverflowingChalice)
    );
    approx(r_trig_fb.metrics[&FlaskRecoveryMult], 100.);
    approx(r_trig_fb.metrics[&LifeFlaskChargesPerMin], 0.);

    let mut mirage_proxy = BuildSpec {
        active_buffs: vec![common::level_20("MirageArcherSpawnPlayer")],
        equipped_bases: life_mana_charm_bases(),
        ..Default::default()
    };
    link_buff(
        &mut mirage_proxy,
        "MirageArcherSpawnPlayer",
        "SupportUhtredsRitePlayer",
    );
    activate(&mut mirage_proxy, ConditionKey::OverflowingChalice);
    let r_mirage = eval_pack(&pack, mirage_proxy, &flask_metrics);
    common::assert_rejected_stat(
        &r_mirage,
        "unmodeled_buff_support",
        "support_uhtreds_chalice_buff_on_skill_use_duration_ms_per_1000_ms_cooldown",
    );
    assert!(
        !r_mirage
            .relevant_conditions
            .contains(&ConditionKey::OverflowingChalice)
    );
    approx(r_mirage.metrics[&FlaskRecoveryMult], 100.);
    approx(r_mirage.metrics[&LifeFlaskChargesPerMin], 0.);
}

#[test]
fn feral_blood_price_and_unfaltering_faith_mechanics() {
    // 1. Feral (`keystone_feral`): enables martial melee weapons for shapeshifting skills
    // and strictly fails closed when dual wielding.
    let mut feral = BuildSpec {
        active_skill_types: vec!["Attack".into(), "Melee".into(), "Shapeshift".into()],
        weapons: vec![common::main_hand(50., 1.4, 5.)],
        equipped_bases: vec![(
            SlotKind::WeaponMain,
            "Metadata/Items/Weapons/OneHandWeapons/OneHandSwords/FourOneHandSword10Endgame".into(),
        )],
        skip_base_implicits: true,
        ..Default::default()
    };
    add_stat(&mut feral, "amulet", "keystone_feral", 1.);
    let r_ok = checked(pack_eval(feral.clone(), &[MainHandAvgHit]));
    approx(r_ok.skill_use["feral_shapeshift_melee_weapon"], 1.);

    let mut feral_dw = feral;
    feral_dw.weapons.push(pobr_core::WeaponSpec {
        slot: SlotKind::WeaponOff,
        ..common::main_hand(50., 1.4, 5.)
    });
    let r_dw = pack_eval(feral_dw, &[MainHandAvgHit]);
    common::assert_rejected_stat(&r_dw, "cannot_dual_wield", "keystone_feral");

    // 2. Blood Price: `blood_price_extra_blood` is verified cosmetic VFX;
    // `unique_blood_price_enemies_in_presence_have_at_least_%_life_reserved` reserves enemy life
    // in Presence and clears `EnemyFullLife`, disabling opening-strike full-life bonuses.
    let mut bp = BuildSpec {
        spell_base: Some(common::spell(&[pobr_core::DamageType::Physical], 100.)),
        ..Default::default()
    };
    add_stat(&mut bp, "open", "opening_strike_damage_+%", 50.);
    activate(&mut bp, ConditionKey::EnemyFullLife);
    let r_full = checked(eval_build(bp.clone(), &[MainHandAvgHit]));
    approx(r_full.metrics[&MainHandAvgHit], 150.);

    add_stat(&mut bp, "helm", "blood_price_extra_blood", 1.);
    add_stat(
        &mut bp,
        "helm2",
        "unique_blood_price_enemies_in_presence_have_at_least_%_life_reserved",
        10.,
    );
    // In Presence (default undistanced encounter): 10% reserved clears EnemyFullLife -> 100 avg hit.
    let r_in = checked(eval_build(bp.clone(), &[MainHandAvgHit]));
    approx(r_in.skill_use["enemy_life_reserved_pct"], 10.);
    approx(r_in.metrics[&MainHandAvgHit], 100.);
    assert_eq!(r_in.coverage_gate.no_combat_slots, 1);

    // Outside Presence (enemy at 10m > 4m Presence): reservation does not apply, EnemyFullLife stays.
    let mut bp_far = bp;
    bp_far.scenario.enemy_distance = Some(100.);
    let r_far = checked(eval_build(bp_far, &[MainHandAvgHit]));
    assert!(!r_far.skill_use.contains_key("enemy_life_reserved_pct"));
    approx(r_far.metrics[&MainHandAvgHit], 150.);

    // 3. Unfaltering Faith: Damage over Time cannot bypass Energy Shield, while Hits still obey
    // `base_all_damage_bypass_energy_shield_%`.
    let mut uf = passive_build(
        "uf",
        &[
            ("base_all_damage_bypass_energy_shield_%", 80.),
            (
                "unique_body_armour_unfaltering_faith_damage_over_time_does_not_bypass_energy_shield",
                1.,
            ),
        ],
    );
    uf.base_life = 1000.;
    uf.base_es = 1000.;
    let r_uf = checked(eval_build(uf, &[PhysMaxHit, MaxLife, MaxEs]));
    approx(r_uf.skill_use["dot_cannot_bypass_es"], 1.);
    approx(r_uf.skill_use["dot_es_bypass_pct"], 0.);
    // Hit pool still uses 80% ES bypass: min(1000 + 1000, 1000 / 0.8) = 1250 (unchanged for hits).
    approx(r_uf.metrics[&PhysMaxHit], 1250.);
}

#[test]
fn global_defence_and_resource_bindings_scale_and_gate_cleanly() {
    use pobr_core::ScenarioVar::MissingEnergyShieldPct;

    // Attribute thresholds and complete steps of helmet Armour use settled values.
    let mut res = passive_build(
        "res_thresh",
        &[
            ("spirit_+_if_at_least_200_strength", 25.),
            ("spirit_+_if_at_least_200_dexterity", 25.),
            ("spirit_+_if_at_least_200_intelligence", 25.),
            ("gain_X_max_mana_per_3_armour_on_equipped_helmet", 1.),
            ("additional_strength", 199.),
            ("additional_dexterity", 200.),
            ("additional_intelligence", 199.),
            ("maximum_mana_+%", 50.),
        ],
    );
    res.base_mana = 200.;
    // Body armour does not count as helmet armour (ineligible).
    res.item_armour_overrides.push(pobr_core::ArmourOverride(
        SlotKind::Armour,
        "Metadata/Items/Armours/BodyArmours/FourBodyStr1".into(),
        [600., 0., 0., 0.],
        0.,
        0.,
    ));
    assert_values(
        res.clone(),
        [(Spirit, 25.), (MaxMana, (200. + 199. * 2.) * 1.5)],
    );
    // Equip a 302-armour helmet -> floor(302 / 3) = 100 base mana, and push Str/Int to 200.
    res.item_armour_overrides.push(pobr_core::ArmourOverride(
        SlotKind::Armour,
        "Metadata/Items/Armours/Helmets/FourHelmetStr1".into(),
        [302., 0., 0., 0.],
        0.,
        0.,
    ));
    add_passives(
        &mut res,
        "bump_attrs",
        &[("additional_strength", 1.), ("additional_intelligence", 1.)],
    );
    assert_values(
        res,
        [(Spirit, 75.), (MaxMana, (200. + 200. * 2. + 100.) * 1.5)],
    );

    // Defending with double Armour leaves the Evasion contribution unchanged.
    let mut dr = passive_build(
        "es_ev_dr",
        &[
            (
                "current_energy_shield_%_as_elemental_damage_reduction",
                100.,
            ),
            ("evasion_rating_also_reduces_physical_damage", 1.),
            ("defend_with_%_armour_while_you_have_energy_shield", 200.),
        ],
    );
    dr.base_life = 1000.;
    dr.base_es = 1000.;
    dr.base_armour = 500.;
    dr.base_evasion = 2000.;
    dr.scenario.base_resistance_penalty = 0.;
    // Phys rating = 500 * 2 (defend) + 2000 (evasion, not doubled) = 3000; budget = 2000.
    let expected_phys = (2000. + (2000_f64.powi(2) + 4. * 300. * 2000.).sqrt()) / 2.;
    // Fire rating = 1000 (current ES); budget = 2000; 0% fire res.
    let expected_fire = (2000. + (2000_f64.powi(2) + 4. * 100. * 2000.).sqrt()) / 2.;
    assert_values(
        dr.clone(),
        [
            (Armour, 1000.),
            (PhysMaxHit, expected_phys),
            (FireMaxHit, expected_fire),
            (ColdMaxHit, expected_fire),
            (LightningMaxHit, expected_fire),
            (ChaosMaxHit, 1500.),
        ],
    );
    // Missing 50% ES drops current ES to 500 (budget 1500, elemental rating 500).
    set_var(&mut dr, MissingEnergyShieldPct, 50.);
    let expected_fire_half = (1500. + (1500_f64.powi(2) + 4. * 50. * 1500.).sqrt()) / 2.;
    assert_values(dr, [(FireMaxHit, expected_fire_half)]);

    // Movement speed increases also apply to ES recharge rate.
    let mut util = passive_build(
        "ms_es_dark",
        &[
            ("base_movement_velocity_+%", 30.),
            ("energy_shield_recharge_rate_+%", 20.),
            ("skills_count_as_consuming_darkness_amount_+%", 8.),
        ],
    );
    let r_without = assert_values(util.clone(), [(EsRechargeRateMult, 120.)]);
    approx(r_without.skill_use["darkness_consumed_mult"], 108.);
    add_stat(
        &mut util,
        "ms_to_es",
        "increases_and_reductions_to_move_speed_apply_to_es_recharge_rate",
        1.,
    );
    assert_values(util, [(EsRechargeRateMult, 150.)]);
}

#[test]
fn occupied_charm_slots_do_not_require_unambiguous_modifiers() {
    let mut build = passive_build(
        "slots",
        &[
            ("num_charm_slots", 3.),
            ("spirit_+_per_empty_charm_slot", 50.),
            ("charm_effect_+%_per_empty_charm_slot", 10.),
        ],
    );
    let charm = (SlotKind::Charm, "Metadata/Items/Flasks/FourCharm1".into());
    build.equipped_bases.extend([charm.clone(), charm]);
    let metrics = [Spirit, CharmUtilityMult];
    let unpacked = eval_build(build.clone(), &metrics);
    assert_reason(&unpacked, "missing_game_pack");
    build.equipped_bases.push((
        SlotKind::Charm,
        "Metadata/Items/Flasks/FourFlaskLife1".into(),
    ));
    let report = pack_eval(build, &metrics);
    assert_reason(&report, "slot_mismatch");
    assert_reason(&report, "ambiguous_flask_base");
    for r in [report, unpacked] {
        approx(r.metrics[&Spirit], 50.);
        approx(r.metrics[&CharmUtilityMult], 110.);
    }
}

#[test]
fn charm_life_and_spectrum_bonuses_scale_converted_spirit() {
    let mut pools = passive_build(
        "base",
        &[
            ("maximum_life_+_per_charm", 46.),
            ("maximum_life_+%", 25.),
            ("base_spirit", 100.),
            ("ascendancy_beidats_will_spirit_+_per_X_maximum_life", 25.),
        ],
    );
    pools.base_life = 1000.;
    pools.equipped_bases.push((
        SlotKind::Flask,
        "Metadata/Items/Flasks/FourFlaskLife1".into(),
    ));
    assert_pack(pools.clone(), [(MaxLife, 1250.), (Spirit, 150.)]);
    for i in 1..=3 {
        pools.equipped_bases.push((
            SlotKind::Charm,
            format!("Metadata/Items/Flasks/FourCharm{i}"),
        ));
    }
    let mut invalid = pools.clone();
    invalid.equipped_bases.push((
        SlotKind::Charm,
        "Metadata/Items/Flasks/FourFlaskLife2".into(),
    ));
    let bad = pack_eval(invalid, &[MaxLife]);
    assert_reason(&bad, "slot_mismatch");
    approx(bad.metrics[&MaxLife], 1422.5);
    let mut ambiguous = pools.clone();
    ambiguous
        .equipped_bases
        .push(ambiguous.equipped_bases[1].clone());
    let conflict = pack_eval(ambiguous, &[MaxLife]);
    assert_reason(&conflict, "ambiguous_flask_base");
    approx(conflict.metrics[&MaxLife], (1000. + 2. * 46.) * 1.25);

    let jewel = |id: &str, stat: &str| {
        let mut p = common::item_pkt(id, SlotKind::Jewel, &[(stat, 2., false)]);
        p.provenance.unique = Some(true);
        p
    };
    let life = "maximum_life_+%_per_stackable_unique_jewel";
    pools.packets.extend([
        jewel("wg_gear_jewel:2:0:global", life),
        jewel("import_item_7_0_1", life),
        jewel("import_item_8_0_2", "spirit_+%_per_stackable_unique_jewel"),
        // A second line on the same item must not introduce another owner.
        jewel(
            "import_item_8_1_3",
            "elemental_resistance_%_per_stackable_unique_jewel",
        ),
    ]);
    // 1138 base, 25% + 12% Life, then 62 Spirit from Beidat and 6% increased Spirit.
    assert_pack(
        pools.clone(),
        [
            (MaxLife, 1138. * 1.37),
            (Spirit, 162. * 1.06),
            (FireRes, 6.),
        ],
    );
    pools.packets.push(jewel("import_squire_ignored", life));
    let report = pack_eval(pools, &[MaxLife, Spirit]);
    approx(report.metrics[&MaxLife], 1138. * 1.37);
    approx(report.metrics[&Spirit], 162. * 1.06);
}

#[test]
fn shapeshift_inherent_form_bonuses_and_effect_scaling() {
    use pobr_core::MetricId::{
        AilmentThreshold, Armour, ChaosMaxHit, EsRechargeDelay, FireMaxHit, MovementSpeed,
        StunThreshold,
    };
    let make = |skill_id: &str| {
        let mut b = BuildSpec {
            level: 90,
            class_name: "Druid".into(),
            base_life: 1000.,
            base_es: 500.,
            base_armour: 1000.,
            skill_level: Some((skill_id.into(), 20)),
            ..Default::default()
        };
        b.scenario.base_resistance_penalty = 0.;
        b.scenario.enemy_hit_damage = Some([0., 1000., 0., 0., 1000.]);
        b
    };

    // Negative case: non-shapeshift skill receives zero form bonuses.
    let human = pack_eval(
        make("ArcPlayer"),
        &[
            MovementSpeed,
            Armour,
            EsRechargeDelay,
            StunThreshold,
            AilmentThreshold,
            FireMaxHit,
            ChaosMaxHit,
        ],
    );
    // Druid base Strength (11) adds +22 life -> 1022 threshold life.
    let life = 1022.;
    approx(human.metrics[&MovementSpeed], 100.);
    approx(human.metrics[&Armour], 1000.);
    approx(human.metrics[&EsRechargeDelay], 4.0);
    approx(human.metrics[&StunThreshold], life);
    approx(human.metrics[&AilmentThreshold], life * 0.5);

    // Wolf form: +30% increased Movement Speed when not Sprinting; drops while Sprinting,
    // and exposes `ConditionKey::Sprinting` in `relevant_conditions`.
    let wolf = pack_eval(make("WolfShredPlayer"), &[MovementSpeed, Armour]);
    approx(wolf.metrics[&MovementSpeed], 130.);
    approx(wolf.metrics[&Armour], 1000.);
    assert!(wolf.relevant_conditions.contains(&ConditionKey::Sprinting));
    let mut wolf_sprint = make("WolfShredPlayer");
    activate(&mut wolf_sprint, ConditionKey::Sprinting);
    let wolf_sprint_rep = pack_eval(wolf_sprint, &[MovementSpeed]);
    approx(wolf_sprint_rep.metrics[&MovementSpeed], 150.);

    // Bear form (lv 90): +(10 + 10 * 90) = +910 base Armour and 30% Armour applies to Elemental.
    let mut bear_build = make("BearRampagePlayer");
    add_stat(
        &mut bear_build,
        "ar",
        "physical_damage_reduction_rating_+%",
        50.,
    );
    let bear = pack_eval(
        bear_build,
        &[Armour, MovementSpeed, FireMaxHit, ChaosMaxHit],
    );
    approx(bear.metrics[&Armour], (1000. + 910.) * 1.5);
    approx(bear.metrics[&MovementSpeed], 100.);
    assert!(bear.metrics[&FireMaxHit] > human.metrics[&FireMaxHit] * 1.05);
    approx(bear.metrics[&ChaosMaxHit], human.metrics[&ChaosMaxHit]);

    // Wyvern form: +50% faster ES recharge start (4 / 1.5s), +50% Stun & Ailment Threshold.
    let wyvern = pack_eval(
        make("WyvernFlameBreathPlayer"),
        &[EsRechargeDelay, StunThreshold, AilmentThreshold, Armour],
    );
    approx(wyvern.metrics[&EsRechargeDelay], 4.0 / 1.5);
    approx(wyvern.metrics[&StunThreshold], life * 1.5);
    approx(wyvern.metrics[&AilmentThreshold], life * 0.5 * 1.5);
    approx(wyvern.metrics[&Armour], 1000.);

    // `shapeshift_form_stats_effect_+%` scales inherent form bonuses cleanly (no unexecuted key).
    let mut wolf_scaled = make("WolfShredPlayer");
    add_stat(
        &mut wolf_scaled,
        "form",
        "shapeshift_form_stats_effect_+%",
        20.,
    );
    let wolf_scaled_rep = pack_eval(wolf_scaled, &[MovementSpeed]);
    assert!(
        !wolf_scaled_rep
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.stat_id == "shapeshift_form_stats_effect_+%")
    );
    approx(wolf_scaled_rep.metrics[&MovementSpeed], 136.);

    let mut wyvern_scaled = make("WyvernFlameBreathPlayer");
    add_stat(
        &mut wyvern_scaled,
        "form",
        "shapeshift_form_stats_effect_+%",
        20.,
    );
    let wyvern_scaled_rep = pack_eval(
        wyvern_scaled,
        &[EsRechargeDelay, StunThreshold, AilmentThreshold],
    );
    assert!(
        !wyvern_scaled_rep
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.stat_id == "shapeshift_form_stats_effect_+%")
    );
    approx(wyvern_scaled_rep.metrics[&EsRechargeDelay], 4.0 / 1.6);
    approx(wyvern_scaled_rep.metrics[&StunThreshold], life * 1.6);
    approx(
        wyvern_scaled_rep.metrics[&AilmentThreshold],
        life * 0.5 * 1.6,
    );
}

#[test]
fn wave3_sacrosanctum_recoup_defensive_flags_spirit_scaling_and_low_ward() {
    use pobr_core::ScenarioVar::MissingWardPct;
    let pack = load_pack();

    // 1. Sacrosanctum (`life_recoup_also_applies_to_energy_shield`) copies base, per-type, and
    //    deflected taken-damage life recoup onto `es_recoup`, while keeping prevented-damage recoup
    //    (e.g. Made to Last) independent of `es_recoup`.
    let mut rec = passive_build(
        "recoup",
        &[
            ("damage_taken_goes_to_life_over_4_seconds_%", 12.),
            ("physical_damage_taken_recouped_as_life_%", 8.),
            ("physical_damage_prevented_recouped_as_life_%", 15.),
            ("deflected_hit_damage_taken_%_recouped_as_life", 10.),
            ("recoup_%_elemental_damage_as_energy_shield", 5.),
            ("life_recoup_also_applies_to_energy_shield", 1.),
        ],
    );
    let r_rec = checked(eval_pack(&pack, rec.clone(), &[MaxLife]));
    approx(
        r_rec.self_effects["life_recoup"]["physical_prevented_pct"],
        15.,
    );
    let es_rec = &r_rec.self_effects["es_recoup"];
    approx(es_rec["any_taken_pct"], 12.);
    approx(es_rec["physical_taken_pct"], 20.);
    approx(es_rec["fire_taken_pct"], 17.);
    approx(es_rec["deflected_bonus_pct"], 10.);
    assert!(!es_rec.contains_key("physical_prevented_pct"));
    // Removing the flag keeps ES recoup at its own elemental 5% with no base/physical/deflected ES recoup.
    rec.packets[0].slots.pop();
    let r_no_sac = checked(eval_pack(&pack, rec, &[MaxLife]));
    let es_no_sac = &r_no_sac.self_effects["es_recoup"];
    assert!(!es_no_sac.contains_key("any_taken_pct"));
    assert!(!es_no_sac.contains_key("physical_taken_pct"));
    approx(es_no_sac["fire_taken_pct"], 5.);
    assert!(!es_no_sac.contains_key("deflected_bonus_pct"));

    // 2. Deflected light-stun immunity, sprinting+hit-recently heavy-stun immunity,
    //    curses ignore hexproof, exposure never expires (only with enemy elemental ailment),
    //    wither never expires, and spirit reservation efficiency per 100 max life.
    let mut flags = passive_build(
        "flags",
        &[
            ("cannot_be_light_stunned_by_deflected_hits", 1.),
            (
                "cannot_be_heavy_stunned_while_sprinting_if_hit_recently",
                1.,
            ),
            ("ignore_hexproof", 1.),
            (
                "exposure_does_not_expire_on_enemies_affected_by_elemental_ailments",
                1.,
            ),
            ("wither_never_expires", 1.),
            (
                "buff_skills_spirit_reservation_efficiency_+%_per_100_maximum_life",
                2.,
            ),
            ("base_spirit", 200.),
        ],
    );
    flags.base_life = 1000.;
    flags.weapons.push(common::main_hand(100., 1.0, 0.));
    flags.active_buffs.push(("HeraldOfIcePlayer".into(), 20));
    let r_off = checked(eval_pack(&pack, flags.clone(), &[MaxLife, Spirit]));
    approx(
        r_off.self_effects["stun"]["deflected_light_stun_immune"],
        1.,
    );
    assert!(!r_off.self_effects["stun"].contains_key("heavy_stun_immune"));
    approx(r_off.skill_use["curses_ignore_hexproof"], 1.);
    approx(r_off.skill_use["wither_infinite_duration"], 1.);
    assert!(!r_off.skill_use.contains_key("exposure_never_expires"));
    // 1000 life -> 10 steps * 2% = +20% spirit reservation efficiency for Herald of Ice -> 120%.
    approx(
        r_off.buff_stats["HeraldOfIcePlayer"]["reservation_efficiency_mult"],
        120.,
    );

    // Only Sprinting (not hit recently) does NOT activate heavy-stun immunity.
    activate(&mut flags, ConditionKey::Sprinting);
    let r_sprint = checked(eval_pack(&pack, flags.clone(), &[MaxLife]));
    assert!(!r_sprint.self_effects["stun"].contains_key("heavy_stun_immune"));

    // Both Sprinting AND BeenHitRecently + EnemyIgnited activate heavy-stun immunity & exposure_never_expires.
    activate(&mut flags, ConditionKey::BeenHitRecently);
    activate(&mut flags, ConditionKey::EnemyIgnited);
    let r_on = checked(eval_pack(&pack, flags, &[MaxLife]));
    approx(r_on.self_effects["stun"]["heavy_stun_immune"], 1.);
    approx(r_on.skill_use["exposure_never_expires"], 1.);

    // 3. Low Runic Ward (`<= 35%` of max ward, i.e. `MissingWardPct >= 65` when `max_ward > 0`):
    //    armour/evasion, spell elemental penetration, and minion Onslaught (with non-double-stacking
    //    and `no_active_minion` inactive handling when no minion is present).
    let mut ward_b = BuildSpec {
        base_armour: 1000.,
        base_evasion: 1000.,
        base_ward: 0.,
        skill_level: Some(("ArcPlayer".into(), 20)),
        ..passive_build(
            "low_ward",
            &[
                ("armour_and_evasion_rating_+%_while_on_low_ward", 50.),
                (
                    "spells_penetrates_elemental_resist_%_while_on_low_ward",
                    15.,
                ),
                (
                    "minions_in_presence_have_onslaught_while_you_are_on_low_ward",
                    1.,
                ),
            ],
        )
    };
    ward_b.scenario.enemy_resists[3] = 30.;
    // Zero max ward -> NOT on low ward even at 100% missing ward; absent minion -> Inactive("no_active_minion").
    set_var(&mut ward_b, MissingWardPct, 100.);
    let r_zero_ward = checked(eval_pack(
        &pack,
        ward_b.clone(),
        &[Armour, Evasion, pobr_core::MetricId::MainHandAvgHit],
    ));
    let arc_base_hit = r_zero_ward.metrics[&pobr_core::MetricId::MainHandAvgHit];
    approx(r_zero_ward.metrics[&Armour], 1000.);
    approx(r_zero_ward.metrics[&Evasion], 1000.);
    assert!(r_zero_ward.relevant_vars.contains(&MissingWardPct));
    assert!(
        r_zero_ward
            .coverage_gate
            .inactive
            .iter()
            .any(|e| e.reason == "no_active_minion")
    );

    // With max_ward = 500: 64% missing (36% ward left) is NOT low ward; 65% missing (35% left) IS low ward.
    ward_b.base_ward = 500.;
    ward_b.minion = Some(pobr_core::MinionSpec {
        base_life: 500.,
        base_damage: 100.,
        base_aps: 1.0,
        damage_type: Some(pobr_core::DamageType::Physical),
        skill_types: vec!["Attack".into(), "Companion".into()],
        ..Default::default()
    });
    activate(&mut ward_b, ConditionKey::CompanionInPresence);
    set_var(&mut ward_b, MissingWardPct, 64.);
    let r_high = checked(eval_pack(
        &pack,
        ward_b.clone(),
        &[
            Armour,
            Evasion,
            pobr_core::MetricId::MainHandAvgHit,
            pobr_core::MetricId::MinionDps,
        ],
    ));
    approx(r_high.metrics[&Armour], 1000.);
    approx(
        r_high.metrics[&pobr_core::MetricId::MainHandAvgHit],
        arc_base_hit,
    );
    approx(r_high.metrics[&pobr_core::MetricId::MinionDps], 100.);

    set_var(&mut ward_b, MissingWardPct, 65.);
    let r_low = checked(eval_pack(
        &pack,
        ward_b.clone(),
        &[
            Armour,
            Evasion,
            pobr_core::MetricId::MainHandAvgHit,
            pobr_core::MetricId::MinionDps,
        ],
    ));
    approx(r_low.metrics[&Armour], 1500.);
    approx(r_low.metrics[&Evasion], 1500.);
    // 15% lightning penetration turns 30% enemy lightning res (0.70x) into 15% (0.85x).
    approx(
        r_low.metrics[&pobr_core::MetricId::MainHandAvgHit],
        arc_base_hit * (0.85 / 0.70),
    );
    approx(r_low.metrics[&pobr_core::MetricId::MinionDps], 120.);
    approx(r_low.skill_use["minion_movement_speed_mult"], 110.);

    // Adding a second Onslaught source (shapeshifted companion) must NEVER double-stack Onslaught.
    add_stat(
        &mut ward_b,
        "dup_ons",
        "companions_in_presence_have_onslaught_while_you_are_shapeshifted",
        1.,
    );
    activate(&mut ward_b, ConditionKey::Shapeshifted);
    let r_dedup = checked(eval_pack(
        &pack,
        ward_b.clone(),
        &[pobr_core::MetricId::MinionDps],
    ));
    approx(r_dedup.metrics[&pobr_core::MetricId::MinionDps], 120.);
    approx(r_dedup.skill_use["minion_movement_speed_mult"], 110.);

    // Minion-specific presence: generic `HasAllyInPresence` alone or explicit `MinionsInPresence = 0`
    // must NOT grant Low-Ward minion Onslaught, while `MinionsInPresence = 1` alone DOES grant it.
    let mut minion_pres = BuildSpec {
        base_ward: 500.,
        skill_level: Some(("ArcPlayer".into(), 20)),
        minion: Some(pobr_core::MinionSpec {
            base_life: 500.,
            base_damage: 100.,
            base_aps: 1.0,
            damage_type: Some(pobr_core::DamageType::Physical),
            skill_types: vec!["Attack".into()],
            ..Default::default()
        }),
        ..passive_build(
            "low_ward_minion_pres",
            &[(
                "minions_in_presence_have_onslaught_while_you_are_on_low_ward",
                1.,
            )],
        )
    };
    set_var(&mut minion_pres, MissingWardPct, 65.);
    let mut ally_only = minion_pres.clone();
    activate(&mut ally_only, ConditionKey::HasAllyInPresence);
    approx(
        checked(eval_pack(
            &pack,
            ally_only.clone(),
            &[pobr_core::MetricId::MinionDps],
        ))
        .metrics[&pobr_core::MetricId::MinionDps],
        100.,
    );
    set_var(
        &mut ally_only,
        pobr_core::ScenarioVar::MinionsInPresence,
        0.,
    );
    approx(
        checked(eval_pack(
            &pack,
            ally_only,
            &[pobr_core::MetricId::MinionDps],
        ))
        .metrics[&pobr_core::MetricId::MinionDps],
        100.,
    );
    let mut explicit_one = minion_pres.clone();
    set_var(
        &mut explicit_one,
        pobr_core::ScenarioVar::MinionsInPresence,
        1.,
    );
    approx(
        checked(eval_pack(
            &pack,
            explicit_one,
            &[pobr_core::MetricId::MinionDps],
        ))
        .metrics[&pobr_core::MetricId::MinionDps],
        120.,
    );
    // Explicit `MinionsInPresence = 0` overrides `CompanionInPresence` fallback.
    let mut explicit_zero_comp = minion_pres;
    activate(&mut explicit_zero_comp, ConditionKey::CompanionInPresence);
    set_var(
        &mut explicit_zero_comp,
        pobr_core::ScenarioVar::MinionsInPresence,
        0.,
    );
    approx(
        checked(eval_pack(
            &pack,
            explicit_zero_comp,
            &[pobr_core::MetricId::MinionDps],
        ))
        .metrics[&pobr_core::MetricId::MinionDps],
        100.,
    );

    // Wave 4: cross-flask recovery (`life_mana_flasks_restore_mana_life`), global free charm
    // chance (`charms_%_chance_on_use_to_use_another_charm_without_consuming_charges`), and
    // `enemies_blinded_by_you_cannot_inflict_damaging_ailments`.
    let life_id = "Metadata/Items/Flasks/FourFlaskLife7";
    let mana_id = "Metadata/Items/Flasks/FourFlaskMana7";
    let charm_id = "Metadata/Items/Flasks/FourCharm1";
    let mut flask_b = BuildSpec {
        equipped_bases: vec![
            (SlotKind::Flask, life_id.into()),
            (SlotKind::Flask, mana_id.into()),
            (SlotKind::Charm, charm_id.into()),
        ],
        ..Default::default()
    };
    let r_fbase = checked(eval_pack(&pack, flask_b.clone(), &[MaxLife]));
    assert!(r_fbase.flasks[0].life > 0. && r_fbase.flasks[0].mana == 0.);
    assert!(r_fbase.flasks[1].mana > 0. && r_fbase.flasks[1].life == 0.);
    flask_b.packets.push(passive_pkt(
        "wave4_flask_charm",
        &[
            ("life_mana_flasks_restore_mana_life", 1.),
            (
                "charms_%_chance_on_use_to_use_another_charm_without_consuming_charges",
                15.,
            ),
            (
                "enemies_blinded_by_you_cannot_inflict_damaging_ailments",
                1.,
            ),
        ],
    ));
    let r_cross = checked(eval_pack(&pack, flask_b.clone(), &[MaxLife]));
    approx(r_cross.flasks[0].mana, r_fbase.flasks[0].life);
    approx(r_cross.flasks[1].life, r_fbase.flasks[1].mana);
    // A single equipped charm cannot trigger another charm.
    assert!(
        !r_cross.flasks[2]
            .on_use
            .contains_key("free_charm_chance_pct")
    );
    assert!(
        r_cross
            .relevant_conditions
            .contains(&ConditionKey::EnemyBlinded)
    );
    let mut two_charms = flask_b.clone();
    two_charms
        .equipped_bases
        .push((SlotKind::Charm, "Metadata/Items/Flasks/FourCharm2".into()));
    let r_two_charms = checked(eval_pack(&pack, two_charms, &[MaxLife]));
    approx(r_two_charms.flasks[2].on_use["free_charm_chance_pct"], 15.);
    approx(r_two_charms.flasks[3].on_use["free_charm_chance_pct"], 15.);

    // Local requirement conversion to Dex/Int stays fail-closed on Str BGH when BGH armour-from-req is active.
    let boots = "Metadata/Items/Armours/Boots/FourBootsStr2";
    let mut req_b = BuildSpec {
        equipped_bases: vec![(SlotKind::Armour, boots.into())],
        skip_base_implicits: true,
        packets: vec![pobr_core::SourcePacket {
            instance_id: pobr_core::SourceInstanceId("boots_req".into()),
            domain: pobr_core::SourceDomain::Item {
                slot: SlotKind::Armour,
                is_local_section: true,
            },
            provenance: pobr_core::Provenance {
                entity_id: boots.into(),
                ..Default::default()
            },
            slots: vec![pobr_core::StatSlot {
                stat_id: "local_requirements_%_to_convert_to_dexterity".into(),
                value: 40.,
                is_local: true,
            }],
        }],
        ..Default::default()
    };
    let _ = checked(eval_pack(&pack, req_b.clone(), &[Armour]));
    req_b.packets.push(passive_pkt(
        "bgh_req",
        &[(
            "armour_+_from_%_strength_requirements_from_boots_gloves_helmets",
            100.,
        )],
    ));
    let r_req_fail = eval_pack(&pack, req_b, &[Armour]);
    assert!(
        r_req_fail
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.stat_id == "local_requirements_%_to_convert_to_dexterity")
    );
    assert!(
        !r_cross
            .skill_use
            .contains_key("blinded_enemies_no_damaging_ailments")
    );
    activate(&mut flask_b, ConditionKey::EnemyBlinded);
    approx(
        checked(eval_pack(&pack, flask_b, &[MaxLife])).skill_use["blinded_enemies_no_damaging_ailments"],
        1.,
    );
}

#[test]
fn rev9_charm_active_buffs_slot_cap_dedup_effect_scaling_and_immunities() {
    let pack = load_pack();
    let ruby = "Metadata/Items/Flasks/FourCharm8";
    let sapphire = "Metadata/Items/Flasks/FourCharm9";
    let topaz = "Metadata/Items/Flasks/FourCharm10";
    let amethyst = "Metadata/Items/Flasks/FourCharm11";
    let golden = "Metadata/Items/Flasks/FourCharm12";
    let thawing = "Metadata/Items/Flasks/FourCharm1";
    let stone = "Metadata/Items/Flasks/FourCharm6";
    let silver = "Metadata/Items/Flasks/FourCharm7";
    let cleansing = "Metadata/Items/Flasks/FourCharm13";

    // 1. Fail-closed when CharmActive is off, while surfacing CharmActive in relevant_conditions.
    let mut b = BuildSpec {
        base_life: 1000.,
        skip_base_implicits: true,
        equipped_bases: vec![
            (SlotKind::Charm, ruby.into()),
            (SlotKind::Charm, amethyst.into()),
        ],
        packets: vec![
            passive_pkt("slots", &[("num_charm_slots", 3.)]),
            charm_pkt("c1", ruby, 1, "local_flask_use_on_fire_damage_taken"),
            charm_pkt("c2", amethyst, 2, "local_flask_use_on_chaos_damage_taken"),
        ],
        ..Default::default()
    };
    let res_metrics = [
        FireRes,
        ColdRes,
        LightningRes,
        ChaosRes,
        CurseEffectOnSelf,
        SelfImmunityCount,
    ];
    let r_off = checked(eval_pack(&pack, b.clone(), &res_metrics));
    approx(r_off.metrics[&FireRes], 0.);
    approx(r_off.metrics[&ChaosRes], 0.);
    assert!(
        r_off
            .relevant_conditions
            .contains(&ConditionKey::CharmActive)
    );

    // 2. Activating CharmActive grants Ruby (+25% Fire) and Amethyst (+18% Chaos).
    activate(&mut b, ConditionKey::CharmActive);
    let r_on = checked(eval_pack(&pack, b.clone(), &res_metrics));
    approx(r_on.metrics[&FireRes], 25.);
    approx(r_on.metrics[&ChaosRes], 18.);

    // 3. Charm effect scaling (charm_effect_+% + per empty charm slot) truncates per PoE2 rules.
    // 3 slots - 2 equipped = 1 empty slot (+10%) + 15% flat = +25% charm effect -> 1.25x:
    // Ruby: floor(25 * 1.25) = 31; Amethyst: floor(18 * 1.25) = 22.
    let mut scaled = b.clone();
    scaled.packets.push(passive_pkt(
        "charm_eff",
        &[
            ("charm_effect_+%", 15.),
            ("charm_effect_+%_per_empty_charm_slot", 10.),
        ],
    ));
    let r_scaled = checked(eval_pack(&pack, scaled, &res_metrics));
    approx(r_scaled.metrics[&FireRes], 31.);
    approx(r_scaled.metrics[&ChaosRes], 22.);

    // Exact IEEE-754 integer boundary: 25 * 1.16 = 28.999999999999996 must preserve 29,
    // while non-integer 25 * 1.15 = 28.75 still truncates to 28.
    for (eff, expected_fire) in [(16., 29.), (15., 28.)] {
        let mut exact_b = b.clone();
        exact_b.packets.push(passive_pkt(
            "charm_eff_boundary",
            &[("charm_effect_+%", eff)],
        ));
        let r_exact = checked(eval_pack(&pack, exact_b, &res_metrics));
        approx(r_exact.metrics[&FireRes], expected_fire);
    }

    // 4. Duplicate identical bases do NOT stack, and still consume charm slot capacity.
    // 2 slots with [Ruby@1, Ruby@2, Amethyst@3]: Amethyst@3 is outside cap=2, Ruby applies once.
    let mut dup = BuildSpec {
        base_life: 1000.,
        skip_base_implicits: true,
        equipped_bases: vec![
            (SlotKind::Charm, amethyst.into()),
            (SlotKind::Charm, ruby.into()),
            (SlotKind::Charm, ruby.into()),
        ],
        packets: vec![
            passive_pkt("slots", &[("num_charm_slots", 2.)]),
            charm_pkt("c3", amethyst, 3, "local_flask_use_on_chaos_damage_taken"),
            charm_pkt("c1", ruby, 1, "local_flask_use_on_fire_damage_taken"),
            charm_pkt("c2", ruby, 2, "local_flask_use_on_fire_damage_taken"),
        ],
        ..Default::default()
    };
    activate(&mut dup, ConditionKey::CharmActive);
    let r_dup = checked(eval_pack(&pack, dup, &res_metrics));
    approx(r_dup.metrics[&FireRes], 25.);
    approx(r_dup.metrics[&ChaosRes], 0.);

    // 5. Slot gaps (Charm 2 + Charm 3 with cap=2) both activate cleanly.
    let mut gap = BuildSpec {
        base_life: 1000.,
        skip_base_implicits: true,
        equipped_bases: vec![
            (SlotKind::Charm, sapphire.into()),
            (SlotKind::Charm, topaz.into()),
        ],
        packets: vec![
            passive_pkt("slots", &[("num_charm_slots", 2.)]),
            charm_pkt("c2", sapphire, 2, "local_flask_use_on_cold_damage_taken"),
            charm_pkt("c3", topaz, 3, "local_flask_use_on_lightning_damage_taken"),
        ],
        ..Default::default()
    };
    activate(&mut gap, ConditionKey::CharmActive);
    let r_gap = checked(eval_pack(&pack, gap, &res_metrics));
    approx(r_gap.metrics[&ColdRes], 25.);
    approx(r_gap.metrics[&LightningRes], 25.);

    // 6. Zero charm slots (no belt) grants 0 buffs and omits CharmActive from relevant_conditions.
    let mut no_slots = BuildSpec {
        base_life: 1000.,
        skip_base_implicits: true,
        equipped_bases: vec![(SlotKind::Charm, ruby.into())],
        packets: vec![charm_pkt(
            "c1",
            ruby,
            1,
            "local_flask_use_on_fire_damage_taken",
        )],
        ..Default::default()
    };
    activate(&mut no_slots, ConditionKey::CharmActive);
    let r_no_slots = checked(eval_pack(&pack, no_slots, &res_metrics));
    approx(r_no_slots.metrics[&FireRes], 0.);
    assert!(
        !r_no_slots
            .relevant_conditions
            .contains(&ConditionKey::CharmActive)
    );

    // 7. CannotUseCharms (Pragmatism / Oasis) suppresses active charm buffs and relevant toggle.
    let mut pragmatism = b.clone();
    add_stat(&mut pragmatism, "pragmatism", "cannot_use_charms", 1.);
    let r_prag = checked(eval_pack(&pack, pragmatism, &res_metrics));
    approx(r_prag.metrics[&FireRes], 0.);
    approx(r_prag.metrics[&ChaosRes], 0.);
    assert!(
        !r_prag
            .relevant_conditions
            .contains(&ConditionKey::CharmActive)
    );

    // 8. Golden Charm (rarity-only NoCombatEffect) does not spuriously surface CharmActive.
    let golden_only = BuildSpec {
        base_life: 1000.,
        skip_base_implicits: true,
        equipped_bases: vec![(SlotKind::Charm, golden.into())],
        packets: vec![
            passive_pkt("slots", &[("num_charm_slots", 1.)]),
            charm_pkt(
                "c1",
                golden,
                1,
                "local_flask_use_on_killing_rare_or_unique_enemy",
            ),
        ],
        ..Default::default()
    };
    let r_gold = checked(eval_pack(&pack, golden_only, &res_metrics));
    assert!(
        !r_gold
            .relevant_conditions
            .contains(&ConditionKey::CharmActive)
    );

    // 9. Immunity charms: Thawing (freeze), Stone (light+heavy stun), Silver (slow), Cleansing (curse).
    // Binary immunities and -100% slow potency must NOT scale numerically with charm_effect_+%.
    let mut imm = BuildSpec {
        base_life: 1000.,
        skip_base_implicits: true,
        equipped_bases: vec![
            (SlotKind::Charm, thawing.into()),
            (SlotKind::Charm, stone.into()),
            (SlotKind::Charm, silver.into()),
            (SlotKind::Charm, cleansing.into()),
        ],
        packets: vec![
            passive_pkt(
                "slots",
                &[("num_charm_slots", 4.), ("charm_effect_+%", 50.)],
            ),
            charm_pkt("c1", thawing, 1, "local_flask_use_on_affected_by_freeze"),
            charm_pkt("c2", stone, 2, "local_flask_use_on_stunned"),
            charm_pkt("c3", silver, 3, "local_flask_use_on_affected_by_slow"),
            charm_pkt("c4", cleansing, 4, "local_charm_trigger_when_cursed"),
        ],
        ..Default::default()
    };
    let r_imm_off = checked(eval_pack(&pack, imm.clone(), &res_metrics));
    approx(r_imm_off.metrics[&SelfImmunityCount], 0.);
    approx(r_imm_off.metrics[&CurseEffectOnSelf], 100.);
    assert!(!r_imm_off.self_effects.contains_key("stun"));

    activate(&mut imm, ConditionKey::CharmActive);
    let r_imm_on = checked(eval_pack(&pack, imm, &res_metrics));
    approx(r_imm_on.metrics[&SelfImmunityCount], 1.);
    approx(r_imm_on.metrics[&CurseEffectOnSelf], 0.);
    approx(r_imm_on.self_effects["stun"]["light_stun_chance_mult"], 0.);
    approx(r_imm_on.self_effects["stun"]["heavy_stun_immune"], 1.);
    approx(r_imm_on.self_effects["slow"]["effect_mult"], 0.);

    // 10. Ambiguous duplicate unslotted charms consume slots and fail closed without granting buffs.
    let mut ambig = BuildSpec {
        base_life: 1000.,
        skip_base_implicits: true,
        equipped_bases: vec![
            (SlotKind::Charm, ruby.into()),
            (SlotKind::Charm, ruby.into()),
            (SlotKind::Charm, amethyst.into()),
        ],
        packets: vec![passive_pkt("slots", &[("num_charm_slots", 2.)])],
        ..Default::default()
    };
    activate(&mut ambig, ConditionKey::CharmActive);
    let r_ambig = eval_pack(&pack, ambig, &res_metrics);
    assert_reason(&r_ambig, "ambiguous_flask_base");
    approx(r_ambig.metrics[&FireRes], 0.);
    approx(r_ambig.metrics[&ChaosRes], 0.);

    // 11. Mixed slotted + unslotted AND slotted + ambiguous duplicate charms still sort by slot
    // order so Slot 1 beats Slot 3 under cap=1, and conflicting Slot 1 charms block Slot 2 fail-closed.
    let mut mixed_unslotted = BuildSpec {
        base_life: 1000.,
        skip_base_implicits: true,
        equipped_bases: vec![
            (SlotKind::Charm, amethyst.into()),
            (SlotKind::Charm, sapphire.into()),
            (SlotKind::Charm, ruby.into()),
        ],
        packets: vec![
            passive_pkt("slots", &[("num_charm_slots", 1.)]),
            charm_pkt("c3", amethyst, 3, "local_flask_use_on_chaos_damage_taken"),
            charm_pkt("c1", sapphire, 1, "local_flask_use_on_cold_damage_taken"),
        ],
        ..Default::default()
    };
    activate(&mut mixed_unslotted, ConditionKey::CharmActive);
    let r_mixed = checked(eval_pack(&pack, mixed_unslotted, &res_metrics));
    approx(r_mixed.metrics[&ColdRes], 25.);
    approx(r_mixed.metrics[&ChaosRes], 0.);
    approx(r_mixed.metrics[&FireRes], 0.);

    let mut mixed_ambig = BuildSpec {
        base_life: 1000.,
        skip_base_implicits: true,
        equipped_bases: vec![
            (SlotKind::Charm, amethyst.into()),
            (SlotKind::Charm, sapphire.into()),
            (SlotKind::Charm, ruby.into()),
            (SlotKind::Charm, ruby.into()),
        ],
        packets: vec![
            passive_pkt("slots", &[("num_charm_slots", 1.)]),
            charm_pkt("c3", amethyst, 3, "local_flask_use_on_chaos_damage_taken"),
            charm_pkt("c1", sapphire, 1, "local_flask_use_on_cold_damage_taken"),
        ],
        ..Default::default()
    };
    activate(&mut mixed_ambig, ConditionKey::CharmActive);
    let r_mixed_ambig = eval_pack(&pack, mixed_ambig, &res_metrics);
    assert_reason(&r_mixed_ambig, "ambiguous_flask_base");
    approx(r_mixed_ambig.metrics[&ColdRes], 25.);
    approx(r_mixed_ambig.metrics[&ChaosRes], 0.);

    let mut conflict_slot1 = BuildSpec {
        base_life: 1000.,
        skip_base_implicits: true,
        equipped_bases: vec![
            (SlotKind::Charm, amethyst.into()),
            (SlotKind::Charm, ruby.into()),
            (SlotKind::Charm, sapphire.into()),
        ],
        packets: vec![
            passive_pkt("slots", &[("num_charm_slots", 1.)]),
            charm_pkt("c2", amethyst, 2, "local_flask_use_on_chaos_damage_taken"),
            charm_pkt("c1a", ruby, 1, "local_flask_use_on_fire_damage_taken"),
            charm_pkt("c1b", sapphire, 1, "local_flask_use_on_cold_damage_taken"),
        ],
        ..Default::default()
    };
    activate(&mut conflict_slot1, ConditionKey::CharmActive);
    let r_c1 = eval_pack(&pack, conflict_slot1, &res_metrics);
    assert_reason(&r_c1, "ambiguous_flask_base");
    approx(r_c1.metrics[&FireRes], 0.);
    approx(r_c1.metrics[&ColdRes], 0.);
    approx(r_c1.metrics[&ChaosRes], 0.);

    // 12. Invalid-parameter or unusable (uses_from_full == 0) charms grant 0 buffs and omit CharmActive.
    let mut invalid_cost = BuildSpec {
        base_life: 1000.,
        skip_base_implicits: true,
        equipped_bases: vec![(SlotKind::Charm, ruby.into())],
        packets: vec![
            passive_pkt(
                "slots",
                &[("num_charm_slots", 1.), ("charm_charges_used_+%", -100.)],
            ),
            charm_pkt("c1", ruby, 1, "local_flask_use_on_fire_damage_taken"),
        ],
        ..Default::default()
    };
    activate(&mut invalid_cost, ConditionKey::CharmActive);
    let r_inv = eval_pack(&pack, invalid_cost, &res_metrics);
    assert_reason(&r_inv, "invalid_flask_parameters");
    approx(r_inv.metrics[&FireRes], 0.);
    assert!(
        !r_inv
            .relevant_conditions
            .contains(&ConditionKey::CharmActive)
    );

    let mut unusable_cost = BuildSpec {
        base_life: 1000.,
        skip_base_implicits: true,
        equipped_bases: vec![(SlotKind::Charm, ruby.into())],
        packets: vec![
            passive_pkt(
                "slots",
                &[("num_charm_slots", 1.), ("charm_charges_used_+%", 150.)],
            ),
            charm_pkt("c1", ruby, 1, "local_flask_use_on_fire_damage_taken"),
        ],
        ..Default::default()
    };
    activate(&mut unusable_cost, ConditionKey::CharmActive);
    let r_unusable = checked(eval_pack(&pack, unusable_cost, &res_metrics));
    assert_eq!(r_unusable.flasks[0].uses_from_full, 0);
    approx(r_unusable.metrics[&FireRes], 0.);
    assert!(
        !r_unusable
            .relevant_conditions
            .contains(&ConditionKey::CharmActive)
    );

    // 13. CannotUseCharms also suppresses CharmActive on unique charms with explicit CharmActive mods.
    let mut unique_blocked = passive_build(
        "sanguis_pragmatism",
        &[
            ("charm_create_consecrated_ground_when_used", 1.),
            ("cannot_use_charms", 1.),
        ],
    );
    activate(&mut unique_blocked, ConditionKey::CharmActive);
    let r_ub = checked(eval_pack(&pack, unique_blocked, &[CurseEffectOnSelf]));
    approx(r_ub.metrics[&CurseEffectOnSelf], 100.);
    assert!(
        !r_ub
            .relevant_conditions
            .contains(&ConditionKey::CharmActive)
    );
}

#[test]
fn rev9_tactician_embankment_auras_and_buff_template_consistency() {
    let pack = load_pack();

    // 1. Artillery Ballista + Strategic Embankments (node 4086): +20% inc skill speed,
    // scaled by aura_effect_+% with PoE2 integer truncation.
    let bow = pobr_core::WeaponSpec {
        slot: SlotKind::WeaponMain,
        base_phys_min: 100.,
        base_phys_max: 100.,
        base_aps: 1.0,
        base_crit_pct: 5.,
        ..Default::default()
    };
    let mk_totem = |skill: &str, with_node: bool, aura_eff: f64| {
        let mut b = BuildSpec {
            base_life: 1000.,
            weapons: vec![bow.clone()],
            skill_level: Some((skill.into(), 20)),
            ..Default::default()
        };
        if with_node {
            b.allocated_passives.push(4086);
        }
        if aura_eff != 0. {
            add_stat(&mut b, "aura_eff", "aura_effect_+%", aura_eff);
        }
        b
    };

    let base_art = eval_pack(
        &pack,
        mk_totem("ArtilleryBallistaPlayer", false, 0.),
        &[CombinedAps],
    );
    let aura_art = eval_pack(
        &pack,
        mk_totem("ArtilleryBallistaPlayer", true, 0.),
        &[CombinedAps],
    );
    let scaled_art = eval_pack(
        &pack,
        mk_totem("ArtilleryBallistaPlayer", true, 25.),
        &[CombinedAps],
    );
    assert_eq!(
        aura_art.coverage_gate.unsupported,
        base_art.coverage_gate.unsupported
    );
    assert_eq!(
        scaled_art.coverage_gate.unsupported,
        base_art.coverage_gate.unsupported
    );
    approx(
        aura_art.metrics[&CombinedAps] / base_art.metrics[&CombinedAps],
        1.20,
    );
    approx(
        scaled_art.metrics[&CombinedAps] / base_art.metrics[&CombinedAps],
        1.25,
    );

    // 2. Siege Ballista (granted projectile sub-skill): +25% MORE damage ONLY when
    // EnemyImmobilised, surfacing EnemyImmobilised, and scaling with aura_effect_+%.
    let mk_siege_hit = |with_node: bool, aura_eff: f64| {
        mk_totem("SiegeBallistaProjectilePlayer", with_node, aura_eff)
    };
    let siege_off = eval_pack(&pack, mk_siege_hit(true, 0.), &[MainHandAvgHit]);
    let siege_base = eval_pack(&pack, mk_siege_hit(false, 0.), &[MainHandAvgHit]);
    assert_eq!(
        siege_off.coverage_gate.unsupported,
        siege_base.coverage_gate.unsupported
    );
    assert!(siege_base.metrics[&MainHandAvgHit] > 0.);
    approx(
        siege_off.metrics[&MainHandAvgHit],
        siege_base.metrics[&MainHandAvgHit],
    );
    assert!(
        siege_off
            .relevant_conditions
            .contains(&ConditionKey::EnemyImmobilised)
    );
    let mut siege_immob = mk_siege_hit(true, 20.);
    activate(&mut siege_immob, ConditionKey::EnemyImmobilised);
    let r_siege_immob = eval_pack(&pack, siege_immob, &[MainHandAvgHit]);
    assert_eq!(
        r_siege_immob.coverage_gate.unsupported,
        siege_base.coverage_gate.unsupported
    );
    // floor(25 * 1.2) = 30% MORE damage.
    approx(
        r_siege_immob.metrics[&MainHandAvgHit] / siege_base.metrics[&MainHandAvgHit],
        1.30,
    );

    // 3. Shockwave Totem (+30% AoE), Dark Effigy (+40% DoT), Ancestral Warrior Totem (+40% Glory),
    // Meta Mortar Cannon (+25% Fire gain), and Spell Totem (+50% Crit Chance) all deliver concrete
    // metric deltas on both direct and socketed/linked active skills.
    let r_sq_base = eval_pack(
        &pack,
        mk_totem("ShockwaveTotemQuakePlayer", false, 0.),
        &[AreaOfEffect],
    );
    let r_sq_aura = eval_pack(
        &pack,
        mk_totem("ShockwaveTotemQuakePlayer", true, 20.),
        &[AreaOfEffect],
    );
    assert_eq!(
        r_sq_aura.coverage_gate.unsupported,
        r_sq_base.coverage_gate.unsupported
    );
    approx(
        r_sq_aura.metrics[&AreaOfEffect] / r_sq_base.metrics[&AreaOfEffect],
        1.36,
    );

    // Dark Effigy (+40% DoT, +48% at +20% aura_effect) via non-ailment Chaos DoT on DarkEffigyProjectilePlayer.
    let mk_dark = |with_node: bool, aura_eff: f64| {
        let mut b = mk_totem("DarkEffigyProjectilePlayer", with_node, aura_eff);
        b.base_chaos_dot_dps = 100.;
        b
    };
    let r_dk_base = eval_pack(&pack, mk_dark(false, 0.), &[MainHandAvgHit]);
    let r_dk_aura = eval_pack(&pack, mk_dark(true, 20.), &[MainHandAvgHit]);
    assert_eq!(
        r_dk_aura.coverage_gate.unsupported,
        r_dk_base.coverage_gate.unsupported
    );
    approx(r_dk_base.skill_use["chaos_dot_dps"], 100.);
    approx(r_dk_aura.skill_use["chaos_dot_dps"], 148.);

    // 4. Meta Totem containers via imported multi-active socket groups (PoB2 XML / linked_group_actives)
    // AND direct linked meta-totem supports:
    // - MetaMortarCannonPlayer + ExplosiveGrenadePlayer: +25% damage gained as extra Fire (+30% at +20% aura_effect)
    // - SummonMetaTotemSpellTotemPlayer + SparkPlayer: +50% inc Crit Chance
    // - AncestralWarriorTotemPlayer + SunderPlayer: +40% inc Glory Generation
    let import_group = |main_idx: usize, gems: &[&str], with_node: bool| {
        let nodes = if with_node { "4086" } else { "" };
        let gems_xml: String = gems
            .iter()
            .map(|id| format!(r#"<Gem skillId="{id}" level="20" enabled="true"/>"#))
            .collect();
        let xml = format!(
            r#"<PathOfBuilding2>
              <Build level="90" className="Mercenary" ascendClassName="Tactician" mainSocketGroup="1"/>
              <Tree activeSpec="1"><Spec nodes="{nodes}"/></Tree>
              <Skills activeSkillSet="1"><SkillSet id="1">
                <Skill enabled="true" mainActiveSkill="{main_idx}">{gems_xml}</Skill>
              </SkillSet></Skills>
            </PathOfBuilding2>"#
        );
        let code = pobr_core::build_export::encode_pob_xml(&xml).unwrap();
        let mut build = pobr_core::import_build_code(&code, Some(&pack), None)
            .unwrap()
            .build;
        build.weapons = vec![bow.clone()];
        build
    };

    // 4a. Mortar Cannon + Explosive Grenade (mainActiveSkill=1 auto-normalized to ExplosiveGrenadePlayer)
    let mc_base = import_group(
        1,
        &["MetaMortarCannonPlayer", "ExplosiveGrenadePlayer"],
        false,
    );
    let mut mc_aura = import_group(
        1,
        &["MetaMortarCannonPlayer", "ExplosiveGrenadePlayer"],
        true,
    );
    add_stat(&mut mc_aura, "aura_eff", "aura_effect_+%", 20.);
    let r_mc_base = eval_pack(&pack, mc_base, &[MainHandAvgHit]);
    let r_mc_aura = eval_pack(&pack, mc_aura, &[MainHandAvgHit]);
    assert_eq!(
        r_mc_aura.coverage_gate.unsupported,
        r_mc_base.coverage_gate.unsupported
    );
    assert!(r_mc_aura.coverage_gate.inactive.is_empty());
    approx(
        r_mc_aura.metrics[&MainHandAvgHit] / r_mc_base.metrics[&MainHandAvgHit],
        1.30,
    );

    // 4b. Direct linked SupportMortarCannonPlayer on ExplosiveGrenadePlayer vs incompatible SparkPlayer
    let mut mc_sup_base = BuildSpec {
        base_life: 1000.,
        weapons: vec![bow.clone()],
        skill_level: Some(("ExplosiveGrenadePlayer".into(), 20)),
        linked_supports: vec!["SupportMortarCannonPlayer".into()],
        ..Default::default()
    };
    let mut mc_sup_aura = mc_sup_base.clone();
    mc_sup_aura.allocated_passives.push(4086);
    let r_msb = eval_pack(&pack, mc_sup_base.clone(), &[MainHandAvgHit]);
    let r_msa = eval_pack(&pack, mc_sup_aura, &[MainHandAvgHit]);
    assert_eq!(
        r_msa.coverage_gate.unsupported,
        r_msb.coverage_gate.unsupported
    );
    approx(
        r_msa.metrics[&MainHandAvgHit] / r_msb.metrics[&MainHandAvgHit],
        1.25,
    );
    mc_sup_base.skill_level = Some(("SparkPlayer".into(), 20));
    mc_sup_base.allocated_passives.push(4086);
    let r_incompat = eval_pack(&pack, mc_sup_base, &[MainHandAvgHit]);
    assert!(
        r_incompat
            .coverage_gate
            .inactive
            .iter()
            .any(|e| e.reason == "no_active_totem")
    );

    // 4c. Spell Totem + Spark (mainActiveSkill=2): +50% inc Crit Chance
    // Plus IEEE-754 integer boundary: 50 * 1.16 = 57.99999999999999 -> 58 (9 * 1.58 = 14.22%),
    // while 50 * 1.15 = 57.5 -> 57 (9 * 1.57 = 14.13%).
    let st_base = import_group(
        2,
        &["SummonMetaTotemSpellTotemPlayer", "SparkPlayer"],
        false,
    );
    let st_aura = import_group(2, &["SummonMetaTotemSpellTotemPlayer", "SparkPlayer"], true);
    let r_st_base = checked(eval_pack(&pack, st_base, &[CritChance]));
    let r_st_aura = checked(eval_pack(&pack, st_aura.clone(), &[CritChance]));
    assert!(r_st_aura.coverage_gate.inactive.is_empty());
    approx(
        r_st_aura.metrics[&CritChance] / r_st_base.metrics[&CritChance],
        1.50,
    );
    for (eff, expected_crit) in [(16., 0.1422), (15., 0.1413)] {
        let mut st_eff = st_aura.clone();
        add_stat(&mut st_eff, "aura_eff_boundary", "aura_effect_+%", eff);
        let r_st_eff = checked(eval_pack(&pack, st_eff, &[CritChance]));
        approx(r_st_eff.metrics[&CritChance], expected_crit);
    }

    // 4c-ii. Direct SupportSpec with canonical `id` and Passive domain activates Spell Totem aura,
    // while rejected linked_supports (invalid level 999) and conflicting/skill-local aura_effect
    // packets fail closed without applying or scaling the Embankment Aura.
    let mut direct_sup = BuildSpec {
        base_life: 1000.,
        skill_level: Some(("SparkPlayer".into(), 20)),
        allocated_passives: vec![4086],
        supports: vec![pobr_core::SupportSpec {
            id: "SupportMetaTotemSpellTotemPlayer".into(),
            packet: passive_pkt("t", &[("spell_damage_+%", 10.)]),
        }],
        ..Default::default()
    };
    let r_direct_sup = checked(eval_pack(&pack, direct_sup.clone(), &[CritChance]));
    assert!(r_direct_sup.coverage_gate.inactive.is_empty());
    approx(r_direct_sup.metrics[&CritChance], 0.135);
    direct_sup.supports[0].packet.domain = pobr_core::SourceDomain::Skill {
        effect_id: "SupportMortarCannonPlayer".into(),
        set_id: "SupportMortarCannonPlayer".into(),
    };
    let r_conflict_sup = eval_pack(&pack, direct_sup, &[CritChance]);
    assert!(
        r_conflict_sup
            .coverage_gate
            .unsupported
            .iter()
            .any(|e| e.reason == "conflicting_support_id")
    );
    assert!(
        r_conflict_sup
            .coverage_gate
            .inactive
            .iter()
            .any(|e| e.reason == "no_active_totem")
    );
    approx(r_conflict_sup.metrics[&CritChance], 0.09);

    let bad_lv_sup = BuildSpec {
        base_life: 1000.,
        skill_level: Some(("SparkPlayer".into(), 20)),
        allocated_passives: vec![4086],
        linked_supports: vec!["SupportMetaTotemSpellTotemPlayer".into()],
        linked_support_levels: vec![("SupportMetaTotemSpellTotemPlayer".into(), 999)],
        ..Default::default()
    };
    let r_bad_lv = eval_pack(&pack, bad_lv_sup, &[CritChance]);
    assert!(
        r_bad_lv
            .coverage_gate
            .unsupported
            .iter()
            .any(|e| e.reason == "unknown_support_level")
    );
    assert!(
        r_bad_lv
            .coverage_gate
            .inactive
            .iter()
            .any(|e| e.reason == "no_active_totem")
    );
    approx(r_bad_lv.metrics[&CritChance], 0.09);

    // Skill-local and Squire `aura_effect_+%` packets (even without packet_targets entries)
    // must never strip into global Embankment Aura scaling.
    for (pkt_id, domain) in [
        (
            "spark_local_aura",
            pobr_core::SourceDomain::Skill {
                effect_id: "SparkPlayer".into(),
                set_id: "SparkPlayer".into(),
            },
        ),
        (
            "squire_aura_helmet",
            pobr_core::SourceDomain::Item {
                slot: SlotKind::Armour,
                is_local_section: false,
            },
        ),
    ] {
        let mut bad_aura_eff = st_aura.clone();
        bad_aura_eff.packets.push(pobr_core::SourcePacket {
            instance_id: pobr_core::SourceInstanceId(pkt_id.into()),
            domain,
            provenance: pobr_core::Provenance::default(),
            slots: vec![pobr_core::StatSlot {
                stat_id: "aura_effect_+%".into(),
                value: 100.,
                is_local: false,
            }],
        });
        let r_bad_aura = eval_pack(&pack, bad_aura_eff, &[CritChance]);
        common::assert_rejected_stat(&r_bad_aura, "unexecuted_mod_key", "aura_effect_+%");
        approx(r_bad_aura.metrics[&CritChance], 0.135);
    }

    // 4d. Ancestral Warrior Totem + Sunder (mainActiveSkill=2): +40% inc Glory Generation
    let aw_base = import_group(2, &["AncestralWarriorTotemPlayer", "SunderPlayer"], false);
    let aw_aura = import_group(2, &["AncestralWarriorTotemPlayer", "SunderPlayer"], true);
    let r_aw_base = eval_pack(&pack, aw_base, &[GloryGenMult]);
    let r_aw_aura = eval_pack(&pack, aw_aura, &[GloryGenMult]);
    assert_eq!(
        r_aw_aura.coverage_gate.unsupported,
        r_aw_base.coverage_gate.unsupported
    );
    assert!(r_aw_aura.coverage_gate.inactive.is_empty());
    approx(r_aw_base.metrics[&GloryGenMult], 100.);
    approx(r_aw_aura.metrics[&GloryGenMult], 140.);

    // 5. Shared aura_effect_+% coexists cleanly with an active Banner buff (WarBannerPlayer)
    // and still scales ArtilleryBallistaProjectilePlayer's Embankment Aura (+25% at +25% aura_effect).
    let mut with_banner_base = mk_totem("ArtilleryBallistaProjectilePlayer", false, 25.);
    with_banner_base
        .active_buffs
        .push(("WarBannerPlayer".into(), 20));
    let mut with_banner_aura = with_banner_base.clone();
    with_banner_aura.allocated_passives.push(4086);
    let r_bb = eval_pack(&pack, with_banner_base, &[CombinedAps]);
    let r_ba = eval_pack(&pack, with_banner_aura, &[CombinedAps]);
    assert_eq!(
        r_ba.coverage_gate.unsupported,
        r_bb.coverage_gate.unsupported
    );
    approx(
        r_ba.metrics[&CombinedAps] / r_bb.metrics[&CombinedAps],
        1.25,
    );

    // 6. Non-totem skill with node 4086 marks Strategic Embankments inactive cleanly,
    // and leaves aura_effect_+% fail-closed when no aura or active totem is present;
    // rejected Tactician packets (Squire / Skill source) also keep aura_effect_+% fail-closed;
    // pack=None also fails closed.
    let mut spark_plain = BuildSpec {
        base_life: 1000.,
        skill_level: Some(("SparkPlayer".into(), 20)),
        allocated_passives: vec![4086],
        ..Default::default()
    };
    let r_inactive = checked(eval_pack(&pack, spark_plain.clone(), &[MainHandAvgHit]));
    assert!(
        r_inactive
            .coverage_gate
            .inactive
            .iter()
            .any(|e| e.stat_id == "tactician_grants_aura_to_deployed_totems"
                && e.reason == "no_active_totem")
    );
    add_stat(&mut spark_plain, "unused_aura", "aura_effect_+%", 20.);
    let r_unused_aura = eval_pack(&pack, spark_plain, &[MainHandAvgHit]);
    common::assert_rejected_stat(&r_unused_aura, "unexecuted_mod_key", "aura_effect_+%");

    for (pkt_id, domain) in [
        (
            "squire_helmet",
            pobr_core::SourceDomain::Item {
                slot: SlotKind::Armour,
                is_local_section: false,
            },
        ),
        (
            "skill_tactician",
            pobr_core::SourceDomain::Skill {
                effect_id: "ArtilleryBallistaPlayer".into(),
                set_id: "ArtilleryBallistaPlayer".into(),
            },
        ),
    ] {
        let mut bad_src = mk_totem("ArtilleryBallistaPlayer", false, 20.);
        bad_src.packets.push(pobr_core::SourcePacket {
            instance_id: pobr_core::SourceInstanceId(pkt_id.into()),
            domain,
            provenance: pobr_core::Provenance::default(),
            slots: vec![pobr_core::StatSlot {
                stat_id: "tactician_grants_aura_to_deployed_totems".into(),
                value: 1.,
                is_local: false,
            }],
        });
        let r_bad = eval_pack(&pack, bad_src, &[CombinedAps]);
        common::assert_rejected_stat(
            &r_bad,
            "unexecuted_mod_key",
            "tactician_grants_aura_to_deployed_totems",
        );
        common::assert_rejected_stat(&r_bad, "unexecuted_mod_key", "aura_effect_+%");
    }
    let r_no_pack = eval_build(
        passive_build(
            "bad_tac",
            &[("tactician_grants_aura_to_deployed_totems", 1.)],
        ),
        &[MaxLife],
    );
    common::assert_rejected_stat(
        &r_no_pack,
        "unexecuted_mod_key",
        "tactician_grants_aura_to_deployed_totems",
    );

    // 6. Real rev-9 game-pack consistency guard:
    // - All 13 charms carry non-empty flask_buff_stats and every stat binds cleanly.
    // - All 7 Tactician totem skills link to valid buff_templates.
    // - Hardcoded named-buff constants in pobr-core match official rev-9 buff_templates.
    let charm_bases: Vec<_> = pack
        .base_items
        .iter()
        .filter(|b| !b.flask_buff_stats.is_empty())
        .collect();
    assert_eq!(charm_bases.len(), 13);
    let tactician_skills: Vec<_> = pack
        .skill_sets
        .iter()
        .filter(|s| s.is_primary && !s.is_support && s.tactician_buff.is_some())
        .collect();
    assert!(tactician_skills.len() >= 7);
    for ss in tactician_skills {
        let tid = ss.tactician_buff.as_deref().unwrap();
        let tmpl = pack
            .buff_templates
            .get(tid)
            .unwrap_or_else(|| panic!("missing tactician buff template {tid}"));
        assert!(!tmpl.stats.is_empty(), "empty tactician template {tid}");
    }
    let check_tmpl = |id: &str, expected: &[(&str, i32)]| {
        let tmpl = pack
            .buff_templates
            .get(id)
            .unwrap_or_else(|| panic!("missing buff template {id}"));
        for &(stat, val) in expected {
            assert_eq!(
                tmpl.stats.get(stat).copied(),
                Some(val),
                "buff_template {id}.{stat} drifted"
            );
        }
    };
    check_tmpl(
        "DeadeyeTailwind",
        &[
            ("skill_speed_+%", 2),
            ("base_movement_velocity_+%", 1),
            ("evasion_rating_+%", 10),
        ],
    );
    check_tmpl(
        "BloodthirstyGladiator",
        &[
            ("faster_bleed_%", 10),
            ("physical_damage_reduction_rating_+%", 30),
        ],
    );
    check_tmpl(
        "SkilledGladiator",
        &[("skill_speed_+%", 10), ("evasion_rating_+%", 30)],
    );
    check_tmpl(
        "GladiatorsProwess",
        &[
            ("skill_speed_+%", 15),
            ("faster_bleed_%", 15),
            ("evasion_and_physical_damage_reduction_rating_+%", 30),
        ],
    );
    check_tmpl(
        "PuppetMaster",
        &[
            ("minion_commanded_skill_damage_+%", 10),
            ("command_skill_cast_speed_+%", 5),
            (
                "movement_speed_penalty_+%_while_performing_command_skill",
                -3,
            ),
            ("minion_movement_speed_+%", 2),
            ("minion_skill_speed_+%", 3),
        ],
    );
    check_tmpl(
        "Executioner",
        &[
            ("base_culling_strike_threshold_+%", 100),
            ("damage_vs_enemies_on_low_life_+%", 100),
        ],
    );
    check_tmpl(
        "OverflowingChalice",
        &[
            (
                "generate_x_charges_for_life_and_mana_flasks_per_minute",
                120,
            ),
            ("flask_life_and_mana_to_recover_+%", 30),
        ],
    );
    check_tmpl(
        "DaressosDance",
        &[
            ("base_deflection_rating_%_of_evasion_rating", 10),
            ("skill_speed_+%", 2),
        ],
    );
    check_tmpl("FearIncarnate", &[("base_culling_strike_threshold_+%", 10)]);
    check_tmpl(
        "BonesBuff",
        &[("bones_buff_spell_physical_damage_+%_final", 10)],
    );
}
