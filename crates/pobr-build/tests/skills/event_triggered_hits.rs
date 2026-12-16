//! Secondary hits retain damage independently of the configured event rate.

use pobr_build::{BuildData, DataOrchestratorOptions, calculate_with_data, parse_build};
use pobr_calc::calc::OutputTable;

use crate::test_data as data;

fn calculate(data: &BuildData, primary: &str, extra: &[&str]) -> OutputTable {
    calculate_effect(data, primary, 2, extra)
}

fn calculate_effect(data: &BuildData, primary: &str, index: usize, extra: &[&str]) -> OutputTable {
    configured(data, primary, index, extra, &[])
}

fn configured(
    data: &BuildData,
    primary: &str,
    index: usize,
    extra: &[&str],
    inputs: &[(&str, f64)],
) -> OutputTable {
    let inputs = inputs
        .iter()
        .map(|(key, value)| format!(r#"<Input name="{key}" number="{value}"/>"#))
        .collect::<String>();
    let local_armour = 30 - data.armour_base("Splintered Tower Shield").unwrap().armour;
    let xml = format!(
        r#"<PathOfBuilding2>
<Config>{inputs}</Config>
<Build level="90" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true" mainActiveSkill="{index}"><Gem skillId="{primary}" level="20" quality="0" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Wooden Club
Implicits: 0
</Item><Item id="2">Rarity: NORMAL
Splintered Tower Shield
Armour: 30
Implicits: 0
+{local_armour} to Armour
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/><Slot name="Weapon 2" itemId="2"/></ItemSet></Items>
</PathOfBuilding2>"#
    );
    calculate_with_data(
        &parse_build(&xml).unwrap(),
        data,
        &DataOrchestratorOptions {
            extra_modifier_texts: extra.iter().map(|line| (*line).into()).collect(),
            ..Default::default()
        },
    )
    .unwrap()
}

fn noncrit_hit(output: &OutputTable) -> f64 {
    output.damage_components.iter().map(|part| part.avg()).sum()
}

#[test]
fn blood_explosion_uses_its_own_base_damage_and_checks_accuracy() {
    let data = data();
    let output = calculate(&data, "BloodhoundsMarkPlayer", &[]);
    // GrantedEffectStatSets level 20: 196–294 physical, 408% damage.
    // ActiveSkills calls this Physical Attack damage, independent of weapons;
    // its implicit stats do not grant global_always_hit. Crit base is 5%.
    assert!((noncrit_hit(&output) - (196.0 + 294.0) / 2.0 * 4.08).abs() < 1e-6);
    // Exercise the sweep's boss view so the accuracy distinction cannot
    // silently disappear.
    let mut build = pobr_build::Build::new()
        .with_character(pobr_build::CharacterIdentity {
            level: 90,
            class_name: "Witch".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(
            pobr_build::SocketGroup::new().with_gem_skill("BloodhoundsMarkPlayer", 20),
        );
    build.socket_groups[0].main_active_skill = Some(2);
    let effective = calculate_with_data(
        &build,
        &data,
        &DataOrchestratorOptions::against_reference_enemy(),
    )
    .unwrap();
    assert!(effective.hit_chance > 0.0 && effective.hit_chance < 1.0);
    assert!((effective.crit_chance - 0.05 * effective.hit_chance).abs() < 1e-6);
}

#[test]
fn curse_and_shield_shockwaves_have_hits_without_an_event_rate() {
    let data = data();
    for (skill, expected) in [
        // Level 20: 128–192 physical, 204% damage.
        ("CurseOfRepulsionPlayer", (128.0 + 192.0) / 2.0 * 2.04),
        // Level 20: 85–128 plus 5–7 per complete 15 shield Armour.
        (
            "FortifyingCryPlayer",
            (85.0 + 128.0 + 2.0 * (5.0 + 7.0)) / 2.0 * 2.04,
        ),
    ] {
        let output = calculate(&data, skill, &["100% increased Attack Speed"]);
        assert!(
            (noncrit_hit(&output) - expected).abs() < 1e-6,
            "{skill}: {output:?}"
        );
        assert!(output.average_damage > 0.0, "{skill}");
        assert_eq!(output.action_rate, 0.0, "{skill}");
        assert_eq!(output.effective_action_rate, 0.0, "{skill}");
        assert_eq!(output.dps, 0.0, "{skill}");
    }
}

#[test]
fn combust_and_caltrops_do_not_use_weapon_speed_as_event_frequency() {
    let data = data();
    for (skill, expected) in [
        // Level 20 Combust: 362% weapon damage, all converted to fire.
        ("TemperWeaponPlayer", (6.0 + 10.0) / 2.0 * 3.62),
        // Level 20 Caltrops: 159–238 physical, 143% damage, plus the club.
        (
            "TrailOfCaltropsPlayer",
            (159.0 + 238.0 + 6.0 + 10.0) / 2.0 * 1.43,
        ),
    ] {
        let output = calculate(&data, skill, &["100% increased Attack Speed"]);
        assert!(
            (noncrit_hit(&output) - expected).abs() < 1e-6,
            "{skill}: {output:?}"
        );
        assert!(output.average_damage > 0.0, "{skill}");
        assert_eq!(output.action_rate, 0.0, "{skill}");
        assert_eq!(output.effective_action_rate, 0.0, "{skill}");
        assert_eq!(output.dps, 0.0, "{skill}");
        assert_eq!(output.combined_dps, 0.0, "{skill}");
    }
}

/// GrantedEffectStatSets and GrantedEffectLevels at level 20. The cooldown
/// limits the trigger rate, but supplies no hits, Charges, Marks or flask uses.
#[test]
fn external_triggers_keep_the_skill_without_inventing_a_source_rate() {
    let data = data();
    for (skill, cooldown, expected_hit) in [
        // UniqueMoltenShowerSkill1 requires hits with this weapon.
        ("TriggeredMoltenShowerPlayer", 0.25, 8.0 * 1.32),
        // triggered_moonbeam_on_hit_from_power_charge_spent
        ("TriggeredMoonbeamFromPowerChargePlayer", 2.0, 8.0 * 3.89),
        // skill_is_triggered_when_your_hazard_triggers
        ("ReleaseDartsPlayer", 0.3, 8.0 * 1.16),
        // triggered_by_fidelio_unique_mark_activation creates a Shade.
        ("CurtainCallPlayer", 0.5, 0.0),
    ] {
        let out = calculate_effect(data, skill, 1, &["100% increased Attack Speed"]);
        assert_eq!(out.action_rate, 0.0, "{skill}");
        assert_eq!(out.effective_action_rate, 0.0, "{skill}");
        assert_eq!(out.skill_trigger_rate, 0.0, "{skill}");
        assert!(
            out.trigger_rate_cap > 0.0 && out.trigger_rate_cap <= 1.0 / cooldown + 1e-8,
            "{skill}"
        );
        assert_eq!(out.combined_dps, 0.0, "{skill}");
        assert!(
            (noncrit_hit(&out) - expected_hit).abs() < 1e-6,
            "{skill}: {}",
            noncrit_hit(&out)
        );
        if skill == "CurtainCallPlayer" {
            assert_eq!(out.shade_life, Some(1747.0));
        }
    }
}

#[test]
fn mountains_wake_has_a_moving_rate_cap_but_no_sustained_pressure_supply() {
    // UniqueMountainsWake1 grants one stack every 250 ms stationary, then
    // consumes one per 200 ms moving. Neither phase supplies the other's duration.
    let lines = [
        "Gain 1 Crushing Pressure every 0.25 seconds while stationary, up to a maximum of 15",
        "Consume 1 Crushing Pressure to Trigger Mountain's Wake every 0.20 seconds while moving",
        "100% increased Attack Speed",
    ];
    let data = data();
    let skill = "TriggeredMountainsWakePlayer";
    let out = calculate_effect(data, skill, 1, &lines);
    // GrantedEffectStatSets main_hand_weapon_* physical, independent of the club.
    assert!(
        (noncrit_hit(&out) - (171.0 + 256.0) / 2.0 * 5.84).abs() < 1e-6,
        "{}",
        noncrit_hit(&out)
    );
    assert_eq!(out.trigger_rate_cap, 5.0);
    assert_eq!(out.action_rate, 0.0);
    assert_eq!(out.skill_trigger_rate, 0.0);
    assert_eq!(out.combined_dps, 0.0);
    assert_eq!(calculate_effect(data, skill, 1, &[]).trigger_rate_cap, 0.0);
    let other = calculate_effect(data, "FireballPlayer", 1, &lines);
    assert_eq!(other.trigger_rate_cap, 0.0);
    assert!(other.dps > 0.0);
}

#[test]
fn dual_wielded_molten_shower_retains_a_hit_and_reports_the_missing_weapon_events() {
    // Both weapons in the sample grant Molten Shower. Each modifier is local
    // (local_%_chance_to_trigger_molten_shower_on_hit_with_this_weapon_per_25_strength).
    let build = parse_build(r#"<PathOfBuilding2>
<Build level="90" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill><Gem skillId="TriggeredMoltenShowerPlayer" level="20"/></Skill></Skills>
<Items><Item id="1">Rarity: NORMAL
Wooden Club
Implicits: 0
</Item><Item id="2">Rarity: NORMAL
Wooden Club
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/><Slot name="Weapon 2" itemId="2"/></ItemSet></Items>
</PathOfBuilding2>"#).unwrap();
    let mut options = DataOrchestratorOptions::against_reference_enemy();
    let run = |options: &DataOrchestratorOptions| {
        pobr_build::calculate_with_data_session(&build, data(), options).unwrap()
    };
    let native = run(&options);
    assert!(native.output().average_damage > 0.0);
    assert_eq!(native.output().combined_dps, 0.0);
    assert!(
        native
            .unsupported_modifier_texts()
            .iter()
            .any(|text| text.contains("hits with the granting weapon"))
    );
    options.require_trigger_events = false;
    let reference = run(&options);
    assert!(reference.output().dps > 0.0);
    assert_eq!(
        reference.output().average_damage,
        native.output().average_damage
    );
}

#[test]
fn blood_nova_uses_consumed_life_only_for_the_flask_hit() {
    // GrantedEffectStatSets, level 20: support_blood_nova_%_of_current_life_consumed
    // is 25 on both sets. Only Nova deals the consumed Life as physical
    // attack damage (https://poe2db.tw/us/Blood_Nova), at 312% of base.
    let skill = "TriggeredBloodNovaFromLifeFlaskPlayer";
    for extra in [0, 400] {
        let out = calculate_effect(data(), skill, 1, &[&format!("+{extra} to maximum Life")]);
        assert!(out.life_unreserved > extra as f64);
        let expected = (out.life_unreserved * 0.25).ceil() * 3.12;
        assert!(
            (noncrit_hit(&out) - expected).abs() < 1e-6,
            "{} vs {expected}",
            noncrit_hit(&out)
        );
        assert_eq!(out.action_rate, 0.0);
        assert_eq!(out.skill_trigger_rate, 0.0);
        assert!(out.trigger_rate_cap > 0.0 && out.trigger_rate_cap <= 0.25);
        assert_eq!(out.combined_dps, 0.0);
    }
    let build = pobr_build::Build::new()
        .add_socket_group(pobr_build::SocketGroup::new().with_gem_skill_stat_set(skill, 20, 2));
    let ground = calculate_with_data(&build, data(), &DataOrchestratorOptions::default()).unwrap();
    assert_eq!(ground.average_damage, 0.0);
}

#[test]
fn configured_grant_rates_are_fractional_capped_and_independent_of_attack_speed() {
    // GrantedEffects/GrantedEffectLevels and the granting stats cited above.
    // These are successful events per second. A second local chance on the
    // other weapon does not double the rate, nor does the payload roll again.
    for (skill, key) in [
        ("TriggeredMoltenShowerPlayer", "moltenShowerRate"),
        ("TriggeredBloodNovaFromLifeFlaskPlayer", "bloodNovaRate"),
        ("TriggeredMoonbeamFromPowerChargePlayer", "moonbeamsRate"),
        ("CurtainCallPlayer", "curtainCallRate"),
        ("ReleaseDartsPlayer", "dartTrapsRate"),
    ] {
        let run = |rate| {
            configured(
                data(),
                skill,
                1,
                &[
                    "100% increased Attack Speed",
                    "Hits with this Weapon have 5% chance to Trigger Molten Shower per 25 Strength",
                    "Hits with this Weapon have 6% chance to Trigger Molten Shower per 25 Strength",
                ],
                &[(key, rate)],
            )
        };
        for rate in [0.0, 0.125, 100.0] {
            let out = run(rate);
            let expected = rate.min(out.trigger_rate_cap);
            assert!(out.trigger_rate_cap > 0.0);
            assert_eq!(out.skill_trigger_rate, expected, "{skill}");
            assert_eq!(out.action_rate, expected, "{skill}");
            assert_eq!(out.effective_action_rate, expected, "{skill}");
            if skill == "CurtainCallPlayer" {
                assert_eq!(out.shade_life, Some(1747.0));
            } else {
                assert_eq!(out.dps > 0.0, rate > 0.0, "{skill}");
            }
        }
        let other = configured(data(), "FireballPlayer", 1, &[], &[(key, 0.125)]);
        assert_eq!(other.skill_trigger_rate, 0.0);
    }
}

#[test]
fn pressure_is_limited_by_both_gain_and_spend_and_explicit_rate_wins() {
    // UniqueMountainsWake1: 1 / 0.25 stationary, 1 / 0.20 moving.
    let skill = "TriggeredMountainsWakePlayer";
    let lines = [
        "Gain 1 Crushing Pressure every 0.25 seconds while stationary, up to a maximum of 15",
        "Consume 1 Crushing Pressure to Trigger Mountain's Wake every 0.20 seconds while moving",
    ];
    for (percent, override_rate, expected) in [
        (0.0, None, 0.0),
        (25.0, None, 1.25),
        (50.0, None, 2.0),
        (100.0, None, 0.0),
        (50.0, Some(0.0), 0.0),
        (50.0, Some(1.5), 1.5),
        (100.0, Some(9.0), 5.0),
    ] {
        let mut inputs = vec![("mountainsWakeMovingPercent", percent)];
        if let Some(rate) = override_rate {
            inputs.push(("mountainsWakeRate", rate));
        }
        let out = configured(data(), skill, 1, &lines, &inputs);
        assert_eq!(out.action_rate, expected);
        assert_eq!(out.skill_trigger_rate, expected);
        assert_eq!(out.dps > 0.0, expected > 0.0);
    }
}
