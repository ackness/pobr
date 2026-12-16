//! Channel cycles use the selected stat set, not an implicit perfect release.
use pobr_build::{
    Build, BuildConfig, BuildData, CharacterIdentity, DataOrchestratorOptions, SocketGroup,
    calculate_with_data_session,
};
use pobr_data::item::{EquipmentSlot, Item, ItemBaseId, ItemRarity, RolledDefence};
use pobr_rules::session::{CalculationSession, CompletedCalculationSession};

use crate::test_data as data;

fn calculate(
    data: &BuildData,
    skill: &str,
    set: u32,
    stages: Option<f64>,
    speed: bool,
) -> CompletedCalculationSession {
    let weapon = match skill {
        "SuperchargedSlamPlayer" => "Felled Greatclub",
        "PerfectStrikePlayer" => "Wooden Club",
        "GatheringStormPlayer" => "Wrapped Quarterstaff",
        _ => "Crude Bow",
    };
    let mut config = BuildConfig::new();
    if let Some(stages) = stages {
        config = config.with_multiplier("ChannelStages", stages);
    }
    let build = Build::new()
        .with_config(config)
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Witch".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(SocketGroup::new().with_gem_skill_stat_set(skill, 20, set))
        .set_item(
            EquipmentSlot::Weapon1,
            Item {
                base: ItemBaseId::from(weapon),
                rarity: ItemRarity::Normal,
                quality: 0,
                corrupted: false,
                implicit_texts: vec![],
                modifier_texts: vec![],
                enchant_texts: vec![],
                rolled_defence: RolledDefence::default(),
                socketed: vec![],
                parsed_stats: vec![],
                mod_line_meta: Vec::new(),
            },
        );
    let options = DataOrchestratorOptions {
        extra_modifier_texts: if speed {
            vec![
                "100% increased Attack Speed".into(),
                "50% increased Action Speed".into(),
            ]
        } else {
            vec![]
        },
        ..Default::default()
    };
    calculate_with_data_session(&build, data, &options).unwrap()
}

#[test]
fn detonating_arrow_defaults_to_max_stages_and_shares_the_count_with_damage() {
    let data = data();
    let default = calculate(&data, "DetonatingArrowPlayer", 1, None, false);
    let one = calculate(&data, "DetonatingArrowPlayer", 1, Some(1.0), false);
    let bounded = calculate(&data, "DetonatingArrowPlayer", 1, Some(20.0), false);
    let cycle = default.channel().unwrap();
    assert_eq!(cycle.stages, 4.0);
    assert!(cycle.default_stages);
    assert!((cycle.cycle_time - 4.0 * cycle.attack_time).abs() < 1e-9);
    assert_eq!(default.output().dps, bounded.output().dps);
    let fire = |session: &CalculationSession| {
        session
            .output()
            .damage_components
            .iter()
            .find(|part| part.damage_type == pobr_data::prelude::DamageType::Fire)
            .unwrap()
            .avg()
    };
    assert!((fire(&default) / fire(&one) - 4.0).abs() < 1e-6);
    assert!((default.output().action_rate * 4.0 - one.output().action_rate).abs() < 1e-6);
    let formula = default.stat_formula("ActionRate").unwrap();
    for op in [
        "channel_maximum_stages",
        "channel_default_stages",
        "channel_stages",
        "channel_time",
        "channel_release",
    ] {
        assert!(
            formula.steps.iter().any(|step| step.op.as_str() == op),
            "{op}"
        );
    }
}

#[test]
fn supercharged_slam_has_immutable_attack_time_and_one_aftershock_per_stage() {
    let data = data();
    let full = calculate(&data, "SuperchargedSlamPlayer", 1, None, false);
    let fast = calculate(&data, "SuperchargedSlamPlayer", 1, None, true);
    let one = calculate(&data, "SuperchargedSlamPlayer", 1, Some(1.0), false);
    let aftershocks = calculate(&data, "SuperchargedSlamPlayer", 2, None, false);
    assert_eq!(full.output().action_rate, fast.output().action_rate);
    let cycle = full.channel().unwrap();
    assert_eq!(cycle.attack_time, 0.85);
    assert!((cycle.cycle_time - 3.55).abs() < 1e-9);
    assert!((full.output().total_hit_avg / one.output().total_hit_avg - 2.2 / 1.4).abs() < 1e-6);
    // Same per-hit damage: impact + 3 Aftershocks versus 3 Aftershocks alone.
    assert!((full.output().total_hit_avg - aftershocks.output().total_hit_avg).abs() < 1e-6);
    assert!((full.output().dps / aftershocks.output().dps - 4.0 / 3.0).abs() < 1e-6);
}

