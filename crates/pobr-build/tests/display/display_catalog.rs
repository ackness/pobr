use pobr_build::SessionDetailExt;
use pobr_build::{display_catalog, display_value, extract_display_values};
use pobr_calc::calc::OutputTable;
use pobr_data::prelude::*;

#[test]
fn block_effect_displays_damage_prevented_without_changing_the_taken_share() {
    // Blocking prevents the entire hit by default. Taking 40% of blocked
    // damage leaves 60% prevented; the EHP input must still be 40% taken.
    for (taken, prevented) in [(0.0, 100.0), (40.0, 60.0), (100.0, 0.0)] {
        let output = OutputTable {
            block_effect: taken,
            ..Default::default()
        };
        assert_eq!(display_value(&output, "BlockEffect"), prevented);
        assert_eq!(output.block_effect, taken);
    }
}

#[test]
fn shock_effect_displays_the_magnitude_modifier_and_its_enemy_sources() {
    use pobr_calc::calc::MinimalInput;
    use pobr_calc::{CalcConfig, Modifier};

    let mut session = super::support::session(MinimalInput::default())
        .with_config(crate::support::with_game_tables(CalcConfig::spell()));
    session.setup_enemy(80, pobr_data::monster::EnemyTier::None);
    session
        .add_modifier_texts(&["Adds 1 to 1 Lightning Damage to Spells"])
        .unwrap();
    session.add_modifiers([Modifier::number("EnemyShockMagnitude", ModType::Inc, 30.0)]);
    session.add_enemy_modifiers([Modifier::number("SelfShockMagnitude", ModType::Inc, 20.0)]);
    session.perform_minimal().unwrap();
    // 30% increased magnitude inflicted and 20% increased magnitude received
    // scale shock by 1.3 * 1.2 = 1.56, independent of damage/threshold.
    assert!((display_value(session.output(), "ShockEffect") - 1.56).abs() < 1e-9);
    assert_eq!(
        session.output().shock_effect,
        0.2,
        "existing magnitude is unchanged"
    );
    assert_eq!(
        display_value(&OutputTable::default(), "ShockEffect"),
        0.0,
        "no shock source"
    );
    let sources = session.detail_sources("ShockEffect");
    let enemy = sources
        .iter()
        .find(|s| s.name == "EnemySelfShockMagnitude")
        .unwrap();
    assert_eq!(enemy.totals.1, 20.0);
    assert_eq!(enemy.rows.len(), 1);
}

#[test]
fn area_modifier_is_defined_without_a_known_skill_radius() {
    use pobr_calc::calc::MinimalInput;

    for (lines, expected) in [
        (vec![], 1.0),
        (vec!["11% less Area of Effect"], 0.89),
        (vec!["40% increased Area of Effect"], 1.4),
    ] {
        let mut session = super::support::session(MinimalInput::default());
        session.add_modifier_texts(&lines).unwrap();
        session.perform_minimal().unwrap();
        assert_eq!(display_value(session.output(), "AoeAreaMod"), expected);
        assert_eq!(session.output().aoe_radius, 0.0);
    }
}

#[test]
fn ailment_threshold_preserves_half_life_for_ci_without_rounding_up() {
    use pobr_calc::calc::MinimalInput;

    let mut session = super::support::session(MinimalInput {
        base_life: 1.0,
        ..Default::default()
    });
    session.perform_minimal().unwrap();
    // The game keyword defines half of Life: 1 * 0.5 = 0.5. It does not
    // specify the oracle's integer ceiling for percentage contributions.
    assert_eq!(display_value(session.output(), "AilmentThreshold"), 0.5);
}

#[test]
fn catalog_defines_core_display_stats() {
    let catalog = display_catalog();
    let ids: Vec<&str> = catalog.iter().map(|def| def.id.as_str()).collect();

    assert!(ids.contains(&"TotalDPS"));
    assert!(ids.contains(&"TotalEHP"));
    assert!(ids.contains(&"BleedDPS"));
    assert!(ids.contains(&"BlockChance"));
}

/// Comparison colouring reads `higher_is_better`, so stats whose cost or delay
/// grows with the value must not inherit the default improvement direction.
#[test]
fn catalog_comparison_directions_match_costs_damage_and_duration_semantics() {
    let lower_is_better = |id: &str| {
        id.ends_with("Cost")
            // Damage taken and its multipliers; the largest survivable hit is the opposite.
            || (id.contains("Taken") && !id.contains("MaximumHitTaken"))
            || matches!(id, "ReqStr" | "ReqDex" | "ReqInt" | "TotalBuildDegen" | "Cooldown" | "EsRechargeDelay")
            || matches!(
                id,
                "TotalTotemPlacementTime"
                    | "TrapThrowingTime"
                    | "MineLayingTime"
                    | "WarcryCastTime"
                    | "ChannelTime"
                    | "ChannelTimeToTrigger"
            )
    };
    let wrong: Vec<_> = display_catalog::display_catalog_ref()
        .iter()
        .filter(|def| lower_is_better(def.id.as_str()) && def.higher_is_better != Some(false))
        .map(|def| def.id.as_str())
        .collect();
    assert!(
        wrong.is_empty(),
        "lower-is-better stats declared otherwise: {wrong:?}"
    );
    for def in display_catalog::display_catalog_ref()
        .iter()
        .filter(|def| def.id.as_str().contains("MaximumHitTaken"))
    {
        assert_eq!(def.higher_is_better, Some(true), "{}", def.id.as_str());
    }
    for def in display_catalog::display_catalog_ref().iter() {
        if let Some((slot, "Duration")) = pobr_calc::calc::utility::item_stat(def.id.as_str()) {
            let expected = if slot.starts_with("Flask") {
                None
            } else {
                Some(true)
            };
            assert_eq!(def.higher_is_better, expected, "{}", def.id.as_str());
        }
    }
}

