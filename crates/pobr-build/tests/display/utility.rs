use pobr_build::SessionDetailExt;
use pobr_calc::calc::MinimalInput;
use pobr_data::{catalog::UtilityBaseStats, prelude::*};

#[test]
fn ultimate_flask_local_properties_and_global_bonuses_are_separate() {
    let mut session = super::support::session(MinimalInput::default());
    // Ultimate Life Flask: 920 life over 3 seconds, 75 charges, 10 per use.
    let base = UtilityBaseStats {
        life: 920.0,
        mana: 0.0,
        duration: 3.0,
        charges_max: 75.0,
        charges_used: 10.0,
    };
    let item = Item {
        base: pobr_data::item::ItemBaseId::from("Ultimate Life Flask"),
        quality: 20,
        modifier_texts: vec![
            "50% increased Amount Recovered".into(),
            "50% increased Recovery Rate".into(),
            "50% of Recovery applied Instantly".into(),
            "40% increased Charges".into(),
            "20% reduced Charges per use".into(),
        ],
        rarity: ItemRarity::Magic,
        corrupted: false,
        implicit_texts: vec![],
        enchant_texts: vec![],
        rolled_defence: RolledDefence::default(),
        socketed: vec![],
        parsed_stats: vec![],
        mod_line_meta: Vec::new(),
    };
    session.add_utility_base("Flask 1", &item, &base);
    session.add_flask_charm("Flask 1", &item);
    let other = Item {
        modifier_texts: vec![],
        quality: 0,
        ..item.clone()
    };
    session.add_utility_base("Flask 2", &other, &base);
    session.add_flask_charm("Flask 2", &other);
    session
        .add_modifier_texts(&[
            "20% increased Life Recovery from Flasks",
            "20% of Flask Recovery applied Instantly",
            "25% increased Flask Charges gained",
            "Flasks gain 0.2 charges per Second",
            "10% reduced Flask Charges used",
        ])
        .unwrap();
    session.perform_minimal().unwrap();
    let out = &session.output().utility_stats;
    let near = |id: &str, expected: f64| {
        assert!(
            (out[id] - expected).abs() < 1e-8,
            "{id}: {} != {expected}",
            out[id]
        )
    };
    // 920 * 1.2 quality * 1.5 local recovery * 1.2 global recovery = 1987.2.
    near("Flask1Recovery", 1987.2);
    near("Flask1InstantRecovery", 1391.04); // 50% local + 20% global.
    near("Flask1Duration", 2.0); // 3 / 1.5 local recovery rate.
    near("Flask1RecoveryPerSecond", 298.08);
    near("Flask1ChargesMax", 105.0);
    near("Flask1ChargesUsed", 7.0); // floor(floor(10 * .8) * .9).
    near("Flask1Uses", 15.0);
    near("Flask1ChargeGen", 0.25); // .2 * 1.25 global charge gain.
    near("Flask2Recovery", 1104.0);
    near("Flask2Duration", 3.0);
    near("Flask2ChargesMax", 75.0);
    near("Flask2ChargesUsed", 9.0);
    assert!(
        session.unsupported_modifier_texts().is_empty(),
        "{:?}",
        session.unsupported_modifier_texts()
    );
    let details = session.derived_detail("Flask1Recovery").unwrap();
    let input = |id: &str| details.inputs.iter().find(|(key, _)| key == id).unwrap().1;
    assert!(
        (input("UtilityBaseRecovery")
            * input("UtilityQualityMod")
            * input("UtilityLocalRecoveryMod")
            * input("UtilityRecoveryMod")
            * input("UtilityEffectMod")
            - out["Flask1Recovery"])
            .abs()
            < 1e-8
    );
    assert_eq!(session.detail_sources("LifeFlaskChargeGen").len(), 2);
}

#[test]
fn charge_on_kill_scales_with_kill_rate_and_gain() {
    use pobr_calc::{CalcConfig, Modifier};
    // Game stat local_%_chance_to_gain_flask_charge_on_kill (Flasks/
    // ComponentCharges via base/mods.json FlaskChanceRechargeOnKill1..3):
    // each kill grants 1 charge, so 25% x 2 kills/s = 0.5 charges/s base.
    let base = UtilityBaseStats {
        life: 0.0,
        mana: 0.0,
        duration: 1.0,
        charges_max: 80.0,
        charges_used: 80.0,
    };
    let with_line = charm(&["25% Chance to gain a Charge when you kill an enemy"]);
    let without = charm(&[]);
    let run = |kills: Option<f64>, gain_inc: f64| {
        let cfg = match kills {
            Some(k) => CalcConfig::default().with_multiplier("EnemyKillsPerSecond", k),
            None => CalcConfig::default(),
        };
        let mut session = super::support::session(MinimalInput::default()).with_config(cfg);
        session.add_utility_base("Charm 1", &with_line, &base);
        session.add_flask_charm("Charm 1", &with_line);
        session.add_utility_base("Charm 2", &without, &base);
        session.add_flask_charm("Charm 2", &without);
        if gain_inc != 0.0 {
            session.add_modifiers([Modifier::number(
                "CharmChargesGained",
                ModType::Inc,
                gain_inc,
            )]);
        }
        session.perform_minimal().unwrap();
        assert!(
            session.unsupported_modifier_texts().is_empty(),
            "{:?}",
            session.unsupported_modifier_texts()
        );
        let out = session.output().utility_stats.clone();
        (out["Charm1ChargeGen"], out["Charm2ChargeGen"])
    };
    // Without a kill rate the line stays gated: no passive generation.
    let (gated1, gated2) = run(None, 0.0);
    assert_eq!(gated1, 0.0);
    assert_eq!(gated2, 0.0);
    // 2 kills/s x 25% = 0.5/s; the unrelated slot is unchanged.
    let (on1, on2) = run(Some(2.0), 0.0);
    assert!((on1 - 0.5).abs() < 1e-9, "{on1}");
    assert_eq!(on2, 0.0);
    // The slot's charges-gained factor scales the on-kill amount: 0.5 x 2 = 1.0.
    let (scaled1, scaled2) = run(Some(2.0), 100.0);
    assert!((scaled1 - 1.0).abs() < 1e-9, "{scaled1}");
    assert_eq!(scaled2, 0.0);
    // An explicit zero kill rate is configured and still yields zero.
    let (zero1, _) = run(Some(0.0), 0.0);
    assert_eq!(zero1, 0.0);
}