#[test]
fn perfect_timing_keeps_selected_damage_and_uses_the_documented_fallback_time() {
    let data = data();
    for (skill, start, release) in [
        ("PerfectStrikePlayer", 0.5, 0.35),
        ("GatheringStormPlayer", 0.5, 0.85),
        ("SnipePlayer", 0.16, 1.33),
    ] {
        let normal = calculate(&data, skill, 1, None, false);
        let perfect = calculate(&data, skill, 2, None, false);
        let cycle = normal.channel().unwrap();
        assert_eq!(cycle, perfect.channel().unwrap());
        assert!(
            (cycle.start_lock - start * cycle.attack_time).abs() < 1e-9,
            "{skill}"
        );
        assert!(
            (cycle.release_time - release * cycle.attack_time).abs() < 1e-9,
            "{skill}"
        );
        assert!(
            perfect.output().total_hit_avg > normal.output().total_hit_avg,
            "{skill}"
        );
        assert!((normal.output().action_rate - 1.0 / cycle.cycle_time).abs() < 1e-6);
    }
}

fn channel_build_with_support(
    skill: &str,
    support: Option<&str>,
    stages: Option<f64>,
    channelling_seconds: Option<f64>,
) -> Build {
    let mut config = BuildConfig::new();
    if let Some(stages) = stages {
        config = config.with_multiplier("ChannelStages", stages);
    }
    if let Some(seconds) = channelling_seconds {
        config.raw_inputs.values.insert(
            "multiplierChannelling".into(),
            pobr_rules::rules::config_interpreter::ConfigInputValue::Number(seconds),
        );
    }
    let mut group = SocketGroup::new().with_gem_skill(skill, 20);
    if let Some(support) = support {
        group = group.with_gem_skill(support, 1);
    }
    let item = |base: &str| Item {
        base: ItemBaseId::from(base),
        rarity: ItemRarity::Normal,
        quality: 0,
        corrupted: false,
        implicit_texts: vec![],
        modifier_texts: vec![],
        enchant_texts: vec![],
        rolled_defence: RolledDefence::default(),
        socketed: vec![],
        parsed_stats: vec![],
        mod_line_meta: Vec::new(),
    };
    let mut build = Build::new()
        .with_config(config)
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Witch".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(group);
    match skill {
        "SuperchargedSlamPlayer" => {
            build = build.set_item(EquipmentSlot::Weapon1, item("Felled Greatclub"))
        }
        "PerfectStrikePlayer" => {
            build = build.set_item(EquipmentSlot::Weapon1, item("Wooden Club"))
        }
        "GatheringStormPlayer" | "ArcticCyclonePlayer" => {
            build = build.set_item(EquipmentSlot::Weapon1, item("Wrapped Quarterstaff"));
        }
        "SnipePlayer" | "DetonatingArrowPlayer" => {
            build = build.set_item(EquipmentSlot::Weapon1, item("Crude Bow"));
        }
        "ShieldChargePlayer" => {
            let mut shield = item("Splintered Tower Shield");
            shield.rolled_defence.armour = Some(100.0);
            build = build.set_item(EquipmentSlot::Weapon2, shield);
        }
        _ => {}
    }
    build
}

