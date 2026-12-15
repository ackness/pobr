//! Repeated spell hits come from the game's timing stats, not cast speed.
use pobr_build::SessionDetailExt;
use pobr_build::{
    Build, BuildConfig, CharacterIdentity, DataOrchestratorOptions, SocketGroup,
    calculate_with_data_session,
};
use pobr_rules::rules::config_interpreter::ConfigInputValue;

use crate::test_data as data;

fn build(skill: &str) -> Build {
    Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Sorceress".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(SocketGroup::new().with_active_skill(skill, 20))
}

#[test]
fn periodic_skills_use_their_own_hit_intervals() {
    for (skill, rate) in [
        ("BallLightningPlayer", 1000.0 / 200.0),
        ("FirestormPlayer", 1000.0 / 200.0),
        ("IcestormPlayer", 1000.0 / 150.0),
        ("ThunderstormPlayer", 1000.0 / 500.0),
        ("SolarOrbPlayer", 1000.0 / 1400.0),
    ] {
        for cast_speed in [false, true] {
            let options = DataOrchestratorOptions {
                extra_modifier_texts: if cast_speed {
                    vec!["100% increased Cast Speed".into()]
                } else {
                    vec![]
                },
                ..Default::default()
            };
            let session = calculate_with_data_session(&build(skill), data(), &options).unwrap();
            assert!(
                (session.output().action_rate - rate).abs() < 1e-6,
                "{skill}: {} != {rate}",
                session.output().action_rate
            );
            let formula = session.stat_formula("ActionRate").unwrap();
            assert_eq!(formula.value, session.output().action_rate);
        }
    }
}

#[test]
fn solar_orb_duration_limits_uptime_only_on_the_game_basis() {
    let options = DataOrchestratorOptions {
        extra_modifier_texts: vec!["99% reduced Skill Effect Duration".into()],
        ..Default::default()
    };
    let game = calculate_with_data_session(&build("SolarOrbPlayer"), data(), &options).unwrap();
    // 10 s * 1% duration, cast every 0.8 s: one eighth uptime.
    assert!(
        (game.output().action_rate - 0.125 / 1.4).abs() < 1e-6,
        "{}",
        game.output().action_rate
    );
    let reference = calculate_with_data_session(
        &build("SolarOrbPlayer"),
        data(),
        &DataOrchestratorOptions {
            periodic_uptime: false,
            ..options
        },
    )
    .unwrap();
    assert!((reference.output().action_rate - 1.0 / 1.4).abs() < 1e-6);
}

#[test]
fn flameblast_and_snap_respect_cooldowns_and_bonestorm_stays_unchanged() {
    for (skill, rate) in [
        ("FlameblastPlayer", 1.0 / 1.09),
        ("SnapPlayer", 1.0 / 0.75),
        ("BonestormPlayer", 8.0),
    ] {
        let session =
            calculate_with_data_session(&build(skill), data(), &DataOrchestratorOptions::default())
                .unwrap();
        assert!(
            (session.output().action_rate - rate).abs() < 1e-6,
            "{skill}: {}",
            session.output().action_rate
        );
        assert!(session.output().total_hit_avg > 0.0);
    }
    let flame = calculate_with_data_session(
        &build("FlameblastPlayer"),
        data(),
        &DataOrchestratorOptions::default(),
    )
    .unwrap();
    // Level 20: 244-367 fire damage, 75% more at the first stage,
    // 8% critical chance and the character's 100% extra critical damage.
    assert!(
        (flame.output().total_hit_avg - (244.0 + 367.0) / 2.0 * 1.75 * 1.08).abs() < 1e-6,
        "{}",
        flame.output().total_hit_avg
    );
}

#[test]
fn flameblast_channel_display_excludes_its_release_and_cooldown() {
    let session = calculate_with_data_session(
        &build("FlameblastPlayer"),
        data(),
        &DataOrchestratorOptions::default(),
    )
    .unwrap();
    // base_minimum_channel_time_ms is 490; the 600-ms release belongs to the
    // use cycle, not the time spent channelling (1.0.0.1 removed Flameblast's cooldown).
    assert_eq!(session.output().channel_time, 0.49);
    assert_eq!(session.output().cooldown, 0.0);
    assert!(1.0 / session.output().action_rate > session.output().channel_time);
}