fn charm(lines: &[&str]) -> Item {
    Item {
        base: pobr_data::item::ItemBaseId::from("Golden Charm"),
        quality: 20,
        modifier_texts: lines.iter().map(|line| (*line).into()).collect(),
        rarity: ItemRarity::Unique,
        corrupted: false,
        implicit_texts: vec!["Used when you kill a Rare or Unique enemy".into()],
        enchant_texts: vec![],
        rolled_defence: RolledDefence::default(),
        socketed: vec![],
        parsed_stats: vec![],
        mod_line_meta: Vec::new(),
    }
}

#[test]
fn charm_capacity_and_frenzy_grants_are_local_and_do_not_set_player_charges() {
    use pobr_calc::Modifier;

    let mut session = super::support::session(MinimalInput::default());
    session.add_modifiers([Modifier::number("CharmLimit", ModType::Base, 3.0)]);
    let base = UtilityBaseStats {
        life: 0.0,
        mana: 0.0,
        duration: 3.0,
        charges_max: 40.0,
        charges_used: 20.0,
    };
    for (slot, lines) in [
        ("Charm 1", vec!["Grants a Frenzy Charge on use"]),
        ("Charm 2", vec!["能量球上限提高 54%"]),
        (
            "Charm 3",
            vec!["Grants 3 Frenzy Charges on use", "能量球上限提高\u{a0}54%"],
        ),
    ] {
        let item = charm(&lines);
        session.add_utility_base(slot, &item, &base);
        if slot == "Charm 3" {
            session.add_inactive_utility_properties(slot, &item);
        } else {
            session.add_flask_charm(slot, &item);
        }
    }
    session.perform_minimal().unwrap();
    let out = session.output();
    assert_eq!(out.utility_stats["Charm2ChargesMax"], 61.0);
    assert_eq!(out.utility_stats["Charm2Uses"], 3.0);
    assert_eq!(out.utility_stats["Charm3ChargesMax"], 61.0);
    assert_eq!(out.utility_stats["Charm1ChargesMax"], 40.0);
    assert_eq!(out.utility_stats["Charm1FrenzyChargesOnUse"], 1.0);
    assert_eq!(out.utility_stats["Charm3FrenzyChargesOnUse"], 3.0);
    assert!(!out.utility_stats.contains_key("Charm2FrenzyChargesOnUse"));
    assert_eq!(out.charge_frenzy_current, 0.0);
    assert!(session.derived_detail("Charm1FrenzyChargesOnUse").is_some());
    assert!(session.unsupported_modifier_texts().is_empty());
}

#[test]
fn charm_mana_recovery_is_per_use_local_and_does_not_add_regeneration() {
    let mut session = super::support::session(MinimalInput::default());
    let base = UtilityBaseStats {
        life: 0.0,
        mana: 0.0,
        duration: 1.0,
        charges_max: 80.0,
        charges_used: 80.0,
    };
    // Game Mods CharmGainManaOnUse8: maximum roll 300 mana, once on use.
    let item = charm(&["Recover 300 Mana when Used"]);
    session.add_utility_base("Charm 1", &item, &base);
    session.add_flask_charm("Charm 1", &item);
    let other = charm(&[]);
    session.add_utility_base("Charm 2", &other, &base);
    session.add_inactive_utility_properties("Charm 2", &other);
    session.perform_minimal().unwrap();
    let out = session.output();
    assert_eq!(out.utility_stats["Charm1ManaRecoveryOnUse"], 300.0);
    assert_eq!(
        pobr_build::display_value(out, "Charm1ManaRecoveryOnUse"),
        300.0
    );
    assert_eq!(out.utility_stats["Charm2ManaRecoveryOnUse"], 0.0);
    assert_eq!(out.mana_regen, 0.0);
    assert_eq!(
        session
            .derived_detail("Charm1ManaRecoveryOnUse")
            .unwrap()
            .inputs,
        vec![("UtilityManaOnUse".into(), 300.0)]
    );
    assert!(session.unsupported_modifier_texts().is_empty());
}