/// Every display catalog entry must have a non-empty id and label.
#[test]
fn catalog_entries_have_non_empty_ids_and_labels() {
    let catalog = display_catalog();
    for def in &catalog {
        assert!(!def.id.as_str().trim().is_empty(), "empty stat id");
        if let Some(label) = &def.label {
            assert!(
                !label.trim().is_empty(),
                "{} has an empty label",
                def.id.as_str()
            );
        }
    }
}

#[test]
fn sidebar_views_preserve_units_and_zero_pool_semantics() {
    let output = OutputTable {
        strength: 101.0,
        dexterity: 202.0,
        intelligence: 303.0,
        rage: 12.0,
        fire_resistance_over_cap: 11.0,
        cold_resistance_over_cap: 22.0,
        lightning_resistance_over_cap: 33.0,
        chaos_resistance_over_cap: 44.0,
        life: 1000.0,
        life_unreserved: 750.0,
        mana: 400.0,
        mana_unreserved: 300.0,
        spirit: 120.0,
        spirit_unreserved: 30.0,
        pre_effective_crit_chance: 0.45,
        crit_chance: 0.40,
        cooldown_stored_uses: 3,
        skill_total_dot: 500.0,
        with_dot_dps: 750.0,
        firing_rate: 5.0,
        reload_time: 0.8,
        culling_dps: 40.0,
        channel_time_to_trigger: 5.0,
        projectile_speed_mod: 1.8,
        ..OutputTable::default()
    };
    for (id, expected) in [
        ("ChannelTimeToTrigger", 5.0),
        ("Str", 101.0),
        ("Dex", 202.0),
        ("Int", 303.0),
        ("Rage", 12.0),
        ("FireResistOverCap", 11.0),
        ("ColdResistOverCap", 22.0),
        ("LightningResistOverCap", 33.0),
        ("ChaosResistOverCap", 44.0),
        ("LifeUnreservedPercent", 75.0),
        ("ManaUnreservedPercent", 75.0),
        ("SpiritUnreservedPercent", 25.0),
        ("PreEffectiveCritChance", 45.0),
        ("StoredUses", 3.0),
        ("TotalDot", 500.0),
        ("WithDotDPS", 750.0),
        ("FiringRate", 5.0),
        ("ReloadTime", 0.8),
        ("CullingDPS", 40.0),
        ("ProjectileSpeedMod", 1.8),
    ] {
        assert_eq!(display_value(&output, id), expected, "{id}");
    }
    for id in [
        "LifeUnreservedPercent",
        "ManaUnreservedPercent",
        "SpiritUnreservedPercent",
    ] {
        assert_eq!(display_value(&OutputTable::default(), id), 0.0, "{id}");
    }
}

/// Defense-extension field batch: all Computed after F-3, golden keys aligned with meta.json.
#[test]
fn catalog_defines_m2_defence_extension_stats_computed() {
    let catalog = display_catalog();
    let catalog_ids: Vec<&str> = catalog.iter().map(|d| d.id.as_str()).collect();
    for id in [
        "Spirit",
        "SpiritUnreserved",
        "BlockChanceMax",
        "SpellBlockChanceMax",
        "EffectiveBlockChance",
        "EffectiveSpellBlockChance",
        "BlockEffect",
        "DeflectionRating",
        "DeflectChance",
        "EvadeChance",
        "MeleeEvadeChance",
        "ProjectileEvadeChance",
        "SpellEvadeChance",
        "SpellProjectileEvadeChance",
        "StunThreshold",
        "SelfStunChance",
        "StunDuration",
        "Ward",
        "LifeRecoverable",
        "EnergyShieldRecoveryCap",
        "PhysicalDamageReduction",
        "NumberOfDamagingHits",
        "NumberOfMitigatedHits",
        "TotalEHPLowestMaxHit",
    ] {
        assert!(catalog_ids.contains(&id), "missing catalog entry {id}");
    }
    let entry = |id: &str| {
        catalog
            .iter()
            .find(|d| d.id.as_str() == id)
            .unwrap_or_else(|| panic!("{id} not found"))
    };
    // BlockEffect is damage prevented; stun-taken stats are lower-is-better.
    assert_eq!(entry("BlockEffect").higher_is_better, Some(true));
    assert_eq!(entry("SelfStunChance").higher_is_better, Some(false));
    assert_eq!(entry("StunDuration").higher_is_better, Some(false));
}

/// After F-3 flips the defense-extension entries to Computed, they show up in extract
/// (externally visible, defaulting to a neutral value of 0).
#[test]
fn m2_defence_extension_entries_included_in_extract() {
    let values = extract_display_values(&OutputTable::default());
    for id in ["Spirit", "EffectiveBlockChance", "NumberOfDamagingHits"] {
        assert!(
            values.iter().any(|v| v.id == DisplayStatId::from(id)),
            "Computed entry {id} should appear in extract output"
        );
    }
}

