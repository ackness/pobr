use pobr_build::{Build, DataOrchestratorOptions, calculate_with_data_session, parse_build};
use pobr_data::modifier::ModType;
use pobr_rules::session::CompletedCalculationSession;

const NON_INSTANT_USE: &str = "Non-Instant Skills with Cooldowns have +1 Cooldown Use";

fn build(skill: &str, weapon: &str, selected: u32, nodes: &str) -> Build {
    parse_build(&format!(
        r#"<PathOfBuilding2>
<Build level="80" className="Shadow" ascendClassName="Infiltrator" mainSocketGroup="1"/>
<Skills><Skill enabled="true" mainActiveSkill="{selected}"><Gem skillId="{skill}" level="1" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
{weapon}
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes="{nodes}"/></Tree>
</PathOfBuilding2>"#
    ))
    .unwrap()
}

fn calculate(build: &Build, lines: &[&str]) -> CompletedCalculationSession {
    calculate_with_data_session(
        build,
        crate::test_data(),
        &DataOrchestratorOptions {
            extra_modifier_texts: lines.iter().map(|line| (*line).to_owned()).collect(),
            ..Default::default()
        },
    )
    .unwrap()
}

#[test]
fn extra_cooldown_stock_requires_a_non_instant_cooldown_skill() {
    // Frost Bomb's level 1 DAT row has a 6000 ms cooldown and one use.
    let frost_bomb = build("FrostBombPlayer", "Wooden Club", 1, "");
    let base = calculate(&frost_bomb, &[]);
    let extra = calculate(&frost_bomb, &[NON_INSTANT_USE]);
    assert_eq!(base.output().cooldown_stored_uses, 1);
    assert_eq!(extra.output().cooldown_stored_uses, 2);
    assert_eq!(extra.output().cooldown, 6.0);
    assert!(base.output().cooldown > extra.output().cooldown);
    assert!((extra.output().action_rate - 1.0 / 6.0).abs() < 1e-8);

    // Emergency Reload has the Instant type. Spark has no cooldown to store.
    for (skill, weapon, uses) in [
        ("EmergencyReloadPlayer", "Makeshift Crossbow", 1),
        ("SparkPlayer", "Wooden Club", 0),
    ] {
        let build = build(skill, weapon, 1, "");
        let base = calculate(&build, &[]);
        let extra = calculate(&build, &[NON_INSTANT_USE]);
        assert_eq!(extra.output().cooldown_stored_uses, uses, "{skill}");
        assert_eq!(extra.output().cooldown, base.output().cooldown, "{skill}");
    }
}

#[test]
fn trap_cooldown_stock_belongs_to_the_placement_action() {
    // Engineering Enigma (53287) adds a use to the ThrowsTrap effect. Freezing
    // Trap starts at two uses; Expert Planning (58418) can grant another.
    let run = |selected, nodes| {
        calculate(
            &build("FreezingTrapThrowPlayer", "Basket Trap", selected, nodes),
            &[],
        )
    };
    let base = run(3, "");
    let engineering = run(3, "53287");
    let both = run(3, "53287,58418");
    assert_eq!(base.output().cooldown_stored_uses, 2);
    assert_eq!(engineering.output().cooldown_stored_uses, 3);
    assert_eq!(engineering.output().cooldown, base.output().cooldown);
    assert_eq!(both.output().cooldown_stored_uses, 4);
    assert!((both.output().cooldown - 6.0 / 1.3).abs() < 1e-8);

    // The payload inherits the base stock only. Neither use modifier
    // targets TriggeredByTrap.
    for (nodes, throw) in [("", base), ("53287", engineering), ("53287,58418", both)] {
        let payload = run(1, nodes);
        assert_eq!(payload.output().cooldown_stored_uses, 2);
        assert_eq!(payload.output().cooldown, throw.output().cooldown);
        assert_eq!(
            payload.mod_db().sum_by_name(
                ModType::Base,
                payload.config(),
                &["AdditionalCooldownUses"]
            ),
            0.0,
        );
    }
}

fn trap_build(host: &str, selected: u32, nodes: &str, extra_gem: &str) -> Build {
    let mut b = build(host, "Basket Trap", selected, nodes);
    if !extra_gem.is_empty() {
        b.socket_groups[0]
            .gem_skills
            .push(pobr_build::build::GemSkillRef {
                skill_id: extra_gem.into(),
                gem_level: 1,
                ..Default::default()
            });
    }
    b
}

// granted_effect_levels: single-use cooldowns round up to a 33 ms tick.
const TRAPS: [(&str, f64, u32); 8] = [
    ("Cluster", 8.019, 1),
    ("Concussive", 6.0, 3),
    ("Electrocution", 5.0, 2),
    ("Fire", 6.0, 2),
    ("Freezing", 6.0, 2),
    ("Null", 5.016, 1),
    ("Poison", 3.0, 3),
    ("Shrapnel", 3.0, 4),
];