#[test]
fn laviangas_constant_flask_has_zero_uses_and_retains_recovery_per_second() {
    let mut session = super::support::session(MinimalInput::default());
    let item = Item {
        base: pobr_data::item::ItemBaseId::from("Gargantuan Mana Flask"),
        quality: 0,
        implicit_texts: vec![],
        modifier_texts: vec![
            "This Flask cannot be Used but applies its Effect constantly".into(),
            "70% reduced Amount Recovered".into(),
        ],
        ..charm(&[])
    };
    // Flasks/ComponentCharges game tables: 185 mana over 2 s, 75/10 charges.
    let base = UtilityBaseStats {
        life: 0.0,
        mana: 185.0,
        duration: 2.0,
        charges_max: 75.0,
        charges_used: 10.0,
    };
    session.add_utility_base("Flask 2", &item, &base);
    session.add_inactive_utility_properties("Flask 2", &item);
    session.perform_minimal().unwrap();
    let out = &session.output().utility_stats;
    assert_eq!(out["Flask2Uses"], 0.0);
    assert!((out["Flask2RecoveryPerSecond"] - 27.75).abs() < 1e-9);
}

fn possession(spirit: &str, enabled: bool) -> pobr_rules::session::CalculationSession {
    use pobr_calc::{CalcConfig, Modifier};
    let mut session = super::support::session(MinimalInput {
        base_life: 1000.0,
        base_hit_min: 100.0,
        base_hit_max: 100.0,
        base_action_rate: 2.0,
        ..Default::default()
    })
    .with_config(CalcConfig::attack().with_mode_combat(true));
    session.add_modifiers([
        Modifier::number("CharmLimit", ModType::Base, 3.0),
        Modifier::number("Armour", ModType::Base, 100.0),
        Modifier::number("Evasion", ModType::Base, 100.0),
        Modifier::number("EnergyShield", ModType::Base, 100.0),
        // These affect the charm, not the separately granted possession buff.
        Modifier::number("CharmEffect", ModType::Inc, 100.0),
    ]);
    let text = format!("Possessed by Spirit Of The {spirit} for 20 seconds on use");
    let item = charm(&[&text]);
    if enabled {
        session.add_flask_charm("Charm 1", &item);
    }
    session.perform_minimal().unwrap();
    session
}

#[test]
fn spirit_bear_grants_20_percent_life_and_20_percent_reduced_damage_taken() {
    let session = possession("Bear", true);
    assert_eq!(session.output().life, 1200.0);
    assert_eq!(session.output().taken_multi_physical, 0.8);
}
#[test]
fn spirit_boar_grants_20_percent_extra_fire_and_always_bleeds() {
    let session = possession("Boar", true);
    assert_eq!(session.base_sum("DamageGainAsFire"), 20.0);
    assert_eq!(session.base_sum("BleedChance"), 100.0);
    assert_eq!(session.output().total_hit_avg, 120.0);
}
#[test]
fn spirit_ox_grants_60_percent_armour_and_20_percent_reduced_damage_taken() {
    let session = possession("Ox", true);
    assert_eq!(session.output().armour, 160.0);
    // 1000 Life / 2 * (1 + 60% from SpiritOfTheOxPossessedPlayer).
    assert_eq!(session.output().ailment_threshold, 800.0);
    assert_eq!(session.output().taken_multi_physical, 0.8);
}
#[test]
fn spirit_cat_grants_60_percent_evasion_and_dex_family_speed() {
    let session = possession("Cat", true);
    assert_eq!(session.output().evasion, 160.0);
    assert_eq!(session.output().action_rate, 2.6);
}
#[test]
fn spirit_stag_grants_20_percent_extra_lightning_and_30_elemental_resistance() {
    let session = possession("Stag", true);
    assert_eq!(session.output().total_hit_avg, 120.0);
    assert_eq!(session.output().fire_resistance, 30.0);
    assert_eq!(session.output().cold_resistance, 30.0);
    assert_eq!(session.output().lightning_resistance, 30.0);
    assert_eq!(session.output().action_rate, 2.6);
}

#[test]
fn spirit_stag_resistance_is_not_shared_by_coal_stoker() {
    use pobr_calc::{CalcConfig, Modifier};
    // SpiritOfTheStagPossessedPlayer grants base_resist_all_elements_% = 30.
    for (active, expected) in [(false, 0.0), (true, 30.0)] {
        let mut session = super::support::session(MinimalInput::default())
            .with_config(CalcConfig::attack().with_mode_combat(true));
        session.add_modifiers([Modifier::number("CharmLimit", ModType::Base, 3.0)]);
        session
            .add_modifier_texts(&[
                "Modifiers to Fire Resistance also grant Cold and Lightning Resistance at 50% of their value",
            ])
            .unwrap();
        let item = charm(&["Possessed by Spirit Of The Stag for 20 seconds on use"]);
        if active {
            session.add_flask_charm("Charm 1", &item);
        } else {
            session.add_inactive_utility_properties("Charm 1", &item);
        }
        session.perform_minimal().unwrap();
        assert_eq!(session.output().fire_resistance, expected);
        assert_eq!(session.output().cold_resistance, expected);
        assert_eq!(session.output().lightning_resistance, expected);
        assert!(session.unsupported_modifier_texts().is_empty());
    }
}