#[test]
fn burgeon_scales_all_modelled_channel_cycle_skills_and_respects_cap() {
    let data = data();
    let cases = [
        ("SuperchargedSlamPlayer", Some(1.0), false),
        ("SuperchargedSlamPlayer", None, false),
        ("DetonatingArrowPlayer", Some(1.0), false),
        ("DetonatingArrowPlayer", None, false),
        ("SnipePlayer", None, false),
        ("PerfectStrikePlayer", None, false),
        ("PerfectStrikePlayer", None, true),
        ("GatheringStormPlayer", None, false),
        ("ShieldChargePlayer", None, false),
    ];
    for (skill, stages, fast) in cases {
        let mut extra = vec!["Adds 1000 to 1000 Physical Damage to Attacks".into()];
        if fast {
            extra.push("100% increased Attack Speed".into());
        }
        let options = DataOrchestratorOptions {
            extra_modifier_texts: extra,
            ..Default::default()
        };
        let plain_build = channel_build_with_support(skill, None, stages, None);
        let plain = calculate_with_data_session(&plain_build, data, &options).unwrap();
        let cycle = plain.channel().expect(skill);
        assert!(cycle.channel_time > 0.0, "{skill}");

        let (plain_scope_cfg, _) = pobr_calc::calc::perform::main_hand_scope(plain.env())
            .unwrap_or_else(|| {
                (
                    plain.config().clone(),
                    pobr_calc::calc::perform::player_input(plain.env()),
                )
            });
        let plain_hit_cfg = plain_scope_cfg.clone().with_keyword_flags(
            plain_scope_cfg.keyword_flags | pobr_data::prelude::KeywordFlags::HIT,
        );
        let plain_more = plain
            .env()
            .player
            .mod_db
            .more_by_name(&plain_hit_cfg, &["Damage"]);

        for (support, per_sec) in [
            ("SupportBurgeonPlayer", 10.0_f64),
            ("SupportBurgeonPlayerTwo", 20.0_f64),
        ] {
            let sup_build = channel_build_with_support(skill, Some(support), stages, None);
            let supported = calculate_with_data_session(&sup_build, data, &options).unwrap();
            let ms = (cycle.channel_time * 1000.0 + 0.0001).floor();
            let expected_more = ((per_sec / 1000.0) * ms).min(40.0);
            let expected_factor =
                (plain_more * (1.0 + expected_more / 100.0) * 100.0).round() / 100.0 / plain_more;
            let (scope_cfg, _) = pobr_calc::calc::perform::main_hand_scope(supported.env())
                .unwrap_or_else(|| {
                    (
                        supported.config().clone(),
                        pobr_calc::calc::perform::player_input(supported.env()),
                    )
                });
            let burgeon_source =
                format!("{support}.support_chanelling_damage_+%_final_per_second_channelling");
            let modifiers = supported.env().player.mod_db.contributions(
                pobr_data::modifier::ModType::More,
                &scope_cfg,
                &["Damage".into()],
            );
            assert!(
                modifiers.iter().any(|row| {
                    (row.value - expected_more).abs() < 1e-9
                        && row
                            .origin
                            .as_ref()
                            .is_some_and(|origin| origin.source_id.id == burgeon_source)
                }),
                "{skill} + {support}: expected exact Burgeon MORE {expected_more}, got {:?}",
                modifiers
                    .iter()
                    .map(|r| (r.value, r.origin.as_ref().map(|o| o.source_id.id.as_str())))
                    .collect::<Vec<_>>()
            );
            assert!(
                (supported.output().total_hit_avg / plain.output().total_hit_avg - expected_factor)
                    .abs()
                    < 1e-4,
                "{skill} + {support} (stages={stages:?}, fast={fast}): channel_time={}, expected={expected_factor}, got={}",
                cycle.channel_time,
                supported.output().total_hit_avg / plain.output().total_hit_avg,
            );
            assert!(
                !supported
                    .unsupported_modifier_texts()
                    .iter()
                    .any(|line| line.contains("SupportBurgeon")),
                "{skill} + {support} must not report missing channel duration"
            );
            let diag = pobr_build::diagnose(&sup_build, data, &options).unwrap();
            let ctx = pobr_build::api::config_context::collect(&sup_build, data, &diag.session);
            assert_ne!(
                ctx.predicates["if_mult"]
                    .get("ChannellingTime")
                    .copied()
                    .flatten(),
                Some(true),
                "{skill} + {support} has a modelled cycle and must not ask for ChannellingTime"
            );
        }
    }
}