#[test]
fn flameblast_burgeon_scales_the_release_hit_with_channel_time() {
    let options = DataOrchestratorOptions {
        extra_modifier_texts: vec!["100% increased Action Speed".into()],
        ..Default::default()
    };
    for (stages, channel_time, more_burgeon) in [
        (None, 0.245, 4.9),
        (Some(4.0), 0.5, 10.0),
        (Some(99.0), 1.25, 25.0),
    ] {
        let mut build = build("FlameblastPlayer");
        build.socket_groups[0] = build.socket_groups[0]
            .clone()
            .with_gem_skill("FlameblastPlayer", 20);
        if let Some(stages) = stages {
            let mut config = BuildConfig::new();
            config.raw_inputs.values.insert(
                "skillFlameblastStages".into(),
                ConfigInputValue::Number(stages),
            );
            build = build.with_config(config);
        }
        let plain = calculate_with_data_session(&build, data(), &options).unwrap();
        build.socket_groups[0] = build.socket_groups[0]
            .clone()
            .with_gem_skill("SupportBurgeonPlayerTwo", 1);
        let supported = calculate_with_data_session(&build, data(), &options).unwrap();
        let output = supported.output();
        assert_eq!(output.channel_time, channel_time);
        assert!((output.action_rate - 1.0 / (channel_time + 0.3)).abs() < 1e-6);
        assert_eq!(output.action_rate, plain.output().action_rate);
        // Check the effective support modifier with its original gem source.
        let modifiers = supported.env().player.mod_db.contributions(
            pobr_data::modifier::ModType::More,
            supported.config(),
            &["Damage".into()],
        );
        assert!(modifiers.iter().any(|row| {
            (row.value - more_burgeon).abs() < 1e-9
                && row.origin.as_ref().is_some_and(|origin| {
                    origin.source_id.id
                        == "SupportBurgeonPlayerTwo.support_chanelling_damage_+%_final_per_second_channelling"
                })
        }));
        assert!(output.total_hit_avg > plain.output().total_hit_avg);
        assert!((output.dps - output.total_hit_avg * output.action_rate).abs() < 1e-5);
    }

    let mut capped = build("FlameblastPlayer")
        .with_config(BuildConfig::new().with_multiplier("FlameblastStage", 10.0));
    capped.socket_groups[0] = SocketGroup::new()
        .with_gem_skill("FlameblastPlayer", 20)
        .with_gem_skill("SupportBurgeonPlayerTwo", 1);
    let session =
        calculate_with_data_session(&capped, data(), &DataOrchestratorOptions::default()).unwrap();
    assert_eq!(session.output().channel_time, 2.5);
    // At 2.5 s, the 20% per second bonus reaches its 40% cap. Ten stages give 8.5x.
    let expected = (244.0 + 367.0) / 2.0 * 8.5 * 1.4 * 1.08;
    assert!((session.output().total_hit_avg - expected).abs() < 1e-6);
}

#[test]
fn non_spell_casts_share_cast_and_skill_speed_without_attack_speed() {
    let skill = "AncientGiftsPlayer";
    let effect = &data().granted_effects[skill];
    assert_eq!(effect.cast_time, Some(1000));
    assert!(
        !effect
            .skill_types
            .iter()
            .any(|t| t == "Spell" || t == "Attack")
    );
    // Wildwood's Gifts uses a 1000 ms cast. The body's 7% and jewel's 3%
    // Cast Speed add to Skill Speed (12% increased, 10% reduced): 1.12/s.
    // Attack Speed cannot apply to this non-attack buff.
    for (cast_speed, expected) in [(false, 1.02), (true, 1.12)] {
        let mut lines = vec![
            "12% increased Skill Speed".into(),
            "10% reduced Skill Speed".into(),
            "100% increased Attack Speed".into(),
        ];
        if cast_speed {
            lines.extend([
                "7% increased Cast Speed".into(),
                "3% increased Cast Speed".into(),
            ]);
        }
        let options = DataOrchestratorOptions {
            extra_modifier_texts: lines,
            ..Default::default()
        };
        let session = calculate_with_data_session(&build(skill), data(), &options).unwrap();
        assert_eq!(session.output().action_rate, expected);
        assert_eq!(session.stat_formula("ActionRate").unwrap().value, expected);
    }
}