#[test]
fn spirit_wolf_grants_30_percent_skill_speed_only_when_source_is_active() {
    assert_eq!(possession("Wolf", true).output().action_rate, 2.6);
    assert_eq!(possession("Wolf", false).output().action_rate, 2.0);
}
#[test]
fn spirit_owl_grants_60_percent_es_80_percent_damage_and_20_percent_extra_cold() {
    let session = possession("Owl", true);
    assert_eq!(session.output().energy_shield, 160.0);
    assert_eq!(session.output().total_hit_avg, 216.0);
}
#[test]
fn spirit_primate_grants_80_percent_damage_and_all_damage_can_chill() {
    let session = possession("Primate", true);
    assert_eq!(session.output().total_hit_avg, 180.0);
    for name in [
        "PhysicalCanChill",
        "FireCanChill",
        "LightningCanChill",
        "ChaosCanChill",
    ] {
        assert!(session.has_flag(name));
    }
}
#[test]
fn spirit_serpent_grants_80_percent_damage_and_always_poisons_with_all_types() {
    let session = possession("Serpent", true);
    assert_eq!(session.output().total_hit_avg, 180.0);
    assert_eq!(session.base_sum("PoisonChance"), 100.0);
    for name in ["FireCanPoison", "ColdCanPoison", "LightningCanPoison"] {
        assert!(session.has_flag(name));
    }
}

#[test]
fn spirit_family_buffs_do_not_stack_and_slot_limits_gate_grants() {
    use pobr_calc::{CalcConfig, Modifier};
    for (limit, expected_gain) in [(1.0, 0.0), (2.0, 20.0)] {
        let mut session = super::support::session(MinimalInput {
            base_action_rate: 2.0,
            ..Default::default()
        })
        .with_config(CalcConfig::attack().with_mode_combat(true));
        session.add_modifiers([Modifier::number("CharmLimit", ModType::Base, limit)]);
        session.add_flask_charm(
            "Charm 1",
            &charm(&["Possessed by Spirit Of The Wolf for 20 seconds on use"]),
        );
        session.add_flask_charm(
            "Charm 2",
            &charm(&["Possessed by Spirit Of The Stag for 20 seconds on use"]),
        );
        session.perform_minimal().unwrap();
        assert_eq!(session.output().action_rate, 2.6);
        assert_eq!(session.base_sum("DamageGainAsLightning"), expected_gain);
        let contributions = session.mod_db().contributions(
            ModType::Inc,
            session.config(),
            &[ModName::from("SkillSpeed")],
        );
        assert_eq!(contributions.len(), 1);
        assert_eq!(
            contributions[0].origin.as_ref().unwrap().source_id.id,
            if limit == 1.0 {
                "flask.charm1"
            } else {
                "flask.charm2"
            }
        );
    }
}

#[test]
fn charm_life_recovery_is_per_use_local_and_independent_of_quality_or_regeneration() {
    let mut session = super::support::session(MinimalInput::default());
    let base = UtilityBaseStats {
        life: 0.0,
        mana: 0.0,
        duration: 1.0,
        charges_max: 80.0,
        charges_used: 80.0,
    };
    // CharmGainLifeOnUse8 rolls 285..350 Life; quality affects duration only.
    let item = charm(&["Recover 350 Life when Used"]);
    session.add_utility_base("Charm 1", &item, &base);
    session.add_flask_charm("Charm 1", &item);
    let other = charm(&[]);
    session.add_utility_base("Charm 2", &other, &base);
    session.add_inactive_utility_properties("Charm 2", &other);
    session.track_modifier_reads();
    session.perform_minimal().unwrap();
    let out = session.output();
    assert_eq!(out.utility_stats["Charm1LifeRecoveryOnUse"], 350.0);
    assert_eq!(
        pobr_build::display_value(out, "Charm1LifeRecoveryOnUse"),
        350.0
    );
    assert_eq!(out.utility_stats["Charm2LifeRecoveryOnUse"], 0.0);
    assert_eq!(out.life_regen, 0.0);
    assert_eq!(
        session
            .derived_detail("Charm1LifeRecoveryOnUse")
            .unwrap()
            .inputs,
        vec![("UtilityLifeOnUse".into(), 350.0)]
    );
    assert!(
        session
            .read_modifier_names()
            .iter()
            .any(|name| name.as_str() == "LocalUtility:Charm1:UtilityLifeOnUse")
    );
    assert!(session.unsupported_modifier_texts().is_empty());
}

