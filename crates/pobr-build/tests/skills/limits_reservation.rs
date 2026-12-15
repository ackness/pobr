//! Cancellable reservation, duration modifier, Full Life threshold and Strike targets
//! on complete builds.

use pobr_build::calc_orchestrator::calculate_with_data_session_tracked;
use pobr_build::display_value;
use pobr_build::{
    DataOrchestratorOptions, calculate_with_data, calculate_with_data_session, parse_build,
};
use pobr_calc::calc::{MinimalInput, OutputTable};
use pobr_data::prelude::{DamageType, ModName, ModType};
use pobr_rules::rules::config_interpreter::ConfigInputValue;
use pobr_rules::session::CompletedCalculationSession;

use crate::test_data as data;

fn calculate(skills: &str, modifiers: &[&str]) -> OutputTable {
    let xml = format!(
        r#"<PathOfBuilding2><Build level="80" className="Witch" mainSocketGroup="1"/><Skills>{skills}</Skills></PathOfBuilding2>"#
    );
    let build = parse_build(&xml).unwrap();
    calculate_with_data(
        &build,
        data(),
        &DataOrchestratorOptions {
            extra_modifier_texts: modifiers.iter().map(|text| text.to_string()).collect(),
            mode_effective: true,
            ..Default::default()
        },
    )
    .unwrap()
}

const FIREBALL: &str =
    r#"<Skill mainActiveSkill="1"><Gem skillId="FireballPlayer" level="20"/></Skill>"#;

#[test]
fn a_permanent_life_reservation_is_reserved_but_not_cancellable() {
    let plain = calculate(FIREBALL, &[]);
    assert_eq!(display_value(&plain, "LifeCancellableReservation"), 100.0);
    assert_eq!(display_value(&plain, "ManaCancellableReservation"), 100.0);
    // "Reserves 25% of Life" is a permanent quarter of maximum Life, and
    // Reservation Efficiency does not change it.
    let reserved = calculate(
        FIREBALL,
        &[
            "Reserves 25% of Life",
            "50% increased Reservation Efficiency of Skills",
        ],
    );
    assert_eq!(display_value(&reserved, "LifeCancellableReservation"), 75.0);
    assert_eq!(
        display_value(&reserved, "ManaCancellableReservation"),
        100.0
    );
    let maximum = reserved.life_reserved + reserved.life_unreserved;
    assert!(
        (reserved.life_reserved - 0.25 * maximum).abs() < 1.0,
        "{} of {maximum}",
        reserved.life_reserved
    );
    assert!(plain.life_reserved < reserved.life_reserved);
}