#[test]
fn selected_warcry_rate_uses_warcry_speed_and_explains_its_sources() {
    let effect = &data().granted_effects["SeismicCryPlayer"];
    assert_eq!(effect.cast_time, Some(800));
    assert!(effect.skill_types.iter().any(|kind| kind == "Warcry"));
    assert!(!effect.skill_types.iter().any(|kind| kind == "Spell"));

    for (extra, expected, increased) in [
        (vec![], 1.25, 0.0),
        // The frozen Warbringer's applied WarcrySpeed totals 868%, including
        // its scaled jewels and Mageblood's 30% Skill Speed. The generic
        // Skill Speed line fans out to WarcrySpeed and must count only once.
        (
            vec!["838% increased Warcry Speed", "30% increased Skill Speed"],
            12.1,
            868.0,
        ),
        (
            vec![
                "838% increased Warcry Speed",
                "30% increased Skill Speed",
                "900% increased Cast Speed",
                "900% increased Attack Speed",
                "20% more Warcry Speed",
                "20% increased Action Speed",
            ],
            17.424,
            868.0,
        ),
    ] {
        let options = DataOrchestratorOptions {
            extra_modifier_texts: std::iter::once("Ignore Warcry Cooldowns")
                .chain(extra)
                .map(str::to_owned)
                .collect(),
            ..Default::default()
        };
        let session =
            calculate_with_data_session(&build("SeismicCryPlayer"), data(), &options).unwrap();
        let output = session.output();
        assert_eq!(output.cooldown, 0.0);
        assert!((output.action_rate - expected).abs() < 1e-9);
        assert!((output.warcry_cast_time - 1.0 / expected).abs() < 1e-6);
        let breakdown = pobr_build::breakdown::stat_breakdown(&session, "ActionRate").unwrap();
        assert_eq!(breakdown.inc_total, increased);
        let formula = breakdown.formula.unwrap();
        assert_eq!(formula.steps[0].operand, 1.25);
        assert_eq!(formula.value, output.action_rate);
        assert_eq!(session.stat_mod_names("ActionRate"), ["WarcrySpeed".into()]);
        assert!(breakdown.mods.iter().all(|row| {
            row.source_text
                .as_deref()
                .is_none_or(|text| !text.contains("Cast Speed") && !text.contains("Attack Speed"))
        }));
    }
}

#[test]
fn selected_warcry_rate_keeps_cooldown_recovery_and_spell_speed_separate() {
    for (recovery, cooldown) in [(false, 8.019), (true, 4.026)] {
        let mut options = DataOrchestratorOptions {
            extra_modifier_texts: vec!["100% increased Warcry Speed".into()],
            ..Default::default()
        };
        if recovery {
            options
                .extra_modifier_texts
                .push("100% increased Warcry Cooldown Recovery Rate".into());
        }
        let session =
            calculate_with_data_session(&build("SeismicCryPlayer"), data(), &options).unwrap();
        assert!((session.output().cooldown - cooldown).abs() < 1e-9);
        assert!((session.output().action_rate - 1.0 / cooldown).abs() < 1e-9);
        assert_eq!(session.output().warcry_cast_time, 0.4);
        assert_eq!(
            session.stat_formula("ActionRate").unwrap().value,
            session.output().action_rate
        );
    }

    let plain = calculate_with_data_session(
        &build("FireballPlayer"),
        data(),
        &DataOrchestratorOptions::default(),
    )
    .unwrap();
    let modified = calculate_with_data_session(
        &build("FireballPlayer"),
        data(),
        &DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "868% increased Warcry Speed".into(),
                "100% increased Cast Speed".into(),
            ],
            ..Default::default()
        },
    )
    .unwrap();
    assert!((modified.output().action_rate - plain.output().action_rate * 2.0).abs() < 2e-9);
}