#[test]
fn all_possession_modifiers_have_readers_except_documented_heavy_stun_buildup() {
    use pobr_calc::calc::charm_spirits::SPIRIT_DEFINITIONS;
    use pobr_calc::{CalcConfig, Modifier};
    for cfg in [CalcConfig::attack(), CalcConfig::spell()] {
        for &(spirit, _, _, _) in SPIRIT_DEFINITIONS {
            let mut session = super::support::session(MinimalInput {
                base_life: 1000.0,
                base_hit_min: 100.0,
                base_hit_max: 100.0,
                base_action_rate: 2.0,
                ..Default::default()
            })
            .with_config(cfg.clone().with_mode_combat(true));
            // Supply all source damage types and a slow to reach conditional readers.
            session
                .add_modifier_texts(&[
                    "Adds 100 to 100 Fire Damage",
                    "Adds 100 to 100 Cold Damage",
                    "Adds 100 to 100 Lightning Damage",
                    "Adds 100 to 100 Chaos Damage",
                    "50% reduced Action Speed",
                ])
                .unwrap();
            session.add_modifiers([
                Modifier::number("SkillBaseCritChance", ModType::Base, 5.0),
                Modifier::number("CharmLimit", ModType::Base, 3.0),
            ]);
            session.add_flask_charm(
                "Charm 1",
                &charm(&[&format!(
                    "Possessed by Spirit Of The {spirit} for 20 seconds on use"
                )]),
            );
            session.track_modifier_reads();
            session.perform_minimal().unwrap();
            let unread: Vec<_> = session
                .unread_modifiers()
                .into_iter()
                .filter(|modifier| modifier.source.as_deref() == Some("CharmSpirit"))
                .map(|modifier| modifier.name.as_str())
                .collect();
            assert!(unread.is_empty(), "{spirit}: {unread:?}");
            if spirit == "Cat" {
                // SpiritOfTheCatPossessedPlayer: 100% increased critical chance.
                assert_eq!(session.output().crit_chance, 0.10); // 5% * (1 + 100%).
            }
        }
    }
}

#[test]
fn charm_guard_uses_strongest_active_grant_life_cap_and_existing_hit_pool() {
    use pobr_calc::{CalcConfig, Modifier};
    // CharmGuardWhileActive6: 355..500 Guard; rank 5: 265..350.
    for (life, enabled, limit, effect, expected) in [
        (1000.0, true, 3.0, 0.0, 500.0),
        (100.0, true, 3.0, 0.0, 200.0), // 200% maximum Life cap.
        (1000.0, false, 3.0, 0.0, 0.0),
        (1000.0, true, 1.0, 0.0, 350.0),  // Second slot unavailable.
        (1000.0, true, 3.0, 20.0, 600.0), // Charm effect, not quality.
    ] {
        let mut session = super::support::session(MinimalInput {
            base_life: life,
            ..Default::default()
        })
        .with_config(CalcConfig::default().with_mode_combat(true));
        session.add_modifiers([
            Modifier::number("CharmLimit", ModType::Base, limit),
            Modifier::number("CharmEffect", ModType::Inc, effect),
        ]);
        let first = charm(&["Also grants 350 Guard"]);
        let second = Item {
            base: pobr_data::item::ItemBaseId::from("Thawing Charm"),
            ..charm(&["Also grants 500 Guard"])
        };
        if enabled {
            session.add_flask_charm("Charm 1", &first);
            session.add_flask_charm("Charm 2", &second);
        } else {
            session.add_inactive_utility_properties("Charm 1", &first);
            session.add_inactive_utility_properties("Charm 2", &second);
        }
        session.track_modifier_reads();
        session.perform_minimal().unwrap();
        assert_eq!(session.output().physical_max_hit, life + expected);
        if enabled {
            assert!(
                session
                    .read_modifier_names()
                    .iter()
                    .any(|name| name.as_str() == "CharmGuard")
            );
        }
    }
}

#[test]
fn shavronnes_satchel_copies_life_flask_recovery_to_energy_shield_only() {
    use pobr_build::display_value;
    use pobr_calc::Modifier;
    for enabled in [false, true] {
        let mut session = super::support::session(MinimalInput::default());
        let item = Item {
            base: pobr_data::item::ItemBaseId::from("Ultimate Life Flask"),
            quality: 0,
            implicit_texts: vec![],
            modifier_texts: vec![],
            ..charm(&[])
        };
        // Game Ultimate Life Flask: 920 over 3 seconds; 20% instant is 184.
        for (slot, life, mana) in [("Flask 1", 920.0, 0.0), ("Flask 2", 0.0, 920.0)] {
            session.add_utility_base(
                slot,
                &item,
                &UtilityBaseStats {
                    life,
                    mana,
                    duration: 3.0,
                    charges_max: 75.0,
                    charges_used: 10.0,
                },
            );
        }
        session
            .add_modifier_texts(&["20% of Flask Recovery applied Instantly"])
            .unwrap();
        if enabled {
            session
                .add_modifier_texts(&["Life Recovery from Flasks also applies to Energy Shield"])
                .unwrap();
        }
        session.add_modifiers(vec![
            Modifier::number("LifeRecoveryRate", ModType::Inc, 50.0),
            Modifier::number("EnergyShieldRecoveryRate", ModType::Inc, 25.0),
        ]);
        session.perform_minimal().unwrap();
        let out = session.output();
        assert_eq!(out.utility_stats["Flask1Recovery"], 1288.0); // 184 + 736 * 1.5.
        assert_eq!(
            display_value(out, "Flask1EnergyShieldRecovery"),
            if enabled { 1104.0 } else { 0.0 }
        );
        assert_eq!(
            display_value(out, "Flask1EnergyShieldInstantRecovery"),
            if enabled { 184.0 } else { 0.0 }
        );
        assert!(
            (display_value(out, "Flask1EnergyShieldRecoveryPerSecond")
                - if enabled { 920.0 / 3.0 } else { 0.0 })
            .abs()
                < 1e-9
        );
        assert_eq!(display_value(out, "Flask2EnergyShieldRecovery"), 0.0);
        assert!(
            session
                .derived_detail("Flask1EnergyShieldRecovery")
                .is_some()
        );
    }
}