#[test]
fn extract_display_values_reads_output_table_fields() {
    let output = OutputTable {
        dps: 12345.0,
        total_ehp: 9000.0,
        bleed_dps: 250.0,
        block_chance: 35.0,
        ..OutputTable::default()
    };

    let values = extract_display_values(&output);
    let lookup = |id: &str| {
        values
            .iter()
            .find(|value| value.id == DisplayStatId::from(id))
            .map(|value| value.value)
    };

    assert_eq!(lookup("TotalDPS"), Some(12345.0));
    assert_eq!(lookup("TotalEHP"), Some(9000.0));
    assert_eq!(lookup("BleedDPS"), Some(250.0));
    assert_eq!(lookup("BlockChance"), Some(35.0));
}

#[test]
fn sparse_display_values_preserve_percentage_units_and_unknown_defaults() {
    let output = OutputTable {
        hit_chance: 0.875,
        crit_chance: 0.123,
        projectile_count: 1.45,
        dps: 12345.0,
        total_ehp: 9000.0,
        ..OutputTable::default()
    };
    assert_eq!(display_value(&output, "HitChance"), 87.5);
    assert_eq!(display_value(&output, "CritChance"), 12.3);
    assert_eq!(display_value(&output, "ProjectileCount"), 1.45);
    assert_eq!(display_value(&output, "UnknownStat"), 0.0);
    for value in extract_display_values(&output) {
        assert_eq!(display_value(&output, value.id.as_str()), value.value);
    }
}

#[test]
fn extract_covers_every_computed_catalog_entry() {
    let total = display_catalog().len();
    let mut output = OutputTable {
        full_dps: Some(Default::default()),
        grenade_recharge_rate: Some(Default::default()),
        shade_life: Some(100.0),
        maximum_nightguard: Some(900.0),
        nightguard_reservation_duration: Some(5.0),
        base_es_recovery_per_block: Some(10.0),
        mana_cost_self_damage: Some(3.0),
        limit_views: pobr_calc::calc::limit_display::LimitViews {
            trap_limit: Some(5.0),
            orb_limit: Some(2.0),
            additional_orb_limit: Some(1.0),
            shade_limit: Some(3.0),
            shade_duration: Some(6.0),
            different_companion_allowance: Some(2.0),
            unique_tamed_beast_limit: Some(1.0),
            ..Default::default()
        },
        ..Default::default()
    };
    // Per-slot figures are absent until that slot holds an item.
    assert!(
        extract_display_values(&output)
            .iter()
            .all(|value| pobr_calc::calc::utility::item_stat(value.id.as_str()).is_none())
    );
    for def in display_catalog() {
        if pobr_calc::calc::utility::item_stat(def.id.as_str()).is_some() {
            output
                .utility_stats
                .insert(def.id.as_str().to_string(), 0.0);
        }
    }
    let values = extract_display_values(&output);
    assert!(
        values
            .iter()
            .any(|value| value.id.as_str() == "ShadeLife" && value.value == 100.0)
    );
    assert_eq!(values.len(), total);
}

// Wave 2 field coverage tests

/// Verify all Wave 2 defense extension fields land in the catalog.
#[test]
fn catalog_defines_wave2_defence_extension_stats() {
    let catalog = display_catalog();
    let ids: Vec<&str> = catalog.iter().map(|def| def.id.as_str()).collect();

    // ES recharge
    assert!(ids.contains(&"EsRechargeRate"), "missing EsRechargeRate");
    assert!(ids.contains(&"EsRechargeDelay"), "missing EsRechargeDelay");
    assert!(
        ids.contains(&"EsRechargePerSecond"),
        "missing EsRechargePerSecond"
    );

    // Avoidance
    assert!(
        ids.contains(&"AvoidAllDamageFromHits"),
        "missing AvoidAllDamageFromHits"
    );
    assert!(
        ids.contains(&"AvoidProjectileDamage"),
        "missing AvoidProjectileDamage"
    );
    assert!(ids.contains(&"AvoidStun"), "missing AvoidStun");
    assert!(ids.contains(&"AvoidIgnite"), "missing AvoidIgnite");
    assert!(ids.contains(&"AvoidShock"), "missing AvoidShock");
    assert!(ids.contains(&"AvoidChill"), "missing AvoidChill");
    assert!(ids.contains(&"AvoidFreeze"), "missing AvoidFreeze");
    assert!(ids.contains(&"AvoidPoison"), "missing AvoidPoison");
    assert!(ids.contains(&"AvoidBleeding"), "missing AvoidBleeding");

    // Taken multipliers
    assert!(
        ids.contains(&"TakenMultiPhysical"),
        "missing TakenMultiPhysical"
    );
    assert!(ids.contains(&"TakenMultiFire"), "missing TakenMultiFire");
    assert!(ids.contains(&"TakenMultiCold"), "missing TakenMultiCold");
    assert!(
        ids.contains(&"TakenMultiLightning"),
        "missing TakenMultiLightning"
    );
    assert!(ids.contains(&"TakenMultiChaos"), "missing TakenMultiChaos");
    assert!(
        ids.contains(&"CritExtraDamageReduction"),
        "missing CritExtraDamageReduction"
    );
    assert!(ids.contains(&"EnemyCritEffect"), "missing EnemyCritEffect");
}