#[test]
fn plasma_blast_reports_channel_time_without_crossbow_reload() {
    let build = pobr_build::parse_build(
        r#"<PathOfBuilding2><Build className="Mercenary" level="90" mainSocketGroup="1"/>
<Skills><Skill mainActiveSkill="1"><Gem skillId="PlasmaBlastPlayer" level="20"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Makeshift Crossbow
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items></PathOfBuilding2>"#,
    )
    .unwrap();
    let mut data = data().clone();
    data.skill_stat_sets
        .get_mut("PlasmaBlastPlayer")
        .unwrap()
        .sets[0]
        .constant_stats
        .push(pobr_data::catalog::SkillDamageStat {
            stat: "total_attack_time_+_ms".into(),
            value: 2000.0,
        });
    let session =
        calculate_with_data_session(&build, &data, &DataOrchestratorOptions::default()).unwrap();
    let out = session.output();
    // Base weapon attack time + 2.0s `total_attack_time_+_ms`, excluding
    // crossbow reload and release animation.
    assert!(out.channel_time > 2.5, "got {}", out.channel_time);
    assert!(out.reload_time > 0.0, "got {}", out.reload_time);
    assert!(
        out.channel_time + out.reload_time < 1.0 / out.action_rate + 0.05
            || out.channel_time < 1.0 / out.action_rate,
        "channel_time={} reload={} action_rate={}",
        out.channel_time,
        out.reload_time,
        out.action_rate
    );
    let sources = session.detail_sources("ChannelTime");
    let total_attack_time = sources
        .iter()
        .find(|group| group.name == "TotalAttackTime")
        .expect("TotalAttackTime in ChannelTime detail sources");
    assert_eq!(total_attack_time.totals.0, 2.0);
}