/// Game stats `local_flask_amount_to_recover_+%_when_on_low_mana` and `_on_low_life`
/// ("88% more Recovery if used while on Low Mana / Low Life") are a MORE on the flask's own
/// recovery that applies only while the matching Low pool condition holds. The generic path
/// read both as `FlaskLifeRecoveryLowLife`, a name nothing reads.
#[test]
fn flask_more_recovery_if_used_on_low_pool_applies_only_under_its_condition() {
    // Game Gargantuan Mana Flask: 185 mana over 2 s; Gargantuan Life Flask: 710 life over 5 s.
    let mana = Item {
        base: pobr_data::item::ItemBaseId::from("Gargantuan Mana Flask"),
        quality: 0,
        implicit_texts: vec![],
        modifier_texts: vec![
            "50% increased Amount Recovered".into(),
            "88% more Recovery if used while on Low Mana".into(),
        ],
        rarity: ItemRarity::Magic,
        ..charm(&[])
    };
    let life = Item {
        base: pobr_data::item::ItemBaseId::from("Gargantuan Life Flask"),
        modifier_texts: vec![
            "50% increased Amount Recovered".into(),
            "88% more Recovery if used while on Low Life".into(),
        ],
        ..mana.clone()
    };
    let mana_base = UtilityBaseStats {
        life: 0.0,
        mana: 185.0,
        duration: 2.0,
        charges_max: 75.0,
        charges_used: 10.0,
    };
    let life_base = UtilityBaseStats {
        life: 710.0,
        mana: 0.0,
        duration: 5.0,
        charges_max: 75.0,
        charges_used: 10.0,
    };
    let recoveries = |condition: Option<&str>| {
        let mut session = super::support::session(MinimalInput::default());
        session.add_utility_base("Flask 1", &mana, &mana_base);
        session.add_flask_charm("Flask 1", &mana);
        session.add_utility_base("Flask 2", &life, &life_base);
        session.add_flask_charm("Flask 2", &life);
        if let Some(condition) = condition {
            session.set_condition(condition, true);
        }
        session.perform_minimal().unwrap();
        assert!(
            session.unsupported_modifier_texts().is_empty(),
            "{:?}",
            session.unsupported_modifier_texts()
        );
        let out = &session.output().utility_stats;
        (
            out["Flask1Recovery"],
            out["Flask1RecoveryPerSecond"],
            out["Flask2Recovery"],
        )
    };
    let near = |actual: f64, expected: f64| {
        assert!((actual - expected).abs() < 1e-9, "{actual} != {expected}");
    };
    // Neither Low pool: 185 * 1.5 = 277.5 mana (138.75 per second over 2 s) and 710 * 1.5 = 1065 life.
    let (mana_amount, mana_rate, life_amount) = recoveries(None);
    near(mana_amount, 277.5);
    near(mana_rate, 138.75);
    near(life_amount, 1065.0);
    // Low Mana: the Mana flask recovers 277.5 * 1.88 = 521.7 (260.85 per second); Life flask unchanged.
    let (mana_amount, mana_rate, life_amount) = recoveries(Some("LowMana"));
    near(mana_amount, 521.7);
    near(mana_rate, 260.85);
    near(life_amount, 1065.0);
    // Low Life: the Life flask recovers 1065 * 1.88 = 2002.2; Mana flask unchanged.
    let (mana_amount, _, life_amount) = recoveries(Some("LowLife"));
    near(mana_amount, 277.5);
    near(life_amount, 2002.2);
}