/// Verify all Wave 2 charge / leech / recoup fields land in the catalog.
#[test]
fn catalog_defines_wave2_charges_leech_recoup_stats() {
    let catalog = display_catalog();
    let ids: Vec<&str> = catalog.iter().map(|def| def.id.as_str()).collect();

    // Charges
    assert!(
        ids.contains(&"ChargePowerCurrent"),
        "missing ChargePowerCurrent"
    );
    assert!(
        ids.contains(&"ChargePowerMaximum"),
        "missing ChargePowerMaximum"
    );
    assert!(
        ids.contains(&"ChargeFrenzyCurrent"),
        "missing ChargeFrenzyCurrent"
    );
    assert!(
        ids.contains(&"ChargeFrenzyMaximum"),
        "missing ChargeFrenzyMaximum"
    );
    assert!(
        ids.contains(&"ChargeEnduranceCurrent"),
        "missing ChargeEnduranceCurrent"
    );
    assert!(
        ids.contains(&"ChargeEnduranceMaximum"),
        "missing ChargeEnduranceMaximum"
    );

    // Leech
    assert!(ids.contains(&"LifeLeechRate"), "missing LifeLeechRate");
    assert!(ids.contains(&"ManaLeechRate"), "missing ManaLeechRate");
    assert!(ids.contains(&"EsLeechRate"), "missing EsLeechRate");

    // Recoup
    assert!(ids.contains(&"LifeRecoupRate"), "missing LifeRecoupRate");
    assert!(ids.contains(&"ManaRecoupRate"), "missing ManaRecoupRate");
    assert!(ids.contains(&"EsRecoupRate"), "missing EsRecoupRate");
}

/// Verify all Wave 2 ailment extension fields land in the catalog.
#[test]
fn catalog_defines_wave2_ailment_extension_stats() {
    let catalog = display_catalog();
    let ids: Vec<&str> = catalog.iter().map(|def| def.id.as_str()).collect();

    assert!(ids.contains(&"ChillEffect"), "missing ChillEffect");
    assert!(ids.contains(&"FreezeDuration"), "missing FreezeDuration");
    assert!(
        ids.contains(&"ElectrocuteDuration"),
        "missing ElectrocuteDuration"
    );
    assert!(
        ids.contains(&"FreezeBuildupPct"),
        "missing FreezeBuildupPct"
    );
    assert!(
        ids.contains(&"ElectrocuteBuildupPct"),
        "missing ElectrocuteBuildupPct"
    );
    assert!(ids.contains(&"BleedStackedDPS"), "missing BleedStackedDPS");
    assert!(
        ids.contains(&"BleedActiveStacks"),
        "missing BleedActiveStacks"
    );
    assert!(
        ids.contains(&"PoisonStackedDPS"),
        "missing PoisonStackedDPS"
    );
    assert!(
        ids.contains(&"PoisonActiveStacks"),
        "missing PoisonActiveStacks"
    );
}

/// Verify all Wave 2 skill mechanics / trigger / cost fields land in the catalog.
#[test]
fn catalog_defines_wave2_skill_mechanics_stats() {
    let catalog = display_catalog();
    let ids: Vec<&str> = catalog.iter().map(|def| def.id.as_str()).collect();

    assert!(ids.contains(&"AoeRadius"), "missing AoeRadius");
    assert!(ids.contains(&"AoeAreaMod"), "missing AoeAreaMod");
    assert!(ids.contains(&"ProjectileCount"), "missing ProjectileCount");
    assert!(ids.contains(&"Cooldown"), "missing Cooldown");
    assert!(
        ids.contains(&"CooldownStoredUses"),
        "missing CooldownStoredUses"
    );
    assert!(ids.contains(&"ManaCost"), "missing ManaCost");
    assert!(ids.contains(&"LifeCost"), "missing LifeCost");
    assert!(ids.contains(&"SpiritReserved"), "missing SpiritReserved");
    assert!(ids.contains(&"TriggerRateCap"), "missing TriggerRateCap");
    assert!(
        ids.contains(&"SkillTriggerRate"),
        "missing SkillTriggerRate"
    );
}

/// Verify Wave 2 OutputTable field extraction round-trips correctly.
#[test]
fn extract_wave2_defence_values_from_output_table() {
    let output = OutputTable {
        // ES recharge
        es_recharge_rate: 0.125,
        es_recharge_delay: 4.0,
        es_recharge_per_second: 250.0,
        // Avoidance
        avoid_all_damage_from_hits: 10.0,
        avoid_stun: 20.0,
        avoid_ignite: 30.0,
        avoid_shock: 40.0,
        // Taken
        taken_multi_fire: 1.2,
        crit_extra_damage_reduction: 15.0,
        enemy_crit_effect: 1.5,
        ..OutputTable::default()
    };

    let values = extract_display_values(&output);
    let lookup = |id: &str| {
        values
            .iter()
            .find(|v| v.id == DisplayStatId::from(id))
            .map(|v| v.value)
    };

    assert_eq!(lookup("EsRechargeRate"), Some(0.125));
    let rate = display_catalog()
        .into_iter()
        .find(|def| def.id.as_str() == "EsRechargeRate")
        .unwrap();
    assert_eq!(rate.value_type, StatValueType::Number);
    assert_eq!(lookup("EsRechargeDelay"), Some(4.0));
    assert_eq!(lookup("EsRechargePerSecond"), Some(250.0));
    assert_eq!(lookup("AvoidAllDamageFromHits"), Some(10.0));
    assert_eq!(lookup("AvoidStun"), Some(20.0));
    assert_eq!(lookup("AvoidIgnite"), Some(30.0));
    assert_eq!(lookup("AvoidShock"), Some(40.0));
    assert_eq!(lookup("TakenMultiFire"), Some(1.2));
    assert_eq!(lookup("CritExtraDamageReduction"), Some(15.0));
    assert_eq!(lookup("EnemyCritEffect"), Some(1.5));
}