#[test]
fn mace_added_attack_time_uses_skill_data_and_scales_before_speed() {
    use pobr_calc::calc::FormulaOp;
    use pobr_data::catalog::SkillDamageStat;
    use std::sync::Arc;

    const SKILL: &str = "ArmourBreakerPlayer";
    const BASE_TIME: &str = "additional_weapon_base_attack_time_ms";
    const TOTAL_TIME: &str = "total_attack_time_+_ms";
    const MORE_SPEED: &str = "active_skill_attack_speed_+%_final";
    let build = pobr_build::parse_build(&format!(
        r#"<PathOfBuilding2><Build className="Warrior" level="90" mainSocketGroup="1"/>
<Skills><Skill mainActiveSkill="1"><Gem skillId="{SKILL}" level="20"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Wooden Club
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items></PathOfBuilding2>"#,
    ))
    .unwrap();
    let mut data = data().clone();
    data.stat_map_catalog = None;
    data.base_items
        .get_mut("Wooden Club")
        .unwrap()
        .weapon
        .as_mut()
        .unwrap()
        .speed_ms = 1000;
    // The pinned 0.5.5.10 pack has the old 80%-of-base skill but no rows with
    // BASE_TIME. The 1.0 examples and the cross-version controls are synthetic.
    for (modern, base_ms, total_ms, more_speed, panel_time) in [
        (false, 0.0, 0.0, 0.0, 0.625),
        (false, 200.0, 0.0, 0.0, 0.625),
        (false, 0.0, 200.0, 0.0, 0.825),
        (true, 0.0, 0.0, 0.0, 0.5),
        (true, 200.0, 0.0, 0.0, 0.6),
        (true, 0.0, 200.0, 0.0, 0.7),
        (true, 200.0, 200.0, 0.0, 0.8),
        (true, 200.0, 0.0, 50.0, 0.8),
    ] {
        let options = DataOrchestratorOptions {
            extra_modifier_texts: if more_speed == 0.0 {
                vec!["100% increased Attack Speed".into()]
            } else {
                vec![]
            },
            ..Default::default()
        };
        Arc::make_mut(&mut data.constants).poe_1_0_enemy_rules = modern;
        for row in data.granted_effect_levels.get_mut(SKILL).unwrap() {
            row.attack_speed_multiplier = (!modern).then_some(-20.0);
        }
        let stats = &mut data.skill_stat_sets.get_mut(SKILL).unwrap().sets[0].constant_stats;
        stats.retain(|row| ![BASE_TIME, TOTAL_TIME, MORE_SPEED].contains(&row.stat.as_str()));
        for (stat, value) in [
            (BASE_TIME, base_ms),
            (TOTAL_TIME, total_ms),
            (MORE_SPEED, more_speed),
        ] {
            if value > 0.0 {
                stats.push(SkillDamageStat {
                    stat: stat.into(),
                    value,
                });
            }
        }
        let session = calculate_with_data_session(&build, &data, &options).unwrap();
        let out = session.output();
        let case = (modern, base_ms, total_ms, more_speed);
        assert!(
            (out.action_rate - 1.0 / panel_time).abs() < 1e-8,
            "{case:?}: {}",
            out.action_rate
        );
        assert_eq!(out.effective_action_rate, out.action_rate, "{case:?}");
        if total_ms == 0.0 {
            assert!(
                (out.skill_use_time.unwrap().tooltip_use_time - panel_time).abs() < 1e-8,
                "{case:?}"
            );
        }
        let formula = session.stat_formula("ActionRate").unwrap();
        assert_eq!(formula.value, out.action_rate);
        let timing_steps: Vec<_> = formula
            .steps
            .iter()
            .filter_map(|step| {
                matches!(
                    step.op,
                    FormulaOp::AddedTime | FormulaOp::Increased | FormulaOp::More
                )
                .then_some(step.op)
            })
            .collect();
        let mut expected = Vec::new();
        if modern && base_ms > 0.0 {
            expected.push(FormulaOp::AddedTime);
        }
        expected.push(if more_speed == 0.0 {
            FormulaOp::Increased
        } else {
            FormulaOp::More
        });
        if total_ms > 0.0 {
            expected.push(FormulaOp::AddedTime);
        }
        assert_eq!(timing_steps, expected, "{case:?}");
    }

    // Own-base-time / NonWeaponAttack skills also scale Added Attack Time in 1.0.
    let mut non_weapon = data.clone();
    Arc::make_mut(&mut non_weapon.constants).poe_1_0_enemy_rules = true;
    non_weapon
        .granted_effects
        .get_mut(SKILL)
        .unwrap()
        .skill_types
        .push("NonWeaponAttack".into());
    for row in non_weapon.granted_effect_levels.get_mut(SKILL).unwrap() {
        row.attack_speed_multiplier = None;
        row.attack_time_ms = None;
    }
    non_weapon.granted_effects.get_mut(SKILL).unwrap().cast_time = Some(1000);
    non_weapon.skill_stat_sets.get_mut(SKILL).unwrap().sets[0]
        .constant_stats
        .retain(|row| ![BASE_TIME, TOTAL_TIME, MORE_SPEED].contains(&row.stat.as_str()));
    non_weapon.skill_stat_sets.get_mut(SKILL).unwrap().sets[0]
        .constant_stats
        .push(SkillDamageStat {
            stat: BASE_TIME.into(),
            value: 400.0,
        });
    let session = calculate_with_data_session(
        &build,
        &non_weapon,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec!["100% increased Attack Speed".into()],
            ..Default::default()
        },
    )
    .unwrap();
    // Base 1.0s (cast_time overrides weapon) + 0.4s added, / (1 + 1.0) = 0.7s -> ~1.42857/s.
    assert!(
        (session.output().action_rate - 1.0 / 0.7).abs() < 1e-6,
        "NonWeaponAttack added attack time rate: {}",
        session.output().action_rate
    );
}