#[test]
fn burgeon_on_continuous_channel_reports_limitation_and_uses_configured_duration() {
    let data = data();
    // `multiplierChannelling` is a "When In Combat" option (`Condition:Combat`),
    // active in effective calculation mode.
    let options = DataOrchestratorOptions {
        mode_effective: true,
        ..Default::default()
    };
    for skill in ["IncineratePlayer", "BonestormPlayer", "ArcticCyclonePlayer"] {
        let plain_build = channel_build_with_support(skill, None, None, None);
        let plain = calculate_with_data_session(&plain_build, data, &options).unwrap();
        assert!(plain.output().total_hit_avg > 0.0, "{skill}");

        // Unconfigured: must not invent uptime, must report limitation, and
        // must expose `multiplierChannelling` (`if_mult: ChannellingTime`).
        let unconfigured_build =
            channel_build_with_support(skill, Some("SupportBurgeonPlayerTwo"), None, None);
        let unconfigured =
            calculate_with_data_session(&unconfigured_build, data, &options).unwrap();
        assert_eq!(
            unconfigured.output().total_hit_avg,
            plain.output().total_hit_avg,
            "{skill}: unconfigured Burgeon must not invent channel time"
        );
        assert!(
            unconfigured
                .unsupported_modifier_texts()
                .iter()
                .any(|line| line.contains("SupportBurgeon")
                    && line.contains("multiplierChannelling")),
            "{skill}: expected Burgeon missing-duration limitation, got {:?}",
            unconfigured.unsupported_modifier_texts()
        );
        let diag = pobr_build::diagnose(&unconfigured_build, data, &options).unwrap();
        let ctx =
            pobr_build::api::config_context::collect(&unconfigured_build, data, &diag.session);
        assert_eq!(
            ctx.predicates["if_mult"]["ChannellingTime"],
            Some(true),
            "{skill}: unconfigured Burgeon must expose multiplierChannelling"
        );

        // Configured duration: scales linearly and respects the 40% cap; clears limitation.
        for (support, seconds, expected_more) in [
            ("SupportBurgeonPlayer", 1.5, 15.0_f64),
            ("SupportBurgeonPlayerTwo", 1.5, 30.0_f64),
            ("SupportBurgeonPlayerTwo", 3.0, 40.0_f64),
        ] {
            let factor = 1.0 + expected_more / 100.0;
            let configured_build =
                channel_build_with_support(skill, Some(support), None, Some(seconds));
            let configured =
                calculate_with_data_session(&configured_build, data, &options).unwrap();
            let (scope_cfg, _) = pobr_calc::calc::perform::main_hand_scope(configured.env())
                .unwrap_or_else(|| {
                    (
                        configured.config().clone(),
                        pobr_calc::calc::perform::player_input(configured.env()),
                    )
                });
            let burgeon_source =
                format!("{support}.support_chanelling_damage_+%_final_per_second_channelling");
            let modifiers = configured.env().player.mod_db.contributions(
                pobr_data::modifier::ModType::More,
                &scope_cfg,
                &["Damage".into()],
            );
            assert!(
                modifiers.iter().any(|row| {
                    (row.value - expected_more).abs() < 1e-9
                        && row
                            .origin
                            .as_ref()
                            .is_some_and(|origin| origin.source_id.id == burgeon_source)
                }),
                "{skill} + {support} @ {seconds}s: expected exact Burgeon MORE {expected_more}"
            );
            assert!(
                (configured.output().total_hit_avg / plain.output().total_hit_avg - factor).abs()
                    < 2e-3,
                "{skill} + {support} @ {seconds}s: expected {factor}, got {}",
                configured.output().total_hit_avg / plain.output().total_hit_avg
            );
            assert!(
                !configured
                    .unsupported_modifier_texts()
                    .iter()
                    .any(|line| line.contains("SupportBurgeon")),
                "{skill} + {support} @ {seconds}s must clear missing-duration limitation"
            );
        }
    }
}