/// Verify Wave 2 charge / leech / recoup round-trip.
#[test]
fn extract_wave2_charges_leech_recoup_from_output_table() {
    let output = OutputTable {
        charge_power_current: 3.0,
        charge_power_maximum: 3,
        charge_frenzy_current: 2.0,
        charge_frenzy_maximum: 4,
        charge_endurance_current: 1.0,
        charge_endurance_maximum: 3,
        life_leech_rate: 500.0,
        mana_leech_rate: 100.0,
        es_leech_rate: 200.0,
        life_recoup_rate: 50.0,
        mana_recoup_rate: 40.0,
        es_recoup_rate: 30.0,
        ..OutputTable::default()
    };

    let values = extract_display_values(&output);
    let lookup = |id: &str| {
        values
            .iter()
            .find(|v| v.id == DisplayStatId::from(id))
            .map(|v| v.value)
    };

    assert_eq!(lookup("ChargePowerCurrent"), Some(3.0));
    assert_eq!(lookup("ChargePowerMaximum"), Some(3.0));
    assert_eq!(lookup("ChargeFrenzyCurrent"), Some(2.0));
    assert_eq!(lookup("ChargeFrenzyMaximum"), Some(4.0));
    assert_eq!(lookup("ChargeEnduranceCurrent"), Some(1.0));
    assert_eq!(lookup("ChargeEnduranceMaximum"), Some(3.0));
    assert_eq!(lookup("LifeLeechRate"), Some(500.0));
    assert_eq!(lookup("ManaLeechRate"), Some(100.0));
    assert_eq!(lookup("EsLeechRate"), Some(200.0));
    assert_eq!(lookup("LifeRecoupRate"), Some(50.0));
    assert_eq!(lookup("ManaRecoupRate"), Some(40.0));
    assert_eq!(lookup("EsRecoupRate"), Some(30.0));
}

/// Verify Wave 2 ailment extension round-trip.
#[test]
fn extract_wave2_ailment_values_from_output_table() {
    let output = OutputTable {
        chill_effect: 30.0,
        freeze_buildup_pct: 15.0,
        electrocute_buildup_pct: 20.0,
        electrocute_duration: 6.25,
        bleed_stacked_dps: 800.0,
        bleed_active_stacks: 5.0,
        poison_stacked_dps: 1200.0,
        poison_active_stacks: 8.0,
        ..OutputTable::default()
    };

    let values = extract_display_values(&output);
    let lookup = |id: &str| {
        values
            .iter()
            .find(|v| v.id == DisplayStatId::from(id))
            .map(|v| v.value)
    };

    assert_eq!(lookup("ChillEffect"), Some(30.0));
    assert_eq!(lookup("FreezeBuildupPct"), Some(15.0));
    assert_eq!(lookup("ElectrocuteBuildupPct"), Some(20.0));
    assert_eq!(lookup("ElectrocuteDuration"), Some(6.25));
    // The engine includes the factor of 100; these are percentages per damage point.
    for id in ["FreezeBuildupPct", "ElectrocuteBuildupPct"] {
        let def = display_catalog()
            .into_iter()
            .find(|def| def.id.as_str() == id)
            .unwrap();
        assert_eq!(def.value_type, StatValueType::Percent, "{id}");
    }
    assert_eq!(lookup("BleedStackedDPS"), Some(800.0));
    assert_eq!(lookup("BleedActiveStacks"), Some(5.0));
    assert_eq!(lookup("PoisonStackedDPS"), Some(1200.0));
    assert_eq!(lookup("PoisonActiveStacks"), Some(8.0));
}

/// Verify Wave 2 skill mechanics / trigger / cost round-trip.
#[test]
fn extract_wave2_skill_mechanics_values_from_output_table() {
    let output = OutputTable {
        aoe_radius: 15.0,
        aoe_area_mod: 1.4,
        projectile_count: 3.0,
        cooldown: 0.5,
        cooldown_stored_uses: 2,
        mana_cost: 45.0,
        life_cost: 10.0,
        spirit_reserved: 30.0,
        trigger_rate_cap: 4.0,
        skill_trigger_rate: 3.5,
        ..OutputTable::default()
    };

    let values = extract_display_values(&output);
    let lookup = |id: &str| {
        values
            .iter()
            .find(|v| v.id == DisplayStatId::from(id))
            .map(|v| v.value)
    };

    assert_eq!(lookup("AoeRadius"), Some(15.0));
    assert_eq!(lookup("AoeAreaMod"), Some(1.4));
    assert_eq!(lookup("ProjectileCount"), Some(3.0));
    assert_eq!(lookup("Cooldown"), Some(0.5));
    assert_eq!(lookup("CooldownStoredUses"), Some(2.0));
    assert_eq!(lookup("ManaCost"), Some(45.0));
    assert_eq!(lookup("LifeCost"), Some(10.0));
    assert_eq!(lookup("SpiritReserved"), Some(30.0));
    assert_eq!(lookup("TriggerRateCap"), Some(4.0));
    assert_eq!(lookup("SkillTriggerRate"), Some(3.5));
}