/// Game stats `local_flask_removes_%_of_life_recovery_from_mana_on_use` and
/// `local_flask_removes_%_of_mana_recovery_from_life_on_use`: the flask keeps its whole
/// recovery and the other pool pays that percentage of it on each use. The per-slot
/// `ManaRemovedOnUse` / `LifeRemovedOnUse` equal the percentage times the slot's total
/// `Recovery`; the other direction stays 0, and the line does not touch `Recovery`.
#[test]
fn flask_removal_is_a_share_of_the_flasks_own_recovery_per_use() {
    // Game Gargantuan Life Flask: 710 life over 5 s; Gargantuan Mana Flask: 185 mana over 2 s.
    let life = Item {
        base: pobr_data::item::ItemBaseId::from("Gargantuan Life Flask"),
        quality: 0,
        implicit_texts: vec![],
        modifier_texts: vec![
            "50% increased Amount Recovered".into(),
            "Removes 15% of Life Recovered from Mana when used".into(),
            "88% more Recovery if used while on Low Life".into(),
        ],
        rarity: ItemRarity::Magic,
        ..charm(&[])
    };
    let mana = Item {
        base: pobr_data::item::ItemBaseId::from("Gargantuan Mana Flask"),
        modifier_texts: vec![
            "50% increased Amount Recovered".into(),
            "Removes 25% of Mana Recovered from Life when used".into(),
        ],
        ..life.clone()
    };
    let life_base = UtilityBaseStats {
        life: 710.0,
        mana: 0.0,
        duration: 5.0,
        charges_max: 75.0,
        charges_used: 10.0,
    };
    let mana_base = UtilityBaseStats {
        life: 0.0,
        mana: 185.0,
        duration: 2.0,
        charges_max: 75.0,
        charges_used: 10.0,
    };
    let run = |low_life: bool| {
        let mut session = super::support::session(MinimalInput::default());
        session.add_utility_base("Flask 1", &life, &life_base);
        session.add_flask_charm("Flask 1", &life);
        session.add_utility_base("Flask 2", &mana, &mana_base);
        session.add_flask_charm("Flask 2", &mana);
        session.set_condition("LowLife", low_life);
        session.perform_minimal().unwrap();
        assert!(
            session.unsupported_modifier_texts().is_empty(),
            "{:?}",
            session.unsupported_modifier_texts()
        );
        session
    };
    let near = |actual: f64, expected: f64| {
        assert!((actual - expected).abs() < 1e-9, "{actual} != {expected}");
    };
    let session = run(false);
    let out = &session.output().utility_stats;
    // The Life flask recovers 710 * 1.5 = 1065; 15% of it is taken from Mana: 159.75.
    near(out["Flask1Recovery"], 1065.0);
    near(out["Flask1ManaRemovedOnUse"], 159.75);
    near(out["Flask1LifeRemovedOnUse"], 0.0);
    // The Mana flask recovers 185 * 1.5 = 277.5; 25% of it is taken from Life: 69.375.
    near(out["Flask2Recovery"], 277.5);
    near(out["Flask2LifeRemovedOnUse"], 69.375);
    near(out["Flask2ManaRemovedOnUse"], 0.0);
    let detail = session.derived_detail("Flask1ManaRemovedOnUse").unwrap();
    let input = |id: &str| detail.inputs.iter().find(|(key, _)| key == id).unwrap().1;
    near(input("UtilityRemovedPercent"), 15.0);
    near(
        input("UtilityRecovery") * input("UtilityRemovedPercent") / 100.0,
        out["Flask1ManaRemovedOnUse"],
    );

    // Low Life makes the Life flask recover 1065 * 1.88 = 2002.2, so 15% of it is 300.33; the
    // removal follows the flask's final recovery rather than its base.
    let session = run(true);
    let out = &session.output().utility_stats;
    near(out["Flask1Recovery"], 2002.2);
    near(out["Flask1ManaRemovedOnUse"], 300.33);
    near(out["Flask2LifeRemovedOnUse"], 69.375);
}

#[test]
fn olroth_guard_is_an_explicit_remaining_snapshot_independent_of_active_flask() {
    use pobr_build::display_value;
    use pobr_calc::{CalcConfig, Modifier};
    for (life, combat, active, present, input, expected) in [
        (1000.0, true, false, true, None, 0.0),
        (1000.0, true, false, true, Some(300.0), 300.0),
        (1000.0, true, true, true, Some(300.0), 300.0),
        (100.0, true, false, true, Some(300.0), 200.0),
        (1000.0, true, false, true, Some(0.0), 0.0),
        (1000.0, true, false, true, Some(-1.0), 0.0),
        (1000.0, false, false, true, Some(300.0), 0.0),
        (1000.0, true, false, false, Some(300.0), 0.0),
    ] {
        let mut cfg = CalcConfig::new().with_mode_combat(combat);
        if let Some(amount) = input {
            cfg = cfg.with_multiplier("OlrothGuard", amount);
        }
        let mut session = super::support::session(MinimalInput {
            base_life: life,
            ..Default::default()
        })
        .with_config(cfg);
        // The captured Ward may exceed the character's current Ward after a
        // buff ends. Neither current Ward nor maximum Ward is the Guard input.
        session.add_modifiers([Modifier::number("Ward", ModType::Base, 50.0)]);
        let item = Item {
            base: "Ultimate Life Flask".into(),
            implicit_texts: vec![],
            quality: 20,
            ..charm(if present {
                &["Gain Guard equal to Current Runic Ward for 10 seconds when Effect ends"]
            } else {
                &[]
            })
        };
        // Two copies describe a single strongest Guard buff, never a sum.
        for slot in ["Flask 1", "Flask 2"] {
            session.add_utility_base(
                slot,
                &item,
                &UtilityBaseStats {
                    life: 920.0,
                    mana: 0.0,
                    duration: 3.0,
                    charges_max: 75.0,
                    charges_used: 10.0,
                },
            );
            if active {
                session.add_flask_charm(slot, &item);
            } else {
                session.add_inactive_utility_properties(slot, &item);
            }
        }
        session.add_modifiers([Modifier::number("FlaskEffect", ModType::Inc, 100.0)]);
        session.perform_minimal().unwrap();
        assert!(session.unsupported_modifier_texts().is_empty());
        assert_eq!(
            display_value(session.output(), "Flask1GuardAfterEffect"),
            expected
        );
        assert_eq!(
            display_value(session.output(), "Flask2GuardAfterEffect"),
            expected
        );
        assert_eq!(
            display_value(session.output(), "Flask1GuardDuration"),
            if present { 10.0 } else { 0.0 }
        );
        assert_eq!(session.output().physical_max_hit, life + 50.0 + expected);
        let detail = session.derived_detail("Flask1GuardAfterEffect").unwrap();
        assert!(detail.formula.contains("GuardLifeCap"));
    }
}