#[test]
fn beidat_reservations_follow_each_passive_line_in_the_loaded_tree() {
    // 1.0 changes the three passives' values from 25% to 33%, not the reservation formula.
    let mut data = data().clone();
    let ids = [24039, 36564, 46644];
    let mut build = parse_build(r#"<PathOfBuilding2><Build level="80" className="Witch" ascendClassName="Infernalist"/></PathOfBuilding2>"#).unwrap();
    for (modern, percent) in [(true, 33.0), (false, 25.0)] {
        std::sync::Arc::make_mut(&mut data.constants).poe_1_0_enemy_rules = modern;
        if !modern {
            for id in ids {
                let lines = &mut data.passive_nodes.get_mut(&id).unwrap().stats;
                *lines
                    .iter_mut()
                    .find(|line| line.as_str() == "[Reservation|Reserves] 33% of Life")
                    .unwrap() = "[Reservation|Reserves] 25% of Life".into();
            }
        }
        build.tree.allocated_nodes.clear();
        for (i, id) in ids.into_iter().enumerate() {
            build
                .tree
                .allocated_nodes
                .push(pobr_data::passive_tree::NodeId(id));
            let out = calculate_with_data(&build, &data, &Default::default()).unwrap();
            assert_eq!(
                display_value(&out, "LifeCancellableReservation"),
                100.0 - (i + 1) as f64 * percent
            );
            assert!(
                (out.life_unreserved - out.life * (1.0 - (i + 1) as f64 * percent / 100.0)).abs()
                    < 1.0
            );
        }
    }
}

#[test]
fn duration_mod_is_the_duration_calculations_modifier() {
    let plain = calculate(FIREBALL, &[]);
    assert_eq!(display_value(&plain, "DurationMod"), 1.0);
    let longer = calculate(FIREBALL, &["40% increased Skill Effect Duration"]);
    assert!((display_value(&longer, "DurationMod") - 1.4).abs() < 1e-9);
}

#[test]
fn ancestral_boost_reference_retains_supported_strike_targets() {
    // A spell is not a Strike.
    assert_eq!(
        display_value(&calculate(FIREBALL, &[]), "StrikeTargets"),
        0.0
    );
    // Hit and Run adds HasUsageCondition. Ancestral Call II excludes it.
    let mut build = parse_build(
        r#"<PathOfBuilding2>
<Build level="90" className="Monk" mainSocketGroup="1"/>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Wrapped Quarterstaff
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Skills><Skill><Gem skillId="FlickerStrikePlayer" level="20"/>
<Gem skillId="SupportAncestralCallPlayerTwo" level="1"/>
<Gem skillId="SupportHitAndRunPlayer" level="1"/>
</Skill></Skills></PathOfBuilding2>"#,
    )
    .unwrap();
    let out = calculate_with_data(
        &build,
        data(),
        &DataOrchestratorOptions {
            ancestral_boost_snapshots: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(display_value(&out, "StrikeTargets"), 1.0);

    // Disabling Hit and Run allows Ancestral Call II to support Flicker Strike.
    let main_group = build.main_socket_group.unwrap() - 1;
    for gem in &mut build.socket_groups[main_group].gem_skills {
        if gem.skill_id == "SupportHitAndRunPlayer" {
            gem.enabled = false;
        }
    }
    let out = calculate_with_data(&build, data(), &DataOrchestratorOptions::default()).unwrap();
    assert_eq!(display_value(&out, "StrikeTargets"), 1.0);
    let out = calculate_with_data(
        &build,
        data(),
        &DataOrchestratorOptions {
            ancestral_boost_snapshots: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(display_value(&out, "StrikeTargets"), 3.0);
}

fn ancestral_snapshot(
    skill: &str,
    support: &str,
    cry: bool,
    inputs: &str,
    reference: bool,
) -> CompletedCalculationSession {
    let cry = if cry {
        r#"<Skill><Gem skillId="AncestralCryPlayer" level="20" quality="0"/></Skill>"#
    } else {
        ""
    };
    let xml = format!(
        r#"<PathOfBuilding2>
        <Build level="80" className="Warrior" mainSocketGroup="1"/>
        <Skills><Skill mainActiveSkill="1"><Gem skillId="{skill}" level="20"/>{support}</Skill>{cry}</Skills>
        <Config>{inputs}</Config></PathOfBuilding2>"#
    );
    let options = DataOrchestratorOptions {
        base_input: MinimalInput {
            base_hit_min: 100.0,
            base_hit_max: 100.0,
            base_action_rate: 2.0,
            ..Default::default()
        },
        ..Default::default()
    };
    calculate_with_data_session(
        &parse_build(&xml).unwrap(),
        data(),
        &if reference {
            DataOrchestratorOptions {
                ancestral_boost_snapshots: false,
                ..options
            }
        } else {
            options
        },
    )
    .unwrap()
}

const BOOSTED: &str = r#"<Input name="conditionAncestrallyBoosted" boolean="true"/>"#;
const CRY_ACTIVE: &str = r#"<Input name="conditionAncestralCryActive" boolean="true"/>"#;

#[test]
fn ancestral_boost_guided_hand_selects_only_the_next_player_attack() {
    let mut build = parse_build(
        r#"<PathOfBuilding2>
        <Build level="80" className="Warrior" mainSocketGroup="1"/>
        <Skills>
          <Skill includeInFullDPS="true"><Gem skillId="EarthshatterPlayer" level="20"/></Skill>
          <Skill includeInFullDPS="true"><Gem skillId="ArmourBreakerPlayer" level="20"/></Skill>
        </Skills>
        <Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Wooden Club
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
        </PathOfBuilding2>"#,
    )
    .unwrap();
    let options = DataOrchestratorOptions::default();
    let hit_dps = |build: &pobr_build::Build| {
        let report =
            pobr_build::calc_orchestrator::full_dps::calculate(build, data(), &options).unwrap();
        ["EarthshatterPlayer", "ArmourBreakerPlayer"].map(|id| {
            let row = report.skills.iter().find(|row| row.skill_id == id).unwrap();
            assert!(row.hit_dps > 0.0, "{id}: {row:?}");
            row.hit_dps
        })
    };
    let condition = "NextAttackAfterHeavyStunningRareOrUnique";
    build.config.conditions.insert(condition.into(), true);
    let no_node = hit_dps(&build);
    build
        .tree
        .allocated_nodes
        .push(pobr_data::passive_tree::NodeId(4331));
    build.config.conditions.remove(condition);
    build
        .config
        .conditions
        .insert("AncestrallyBoosted".into(), true);
    let unconfirmed = hit_dps(&build);
    assert_eq!(unconfirmed, no_node);

    build.config.conditions.remove("AncestrallyBoosted");
    build.config.raw_inputs.values.insert(
        "conditionNextAttackAfterHeavyStunningRareOrUnique".into(),
        pobr_rules::rules::config_interpreter::ConfigInputValue::Bool(true),
    );
    let boosted = hit_dps(&build);
    assert!(boosted[0] > unconfirmed[0] * 1.3);
    assert_eq!(boosted[1], unconfirmed[1]);
    let session = calculate_with_data_session(&build, data(), &options).unwrap();
    assert_eq!(session.base_sum("GuidedHandBoostWindow"), 4.0);
    assert_eq!(
        session.mod_db().sum(
            ModType::Inc,
            session.config(),
            &[ModName::from("AreaOfEffect")]
        ),
        25.0
    );
    build
        .config
        .conditions
        .insert("AncestrallyBoosted".into(), false);
    assert_eq!(hit_dps(&build), unconfirmed);
}

#[test]
fn ancestral_boost_periodic_spear_implicit_selects_one_eligible_strike() {
    // SpearImplicitAncestralBoost1: local interval 6000 ms on Seaglass Spear.
    let xml = r#"<PathOfBuilding2>
        <Build level="80" className="Huntress" mainSocketGroup="1"/>
        <Skills><Skill><Gem skillId="RakePlayer" level="20"/></Skill>
        <Skill><Gem skillId="RakePlayer" level="20"/></Skill></Skills>
        <Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Seaglass Spear
Implicits: 1
Strikes are Ancestrally Boosted, no more than once every 6 seconds
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
        </PathOfBuilding2>"#;
    let options = DataOrchestratorOptions::default();
    let calculate =
        |build: &pobr_build::Build| calculate_with_data_session(build, data(), &options).unwrap();
    let mut build = parse_build(xml).unwrap();
    let off = calculate(&build);
    let strike_targets = |out: &OutputTable| display_value(out, "StrikeTargets");
    assert_eq!(strike_targets(off.output()), 1.0);
    build
        .config
        .conditions
        .insert("AncestrallyBoosted".into(), true);
    assert_eq!(strike_targets(calculate(&build).output()), 3.0);
    for (elapsed, targets) in [(5.999, 1.0), (6.0, 3.0)] {
        build
            .config
            .multipliers
            .insert("AncestralBoostElapsedSeconds".into(), elapsed);
        let session = calculate(&build);
        assert_eq!(strike_targets(session.output()), targets, "{elapsed}");
        assert_eq!(session.output().total_hit_avg, off.output().total_hit_avg);
        assert_eq!(session.output().action_rate, off.output().action_rate);
    }

    let report =
        pobr_build::calc_orchestrator::calculate_skill_metrics(&build, data(), &options).unwrap();
    assert_eq!(
        strike_targets(report.skills[0].output.as_ref().unwrap()),
        3.0
    );
    assert_eq!(
        strike_targets(report.skills[1].output.as_ref().unwrap()),
        1.0
    );
    for skill in ["SpearfieldPlayer", "DisengagePlayer"] {
        let mut ineligible = parse_build(&xml.replace("RakePlayer", skill)).unwrap();
        ineligible.config = build.config.clone();
        assert!(
            !calculate(&ineligible)
                .config()
                .condition("AncestrallyBoosted"),
            "{skill}"
        );
    }
}

#[test]
fn ancestral_boost_raw_config_edits_and_native_state_are_tracked() {
    let mut build = parse_build(
        r#"<PathOfBuilding2>
        <Build level="80" className="Warrior" mainSocketGroup="1"/>
        <Skills><Skill><Gem skillId="BoneshatterPlayer" level="20"/>
        <Gem skillId="SupportAncestralCallPlayer" level="1"/></Skill>
        <Skill><Gem skillId="AncestralCryPlayer" level="20" quality="20"/></Skill></Skills>
        <Config><Input name="conditionAncestrallyBoosted" boolean="true"/>
        <Input name="multiplierAncestralBoostElapsedSeconds" number="99"/></Config>
        </PathOfBuilding2>"#,
    )
    .unwrap();
    let options = DataOrchestratorOptions::default();
    // This is the same raw map JSON `config_inputs` writes. An edit must
    // replace the imported condition/timer rather than leave the old state.
    build.config.raw_inputs.values.insert(
        "conditionAncestrallyBoosted".into(),
        ConfigInputValue::Bool(false),
    );
    build.config.raw_inputs.values.insert(
        "conditionAncestralCryActive".into(),
        ConfigInputValue::Bool(true),
    );
    build.config.raw_inputs.values.insert(
        "multiplierAncestralBoostElapsedSeconds".into(),
        ConfigInputValue::Number(0.0),
    );
    let (off, _) = calculate_with_data_session_tracked(&build, data(), &options).unwrap();
    assert!(!off.config().condition("AncestrallyBoosted"));
    let reads = off.read_variables();
    for condition in ["AncestrallyBoosted", "AncestralCryActive"] {
        assert!(
            reads.conditions.contains(condition),
            "{condition} must be discoverable"
        );
    }
    assert!(reads.multipliers.contains("AncestralBoostElapsedSeconds"));
    build.config.raw_inputs.values.insert(
        "conditionAncestrallyBoosted".into(),
        ConfigInputValue::Bool(true),
    );
    let cry = calculate_with_data_session(&build, data(), &options).unwrap();
    assert!(cry.config().condition("AncestrallyBoosted"));
    assert_eq!(cry.base_sum("PhysicalDamageConvertToFire"), 100.0);
    assert_eq!(
        cry.mod_db()
            .more(cry.config(), &[ModName::from("FireDamage")]),
        1.0
    );
    // The fire bonus is the additional quality effect, enabled by Advanced
    // Thaumaturgy, not the ordinary duration quality on this Cry.
    build
        .tree
        .allocated_nodes
        .push(pobr_data::passive_tree::NodeId(14429));
    let extra_quality = calculate_with_data_session(&build, data(), &options).unwrap();
    assert_eq!(
        extra_quality
            .mod_db()
            .more(extra_quality.config(), &[ModName::from("FireDamage")]),
        1.1
    );
    build.tree.allocated_nodes.clear();
    build.config.raw_inputs.values.insert(
        "conditionAncestralCryActive".into(),
        ConfigInputValue::Bool(false),
    );
    let cooling = calculate_with_data_session(&build, data(), &options).unwrap();
    assert!(!cooling.config().condition("AncestrallyBoosted"));
    build.config.raw_inputs.values.insert(
        "multiplierAncestralBoostElapsedSeconds".into(),
        ConfigInputValue::Number(5.0),
    );
    assert!(
        calculate_with_data_session(&build, data(), &options)
            .unwrap()
            .config()
            .condition("AncestrallyBoosted")
    );

    // Native callers can supply the same state without an imported XML map.
    build.config.raw_inputs.values.clear();
    build
        .config
        .conditions
        .insert("AncestrallyBoosted".into(), true);
    build
        .config
        .multipliers
        .insert("AncestralBoostElapsedSeconds".into(), 4.0);
    assert!(
        !calculate_with_data_session(&build, data(), &options)
            .unwrap()
            .config()
            .condition("AncestrallyBoosted")
    );
    build
        .config
        .multipliers
        .remove("AncestralBoostElapsedSeconds");
    build.config.conditions.remove("AncestrallyBoosted");
    build
        .config
        .raw_inputs
        .values
        .insert("warcryMode".into(), ConfigInputValue::Text("MAX".into()));
    assert!(
        calculate_with_data_session(&build, data(), &options)
            .unwrap()
            .config()
            .condition("AncestrallyBoosted")
    );
}

#[test]
fn ancestral_boost_native_intervals_select_one_use_without_assuming_frequency() {
    for (skill, support, interval, cooldown_name) in [
        (
            "BoneshatterPlayer",
            "SupportAncestralCallPlayer",
            5.0,
            "AncestralCallCooldown",
        ),
        (
            "BoneshatterPlayer",
            "SupportAncestralCallPlayerTwo",
            3.0,
            "AncestralCallCooldown",
        ),
        (
            "EarthquakePlayer",
            "FistOfWarSupportPlayer",
            6.0,
            "FistOfWarCooldown",
        ),
        (
            "EarthquakePlayer",
            "FistOfWarSupportPlayerTwo",
            4.0,
            "FistOfWarCooldown",
        ),
        (
            "EarthquakePlayer",
            "FistOfWarSupportPlayerThree",
            10.0,
            "FistOfWarCooldown",
        ),
    ] {
        let gem = format!(r#"<Gem skillId="{support}" level="1"/>"#);
        let off = ancestral_snapshot(skill, &gem, false, "", false);
        assert_eq!(
            off.base_sum(cooldown_name),
            interval,
            "{support}: native milliseconds"
        );
        assert!(
            !off.config().condition("AncestrallyBoosted"),
            "{support}: no automatic uptime"
        );
        for (elapsed, expected) in [(interval - 0.001, false), (interval, true), (-1.0, false)] {
            let inputs = format!(
                r#"{BOOSTED}<Input name="multiplierAncestralBoostElapsedSeconds" number="{elapsed}"/>"#
            );
            let state = ancestral_snapshot(skill, &gem, false, &inputs, false);
            assert_eq!(
                state.config().condition("AncestrallyBoosted"),
                expected,
                "{support}: {elapsed}"
            );
            assert_eq!(
                state.output().action_rate,
                off.output().action_rate,
                "readiness does not change attack frequency"
            );
        }
        let on = ancestral_snapshot(skill, &gem, false, BOOSTED, false);
        assert!(
            on.config().condition("AncestrallyBoosted"),
            "{support}: explicit snapshot"
        );
        let disabled = gem.replace("level=", "enabled=\"false\" level=");
        assert!(
            !ancestral_snapshot(skill, &disabled, false, BOOSTED, false)
                .config()
                .condition("AncestrallyBoosted")
        );
    }
    // 1.0.0.1 Ancestral Call III removed its cooldown interval (permanent boost with -50% damage).
    let call_three = ancestral_snapshot(
        "BoneshatterPlayer",
        r#"<Gem skillId="SupportAncestralCallPlayerThree" level="1"/>"#,
        false,
        "",
        false,
    );
    assert_eq!(call_three.base_sum("AncestralCallCooldown"), 0.0);
}

#[test]
fn ancestral_boost_strike_targets_do_not_multiply_damage_and_slam_effect_is_doubled_once() {
    let call = r#"<Gem skillId="SupportAncestralCallPlayer" level="1"/>"#;
    let plain = ancestral_snapshot("BoneshatterPlayer", "", false, "", false);
    let strike = ancestral_snapshot("BoneshatterPlayer", call, false, BOOSTED, false);
    assert_eq!(display_value(strike.output(), "StrikeTargets"), 3.0);
    assert_eq!(strike.output().total_hit_avg, plain.output().total_hit_avg);
    assert_eq!(strike.output().combined_dps, plain.output().combined_dps);
    let call_three = call.replace(
        "SupportAncestralCallPlayer",
        "SupportAncestralCallPlayerThree",
    );
    let third = ancestral_snapshot("BoneshatterPlayer", &call_three, false, BOOSTED, false);
    assert_eq!(display_value(third.output(), "StrikeTargets"), 3.0);
    assert!((third.output().total_hit_avg / plain.output().total_hit_avg - 0.5).abs() < 0.001);

    let plain = ancestral_snapshot("EarthquakePlayer", "", false, "", false);
    assert!(plain.output().total_hit_avg > 0.0);
    for (support, effect) in [
        ("FistOfWarSupportPlayer", 1.0),
        ("FistOfWarSupportPlayerThree", 2.0),
    ] {
        let gem = format!(r#"<Gem skillId="{support}" level="1"/>"#);
        let slam = ancestral_snapshot("EarthquakePlayer", &gem, false, BOOSTED, false);
        assert_eq!(slam.config().multiplier("AncestralBoostEffect"), effect);
        assert_eq!(display_value(slam.output(), "StrikeTargets"), 0.0);
        assert!(
            (slam.output().total_hit_avg / plain.output().total_hit_avg - (1.0 + 0.3 * effect))
                .abs()
                < 0.001
        );
        assert_eq!(
            slam.mod_db().sum(
                ModType::Inc,
                slam.config(),
                &[ModName::from("AreaOfEffect")]
            ),
            25.0 * effect
        );
        let reference = ancestral_snapshot("EarthquakePlayer", &gem, false, BOOSTED, true);
        assert_eq!(
            reference.output().total_hit_avg,
            plain.output().total_hit_avg
        );
    }
}

#[test]
fn ancestral_boost_cry_requires_an_active_source_and_never_boosts_triggered_or_proxy_attacks() {
    for skill in ["BoneshatterPlayer", "EarthquakePlayer"] {
        let plain = ancestral_snapshot(skill, "", false, "", false);
        for (cry, inputs) in [(false, BOOSTED), (false, CRY_ACTIVE), (true, "")] {
            let inactive = ancestral_snapshot(skill, "", cry, inputs, false);
            assert!(!inactive.config().condition("AncestrallyBoosted"));
            assert_eq!(
                inactive.output().total_hit_avg,
                plain.output().total_hit_avg
            );
        }
        let active = ancestral_snapshot(skill, "", true, CRY_ACTIVE, false);
        assert!(active.config().condition("AncestrallyBoosted"));
        assert_eq!(active.base_sum("PhysicalDamageConvertToFire"), 100.0);
        assert_eq!(active.config().multiplier("AncestralBoostEffect"), 1.0);
        assert!(
            active
                .output()
                .damage_components
                .iter()
                .all(|c| c.damage_type != DamageType::Physical || c.avg() == 0.0)
        );
        let reference = ancestral_snapshot(skill, "", true, CRY_ACTIVE, true);
        assert!(!reference.config().condition("AncestrallyBoosted"));
        assert_eq!(
            reference.output().total_hit_avg,
            plain.output().total_hit_avg
        );
    }
    let both = ancestral_snapshot(
        "BoneshatterPlayer",
        r#"<Gem skillId="SupportAncestralCallPlayerTwo" level="1"/>"#,
        true,
        &format!("{BOOSTED}{CRY_ACTIVE}"),
        false,
    );
    assert_eq!(
        display_value(both.output(), "StrikeTargets"),
        3.0,
        "Cry and Call grant one shared boost"
    );
    let off = ancestral_snapshot(
        "BoneshatterPlayer",
        "",
        true,
        &format!(r#"{CRY_ACTIVE}<Input name="conditionAncestrallyBoosted" boolean="false"/>"#),
        false,
    );
    assert!(!off.config().condition("AncestrallyBoosted"));
    assert_eq!(off.base_sum("PhysicalDamageConvertToFire"), 0.0);
    for skill in [
        "FireballPlayer",
        "AncestralCryShockwavePlayer",
        "ShockwaveTotemQuakePlayer",
    ] {
        let session = ancestral_snapshot(
            skill,
            r#"<Gem skillId="FistOfWarSupportPlayerThree" level="1"/>"#,
            true,
            &format!("{BOOSTED}{CRY_ACTIVE}"),
            false,
        );
        assert!(!session.config().condition("AncestrallyBoosted"), "{skill}");
        assert_eq!(session.config().multiplier("AncestralBoostEffect"), 0.0);
        assert_eq!(session.base_sum("PhysicalDamageConvertToFire"), 0.0);
    }
}

/// Passives 17112 ("Ancestrally Boosted Attacks deal 16% increased Damage") and 18207 ("8% increased Damage" and
/// "4% increased Area of Effect of Ancestrally Boosted Attacks") read the Ancestral Boost snapshot: they add to a
/// boosted attack only. The lines used to parse to names nothing read.
#[test]
fn ancestrally_boosted_passives_apply_only_to_a_boosted_attack() {
    let inc = |inputs: &str, name: &str| {
        let mut build = parse_build(&format!(
            r#"<PathOfBuilding2>
        <Build level="80" className="Warrior" mainSocketGroup="1"/>
        <Skills><Skill><Gem skillId="BoneshatterPlayer" level="20"/>
        <Gem skillId="SupportAncestralCallPlayer" level="1"/></Skill></Skills>
        <Config>{inputs}</Config></PathOfBuilding2>"#
        ))
        .unwrap();
        for node in [17112, 18207] {
            build
                .tree
                .allocated_nodes
                .push(pobr_data::passive_tree::NodeId(node));
        }
        let session =
            calculate_with_data_session(&build, data(), &DataOrchestratorOptions::default())
                .unwrap();
        session
            .mod_db()
            .sum(ModType::Inc, session.config(), &[ModName::from(name)])
    };
    assert_eq!(inc(BOOSTED, "Damage") - inc("", "Damage"), 24.0);
    assert_eq!(inc(BOOSTED, "AreaOfEffect") - inc("", "AreaOfEffect"), 4.0);
}

/// Freeze Threshold exposes flat additions and a multiplier alongside the modeled total.
/// The total uses the Ailment Threshold as its base; this is not an in-game measurement.
#[test]
fn freeze_threshold_views_read_the_additions_and_the_increases() {
    let plain = calculate(FIREBALL, &[]);
    assert_eq!(display_value(&plain, "FreezeThresholdAdded"), 0.0);
    assert_eq!(display_value(&plain, "FreezeThresholdMod"), 1.0);
    let built = calculate(
        FIREBALL,
        &[
            "+400 to maximum Energy Shield",
            "Gain 50% of maximum Energy Shield as additional Freeze Threshold",
            "60% increased Freeze Threshold",
        ],
    );
    let es = display_value(&built, "EnergyShield");
    assert!(es >= 400.0, "{es}");
    let added = display_value(&built, "FreezeThresholdAdded");
    assert!((added - es * 0.5).abs() <= 1.0, "{added} vs half of {es}");
    assert!((display_value(&built, "FreezeThresholdMod") - 1.6).abs() < 1e-9);
    // The total starts from the Ailment Threshold, which the game's chance to Freeze is measured against.
    let ailment = display_value(&built, "AilmentThreshold");
    let total = display_value(&built, "FreezeThreshold");
    assert!((total - (ailment + added) * 1.6).abs() < 1e-6, "{total}");
    assert_eq!(
        display_value(&plain, "FreezeThreshold"),
        display_value(&plain, "AilmentThreshold")
    );
}

/// "N% increased Magnitude of Daze" scales the 50% more Stun Buildup a Dazed enemy takes: the factor on the buildup
/// is 1 + 0.5 * (1 + increased), and nothing changes while the enemy is not declared Dazed.
#[test]
fn daze_magnitude_scales_the_stun_buildup_of_a_dazed_enemy() {
    let buildup = |dazed: bool, line: Option<&str>| {
        let config = if dazed {
            r#"<Input name="conditionEnemyDazed" boolean="true"/>"#
        } else {
            ""
        };
        let build = parse_build(&format!(
            r#"<PathOfBuilding2><Build level="80" className="Witch" mainSocketGroup="1"/><Skills>{FIREBALL}</Skills><Config>{config}</Config></PathOfBuilding2>"#
        ))
        .unwrap();
        let output = calculate_with_data(
            &build,
            data(),
            &DataOrchestratorOptions {
                extra_modifier_texts: line.iter().map(|text| text.to_string()).collect(),
                mode_effective: true,
                ..Default::default()
            },
        )
        .unwrap();
        display_value(&output, "HeavyStunBuildupAvg")
    };
    let plain = buildup(false, None);
    assert!(plain > 0.0);
    // Dazed: 50% more.
    assert!((buildup(true, None) / plain - 1.5).abs() < 1e-6);
    // +100% magnitude: 1 + 0.5 * 2 = 2.
    let scaled = buildup(true, Some("100% increased Magnitude of Daze"));
    assert!((scaled / plain - 2.0).abs() < 1e-6, "{}", scaled / plain);
    // Not Dazed: the magnitude changes nothing.
    assert_eq!(
        buildup(false, Some("100% increased Magnitude of Daze")),
        plain
    );
}

/// Incision stacks give the enemy 10% chance to be inflicted with Bleeding per stack (the stack input is clamped to
/// 10), "N% increased effect of Incision" scales it, and nothing counts unless the character inflicts Incision.
#[test]
fn incision_stacks_give_the_enemy_a_chance_to_bleed() {
    const SUPPORTED: &str = r#"<Skill mainActiveSkill="1"><Gem skillId="BoneshatterPlayer" level="20"/><Gem skillId="SupportIncisionPlayer" level="20"/></Skill>"#;
    const BARE: &str =
        r#"<Skill mainActiveSkill="1"><Gem skillId="BoneshatterPlayer" level="20"/></Skill>"#;
    let chance = |skills: &str, stacks: Option<u32>, line: Option<&str>| {
        let config = stacks.map_or_else(String::new, |stacks| {
            format!(r#"<Input name="multiplierIncisionStackCount" number="{stacks}"/>"#)
        });
        let build = parse_build(&format!(
            r#"<PathOfBuilding2><Build level="80" className="Warrior" mainSocketGroup="1"/><Skills>{skills}</Skills><Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Wooden Club
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items><Config>{config}</Config></PathOfBuilding2>"#
        ))
        .unwrap();
        let output = calculate_with_data(
            &build,
            data(),
            &DataOrchestratorOptions {
                extra_modifier_texts: line.iter().map(|text| text.to_string()).collect(),
                mode_effective: true,
                ..Default::default()
            },
        )
        .unwrap();
        display_value(&output, "BleedChance")
    };
    let none = chance(SUPPORTED, None, None);
    assert_eq!(none, chance(SUPPORTED, Some(0), None));
    let four = chance(SUPPORTED, Some(4), None);
    assert!((four - none - 40.0).abs() < 1e-6, "{none} -> {four}");
    // Ten stacks is the maximum.
    assert_eq!(
        chance(SUPPORTED, Some(25), None),
        chance(SUPPORTED, Some(10), None)
    );
    // +50% effect of Incision: 15% per stack.
    let scaled = chance(SUPPORTED, Some(4), Some("50% increased effect of Incision"));
    assert!((scaled - none - 60.0).abs() < 1e-6, "{scaled}");
    // Without a source of Incision the configured stacks change nothing.
    assert_eq!(chance(BARE, Some(10), None), chance(BARE, None, None));
    // Another group's hits leave Incision for the main skill to consume.
    for support in ["SupportIncisionPlayer", "SupportBleedPlayerFour"] {
        // Attack supports on a summon apply to its minion's attacks.
        for skill in ["MeleePlayer", "WolfPackPlayer", "WildProtectorPlayer"] {
            let secondary = format!(
                r#"{BARE}<Skill><Gem skillId="{skill}" level="20"/><Gem skillId="{support}" level="1"/></Skill>"#
            );
            assert_eq!(
                chance(&secondary, Some(10), None),
                100.0,
                "{skill}: {support}"
            );
            assert_eq!(chance(&secondary, None, None), none, "{skill}: {support}");
            // Disabled gems/groups and incompatible supports are not sources.
            for unavailable in [
                secondary.replace("<Skill>", r#"<Skill enabled="false">"#),
                secondary.replace(
                    &format!(r#"skillId="{skill}" level="20"/>"#),
                    &format!(r#"skillId="{skill}" level="20" enabled="false"/>"#),
                ),
                secondary.replace("level=\"1\"/>", "level=\"1\" enabled=\"false\"/>"),
                secondary.replace(skill, "EnfeeblePlayer"),
            ] {
                assert_eq!(
                    chance(&unavailable, Some(10), None),
                    none,
                    "{skill}: {support}"
                );
            }
        }
    }
}