#[test]
fn full_dps_is_absent_until_requested_and_exposes_both_totals() {
    let mut output = OutputTable::default();
    assert!(
        !extract_display_values(&output)
            .iter()
            .any(|row| row.id.as_str() == "FullDPS")
    );
    output.full_dps = Some(pobr_calc::calc::output::FullDpsOutput {
        dps: 1234.0,
        dot_dps: 234.0,
        skills: Vec::new(),
    });
    assert_eq!(display_value(&output, "FullDPS"), 1234.0);
    assert_eq!(display_value(&output, "FullDotDPS"), 234.0);
    assert!(
        extract_display_values(&output)
            .iter()
            .any(|row| row.id.as_str() == "FullDPS")
    );
}

#[test]
fn ehp_catalog_fields_have_neutral_defaults_and_preserve_units() {
    let catalog = display_catalog();
    let mut ids = Vec::new();
    for kind in ["Physical", "Fire", "Cold", "Lightning", "Chaos"] {
        for suffix in [
            "EnemyDamage",
            "TakenDamage",
            "TakenHit",
            "TakenHitMult",
            "EnergyShieldBypass",
        ] {
            ids.push((
                format!("{kind}{suffix}"),
                if suffix == "EnergyShieldBypass" {
                    StatValueType::Percent
                } else {
                    StatValueType::Number
                },
            ));
        }
    }
    for id in [
        "FireDamageReduction",
        "ColdDamageReduction",
        "LightningDamageReduction",
        "ConfiguredDamageChance",
        "ConfiguredNotHitChance",
        "DamageTakenOnBlock",
    ] {
        ids.push((id.into(), StatValueType::Percent));
    }
    for id in ["totalEnemyDamage", "totalTakenDamage", "totalTakenHit"] {
        ids.push((id.into(), StatValueType::Number));
    }
    // TotalPool, DotEHP, TakenDotMult and EHPSurvivalTime are checked in
    // `further_ehp_catalog_fields_have_units_and_neutral_defaults`.
    for (id, unit) in ids {
        let def = catalog.iter().find(|d| d.id.as_str() == id).unwrap();
        assert_eq!(def.value_type, unit);
        assert_eq!(def.category, DisplayStatCategory::Mitigation);
        assert_eq!(display_value(&OutputTable::default(), &id), 0.0);
    }
}

#[test]
fn further_ehp_catalog_fields_have_units_and_neutral_defaults() {
    let catalog = display_catalog();
    let mut ids = vec![
        (
            "DamageReductionMax".to_string(),
            StatValueType::Percent,
            DisplayStatCategory::Mitigation,
        ),
        (
            "LifeHitPool".to_string(),
            StatValueType::Number,
            DisplayStatCategory::Resource,
        ),
        (
            "EHPSurvivalTime".to_string(),
            StatValueType::TimeSeconds,
            DisplayStatCategory::Mitigation,
        ),
    ];
    for kind in ["Physical", "Fire", "Cold", "Lightning", "Chaos"] {
        for (suffix, unit, category) in [
            (
                "EnemyDamageMult",
                StatValueType::Number,
                DisplayStatCategory::Mitigation,
            ),
            (
                "EnemyPen",
                StatValueType::Percent,
                DisplayStatCategory::Mitigation,
            ),
            (
                "ResistTakenHitMulti",
                StatValueType::Number,
                DisplayStatCategory::Mitigation,
            ),
            (
                "AttackTakenHitMult",
                StatValueType::Number,
                DisplayStatCategory::Mitigation,
            ),
            (
                "SpellTakenHitMult",
                StatValueType::Number,
                DisplayStatCategory::Mitigation,
            ),
            (
                "AfterReductionTakenHitMulti",
                StatValueType::Number,
                DisplayStatCategory::Mitigation,
            ),
            (
                "BaseTakenHitMult",
                StatValueType::Number,
                DisplayStatCategory::Mitigation,
            ),
            (
                "DamageReductionMax",
                StatValueType::Percent,
                DisplayStatCategory::Mitigation,
            ),
            (
                "ManaEffectiveLife",
                StatValueType::Number,
                DisplayStatCategory::Resource,
            ),
            (
                "MoMHitPool",
                StatValueType::Number,
                DisplayStatCategory::Resource,
            ),
            (
                "TotalHitPool",
                StatValueType::Number,
                DisplayStatCategory::Resource,
            ),
        ] {
            ids.push((format!("{kind}{suffix}"), unit, category));
        }
        if kind != "Physical" {
            ids.push((
                format!("{kind}ResistTotal"),
                StatValueType::Percent,
                DisplayStatCategory::Resistance,
            ));
        }
        // No reflect model.
        assert!(
            !catalog
                .iter()
                .any(|d| d.id.as_str() == format!("{kind}TakenReflect"))
        );
        for (suffix, unit, category) in [
            (
                "TakenDotMult",
                StatValueType::Number,
                DisplayStatCategory::Mitigation,
            ),
            (
                "TotalPool",
                StatValueType::Number,
                DisplayStatCategory::Resource,
            ),
            (
                "DotEHP",
                StatValueType::Number,
                DisplayStatCategory::Mitigation,
            ),
        ] {
            ids.push((format!("{kind}{suffix}"), unit, category));
        }
        if kind != "Physical" {
            ids.push((
                format!("{kind}ResistOverTime"),
                StatValueType::Percent,
                DisplayStatCategory::Resistance,
            ));
        }
    }
    for (id, unit, category) in ids {
        let def = catalog.iter().find(|d| d.id.as_str() == id).unwrap();
        assert_eq!(def.value_type, unit, "{id}");
        assert_eq!(def.category, category, "{id}");
        assert_eq!(display_value(&OutputTable::default(), &id), 0.0, "{id}");
    }
}