#[test]
fn olroth_guard_competes_with_charm_guard_instead_of_stacking() {
    use pobr_calc::{CalcConfig, Modifier};
    let mut session = super::support::session(MinimalInput {
        base_life: 1000.0,
        ..Default::default()
    })
    .with_config(
        CalcConfig::new()
            .with_mode_combat(true)
            .with_multiplier("OlrothGuard", 300.0),
    );
    session.add_modifiers([Modifier::number("CharmGuard", ModType::Base, 500.0)]);
    let item = charm(&["Gain Guard equal to Current Runic Ward for 10 seconds when Effect ends"]);
    session.add_inactive_utility_properties("Flask 2", &item);
    session.perform_minimal().unwrap();
    assert_eq!(session.output().physical_max_hit, 1500.0);
}

#[test]
fn dynamism_reports_generation_events_without_assigning_held_charge_counts() {
    use pobr_build::display_value;
    use pobr_calc::{CalcConfig, Modifier};
    for (sources, allies) in [(0, false), (1, false), (2, false), (1, true)] {
        let mut session = super::support::session(MinimalInput::default())
            .with_config(CalcConfig::new().with_mode_combat(true));
        for _ in 0..sources {
            session
                .add_modifier_texts(&["Grants Thaumaturgical Dynamism"])
                .unwrap();
        }
        if allies {
            session.add_modifiers([Modifier::flag("ChargesGainedByAllies")]);
        }
        session.track_modifier_reads();
        session.perform_minimal().unwrap();
        let rate = if sources > 0 { 0.2 } else { 0.0 };
        assert_eq!(
            display_value(session.output(), "DynamismChargeInterval"),
            if sources > 0 { 5.0 } else { 0.0 }
        );
        assert_eq!(
            display_value(session.output(), "DynamismChargeEventRate"),
            if allies { 0.0 } else { rate }
        );
        assert_eq!(
            display_value(session.output(), "DynamismAllyChargeEventRate"),
            if allies { rate } else { 0.0 }
        );
        for charge in ["PowerCharge", "FrenzyCharge", "EnduranceCharge"] {
            assert_eq!(session.config().multiplier(charge), 0.0);
        }
        if sources > 0 {
            assert!(
                session
                    .read_modifier_names()
                    .iter()
                    .any(|name| name.as_str() == "ThaumaturgicalDynamismChargeInterval")
            );
        }
        let detail = session.derived_detail("DynamismChargeEventRate").unwrap();
        assert!(!detail.formula.is_empty());
    }
}

#[test]
fn rage_charm_only_reports_the_replenishment_available_on_its_own_use() {
    use pobr_calc::Modifier;
    for (current, charges, expected) in [
        (0.0, 40.0, 35.0),
        (14.0, 40.0, 21.0),
        (35.0, 40.0, 0.0),
        (0.0, 10.0, 0.0),
    ] {
        let mut session = super::support::session(MinimalInput::default());
        let base = UtilityBaseStats {
            life: 0.0,
            mana: 0.0,
            duration: 3.0,
            charges_max: charges,
            charges_used: 20.0,
        };
        let item = charm(&["Grants up to your maximum Rage on use"]);
        session.add_utility_base("Charm 1", &item, &base);
        session.add_inactive_utility_properties("Charm 1", &item);
        session.add_utility_base("Charm 2", &item, &base);
        session.add_inactive_utility_properties("Charm 2", &item);
        session.add_utility_base("Charm 3", &charm(&[]), &base);
        session.add_modifiers([
            Modifier::number("CharmLimit", ModType::Base, 1.0),
            Modifier::number("MaximumRage", ModType::Base, 5.0),
        ]);
        session.add_modifiers([Modifier::number(
            "Multiplier:RageStack",
            ModType::Base,
            current,
        )]);
        session.perform_minimal().unwrap();
        let out = session.output();
        assert!(session.unsupported_modifier_texts().is_empty());
        assert_eq!(out.rage, 0.0);
        assert_eq!(out.utility_stats["Charm1RageOnUse"], expected);
        assert_eq!(out.utility_stats["Charm2RageOnUse"], 0.0);
        assert!(!out.utility_stats.contains_key("Charm3RageOnUse"));
        assert!(session.derived_detail("Charm1RageOnUse").is_some());
    }
}