#[test]
fn trap_payload_dps_is_limited_by_the_throw_in_every_view() {
    use pobr_build::{calc_orchestrator::full_dps, calculate_skill_metrics, calculate_with_data};
    let data = crate::test_data();
    for (trap, cooldown, uses) in TRAPS {
        let host = format!("{trap}TrapThrowPlayer");
        let mut b = build(&host, "Basket Trap", 1, "");
        b.socket_groups[0].include_in_full_dps = true;
        let opts = DataOrchestratorOptions::default();
        let out = calculate_with_data(&b, data, &opts).unwrap();
        let metrics = calculate_skill_metrics(&b, data, &opts).unwrap();
        let full = full_dps::calculate(&b, data, &opts).unwrap();
        let fast = DataOrchestratorOptions {
            extra_modifier_texts: vec!["100% increased Attack Speed".into()],
            ..Default::default()
        };
        let faster = full_dps::calculate(&b, data, &fast).unwrap();
        let payload = &full.skills[0];
        assert_eq!(payload.skill_id, format!("{trap}TrapPlayer"));
        assert_eq!(out.trigger_rate_cap, 0.0, "{trap}");
        assert_eq!(out.skill_trigger_rate, 0.0, "{trap}");
        assert_eq!(out.cooldown, cooldown, "{trap}");
        assert_eq!(out.cooldown_stored_uses, uses, "{trap}");
        assert!((out.action_rate - cooldown.recip()).abs() < 1e-8, "{trap}");
        assert!(
            out.dps > 0.0 && (out.dps - out.average_damage / cooldown).abs() < 1e-8,
            "{trap}"
        );
        let metric = metrics.skills[0].output.as_ref().unwrap();
        assert_eq!(metric.cooldown, cooldown, "{trap}");
        assert_eq!(metric.dps, out.dps, "{trap}");
        assert_eq!(payload.hit_dps, out.dps, "{trap}");
        assert_eq!(faster.skills[0].dps, payload.dps, "{trap}");
        let throw = full.skills.iter().find(|row| row.skill_id == host).unwrap();
        assert!(throw.error.is_none() && throw.dps == 0.0, "{trap}");
        // Freezing and Null also have a separate effect without TriggeredByTrap.
        if !matches!(trap, "Freezing" | "Null") {
            assert_eq!(full.dps, payload.dps, "{trap}");
            assert_eq!(faster.dps, full.dps, "{trap}");
        }
    }
}

#[test]
fn trap_payload_uses_throw_cadence_without_a_separate_trigger_rate() {
    for (trap, cooldown, _) in TRAPS {
        // Expert Planning also grants a use, so even Cluster and Null skip tick rounding.
        let (recovery_30, recovery_100, expert_planning) = match trap {
            "Cluster" => (6.171, 4.026, 8.0 / 1.3),
            "Null" => (3.861, 2.508, 5.0 / 1.3),
            _ => (cooldown / 1.3, cooldown / 2.0, cooldown / 1.3),
        };
        let host = format!("{trap}TrapThrowPlayer");
        for (nodes, gem, expected) in [
            ("", "SupportAtzirisImpatiencePlayer", recovery_100),
            ("", "SupportCooldownRecoveryPlayer", recovery_30),
            ("58418", "", expert_planning),
            // These meta gems exclude InbuiltTrigger even in the same group.
            ("", "MetaCastOnCritPlayer", cooldown),
            ("", "MetaCastWhenDamageTakenPlayer", cooldown),
        ] {
            let session = calculate(&trap_build(&host, 1, nodes, gem), &[]);
            let out = session.output();
            assert_eq!(out.trigger_rate_cap, 0.0, "{trap} {nodes} {gem}");
            assert_eq!(out.skill_trigger_rate, 0.0, "{trap} {nodes} {gem}");
            assert!(
                (out.cooldown - expected).abs() < 1e-8,
                "{trap} {nodes} {gem}"
            );
            assert!(
                (out.action_rate - expected.recip()).abs() < 1e-8,
                "{trap} {nodes} {gem}"
            );
        }
    }
}