#[test]
fn remaining_calcs_fields_have_units_and_neutral_defaults() {
    let catalog = display_catalog();
    // (id, unit, category, default shown for an empty OutputTable)
    for (id, unit, category, default) in [
        (
            "AccuracyHitChance",
            StatValueType::Percent,
            DisplayStatCategory::Offence,
            0.0,
        ),
        (
            "CullMultiplier",
            StatValueType::Number,
            DisplayStatCategory::Offence,
            1.0,
        ),
        (
            "ReservationDpsMultiplier",
            StatValueType::Number,
            DisplayStatCategory::Offence,
            1.0,
        ),
        (
            "AverageBurstHits",
            StatValueType::Number,
            DisplayStatCategory::Offence,
            0.0,
        ),
        (
            "PreEffectiveCritMultiplier",
            StatValueType::Number,
            DisplayStatCategory::Offence,
            0.0,
        ),
        (
            "EnemyAilmentThreshold",
            StatValueType::Number,
            DisplayStatCategory::Offence,
            0.0,
        ),
        (
            "EnemyCritChance",
            StatValueType::Percent,
            DisplayStatCategory::Mitigation,
            0.0,
        ),
        (
            "SecondMinimalMaximumHitTaken",
            StatValueType::Number,
            DisplayStatCategory::Mitigation,
            0.0,
        ),
        (
            "DeflectEffect",
            StatValueType::Percent,
            DisplayStatCategory::Avoidance,
            0.0,
        ),
        (
            "MaxLifeLeechRatePercent",
            StatValueType::Percent,
            DisplayStatCategory::Recovery,
            0.0,
        ),
        (
            "SelfChillEffect",
            StatValueType::Percent,
            DisplayStatCategory::Defence,
            100.0,
        ),
        (
            "EffectiveLootRarityMod",
            StatValueType::Number,
            DisplayStatCategory::Misc,
            1.0,
        ),
        (
            "GemLevel",
            StatValueType::Number,
            DisplayStatCategory::Misc,
            0.0,
        ),
    ] {
        let def = catalog
            .iter()
            .find(|d| d.id.as_str() == id)
            .unwrap_or_else(|| panic!("{id} is in the catalog"));
        assert_eq!(def.value_type, unit, "{id}");
        assert_eq!(def.category, category, "{id}");
        assert_eq!(display_value(&OutputTable::default(), id), default, "{id}");
    }
    for id in [
        "MaxLifeLeechRate",
        "MaxManaLeechRate",
        "MaxEnergyShieldLeechRate",
    ] {
        let def = catalog.iter().find(|d| d.id.as_str() == id).unwrap();
        assert_eq!(def.value_type, StatValueType::Number, "{id}");
        assert_eq!(def.category, DisplayStatCategory::Recovery, "{id}");
        assert_eq!(display_value(&OutputTable::default(), id), 0.0, "{id}");
    }
}

/// Fields with no active PoE2 mechanic must not appear in the display catalog
/// as constant/guessed placeholders (replaces prose table in docs/calc-outputs.md).
#[test]
fn catalog_excludes_unmodeled_and_legacy_pob2_fields() {
    let catalog = display_catalog();
    let ids: std::collections::BTreeSet<&str> = catalog.iter().map(|d| d.id.as_str()).collect();
    for forbidden in [
        "ActiveTrapLimit",
        "ActiveMineLimit",
        "BloodCharges",
        "BloodChargesMax",
        "InspirationCharges",
        "InspirationChargesMax",
        "PhysicalTakenReflect",
        "FireTakenReflect",
        "ColdTakenReflect",
        "LightningTakenReflect",
        "ChaosTakenReflect",
        "AnyTakenReflect",
        "OffensiveWarcryEffect",
        "MaxOffensiveWarcryEffect",
        "AilmentWarcryEffect",
        "RallyingHitEffect",
        "LifeLeechInstanceRate",
        "MaxLifeLeechInstance",
    ] {
        assert!(
            !ids.contains(forbidden),
            "unmodeled/legacy field `{forbidden}` must not be exposed in display_catalog"
        );
    }
}