#[test]
fn trap_recovery_applies_once_to_both_throw_and_payload() {
    let base = calculate(&build("FreezingTrapThrowPlayer", "Basket Trap", 1, ""), &[]);
    for (nodes, support, rate) in [
        ("58418", "", 1.3),
        ("20380", "", 1.1),
        ("58418,20380", "", 1.4),
        ("", "SupportCooldownRecoveryPlayer", 1.3),
        ("20380", "SupportCooldownRecoveryPlayerTwo", 1.5),
        ("", "SupportSecondWindPlayer", 0.5),
        ("58418", "SupportSecondWindPlayerTwo", 1.3 * 0.6),
        ("", "SupportAtzirisImpatiencePlayer", 2.0),
        ("", "SupportUhtredsConstellation", 0.5),
    ] {
        for selected in [1, 3] {
            let b = trap_build("FreezingTrapThrowPlayer", selected, nodes, support);
            let session = calculate(&b, &[]);
            let out = session.output();
            assert!(
                (out.cooldown - 6.0 / rate).abs() < 1e-8,
                "{nodes} {support} {selected}"
            );
            assert!(
                (out.action_rate - rate / 6.0).abs() < 1e-8,
                "{nodes} {support} {selected}"
            );
            if selected == 1 {
                assert_eq!(out.cooldown_stored_uses, 2);
                assert!(
                    (out.dps - base.output().dps * rate).abs() < 1e-8,
                    "{nodes} {support}"
                );
            }
        }
    }
}

#[test]
fn fast_trap_throws_pay_mana_at_the_action_rate() {
    let b = build("PoisonTrapThrowPlayer", "Basket Trap", 2, "");
    let session = calculate(
        &b,
        &["269% increased Cooldown Recovery Rate for throwing Traps"],
    );
    let out = session.output();
    assert!(out.cooldown > 0.0 && out.cooldown < 1.0);
    assert!(out.action_rate > 1.0 && out.mana_cost > 0.0);
    assert!(
        (out.mana_per_second_cost - out.mana_cost * out.action_rate).abs() < 1e-8,
        "{} vs {} × {}",
        out.mana_per_second_cost,
        out.mana_cost,
        out.action_rate
    );
}

#[test]
fn trap_payload_discloses_the_throw_support_resource_loss() {
    let b = trap_build(
        "PoisonTrapThrowPlayer",
        1,
        "",
        "SupportAtzirisImpatiencePlayer",
    );
    let session = calculate(&b, &[]);
    assert_eq!(session.output().cooldown, 1.5);
    let loss = "stat=lose_%_of_life_es_and_mana_when_skill_is_used:value=25:host=PoisonTrapPlayer:host_set=1:";
    assert_eq!(
        session
            .unsupported_modifier_texts()
            .iter()
            .filter(
                |line| line.starts_with("Support:SupportAtzirisImpatiencePlayer:")
                    && line.contains(loss)
            )
            .count(),
        1
    );
}

#[test]
fn single_use_trap_payload_follows_throw_rounding_without_extra_stock() {
    // TrapImplicitAdditionalCooldown1 on Clockwork Trap.
    let clockwork = "Clockwork Trap\nImplicits: 1\nSkills which Throw Traps have +1 Cooldown Use";
    for (host, selected, base) in [
        ("ClusterTrapThrowPlayer", 2, 8.0),
        ("NullTrapThrowPlayer", 3, 5.0),
    ] {
        for (weapon, nodes, expected) in [
            ("Basket Trap", "53287", base),
            ("Basket Trap", "58418", base / 1.3),
            (clockwork, "", base),
        ] {
            let run = |index| calculate(&build(host, weapon, index, nodes), &[]);
            let throw = run(selected);
            let payload = run(1);
            let action = throw.output();
            assert_eq!(action.cooldown_stored_uses, 2, "{host} {weapon} {nodes}");
            assert!(
                (action.cooldown - expected).abs() < 1e-8,
                "{host} {weapon} {nodes}"
            );
            assert_eq!(payload.output().cooldown_stored_uses, 1);
            assert_eq!(
                payload.mod_db().sum_by_name(
                    ModType::Base,
                    payload.config(),
                    &["AdditionalCooldownUses"]
                ),
                0.0
            );
            assert_eq!(
                payload.output().cooldown,
                action.cooldown,
                "{host} {weapon} {nodes}"
            );
            assert_eq!(payload.output().action_rate, action.action_rate);
        }
    }
}

#[test]
fn spell_total_cast_time_adds_seconds_after_speed() {
    // UniqueTotalCastTime1 supplies total_cast_time_+_ms = 100. Spark's
    // cast starts at 700 ms and is shortened by the cast speed in both cases.
    let spark = build("SparkPlayer", "Wooden Club", 1, "");
    let cast_speed = "100% increased Cast Speed";
    let penalty = "Spells have +0.1 seconds to Total Cast Time";
    let base = calculate(&spark, &[cast_speed]);
    let extra = calculate(&spark, &[cast_speed, penalty]);
    let added_time = extra.output().action_rate.recip() - base.output().action_rate.recip();
    assert!((added_time - 0.1).abs() < 1e-8, "{added_time}");

    let attack = build("RollingSlamPlayer", "Wooden Club", 1, "");
    let base = calculate(&attack, &[]);
    let extra = calculate(&attack, &[penalty]);
    assert!(base.output().action_rate > 0.0);
    assert_eq!(extra.output().action_rate, base.output().action_rate);
}