#[test]
fn electrocute_duration_gates_independently_of_shock_and_applies_enemy_expiration() {
    use pobr_calc::calc::MinimalInput;
    use pobr_calc::{CalcConfig, Modifier};

    let run_hit = |damage_type: DamageType,
                   flags: &[&str],
                   more_duration: f64,
                   buildup_inc: f64,
                   enemy_expire_faster: Option<f64>| {
        let mut session = super::support::session(MinimalInput {
            base_hit_min: 100.0,
            base_hit_max: 200.0,
            base_action_rate: 1.0,
            ..Default::default()
        })
        .with_config(crate::support::with_game_tables(
            CalcConfig::spell()
                .with_damage_type(damage_type)
                .with_mode_effective(true),
        ));
        if damage_type == DamageType::Lightning {
            session.add_modifiers([Modifier::number(
                "PhysicalDamageConvertToLightning",
                ModType::Base,
                100.0,
            )]);
        } else if damage_type == DamageType::Fire {
            session.add_modifiers([Modifier::number(
                "PhysicalDamageConvertToFire",
                ModType::Base,
                100.0,
            )]);
        }
        for flag in flags {
            session.add_modifiers([Modifier::flag(*flag)]);
        }
        if buildup_inc != 0.0 {
            session.add_modifiers([Modifier::number(
                "ElectrocuteBuildup",
                ModType::Inc,
                buildup_inc,
            )]);
        }
        if more_duration != 0.0 {
            session.add_modifiers([Modifier::number(
                "ElectrocuteDuration",
                ModType::More,
                more_duration,
            )]);
        }
        if let Some(expire) = enemy_expire_faster {
            session.add_enemy_modifiers([Modifier::number(
                "BuffExpireFaster",
                ModType::More,
                expire,
            )]);
        }
        session.perform_minimal().unwrap();
        session
    };

    // 1. Lightning hit without LightningCanElectrocute keeps buildup coef > 0, duration = 0.
    let no_perm = run_hit(DamageType::Lightning, &[], 0.0, 0.0, None);
    assert!(no_perm.output().electrocute_buildup_pct > 0.0);
    assert_eq!(display_value(no_perm.output(), "ElectrocuteDuration"), 0.0);
    assert_eq!(
        no_perm
            .derived_detail("ElectrocuteDuration")
            .unwrap()
            .formula,
        "0 * CanElectrocute"
    );

    // 2. Cross-type Shock on Fire does NOT enable Electrocute duration.
    let shock_only = run_hit(DamageType::Fire, &["FireCanShock"], 0.0, 0.0, None);
    assert!(display_value(shock_only.output(), "ShockDuration") > 0.0);
    assert_eq!(
        display_value(shock_only.output(), "ElectrocuteDuration"),
        0.0
    );

    // 3. Cross-type Electrocute on Fire enables BOTH buildup coefficient and Electrocute duration without opening Shock.
    let elec_only = run_hit(DamageType::Fire, &["FireCanElectrocute"], 0.0, 0.0, None);
    assert_eq!(display_value(elec_only.output(), "ShockDuration"), 0.0);
    assert!(
        elec_only.output().electrocute_buildup_pct > 0.0,
        "FireCanElectrocute must compute electrocute_buildup_pct"
    );
    assert_eq!(
        display_value(elec_only.output(), "ElectrocuteDuration"),
        5.0
    );

    // 3b. Permitted source with zero effective buildup (-100% ElectrocuteBuildup) gives 0 buildup & 0 duration.
    for (damage_type, perm) in [
        (DamageType::Lightning, "LightningCanElectrocute"),
        (DamageType::Fire, "FireCanElectrocute"),
    ] {
        let zero_buildup = run_hit(damage_type, &[perm], 0.0, -100.0, None);
        assert_eq!(zero_buildup.output().electrocute_buildup_pct, 0.0);
        assert_eq!(
            display_value(zero_buildup.output(), "ElectrocuteDuration"),
            0.0
        );
        assert_eq!(
            zero_buildup
                .derived_detail("ElectrocuteDuration")
                .unwrap()
                .formula,
            "0 * CanElectrocute"
        );
    }

    // 4. CannotElectrocute overrides permission and zeros duration.
    let prohibited = run_hit(
        DamageType::Lightning,
        &["LightningCanElectrocute", "CannotElectrocute"],
        0.0,
        0.0,
        None,
    );
    assert_eq!(
        display_value(prohibited.output(), "ElectrocuteDuration"),
        0.0
    );

    // 5. Effective enemy BuffExpireFaster MORE -20 extends 5s -> 6.25s and with +25% MORE -> 7.8125s.
    let slowed = run_hit(
        DamageType::Lightning,
        &["LightningCanElectrocute"],
        0.0,
        0.0,
        Some(-20.0),
    );
    assert!(
        (display_value(slowed.output(), "ElectrocuteDuration") - 6.25).abs() < 1e-9,
        "got {}",
        slowed.output().electrocute_duration
    );
    let slowed_support = run_hit(
        DamageType::Lightning,
        &["LightningCanElectrocute"],
        25.0,
        0.0,
        Some(-20.0),
    );
    let val = display_value(slowed_support.output(), "ElectrocuteDuration");
    assert!((val - 7.8125).abs() < 1e-9, "got {val}");
    let detail = slowed_support
        .derived_detail("ElectrocuteDuration")
        .unwrap();
    let input = |id: &str| detail.inputs.iter().find(|(name, _)| name == id).unwrap().1;
    let rebuilt = input("BaseAilmentDuration")
        * (1.0 + input("AilmentDurationIncreased") / 100.0)
        * input("AilmentDurationMore")
        * input("EnemyDebuffDuration");
    assert!((rebuilt - val).abs() < 1e-9);
    assert!((input("EnemyDebuffDuration") - 1.25).abs() < 1e-9);
}
