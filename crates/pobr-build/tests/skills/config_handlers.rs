//! Config inputs must reach calculations, not only appear in a registry.

use pobr_build::SessionDetailExt;
use pobr_build::{BuildData, DataOrchestratorOptions, calculate_with_data, parse_build};
use pobr_calc::calc::OutputTable;
use pobr_gamedata::{data_version, repo_data_root};

use crate::test_data as data;

fn calculate(data: &BuildData, config: &str, effective: bool, extra: &[&str]) -> OutputTable {
    let xml = format!(
        r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="ArmourBreakerPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Test Mace
Wooden Club
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Config>{config}</Config></PathOfBuilding2>"#
    );
    let build = parse_build(&xml).unwrap();
    calculate_with_data(
        &build,
        data,
        &DataOrchestratorOptions {
            mode_effective: effective,
            extra_modifier_texts: extra.iter().map(|text| text.to_string()).collect(),
            ..Default::default()
        },
    )
    .unwrap()
}

#[test]
fn armour_break_config_changes_physical_damage_and_respects_the_effective_view() {
    let data = data();
    let enabled = r#"<Input name="conditionEnemyArmourBroken" boolean="true"/>"#;
    let partial = format!(r#"{enabled}<Input name="multiplierArmourBreak" number="100"/>"#);
    let modifiers = [
        "Never deal Critical Hits",
        "Hits can't be Evaded",
        "Adds 1000 to 1000 Physical Damage to Attacks",
    ];
    let intact = calculate(&data, "", true, &modifiers);
    let full = calculate(&data, enabled, true, &modifiers);
    let partly_broken = calculate(&data, &partial, true, &modifiers);
    assert!(intact.dps > 0.0);
    assert!(full.dps > partly_broken.dps && partly_broken.dps > intact.dps);
    // With no other mitigation, removing all Armour restores the raw hit.
    assert!(
        (full.total_hit_avg
            - full
                .damage_components
                .iter()
                .map(|c| (c.min + c.max) / 2.0)
                .sum::<f64>())
        .abs()
            < 1e-9
    );
    let panel = calculate(&data, "", false, &modifiers);
    assert_eq!(calculate(&data, enabled, false, &modifiers).dps, panel.dps);
    assert_eq!(calculate(&data, &partial, false, &modifiers).dps, panel.dps);
    // A stale numeric field does not enable the unchecked debuff.
    assert_eq!(
        calculate(
            &data,
            r#"<Input name="multiplierArmourBreak" number="100"/>"#,
            true,
            &modifiers
        )
        .dps,
        intact.dps
    );
}

fn config_for_patch(patch: &str) -> (BuildData, Vec<serde_json::Value>) {
    use pobr_gamedata::{GameData, ruleset::ConfigCatalog};
    use std::{collections::BTreeMap, sync::Arc};
    let mut data = data().clone();
    let rows = include_bytes!("../../../../rules/engine/overlay/config_options.json");
    let game = GameData::from_memory(BTreeMap::from([
        ("manifest.json".into(), serde_json::to_vec(&serde_json::json!({"schema_version":2, "poe_version":patch, "languages":[], "domains":{"base":[], "overlay":[]}})).unwrap()),
        ("overlay/config_options.json".into(), rows.to_vec()),
        ("base/active_skill_types.json".into(), std::fs::read(pobr_gamedata::current_data_dir().join("base/active_skill_types.json")).unwrap()),
        ("base/monster_scaling.json".into(), serde_json::to_vec(&data.constants.monster_scaling).unwrap()),
    ]));
    let constants = pobr_build::load_runtime_constants(&game).unwrap();
    Arc::make_mut(&mut data.constants).poe_1_0_enemy_rules = constants.poe_1_0_enemy_rules;
    data.config_catalog = Some(Arc::new(ConfigCatalog::new(
        game.config_options().unwrap().options,
    )));
    (data, game.effective_config_rows().unwrap())
}

#[test]
fn frostfire_uses_explicit_freezes_for_one_ignite_only() {
    use pobr_data::catalog::SkillDamageStat;

    const SUPPORT: &str = "SupportFrostfirePlayer";
    const INPUT: &str = "frostfireFreezesConsumed";
    let (mut modern, modern_options) = config_for_patch("1.0.0");
    let (old, old_options) = config_for_patch("0.5.5.10");
    assert!(modern_options.iter().any(|r| r["var"] == INPUT));
    assert!(!old_options.iter().any(|r| r["var"] == INPUT));

    let snapshot = modern.skill_stat_sets.get(SUPPORT).unwrap();
    let set = &snapshot.sets[0];
    assert!(
        set.constant_stats.iter().any(|row| {
            row.stat == "ignite_effect_+%_final_against_frozen_enemies"
                && (row.value - 25.0).abs() < 1e-9
        }),
        "expected native 1.0 base frozen ignite stat on {SUPPORT}"
    );
    assert!(
        set.constant_stats.iter().any(|row| {
            row.stat == "support_frostfire_ignite_effect_+%_final_per_freeze_consumption"
                && (row.value - 25.0).abs() < 1e-9
        }),
        "expected native 1.0 per-freeze-consumption stat on {SUPPORT}"
    );
    assert!(set.implicit_stats.iter().any(|s| s == "never_freeze"));
    assert!(
        set.implicit_stats
            .iter()
            .any(|s| s == "consume_all_freeze_on_ignite")
    );

    let run = |data: &BuildData, skill: &str, supported, frozen, effective, enemy, count: &str| {
        let count = if count.is_empty() {
            String::new()
        } else {
            format!(r#"<Input name="{INPUT}" {count}/>"#)
        };
        let build = parse_build(&format!(r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="{skill}" level="20" enabled="true"/><Gem skillId="{SUPPORT}" level="1" enabled="{supported}"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Wooden Club
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Config><Input name="enemyIsBoss" string="{enemy}"/><Input name="conditionEnemyFrozen" boolean="{frozen}"/>{count}</Config>
</PathOfBuilding2>"#)).unwrap();
        pobr_build::calculate_with_data_session(
            &build,
            data,
            &DataOrchestratorOptions {
                mode_effective: effective,
                extra_modifier_texts: [
                    "Adds 100 to 100 Fire Damage to Attacks",
                    "100% chance to Ignite",
                    "100% chance to Poison on Hit",
                    "100% chance to inflict Bleeding on Hit",
                ]
                .map(str::to_owned)
                .into(),
                ..Default::default()
            },
        )
        .unwrap()
    };
    let armor_breaker = "ArmourBreakerPlayer";
    let compare = |base: &OutputTable, changed: &OutputTable, factor: f64| {
        assert!(base.ignite_dps > 0.0);
        assert!(
            (changed.ignite_dps / base.ignite_dps - factor).abs() < 1e-6,
            "expected ignite factor {factor}, got {} (base={}, changed={})",
            changed.ignite_dps / base.ignite_dps,
            base.ignite_dps,
            changed.ignite_dps
        );
        assert_eq!(changed.total_hit_avg, base.total_hit_avg);
        assert_eq!(changed.poison_dps, base.poison_dps);
        assert_eq!(changed.bleed_dps, base.bleed_dps);
    };
    let six = r#"number="6""#;
    for enemy in ["None", "Pinnacle"] {
        let baseline = run(&modern, armor_breaker, true, true, true, enemy, "");
        assert!(baseline.output().poison_dps > 0.0 && baseline.output().bleed_dps > 0.0);
        let bare = run(&modern, armor_breaker, false, true, true, enemy, "");
        compare(bare.output(), baseline.output(), 1.0);
        for (count, factor) in [
            (r#"number="0""#, 1.0),
            (r#"number="-1""#, 1.0),
            (r#"number="1.5""#, 1.0),
            (r#"boolean="true""#, 1.0),
            (r#"number="1""#, 1.50),
            (r#"number="2""#, 1.75),
            (six, 2.75),
        ] {
            let changed = run(&modern, armor_breaker, true, true, true, enemy, count);
            compare(baseline.output(), changed.output(), factor);
        }
    }
    for (skill, supported, frozen, effective) in [
        (armor_breaker, false, true, true),
        (armor_breaker, true, false, true),
        (armor_breaker, true, true, false),
    ] {
        let baseline = run(&modern, skill, supported, frozen, effective, "None", "");
        let changed = run(&modern, skill, supported, frozen, effective, "None", six);
        compare(baseline.output(), changed.output(), 1.0);
    }
    // The enabled support cannot override a host's native Freeze consumption gate.
    modern
        .granted_effects
        .get_mut(armor_breaker)
        .unwrap()
        .skill_types
        .push("SkillConsumesIgnite".into());
    let excluded = run(&modern, armor_breaker, true, true, true, "None", six);
    let baseline = run(&modern, armor_breaker, false, true, true, "None", "");
    compare(baseline.output(), excluded.output(), 1.0);
    modern
        .granted_effects
        .get_mut(armor_breaker)
        .unwrap()
        .skill_types
        .pop();

    let legacy = run(&old, armor_breaker, true, true, true, "None", "");
    let ignored = run(&old, armor_breaker, true, true, true, "None", six);
    compare(legacy.output(), ignored.output(), 1.0);

    // Native 1.0 layout reports zero unsupported limits, applies CannotFreeze,
    // and exposes `frostfireFreezesConsumed` via `FrostfireIgniteBonusUnits`.
    let active_build = parse_build(&format!(r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="{armor_breaker}" level="20" enabled="true"/><Gem skillId="{SUPPORT}" level="1" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Wooden Club
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Config><Input name="enemyIsBoss" string="None"/><Input name="conditionEnemyFrozen" boolean="true"/><Input name="{INPUT}" number="1"/></Config>
</PathOfBuilding2>"#)).unwrap();
    let diag = pobr_build::diagnose(
        &active_build,
        &modern,
        &DataOrchestratorOptions {
            mode_effective: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        diag.session.unsupported_modifier_texts().is_empty(),
        "native 1.0 Frostfire must not emit unsupported limits: {:?}",
        diag.session.unsupported_modifier_texts()
    );
    assert!(diag.session.has_flag("CannotFreeze"));
    let ctx = pobr_build::api::config_context::collect(&active_build, &modern, &diag.session);
    assert_eq!(
        ctx.predicates["if_mult"]["FrostfireIgniteBonusUnits"],
        Some(true)
    );

    // Native rules follow the actual game-data values rather than hardcoded 25%,
    // and compose cleanly with additional mapped Ignite modifiers.
    for row in &mut modern.skill_stat_sets.get_mut(SUPPORT).unwrap().sets[0].constant_stats {
        if matches!(
            row.stat.as_str(),
            "ignite_effect_+%_final_against_frozen_enemies"
                | "support_frostfire_ignite_effect_+%_final_per_freeze_consumption"
        ) {
            row.value = 30.0;
        }
    }
    let scaled_one = run(
        &modern,
        armor_breaker,
        true,
        true,
        true,
        "None",
        r#"number="1""#,
    );
    compare(baseline.output(), scaled_one.output(), 1.60);
    modern.skill_stat_sets.get_mut(SUPPORT).unwrap().sets[0]
        .constant_stats
        .push(SkillDamageStat {
            stat: "active_skill_ignite_effect_+%_final".into(),
            value: 40.0,
        });
    let composed = run(
        &modern,
        armor_breaker,
        true,
        true,
        true,
        "None",
        r#"number="1""#,
    );
    compare(baseline.output(), composed.output(), 1.60 * 1.40);
}

#[test]
fn critical_weakness_follows_the_pack_not_the_imported_build() {
    for (patch, modern) in [("0.5.5.10", false), ("1.0.0.1", true)] {
        let (data, options) = config_for_patch(patch);
        assert_eq!(data.constants.poe_1_0_enemy_rules, modern);
        let shown = options
            .iter()
            .find(|r| r["var"] == "enemyCriticalWeaknessStacks")
            .unwrap();
        assert_eq!(
            shown["default"]["placeholder_number"].as_f64(),
            Some(if modern { 10.0 } else { 20.0 })
        );
        let lines = [
            "Base Critical Hit Chance for Attacks with Weapons is 10%",
            "200% increased Critical Hit Chance",
        ];
        for (enabled, stacks, old, new) in [
            (false, Some(2), 30.0, 30.0),
            (true, Some(0), 30.0, 30.0),
            (true, Some(2), 33.0, 32.0),
            (true, Some(30), 60.0, 40.0),
            (true, None, 60.0, 40.0),
        ] {
            let mut config =
                format!(r#"<Input name="conditionEnemyCriticalWeakness" boolean="{enabled}"/>"#);
            if let Some(n) = stacks {
                config.push_str(&format!(
                    r#"<Input name="enemyCriticalWeaknessStacks" number="{n}"/>"#
                ));
            }
            // Before the attack's independent accuracy confirmation roll.
            let actual = calculate(&data, &config, true, &lines).pre_effective_crit_chance * 100.0;
            assert!(
                (actual - if modern { new } else { old }).abs() < 1e-8,
                "{patch}, {config}: {actual}"
            );
            assert!((calculate(&data, &config, false, &lines).crit_chance - 0.30).abs() < 1e-8);
        }
    }
}

#[test]
fn blind_effect_override_scales_the_enemy_ratings() {
    let data = data();
    let enabled = r#"<Input name="conditionEnemyBlinded" boolean="true"/>"#;
    let at_half = format!(r#"{enabled}<Input name="overrideBuffBlinded" number="50"/>"#);
    let at_max = format!(r#"{enabled}<Input name="overrideBuffBlinded" number="1000"/>"#);
    let plain = calculate(&data, "", true, &[]);
    let half = calculate(&data, &at_half, true, &[]);
    let full = calculate(&data, enabled, true, &[]);
    assert!(half.hit_chance > plain.hit_chance && half.hit_chance < full.hit_chance);
    assert_eq!(
        calculate(&data, &at_max, true, &[]).hit_chance,
        full.hit_chance
    );
    assert_eq!(
        calculate(
            &data,
            r#"<Input name="overrideBuffBlinded" number="50"/>"#,
            true,
            &[]
        )
        .hit_chance,
        plain.hit_chance
    );
}

#[test]
fn elusive_override_reaches_the_existing_buff_calculation() {
    let data = data();
    let enabled = r#"<Input name="buffElusive" boolean="true"/>"#;
    let extra = ["Elusive"];
    let average = calculate(&data, enabled, true, &extra);
    let maximum = calculate(
        &data,
        &format!(r#"{enabled}<Input name="overrideBuffElusive" number="100"/>"#),
        true,
        &extra,
    );
    assert_eq!(average.avoid_all_damage_from_hits, 7.0);
    assert_eq!(maximum.avoid_all_damage_from_hits, 15.0);
}

#[test]
fn inexorable_critical_uses_the_configured_seconds_and_the_game_cap() {
    let data = data();
    let crit = |seconds: u32| {
        let xml = format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/>
<Gem skillId="SupportInevitableCriticalsPlayer" level="1" enabled="true"/></Skill></Skills>
<Config><Input name="SecondsSinceInevitableCrit" number="{seconds}"/></Config>
</PathOfBuilding2>"#
        );
        calculate_with_data(&parse_build(&xml).unwrap(), &data, &Default::default())
            .unwrap()
            .crit_chance
    };
    // support_inevitable_criticals_critical_strike_chance_+%_per_second = 10,
    // support_inevitable_criticals_critical_strike_chance_+%_cap = 100.
    let one = crit(1);
    assert!(one > 0.0);
    assert!((crit(5) / one - 1.5 / 1.1).abs() < 1e-9);
    assert!((crit(10) / one - 2.0 / 1.1).abs() < 1e-9);
    assert_eq!(crit(20), crit(10));
}

fn configured_spell(
    data: &BuildData,
    skill: &str,
    set: u32,
    input: &str,
    amount: f64,
) -> OutputTable {
    use pobr_build::{Build, CharacterIdentity, SocketGroup};
    use pobr_rules::rules::config_interpreter::ConfigInputValue;
    let mut build = Build::new()
        .with_character(CharacterIdentity {
            level: 80,
            class_name: "Witch".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(SocketGroup::new().with_gem_skill_stat_set(skill, 1, set));
    build
        .config
        .raw_inputs
        .values
        .insert(input.into(), ConfigInputValue::Number(amount));
    calculate_with_data(
        &build,
        data,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec!["Never deal Critical Hits".into()],
            ..Default::default()
        },
    )
    .unwrap()
}

#[test]
fn corrupted_blood_uses_only_life_actually_lost_to_a_later_hit() {
    let (modern, options) = config_for_patch("1.0.0");
    let (old, old_options) = config_for_patch("0.5.5.10");
    for (rows, new) in [(options, true), (old_options, false)] {
        assert_eq!(
            rows.iter().any(|r| r["var"] == "selfCorruptedBloodStored"),
            new
        );
        assert_eq!(
            rows.iter()
                .any(|r| r["var"] == "conditionCorruptingCryStages"),
            !new
        );
    }
    let hit = r#"<Input name="enemyPhysicalDamage" number="100"/><Input name="enemyFireDamage" number="0"/><Input name="enemyColdDamage" number="0"/><Input name="enemyLightningDamage" number="0"/><Input name="enemyChaosDamage" number="0"/><Input name="enemyCritChance" number="0"/>"#;
    let scenario = |data: &BuildData, stored, recovered, applied, mods: &[&str]| {
        calculate(
            data,
            &format!(
                r#"{hit}<Input name="selfCorruptedBloodStored" number="{stored}"/><Input name="selfCorruptedBloodExcessRecovery" number="{recovered}"/><Input name="incomingCorruptedBloodApplied" number="{applied}"/>"#
            ),
            true,
            mods,
        )
    };
    let plain = scenario(&modern, 0, 0, 0, &[]);
    let view = |out: &OutputTable| out.ehp_terms.unwrap().corrupted_blood;
    assert!(view(&plain).is_none());
    assert!(view(&scenario(&old, 60, 0, 0, &[])).is_none());
    for (stored, recovered, applied, mods, before, lost, extra, remaining) in [
        (60, 0, 0, &[][..], 60.0, 100.0, 60.0, 0.0),
        (60, 20, 0, &[], 40.0, 100.0, 40.0, 0.0),
        (60, 0, 30, &[], 60.0, 100.0, 0.0, 90.0),
        (
            60,
            0,
            0,
            &["+150 to maximum Energy Shield"],
            60.0,
            0.0,
            0.0,
            60.0,
        ),
        (
            60,
            0,
            30,
            &["Immune to Corrupted Blood"],
            0.0,
            100.0,
            0.0,
            0.0,
        ),
        (
            10000,
            0,
            50,
            &[],
            plain.life * 0.5,
            100.0,
            0.0,
            plain.life * 0.5,
        ),
    ] {
        let out = scenario(&modern, stored, recovered, applied, mods);
        let blood = view(&out).unwrap();
        assert_eq!(
            (
                blood.stored_before_hit,
                blood.life_lost_to_damage,
                blood.extra_life_lost,
                blood.stored_after_hit
            ),
            (before, lost, extra, remaining)
        );
        assert_eq!(out.total_build_degen, plain.total_build_degen);
        if mods.is_empty() {
            assert_eq!(out.total_ehp, plain.total_ehp);
        }
    }
}

#[test]
fn corrupted_cry_does_not_convert_legacy_dot_into_stored_life() {
    use pobr_build::{Build, SocketGroup, calculate_with_data_session};
    use pobr_data::catalog::SkillDamageStat;
    let current = data();
    for id in [
        "TriggeredCorruptingCryPlayer",
        "TriggeredCorruptingCryTwoPlayer",
        "TriggeredCorruptingCryThreePlayer",
    ] {
        // 1.0.0.1 stat sets replaced the legacy DoT with skill_corrupted_blood_amount_to_apply.
        let build = Build::new().add_socket_group(SocketGroup::new().with_gem_skill(id, 20));
        let session = calculate_with_data_session(&build, current, &Default::default()).unwrap();
        assert_eq!(session.output().skill_total_dot, 0.0, "{id} current");

        // Verify the guard against legacy 0.5 stat sets carrying physical DoT + stack count.
        let mut legacy = current.clone();
        let set = &mut legacy.skill_stat_sets.get_mut(id).unwrap().sets[0];
        set.constant_stats.push(SkillDamageStat {
            stat: "add_buff_to_target_skill_number_of_corrupted_blood_debuffs_to_inflict".into(),
            value: 1.0,
        });
        set.levels
            .iter_mut()
            .find(|row| row.gem_level == 20)
            .unwrap()
            .stats
            .push(SkillDamageStat {
                stat: "base_physical_damage_to_deal_per_minute".into(),
                value: 17217.0,
            });
        for modern in [false, true] {
            std::sync::Arc::make_mut(&mut legacy.constants).poe_1_0_enemy_rules = modern;
            let session =
                calculate_with_data_session(&build, &legacy, &Default::default()).unwrap();
            assert_eq!(
                session.output().skill_total_dot > 0.0,
                !modern,
                "{id} {modern}"
            );
            assert_eq!(
                session
                    .unsupported_modifier_texts()
                    .iter()
                    .any(|text| text.contains("1.0 stored amount")),
                modern
            );
        }
    }
}

#[test]
fn dark_pact_uses_thirteen_percent_of_the_configured_skeleton_life() {
    let data = data();
    let damage = |life| {
        configured_spell(&data, "DarkPactPlayer", 1, "darkPactSkeletonLife", life).total_hit_avg
    };
    let plain = damage(0.0);
    assert!((damage(1000.0) - plain - 130.0).abs() < 1e-9);
    assert!((damage(2000.0) - plain - 260.0).abs() < 1e-9);
    // The input is scoped to Dark Pact.
    assert_eq!(
        configured_spell(&data, "FireballPlayer", 1, "darkPactSkeletonLife", 1000.0).dps,
        configured_spell(&data, "FireballPlayer", 1, "darkPactSkeletonLife", 0.0).dps
    );
}

#[test]
fn herald_of_ash_uses_its_burning_stat_and_the_configured_overkill() {
    use pobr_data::catalog::SkillDamageStat;
    // 1.0.0.1 reworked Herald of Ash from burning DoT to an attack hit; pin the
    // legacy burning stat on a cloned pack to keep covering the hoaOverkill DoT path.
    let mut data = data().clone();
    data.skill_stat_sets
        .get_mut("HeraldOfAshPlayer")
        .unwrap()
        .sets[1]
        .levels
        .iter_mut()
        .find(|row| row.gem_level == 1)
        .unwrap()
        .stats
        .push(SkillDamageStat {
            stat: "herald_of_ash_burning_%_overkill_damage_per_minute".into(),
            value: 1000.0,
        });
    let damage = |overkill| {
        configured_spell(&data, "HeraldOfAshPlayer", 2, "hoaOverkill", overkill).skill_total_dot
    };
    // Level 1: herald_of_ash_burning_%_overkill_damage_per_minute = 1000.
    assert_eq!(damage(0.0), 0.0);
    assert!((damage(6000.0) - 1000.0).abs() < 1e-9);
    assert!((damage(12000.0) - 2000.0).abs() < 1e-9);
    assert_eq!(
        configured_spell(&data, "FireballPlayer", 1, "hoaOverkill", 6000.0).skill_total_dot,
        0.0
    );
}

#[test]
fn inexorable_critical_two_caps_both_chance_and_critical_damage_penalty() {
    use pobr_build::{Build, CharacterIdentity, SocketGroup};
    use pobr_rules::rules::config_interpreter::ConfigInputValue;
    let data = data();
    let run = |seconds| {
        let mut build = Build::new()
            .with_character(CharacterIdentity {
                level: 80,
                class_name: "Witch".into(),
                ascendancy_name: String::new(),
            })
            .add_socket_group(
                SocketGroup::new()
                    .with_gem_skill("FireballPlayer", 20)
                    .with_gem_skill("SupportInevitableCriticalsPlayerTwo", 1),
            );
        build.config.raw_inputs.values.insert(
            "SecondsSinceInevitableCrit".into(),
            ConfigInputValue::Number(seconds),
        );
        calculate_with_data(&build, &data, &Default::default()).unwrap()
    };
    let zero = run(0.0);
    let one = run(1.0);
    let cap = run(5.0);
    assert!((one.crit_chance / zero.crit_chance - 1.4).abs() < 1e-9);
    assert!((cap.crit_chance / zero.crit_chance - 3.0).abs() < 1e-9);
    assert!(((one.crit_multiplier - 1.0) / (zero.crit_multiplier - 1.0) - 0.9).abs() < 1e-9);
    assert!(((cap.crit_multiplier - 1.0) / (zero.crit_multiplier - 1.0) - 0.5).abs() < 1e-9);
    assert_eq!(run(10.0).crit_multiplier, cap.crit_multiplier);
    assert_eq!(run(10.0).crit_chance, cap.crit_chance);
}

#[test]
fn unchecking_armour_break_clears_the_imported_condition() {
    use pobr_build::{Build, CharacterIdentity, SocketGroup, calculate_with_data_session};
    use pobr_rules::rules::config_interpreter::ConfigInputValue;
    let data = data();
    let mut build = Build::new()
        .with_character(CharacterIdentity {
            level: 80,
            class_name: "Witch".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(SocketGroup::new().with_gem_skill("FireballPlayer", 20));
    build
        .config
        .conditions
        .insert("EnemyArmourBroken".into(), true);
    build.config.raw_inputs.values.insert(
        "conditionEnemyArmourBroken".into(),
        ConfigInputValue::Bool(false),
    );
    let session = calculate_with_data_session(&build, &data, &Default::default()).unwrap();
    assert!(!session.config().condition("EnemyArmourBroken"));
}

#[test]
fn configured_action_speed_slow_reads_potency_and_preserves_reference_basis() {
    let data = data();
    // Config custom modifiers are an existing input for a generic slow.
    // 50% is the game keyword's default maximum Chill magnitude; this
    // test supplies the slow directly, without assuming a Chill application.
    let config = r#"<Input name="customMods" string="50% reduced Action Speed"/>"#;
    let plain = calculate(&data, "", true, &[]);
    let slowed = calculate(&data, config, true, &[]);
    let reduced = calculate(
        &data,
        config,
        true,
        &["30% reduced Slowing Potency of Debuffs on You"],
    );
    let unaffected = calculate(&data, config, true, &["Your speed is unaffected by Slows"]);
    assert!((slowed.action_rate / plain.action_rate - 0.5).abs() < 1e-6);
    assert!((reduced.action_rate / plain.action_rate - 0.65).abs() < 1e-6);
    assert_eq!(unaffected.action_rate, plain.action_rate);
    assert_eq!(slowed.effective_movement_speed_mod, 0.5);
    assert_eq!(reduced.effective_movement_speed_mod, 0.65);
    assert_eq!(unaffected.effective_movement_speed_mod, 1.0);
}

#[test]
fn consecrated_ground_config_and_native_state_agree_without_assuming_a_source() {
    use pobr_calc::calc::MinimalInput;
    use pobr_calc::{CalcConfig, Modifier};
    use pobr_data::prelude::*;
    use pobr_rules::session::CalculationSession;
    let data = data();
    for (configured, combat) in [(false, true), (true, true), (true, false)] {
        let xml_config =
            format!(r#"<Input name="conditionOnConsecratedGround" boolean="{configured}"/>"#);
        // End-to-end config uses the normal combat view.
        if combat {
            let output = calculate(&data, &xml_config, true, &[]);
            let expected = if configured { 0.05 * output.life } else { 0.0 };
            assert!((output.life_regen - expected).abs() < 1e-8);
            assert_eq!(
                output.curse_effect_on_self,
                if configured { 50.0 } else { 100.0 }
            );
        }
        for native_flag in [false, true] {
            let mut cfg = CalcConfig::new().with_mode_combat(combat);
            cfg.track_reads();
            if !native_flag {
                cfg = cfg.with_condition("OnConsecratedGround", configured);
            }
            let mut session = CalculationSession::new(MinimalInput {
                base_life: 1000.0,
                ..Default::default()
            })
            .with_config(cfg);
            // A changed final maximum Life must be used; no flat 50-life grant.
            session.add_modifiers([
                Modifier::number("MaximumLife", ModType::Inc, 50.0),
                // The actor can be on an ally's ground. Its own ground effect
                // and ordinary buff effect cannot silently scale that ground.
                Modifier::number("ConsecratedGroundEffect", ModType::Inc, 100.0),
                Modifier::number("BuffEffect", ModType::Inc, 100.0),
            ]);
            if native_flag && configured {
                session.add_modifiers([
                    Modifier::flag("Condition:OnConsecratedGround"),
                    Modifier::flag("Condition:OnConsecratedGround"),
                ]);
            }
            session.perform_minimal().unwrap();
            assert!(
                session
                    .config()
                    .read_variables()
                    .conditions
                    .contains("OnConsecratedGround")
            );
            assert_eq!(session.output().life, 1500.0);
            assert_eq!(
                session.output().life_regen,
                if configured && combat { 75.0 } else { 0.0 }
            );
            assert_eq!(
                session.output().curse_effect_on_self,
                if configured && combat { 50.0 } else { 100.0 }
            );
            if configured && combat {
                assert!(!session.detail_sources("LifeRegen").is_empty());
                assert!(!session.detail_sources("CurseEffectOnSelf").is_empty());
            }
        }
    }
}

#[test]
fn consecrated_ground_creation_properties_are_local_even_when_the_charm_is_inactive() {
    use pobr_build::{display_catalog, display_value};
    use pobr_calc::calc::MinimalInput;
    use pobr_calc::{CalcConfig, Modifier};
    use pobr_data::{catalog::UtilityBaseStats, prelude::*};
    use pobr_rules::session::CalculationSession;
    let data = data();
    // Check our fixed creation properties against the active game snapshot,
    // not an exporter tooltip or a pinned-version path.
    let mods: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(repo_data_root().join(data_version()).join("base/mods.json"))
            .unwrap(),
    )
    .unwrap();
    let source = mods
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == "UniqueCharmCreateConsecratedGround1")
        .unwrap();
    for (id, expected) in [
        ("charm_create_consecrated_ground_when_used", 1),
        (
            "charm_create_consecrated_ground_when_used_duration_ms",
            4000,
        ),
        ("charm_create_consecrated_ground_when_used_radius", 14),
    ] {
        let stat = source["stats"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["stat_id"] == id)
            .unwrap();
        assert_eq!(stat["min"], expected);
        assert_eq!(stat["max"], expected);
    }
    for present in [false, true] {
        for active in [false, true] {
            for on_ground in [false, true] {
                let item = Item {
                    base: "Staunching Charm".into(),
                    quality: 20,
                    rarity: ItemRarity::Unique,
                    corrupted: false,
                    modifier_texts: if present {
                        vec!["Creates Consecrated Ground on use".into()]
                    } else {
                        vec![]
                    },
                    implicit_texts: vec![],
                    enchant_texts: vec![],
                    rolled_defence: RolledDefence::default(),
                    socketed: vec![],
                    parsed_stats: vec![],
                    mod_line_meta: Vec::new(),
                };
                let mut session = CalculationSession::new(MinimalInput {
                    base_life: 2000.0,
                    ..Default::default()
                })
                .with_config(
                    CalcConfig::new()
                        .with_mode_combat(true)
                        .with_condition("OnConsecratedGround", on_ground),
                );
                session.set_parser_rules(data.parser_rules.as_ref().unwrap().clone());
                // Duplicate sources must not duplicate the ground's benefit.
                for slot in ["Charm 1", "Charm 2"] {
                    session.add_utility_base(
                        slot,
                        &item,
                        &UtilityBaseStats {
                            life: 0.0,
                            mana: 0.0,
                            duration: 3.0,
                            charges_max: 40.0,
                            charges_used: 30.0,
                        },
                    );
                    if active {
                        session.add_flask_charm(slot, &item);
                    } else {
                        session.add_inactive_utility_properties(slot, &item);
                    }
                }
                session.add_modifiers([
                    Modifier::number("CharmEffect", ModType::Inc, 100.0),
                    Modifier::number("CharmDuration", ModType::Inc, 100.0),
                ]);
                session.perform_minimal().unwrap();
                assert!(
                    session.unsupported_modifier_texts().is_empty(),
                    "{:?}",
                    session.unsupported_modifier_texts()
                );
                assert_eq!(
                    session.output().life_regen,
                    if on_ground { 100.0 } else { 0.0 }
                );
                for slot in [1, 2] {
                    for (field, value, input) in [
                        (
                            "ConsecratedGroundDuration",
                            4.0,
                            "UtilityConsecratedGroundDuration",
                        ),
                        (
                            "ConsecratedGroundRadiusMetres",
                            1.4,
                            "UtilityConsecratedGroundRadiusMetres",
                        ),
                    ] {
                        let id = format!("Charm{slot}{field}");
                        let expected = if present { value } else { 0.0 };
                        assert_eq!(display_value(session.output(), &id), expected);
                        let detail = session.derived_detail(&id).unwrap();
                        assert_eq!(detail.formula, input);
                        assert_eq!(detail.inputs, vec![(input.into(), expected)]);
                        assert!(display_catalog().iter().any(|d| d.id.as_str() == id));
                    }
                }
            }
        }
    }
}

const ARSONISTS: &str = "SummonSkeletalArsonistsPlayer";
const WARRIORS: &str = "SummonSkeletalWarriorsPlayer";
/// The Skeletal Reaver can gain Rage.
const REAVERS: &str = "SummonSkeletalReaversPlayer";

/// A level 90 Witch whose main skill summons `skill`, with config `inputs`
/// and the extra player lines `texts`.
fn minion_build(
    skill: &str,
    inputs: &[(
        &str,
        pobr_rules::rules::config_interpreter::ConfigInputValue,
    )],
) -> pobr_build::Build {
    let mut build = parse_build(&format!(
        r#"<PathOfBuilding2>
<Build level="90" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="{skill}" level="20" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#
    ))
    .unwrap();
    for (name, value) in inputs {
        build
            .config
            .raw_inputs
            .values
            .insert((*name).into(), value.clone());
    }
    build
}

fn texts_options(texts: &[&str]) -> DataOrchestratorOptions {
    DataOrchestratorOptions {
        extra_modifier_texts: texts.iter().map(|text| text.to_string()).collect(),
        ..Default::default()
    }
}

fn minion_session(
    data: &BuildData,
    skill: &str,
    inputs: &[(
        &str,
        pobr_rules::rules::config_interpreter::ConfigInputValue,
    )],
    texts: &[&str],
) -> pobr_rules::session::CompletedCalculationSession {
    pobr_build::calculate_with_data_session(
        &minion_build(skill, inputs),
        data,
        &texts_options(texts),
    )
    .unwrap()
}

fn minion_with_onslaught(
    data: &BuildData,
    enabled: bool,
) -> pobr_rules::session::CompletedCalculationSession {
    use pobr_rules::rules::config_interpreter::ConfigInputValue;
    minion_session(
        data,
        ARSONISTS,
        &[("minionBuffOnslaught", ConfigInputValue::Bool(enabled))],
        &[],
    )
}

/// `(action rate, DPS)` of the first minion.
fn minion_speed_and_dps(session: &pobr_rules::session::CompletedCalculationSession) -> (f64, f64) {
    let minion = session.minion_output(0).expect("minion output");
    (minion.action_rate, minion.dps)
}

fn assert_ratio(label: &str, before: f64, after: f64, ratio: f64) {
    assert!(before > 0.0, "{label}: {before}");
    assert!(
        (after / before - ratio).abs() < 1e-6,
        "{label}: {before} -> {after}, expected x{ratio}"
    );
}

#[test]
fn minion_onslaught_config_reaches_the_minions_modifiers() {
    let data = data();
    for enabled in [false, true] {
        let session = minion_with_onslaught(data, enabled);
        let modifiers = session.minion_stat_mods(0, "Condition:Onslaught");
        let source_id = "config.minionBuffOnslaught";
        let configured: Vec<_> = modifiers
            .iter()
            .filter(|row| {
                row.modifier
                    .origin
                    .as_ref()
                    .is_some_and(|origin| origin.source_id.id == source_id)
            })
            .collect();
        assert_eq!(configured.len(), usize::from(enabled));
        if enabled {
            assert_eq!(configured[0].modifier.value.as_bool(), Some(true));
            // The option is stated in combat: the minion is in combat too.
            assert!(configured[0].active, "{:?}", configured[0]);
        }
        assert!(session.mods_named("Condition:Onslaught").is_empty());
    }
}

/// Onslaught is 20% increased Attack and Cast Speed: once, on the minion.
#[test]
fn minion_onslaught_config_increases_minion_speed_and_dps() {
    let data = data();
    let plain = minion_with_onslaught(data, false);
    let onslaught = minion_with_onslaught(data, true);
    let (before, after) = (
        minion_speed_and_dps(&plain),
        minion_speed_and_dps(&onslaught),
    );
    assert_ratio("action rate", before.0, after.0, 1.2);
    assert_ratio("DPS", before.1, after.1, 1.2);
    // The detail views rebuild the minion's context and must agree with it.
    for session in [&plain, &onslaught] {
        let formula = session.minion_stat_formula(0, "TotalDPS");
        assert!(formula.is_some(), "the minion's DPS steps match its output");
    }
}

/// How an option shows on the minion.
enum MinionOutcome {
    /// Its action rate and DPS scale by these factors.
    Scales(f64, f64),
    /// Nothing reads these of its modifiers on the minion: the ledger lists
    /// the option as unread, naming them.
    Unread(&'static [&'static str]),
    /// A state of the minion nothing in the build asks for: no effect here.
    NotAsked(&'static str),
}

/// Every option that configures the minions, with what the game gives:
/// the buffs and conditions take effect on the minion only, against a line
/// that reads them where the build has none of its own. Each charge option
/// sets `Use<Kind>Charges`, a name no calculation reads (the charge rules
/// read the `Condition:` form), so it stays unread in the ledger rather
/// than taking effect silently or wrongly. Minion Rage counts only for a
/// minion that can gain Rage, such as the Skeletal Reaver; for any other the
/// option has no effect.
#[test]
fn every_minion_config_option_takes_effect_on_the_minion_or_is_reported_unread() {
    use pobr_build::usage::{LineStatus, ModifierStatus};
    use pobr_rules::rules::config_interpreter::ConfigInputValue;

    let data = data();
    let on = |name: &'static str| (name, ConfigInputValue::Bool(true));
    let count = |name: &'static str| (name, ConfigInputValue::Number(2.0));
    let per_charge: &[&str] = &[
        "Minions deal 10% increased Damage per Power Charge",
        "Minions deal 10% increased Damage per Frenzy Charge",
        "Minions deal 10% increased Damage per Endurance Charge",
    ];
    #[rustfmt::skip]
    let cases: Vec<(&str, Vec<(&str, ConfigInputValue)>, &str, &[&str], MinionOutcome)> = vec![
        ("minionBuffOnslaught", vec![on("minionBuffOnslaught")], ARSONISTS, &[], MinionOutcome::Scales(1.2, 1.2)),
        // 30% of the Warriors' all-Physical hit as extra Chaos.
        ("minionbuffChaoticMight", vec![on("minionbuffChaoticMight")], WARRIORS, &[], MinionOutcome::Scales(1.0, 1.3)),
        ("minionbuffUnholyMight", vec![on("minionbuffUnholyMight")], WARRIORS, &[], MinionOutcome::Scales(1.0, 1.3)),
        ("minionsConditionFullLife", vec![on("minionsConditionFullLife")], ARSONISTS,
            &["Minions deal 50% increased Damage while on Full Life"], MinionOutcome::Scales(1.0, 1.5)),
        ("minionsConditionFullEnergyShield", vec![on("minionsConditionFullEnergyShield")], ARSONISTS,
            &["Minions have 10% increased Attack Speed while on Full Energy Shield"], MinionOutcome::Scales(1.1, 1.1)),
        ("minionsConditionLeechingEnergyShield", vec![on("minionsConditionLeechingEnergyShield")], ARSONISTS,
            &["Minions deal 20% increased Damage while Leeching"], MinionOutcome::Scales(1.0, 1.2)),
        ("minionsUsePowerCharges", vec![on("minionsUsePowerCharges")], ARSONISTS, per_charge,
            MinionOutcome::Unread(&["UsePowerCharges"])),
        ("minionsUseFrenzyCharges", vec![on("minionsUseFrenzyCharges")], ARSONISTS, per_charge,
            MinionOutcome::Unread(&["UseFrenzyCharges"])),
        ("minionsUseEnduranceCharges", vec![on("minionsUseEnduranceCharges")], ARSONISTS, per_charge,
            MinionOutcome::Unread(&["UseEnduranceCharges"])),
        ("minionsOverridePowerCharges", vec![on("minionsUsePowerCharges"), count("minionsOverridePowerCharges")],
            ARSONISTS, per_charge, MinionOutcome::Unread(&["PowerCharges"])),
        ("minionsOverrideFrenzyCharges", vec![on("minionsUseFrenzyCharges"), count("minionsOverrideFrenzyCharges")],
            ARSONISTS, per_charge, MinionOutcome::Unread(&["FrenzyCharges"])),
        ("minionsOverrideEnduranceCharges", vec![on("minionsUseEnduranceCharges"), count("minionsOverrideEnduranceCharges")],
            ARSONISTS, per_charge, MinionOutcome::Unread(&["EnduranceCharges"])),
        // 20 Rage: 20% more Attack damage for the Reaver.
        ("multiplierMinionRage", vec![("multiplierMinionRage", ConfigInputValue::Number(20.0))], REAVERS, &[],
            MinionOutcome::Scales(1.0, 1.2)),
        // A minion that cannot gain Rage has none: nothing asks for it.
        ("multiplierMinionRage", vec![("multiplierMinionRage", ConfigInputValue::Number(20.0))], ARSONISTS, &[],
            MinionOutcome::NotAsked("Multiplier:RageStack")),
    ];
    let options: std::collections::BTreeSet<_> = cases.iter().map(|case| case.0).collect();
    assert_eq!(options.len(), 13);
    for (option, inputs, skill, texts, outcome) in cases {
        let plain = minion_speed_and_dps(&minion_session(data, skill, &[], texts));
        let session = minion_session(data, skill, &inputs, texts);
        let configured = minion_speed_and_dps(&session);
        let build = minion_build(skill, &inputs);
        let diagnosis = pobr_build::diagnose(&build, data, &texts_options(texts)).unwrap();
        let ledger = pobr_build::usage::line_usage(&diagnosis, &build, data);
        let source_id = format!("config.{option}");
        let lines: Vec<_> = ledger
            .lines
            .iter()
            .filter(|line| line.source_id.as_deref() == Some(source_id.as_str()))
            .collect();
        assert!(!lines.is_empty(), "{option}: no ledger line");
        match outcome {
            MinionOutcome::Scales(rate, dps) => {
                assert_ratio(
                    &format!("{option} action rate"),
                    plain.0,
                    configured.0,
                    rate,
                );
                assert_ratio(&format!("{option} DPS"), plain.1, configured.1, dps);
                for line in lines {
                    assert_eq!(line.status, LineStatus::Applied, "{option}: {line:#?}");
                }
            }
            MinionOutcome::NotAsked(name) => {
                assert_eq!(configured, plain, "{option}");
                for line in &lines {
                    assert_eq!(line.status, LineStatus::NoEffect, "{option}: {line:#?}");
                    assert!(format!("{line:?}").contains(name), "{option}: {line:#?}");
                }
            }
            MinionOutcome::Unread(names) => {
                assert_eq!(configured, plain, "{option}");
                for line in &lines {
                    assert_eq!(line.status, LineStatus::Unread, "{option}: {line:#?}");
                }
                let modifiers: Vec<_> = lines.iter().flat_map(|line| &line.modifiers).collect();
                for name in names {
                    assert!(
                        modifiers.iter().any(|modifier| {
                            modifier.status == ModifierStatus::Unread
                                && modifier.reason.as_deref().is_some_and(|reason| {
                                    reason.contains("no minion's calculation reads")
                                        && reason.contains(name)
                                })
                        }),
                        "{option}: {modifiers:#?}"
                    );
                }
            }
        }
    }
}

/// The character's own state is not its minions': being on Full Life,
/// Leeching, having Onslaught, Chaotic or Unholy Might, Power Charges or
/// Rage leaves a minion's output as it was.
#[test]
fn the_characters_buffs_charges_and_conditions_do_not_reach_its_minions() {
    use pobr_rules::rules::config_interpreter::ConfigInputValue;

    let data = data();
    let texts: &[&str] = &[
        "Minions deal 50% increased Damage while on Full Life",
        "Minions deal 20% increased Damage while Leeching",
        "Minions deal 10% increased Damage per Power Charge",
    ];
    for skill in [ARSONISTS, WARRIORS] {
        let plain = minion_speed_and_dps(&minion_session(data, skill, &[], texts));
        for (option, value) in [
            ("conditionFullLife", ConfigInputValue::Bool(true)),
            ("conditionLeeching", ConfigInputValue::Bool(true)),
            ("buffOnslaught", ConfigInputValue::Bool(true)),
            ("buffChaoticMight", ConfigInputValue::Bool(true)),
            ("buffUnholyMight", ConfigInputValue::Bool(true)),
            ("usePowerCharges", ConfigInputValue::Bool(true)),
            ("multiplierRage", ConfigInputValue::Number(20.0)),
            ("conditionAffectedByArchon", ConfigInputValue::Bool(true)),
        ] {
            let session = minion_session(data, skill, &[(option, value)], texts);
            assert_eq!(minion_speed_and_dps(&session), plain, "{skill} {option}");
        }
    }
}

#[test]
fn consecrated_ground_minions_require_their_own_explicit_state() {
    let data = data();
    check_consecrated_ground_actor_scope(data);
    let mut without_catalog = data.clone();
    without_catalog.config_catalog = None;
    check_consecrated_ground_actor_scope(&without_catalog);
}

fn check_consecrated_ground_actor_scope(data: &BuildData) {
    for player_ground in [false, true] {
        for minion_ground in [false, true] {
            let xml = format!(
                r#"<PathOfBuilding2>
<Build level="90" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="SummonSkeletalArsonistsPlayer" level="20" enabled="true"/></Skill></Skills>
<Config><Input name="conditionOnConsecratedGround" boolean="{player_ground}"/>
<Input name="conditionMinionsOnConsecratedGround" boolean="{minion_ground}"/></Config>
</PathOfBuilding2>"#
            );
            let build = parse_build(&xml).unwrap();
            let session =
                pobr_build::calculate_with_data_session(&build, data, &Default::default()).unwrap();
            let output = session.output();
            assert!(
                (output.life_regen
                    - if player_ground {
                        output.life * 0.05
                    } else {
                        0.0
                    })
                .abs()
                    < 1e-8
            );
            let minion = &output.minions[0];
            assert!(
                (minion.stats["LifeRegen"]
                    - if minion_ground {
                        minion.life * 0.05
                    } else {
                        0.0
                    })
                .abs()
                    < 1e-8,
                "player={player_ground}, minion={minion_ground}: {minion:?}"
            );
            assert_eq!(
                minion.stats["CurseEffectOnSelf"],
                if minion_ground { 50.0 } else { 100.0 }
            );
            if minion_ground {
                for stat in ["LifeRegen", "CurseEffectOnSelf"] {
                    let detail =
                        pobr_build::breakdown::detail::minion_stat_detail(&session, 0, stat)
                            .unwrap();
                    assert!(!detail.breakdown.mods.is_empty());
                }
            }
        }
    }
}

#[test]
fn consecrated_ground_unchecked_config_overrides_imported_state() {
    use pobr_rules::rules::config_interpreter::ConfigInputValue;
    let data = data();
    let mut build = parse_build(
        r#"<PathOfBuilding2><Build level="80" className="Warrior"/>
<Config><Input name="conditionOnConsecratedGround" boolean="true"/></Config></PathOfBuilding2>"#,
    )
    .unwrap();
    assert_eq!(
        build.config.conditions.get("OnConsecratedGround"),
        Some(&true)
    );
    build.config.raw_inputs.values.insert(
        "conditionOnConsecratedGround".into(),
        ConfigInputValue::Bool(false),
    );
    let output = calculate_with_data(&build, &data, &Default::default()).unwrap();
    assert_eq!(output.life_regen, 0.0);
    assert_eq!(output.curse_effect_on_self, 100.0);
}

mod beira_ignited_ground {
    use super::*;
    use pobr_build::{display_catalog, display_value};
    use pobr_calc::calc::MinimalInput;
    use pobr_calc::{CalcConfig, Modifier};
    use pobr_data::{catalog::UtilityBaseStats, prelude::*};
    use pobr_rules::session::CalculationSession;

    const LINE: &str = "Creates Ignited Ground for 4 seconds when used, Igniting enemies as though dealing Fire damage equal to 500% of your maximum Life";

    fn setup(data: &BuildData, cfg: CalcConfig, present: bool, active: bool) -> CalculationSession {
        let mut cfg = cfg;
        cfg.track_reads();
        let mut session = CalculationSession::new(MinimalInput {
            base_life: 1000.0,
            base_hit_min: 10.0,
            base_hit_max: 10.0,
            base_action_rate: 1.0,
            ..Default::default()
        })
        .with_config(cfg);
        session.set_constants(data.constants.clone());
        session.set_parser_rules(data.parser_rules.as_ref().unwrap().clone());
        let item = Item {
            base: "Dousing Charm".into(),
            quality: 20,
            rarity: ItemRarity::Unique,
            corrupted: false,
            modifier_texts: if present { vec![LINE.into()] } else { vec![] },
            implicit_texts: vec![],
            enchant_texts: vec![],
            rolled_defence: RolledDefence::default(),
            socketed: vec![],
            parsed_stats: vec![],
            mod_line_meta: Vec::new(),
        };
        for slot in ["Charm 1", "Charm 2"] {
            session.add_utility_base(
                slot,
                &item,
                &UtilityBaseStats {
                    life: 0.0,
                    mana: 0.0,
                    duration: 3.0,
                    charges_max: 80.0,
                    charges_used: 60.0,
                },
            );
            if active {
                session.add_flask_charm(slot, &item);
            } else {
                session.add_inactive_utility_properties(slot, &item);
            }
        }
        session
    }

    #[test]
    fn snapshot_is_independent_of_charm_activation_and_requires_established_ignite() {
        let data = data();
        let mods: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(repo_data_root().join(data_version()).join("base/mods.json"))
                .unwrap(),
        )
        .unwrap();
        let source = mods
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == "UniqueCharmIgniteEnemiesInPresence1")
            .unwrap();
        let stat = source["stats"].as_array().unwrap().iter().find(|s|
            s["stat_id"] == "charm_ignite_ground_as_though_dealing_fire_damage_equal_to_x%_of_your_maximum_life_when_used"
        ).unwrap();
        assert_eq!(stat["min"], 500);
        assert_eq!(stat["max"], 500);
        for present in [false, true] {
            for active in [false, true] {
                for combat in [false, true] {
                    for established in [false, true] {
                        let mut s = setup(
                            &data,
                            CalcConfig::new()
                                .with_mode_combat(combat)
                                .with_condition("BeiraIgniteActive", established),
                            present,
                            active,
                        );
                        s.add_modifiers([
                            Modifier::number("MaximumLife", ModType::Inc, 50.0),
                            Modifier::number("LifeReserved", ModType::Base, 500.0),
                            Modifier::number("CharmEffect", ModType::Inc, 100.0),
                            Modifier::number("CharmDuration", ModType::Inc, 100.0),
                        ]);
                        s.perform_minimal().unwrap();
                        assert!(s.unsupported_modifier_texts().is_empty());
                        assert_eq!(s.output().life, 1500.0);
                        assert!(s.output().life_unreserved < s.output().life);
                        assert!(
                            s.config()
                                .read_variables()
                                .conditions
                                .contains("BeiraIgniteActive")
                        );
                        let expected = if present { 1500.0 } else { 0.0 };
                        for slot in [1, 2] {
                            for (field, value) in [
                                ("IgnitedGroundDuration", 4.0),
                                ("IgnitedGroundRadiusMetres", 2.0),
                                ("IgnitedGroundSourceDamage", 7500.0),
                                ("IgnitedGroundIgniteDPS", 1500.0),
                                ("IgnitedGroundIgniteDuration", 5.0),
                            ] {
                                let id = format!("Charm{slot}{field}");
                                assert_eq!(
                                    display_value(s.output(), &id),
                                    if present { value } else { 0.0 },
                                    "{id}"
                                );
                                assert!(s.derived_detail(&id).is_some());
                                assert!(display_catalog().iter().any(|d| d.id.as_str() == id));
                                assert_eq!(
                                    pobr_build::breakdown::detail::detail_kind(&id),
                                    pobr_build::breakdown::detail::DetailKind::Derived
                                );
                            }
                        }
                        let current = if established && combat { expected } else { 0.0 };
                        assert_eq!(display_value(s.output(), "BeiraIgniteDPS"), current);
                        assert_eq!(display_value(s.output(), "CombinedIgniteDPS"), current);
                        assert_eq!(s.output().combined_dps, s.output().dps + current);
                        // Local scope must not rewrite the selected skill's enemy state.
                        assert!(!s.config().condition("EnemyIgnited"));
                    }
                }
            }
        }
    }

    #[test]
    fn absent_ground_source_does_not_consume_global_ignite_inputs() {
        let data = data();
        for present in [false, true] {
            let mut s = setup(
                &data,
                CalcConfig::new().with_mode_combat(true),
                present,
                false,
            );
            s.add_modifiers([Modifier::number("IgniteFaster", ModType::Inc, 25.0)]);
            s.track_modifier_reads();
            s.perform_minimal().unwrap();
            assert_eq!(
                s.mod_db()
                    .read_names()
                    .contains(&ModName::from("IgniteFaster")),
                present
            );
            assert_eq!(
                display_value(s.output(), "Charm1IgnitedGroundIgniteDPS"),
                if present { 1250.0 } else { 0.0 }
            );
            assert_eq!(display_value(s.output(), "BeiraIgniteDPS"), 0.0);
        }
    }

    #[test]
    fn non_hit_scope_uses_global_ignite_scaling_and_enemy_mitigation_only() {
        let data = data();
        let cfg = CalcConfig::new()
            .with_mode_combat(true)
            .with_mode_effective(true)
            .with_condition("BeiraIgniteActive", true)
            .with_condition("CriticalStrike", true);
        let mut s = setup(&data, cfg.clone(), true, true);
        s.add_modifiers([
            Modifier::number("AilmentMagnitude", ModType::Inc, 50.0),
            Modifier::number("IgniteFaster", ModType::Inc, 25.0),
            Modifier::number("IgniteDuration", ModType::Inc, 50.0),
            Modifier::number("FirePenetration", ModType::Base, 100.0),
            Modifier::number("Damage", ModType::Inc, 900.0),
            Modifier::number("AilmentMagnitude", ModType::More, 900.0).with_flags(ModFlags::ATTACK),
            Modifier::number("AilmentMagnitude", ModType::More, 900.0).with_flags(ModFlags::SPELL),
            Modifier::number("AilmentMagnitude", ModType::More, 900.0)
                .with_tag(pobr_calc::ModTag::condition("CriticalStrike", false)),
            Modifier::number("AilmentMagnitude", ModType::More, 900.0).with_origin(
                ModifierSource::new(SourceId::new(SourceKind::SupportGem, "test.support")),
            ),
            Modifier::flag("CannotIgnite").with_origin(ModifierSource::new(SourceId::new(
                SourceKind::SkillGem,
                "test.skill",
            ))),
        ]);
        s.add_enemy_modifiers([
            Modifier::number("FireResist", ModType::Base, 50.0),
            Modifier::number("FireDamageTaken", ModType::Inc, 20.0),
        ]);
        s.perform_minimal().unwrap();
        // 1000 Life * 500% * 20% Ignite * 1.5 magnitude * 1.25 rate * .5 resist * 1.2 taken.
        assert_eq!(display_value(s.output(), "BeiraIgniteDPS"), 1125.0);
        assert_eq!(
            display_value(s.output(), "Charm1IgnitedGroundIgniteDuration"),
            6.0
        );
        let detail = s.derived_detail("Charm1IgnitedGroundIgniteDPS").unwrap();
        let input = |name: &str| detail.inputs.iter().find(|(key, _)| key == name).unwrap().1;
        let expected = input("IgnitedGroundSourceDamage")
            * input("IgniteBaseFraction")
            * (1.0 + input("IgniteMagnitudeIncreased") / 100.0)
            * input("IgniteMagnitudeMore")
            * input("EnemyIgniteMultiplier")
            * input("IgniteEffect")
            * input("IgniteRate");
        assert!((expected - 1125.0).abs() < 1e-9);
        for block in ["CannotIgnite", "DealNoDamage", "DealNoFire"] {
            let mut blocked = setup(&data, cfg.clone(), true, true);
            blocked.add_modifiers([Modifier::flag(block)]);
            blocked.perform_minimal().unwrap();
            assert_eq!(
                display_value(blocked.output(), "BeiraIgniteDPS"),
                0.0,
                "{block}"
            );
        }
        let mut stopped = setup(&data, cfg, true, true);
        stopped.add_modifiers([Modifier::number("IgniteFaster", ModType::Inc, -100.0)]);
        stopped.perform_minimal().unwrap();
        assert_eq!(display_value(stopped.output(), "BeiraIgniteDPS"), 0.0);
        assert_eq!(
            display_value(stopped.output(), "Charm1IgnitedGroundIgniteDuration"),
            0.0
        );
        assert_eq!(
            stopped
                .derived_detail("Charm1IgnitedGroundIgniteDuration")
                .unwrap()
                .formula,
            "0 * IgniteBaseDuration"
        );
    }

    #[test]
    fn strongest_ignite_wins_and_reference_basis_excludes_ground_source() {
        let data = data();
        for fire in [100.0, 20000.0] {
            let cfg = CalcConfig::new()
                .with_mode_combat(true)
                .with_damage_type(DamageType::Fire)
                .with_condition("BeiraIgniteActive", true);
            let mut s = setup(&data, cfg, true, true);
            s.add_modifiers([
                Modifier::number("FireDamageMin", ModType::Base, fire),
                Modifier::number("FireDamageMax", ModType::Base, fire),
                Modifier::number("IgniteChance", ModType::Base, 100.0),
            ]);
            s.perform_minimal().unwrap();
            let main = s.output().ignite_stacked_dps.max(s.output().ignite_dps);
            assert!(main > 0.0);
            if fire == 100.0 {
                assert!(main < 1000.0);
            } else {
                assert!(main > 1000.0);
            }
            assert_eq!(
                display_value(s.output(), "CombinedIgniteDPS"),
                main.max(1000.0)
            );
            assert_eq!(s.output().combined_dps, s.output().dps + main.max(1000.0));
        }
        let mut stacked = setup(
            &data,
            CalcConfig::new()
                .with_mode_combat(true)
                .with_condition("BeiraIgniteActive", true),
            true,
            true,
        );
        stacked.add_modifiers([
            Modifier::number("FireDamageMin", ModType::Base, 100.0),
            Modifier::number("FireDamageMax", ModType::Base, 100.0),
            Modifier::number("IgniteChance", ModType::Base, 100.0),
            Modifier::flag("IgniteCanStack"),
            Modifier::number("IgniteStacks", ModType::Base, 1.0),
        ]);
        stacked.perform_minimal().unwrap();
        assert_eq!(stacked.output().ignite_max_stacks, 2.0);
        assert_eq!(display_value(stacked.output(), "BeiraIgniteDPS"), 1000.0);
        assert_eq!(
            display_value(stacked.output(), "CombinedIgniteDPS"),
            stacked
                .output()
                .ignite_stacked_dps
                .max(stacked.output().ignite_dps)
        );
    }

    fn beira_xml() -> String {
        format!(
            r#"<PathOfBuilding2><Build level="80" className="Warrior"/>
<Items activeItemSet="1"><Item id="1">Rarity: UNIQUE
Beira's Anguish
Dousing Charm
Implicits: 0
{LINE}
</Item><ItemSet id="1"><Slot name="Charm 1" itemId="1" active="false"/></ItemSet></Items>
<Config><Input name="conditionBeiraIgniteActive" boolean="true"/></Config></PathOfBuilding2>"#
        )
    }

    #[test]
    fn beira_does_not_give_an_untriggered_support_hit_damage_or_enable_its_cull() {
        let data = data();
        let options = DataOrchestratorOptions::against_reference_enemy();
        let mut group = pobr_build::SocketGroup::new()
            .with_gem_skill("SummonSkeletalSnipersPlayer", 20)
            .with_gem_skill("SupportArmourExplosionPlayer", 1)
            .with_gem_skill("SupportCullingStrikePlayerTwo", 1)
            .with_main_active_skill(3);
        group.include_in_full_dps = true;
        let build = parse_build(&beira_xml())
            .unwrap()
            .add_socket_group(group)
            .with_main_socket_group(1);
        let out = calculate_with_data(&build, &data, &options).unwrap();
        let ground = display_value(&out, "BeiraIgniteDPS");
        assert!(ground > 0.0);
        assert_eq!(display_value(&out, "CombinedIgniteDPS"), 0.0);
        assert_eq!(out.cull_multiplier, 1.0);
        assert!(out.average_damage > 0.0);
        assert_eq!(out.action_rate, 0.0);
        assert_eq!(out.dps, 0.0);
        assert_eq!(out.total_dot_dps, 0.0);
        assert_eq!(out.combined_dps, 0.0);
        assert_eq!(out.culling_dps, 0.0);
        assert_eq!(out.reservation_dps, 0.0);

        let full =
            pobr_build::calc_orchestrator::full_dps::calculate(&build, &data, &options).unwrap();
        assert_eq!(full.skills[2].skill_id, "TriggeredArmourExplosionPlayer");
        assert_eq!(full.skills[2].dps, 0.0);
        assert!(full.skills[0].hit_dps > 0.0);
        assert_eq!(full.dot_dps, ground);
        assert_eq!(full.dps, full.skills[0].hit_dps + ground);
    }

    #[test]
    fn beira_stays_separate_from_a_supports_own_non_stacking_dot() {
        let mut build = parse_build(&beira_xml())
            .unwrap()
            .add_socket_group(
                pobr_build::SocketGroup::new()
                    .with_gem_skill("ElementalWeaknessPlayer", 20)
                    .with_gem_skill("SupportWastingHexPlayer", 1)
                    .with_main_active_skill(2),
            )
            .with_main_socket_group(1);
        let out = calculate_with_data(&build, &data(), &Default::default()).unwrap();
        let ground = display_value(&out, "BeiraIgniteDPS");
        assert!(ground > 0.0);
        assert_eq!(display_value(&out, "CombinedIgniteDPS"), 0.0);
        assert!(out.skill_total_dot > 0.0);
        assert_eq!(out.total_dot_dps, out.skill_total_dot);
        assert_eq!(out.combined_dps, out.skill_total_dot);
        build.socket_groups[0].include_in_full_dps = true;
        let full = pobr_build::calc_orchestrator::full_dps::calculate(
            &build,
            &data(),
            &Default::default(),
        )
        .unwrap();
        assert_eq!(full.dps, out.skill_total_dot + ground);
    }

    #[test]
    fn xml_json_and_native_flag_agree_and_explicit_false_retires_import() {
        use pobr_rules::rules::config_interpreter::ConfigInputValue;
        let data = data();
        let xml = beira_xml();
        let captured = parse_build(
            &xml.replace("4 seconds", "6 seconds")
                .replace("500%", "250%"),
        )
        .unwrap();
        let captured_out = calculate_with_data(&captured, &data, &Default::default()).unwrap();
        assert_eq!(
            display_value(&captured_out, "Charm1IgnitedGroundDuration"),
            6.0
        );
        assert_eq!(
            display_value(&captured_out, "BeiraIgniteDPS"),
            captured_out.life * 0.5
        );
        let mut build = parse_build(&xml).unwrap();
        assert_eq!(
            build.config.conditions.get("BeiraIgniteActive"),
            Some(&true)
        );
        let out = calculate_with_data(&build, &data, &Default::default()).unwrap();
        assert_eq!(display_value(&out, "BeiraIgniteDPS"), out.life);
        // Optional Full DPS must count the charm once, independent of the
        // number of included skills and their simultaneous-source counts.
        let mut full_build = build.clone();
        for (skill, count) in [("SparkPlayer", 3.0), ("FrostboltPlayer", 5.0)] {
            let mut group = pobr_build::SocketGroup::new().with_gem_skill(skill, 20);
            group.include_in_full_dps = true;
            group.group_count = Some(count);
            full_build.socket_groups.push(group);
        }
        let full = pobr_build::calc_orchestrator::full_dps::calculate(
            &full_build,
            &data,
            &Default::default(),
        )
        .unwrap();
        assert_eq!(full.dot_dps, out.life);
        assert_eq!(
            full.skills.iter().map(|row| row.dot_dps).sum::<f64>(),
            out.life
        );
        build.config.raw_inputs.values.insert(
            "conditionBeiraIgniteActive".into(),
            ConfigInputValue::Bool(false),
        );
        let off = calculate_with_data(&build, &data, &Default::default()).unwrap();
        assert_eq!(display_value(&off, "BeiraIgniteDPS"), 0.0);
        for condition in [None, Some(false)] {
            let mut cfg = CalcConfig::new().with_mode_combat(true);
            if let Some(value) = condition {
                cfg = cfg.with_condition("BeiraIgniteActive", value);
            }
            let mut s = setup(&data, cfg, true, false);
            s.add_modifiers([Modifier::flag("Condition:BeiraIgniteActive")]);
            s.perform_minimal().unwrap();
            assert_eq!(
                display_value(s.output(), "BeiraIgniteDPS"),
                if condition.is_none() { 1000.0 } else { 0.0 }
            );
        }
    }
}

#[test]
fn one_zero_updates_exposure_default_retires_qimah_and_keeps_other_interludes() {
    use pobr_gamedata::{GameData, data_version, repo_data_root};
    use pobr_rules::rules::config_interpreter::{ConfigInputValue, RawConfigInputs, interpret};
    use pobr_rules::rules::registry::HandlerRegistry;

    let overlay_bytes = std::fs::read(
        repo_data_root()
            .join(data_version())
            .join("overlay/config_options.json"),
    )
    .unwrap();
    let pack = |patch: &str, overlay: Vec<u8>| {
        let mut files = std::collections::BTreeMap::new();
        files.insert(
            "manifest.json".to_string(),
            serde_json::to_vec(&serde_json::json!({
                "schema_version": 2,
                "poe_version": patch,
                "languages": [],
                "domains": {"base": [], "overlay": ["config_options.json"]},
            }))
            .unwrap(),
        );
        files.insert("overlay/config_options.json".to_string(), overlay);
        GameData::from_memory(files)
    };

    let old_game = pack("0.5.5.10", overlay_bytes.clone());
    let old_rows = old_game.effective_config_rows().unwrap();
    assert!(
        old_rows
            .iter()
            .any(|row| row["var"] == "questInterlude 2QimahSeven Pillars")
    );

    let new_game = pack("1.0.0", overlay_bytes.clone());
    let new_rows = new_game.effective_config_rows().unwrap();
    assert!(
        !new_rows
            .iter()
            .any(|row| row["var"] == "questInterlude 2QimahSeven Pillars")
    );
    for retained in [
        "questInterlude 2Khari CrossingMolten Shrine",
        "questInterlude 3Kriar VillageLythara",
    ] {
        assert!(
            new_rows.iter().any(|row| row["var"] == retained),
            "expected {retained} to remain in 1.0"
        );
    }

    for (game, expected_pct, label) in [(&old_game, 20.0, "-20%"), (&new_game, 30.0, "-30%")] {
        let rows = game.effective_config_rows().unwrap();
        let options = game.config_options().unwrap().options;
        let registry = HandlerRegistry::default();
        for (var, mod_name) in [
            ("conditionEnemyColdExposure", "ColdExposure"),
            ("conditionEnemyFireExposure", "FireExposure"),
            ("conditionEnemyLightningExposure", "LightningExposure"),
        ] {
            let row = rows.iter().find(|r| r["var"] == var).unwrap();
            assert!(
                row["tooltip"].as_str().unwrap().contains(label),
                "{var} tooltip should contain {label}: {}",
                row["tooltip"]
            );
            let value = row["effects"][0]["value"]["value"].as_f64().unwrap();
            assert_eq!(value, expected_pct, "{var}");
            let raw = RawConfigInputs::new().with(var, ConfigInputValue::Bool(true));

            let out = interpret(&options, &raw, &registry);
            let exposure_mod = out
                .enemy_mods
                .iter()
                .find(|m| {
                    m.name.as_str() == mod_name
                        && matches!(m.mod_type, pobr_data::prelude::ModType::Base)
                })
                .unwrap();
            assert_eq!(exposure_mod.value.as_number(), Some(expected_pct));
        }
    }

    // Custom pack Exposure values other than the legacy 20% default must not be overwritten.
    let mut custom_json: serde_json::Value = serde_json::from_slice(&overlay_bytes).unwrap();
    let cold = custom_json["options"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["var"] == "conditionEnemyColdExposure")
        .unwrap();
    cold["tooltip"] = serde_json::json!("Custom -15% Cold Resistance.");
    cold["effects"][0]["value"]["value"] = serde_json::json!(15.0);
    let custom_game = pack("1.0.0", serde_json::to_vec(&custom_json).unwrap());
    let custom_rows = custom_game.effective_config_rows().unwrap();
    let custom_cold = custom_rows
        .iter()
        .find(|r| r["var"] == "conditionEnemyColdExposure")
        .unwrap();
    assert_eq!(custom_cold["effects"][0]["value"]["value"], 15.0);
    assert_eq!(custom_cold["tooltip"], "Custom -15% Cold Resistance.");
}

#[test]
fn one_zero_retires_qimah_seven_pillars_in_calculation_while_keeping_other_interludes() {
    use pobr_build::{DataOrchestratorOptions, calculate_with_data, parse_build};

    let mut data = crate::test_data().clone();
    let xml = r#"<PathOfBuilding2>
<Build level="50" className="Warrior" mainSocketGroup="1"/>
<Config>
  <Input name="questInterlude 2QimahSeven Pillars" string="5% increased Experience Gain&#10;-5% to all Elemental Resistances&#10;3% reduced Movement Speed"/>
  <Input name="questInterlude 3Kriar VillageLythara" string="+40 to Spirit"/>
</Config>
</PathOfBuilding2>"#;
    let build = parse_build(xml).expect("parse build with Qimah quest reward");

    std::sync::Arc::make_mut(&mut data.constants).poe_1_0_enemy_rules = false;
    let legacy = calculate_with_data(&build, &data, &DataOrchestratorOptions::default())
        .expect("calculate 0.5 build");

    std::sync::Arc::make_mut(&mut data.constants).poe_1_0_enemy_rules = true;
    let one_zero = calculate_with_data(&build, &data, &DataOrchestratorOptions::default())
        .expect("calculate 1.0 build");

    assert!(
        (one_zero.fire_resistance - legacy.fire_resistance - 5.0).abs() < 1e-6,
        "1.0 should retire Qimah -5% ele res: legacy={}, one_zero={}",
        legacy.fire_resistance,
        one_zero.fire_resistance
    );
    assert!(
        (one_zero.effective_movement_speed_mod - legacy.effective_movement_speed_mod - 0.03).abs()
            < 1e-6,
        "1.0 should retire Qimah 3% reduced movement speed: legacy={}, one_zero={}",
        legacy.effective_movement_speed_mod,
        one_zero.effective_movement_speed_mod
    );
    assert_eq!(one_zero.spirit, legacy.spirit);
    assert!(one_zero.spirit >= 40.0, "spirit={}", one_zero.spirit);
    assert!(
        build
            .config
            .raw_inputs
            .values
            .contains_key("questInterlude 2QimahSeven Pillars")
    );
}

#[test]
fn effective_config_rows_and_1_0_skill_visibility_match_calculation_catalog() {
    use pobr_build::api::config_context;
    use pobr_build::{DataOrchestratorOptions, diagnose, parse_build};
    use pobr_gamedata::{GameData, data_version, repo_data_root};

    let data = crate::test_data();
    let game = GameData::new(repo_data_root().join(data_version()));
    let rows = game.effective_config_rows().expect("effective_config_rows");
    let row_vars: std::collections::BTreeSet<&str> =
        rows.iter().filter_map(|row| row["var"].as_str()).collect();

    // Every non-volatility PoBR-owned option must be exposed to the Web UI catalog.
    for owned in pobr_gamedata::domains::config_options::owned_config_options_for_rules(true) {
        if matches!(
            owned.var.as_str(),
            "enemyFireResist"
                | "enemyColdResist"
                | "enemyLightningResist"
                | "enemyChaosResist"
                | "enemyBlockChance"
                | "enemyPhysicalReduction"
                | "enemyIsBoss"
        ) {
            continue;
        }
        assert!(
            row_vars.contains(owned.var.as_str()),
            "owned calculation option {} missing from effective_config_rows()",
            owned.var
        );
    }
    assert!(!row_vars.contains("volatilityExplosionQuantity"));
    assert!(!row_vars.contains("volatilityExplosionsPerSecond"));

    // Verify 1.0 skill names match config_context if_skill predicates for restored controls.
    let xml = r#"<PathOfBuilding2>
<Build level="70" className="Mercenary" mainSocketGroup="1"/>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true">
    <Gem skillId="CrossbowBoltPlayer" level="20" enabled="true"/>
    <Gem skillId="SupportFreshClipPlayer" level="1" enabled="true"/>
    <Gem skillId="SupportFreshClipPlayerTwo" level="1" enabled="true"/>
    <Gem skillId="SupportInevitableCriticalsPlayer" level="1" enabled="true"/>
    <Gem skillId="SupportInevitableCriticalsPlayerTwo" level="1" enabled="true"/>
  </Skill>
  <Skill enabled="true">
    <Gem skillId="SummonSpiralingConspiracyPlayer" level="20" enabled="true"/>
  </Skill>
</SkillSet></Skills>
<Items/>
<Config/>
</PathOfBuilding2>"#;
    let build = parse_build(xml).expect("parse 1.0 skill visibility build");
    let diag = diagnose(&build, data, &DataOrchestratorOptions::default()).expect("diagnose");
    let ctx = config_context::collect(&build, data, &diag.session);
    for skill_name in [
        "Inexorable Critical",
        "Avowed Inexorable Critical",
        "Fresh Clip",
        "Rapid Clip",
        "Spiralling Conspiracy",
    ] {
        assert_eq!(
            ctx.predicates
                .get("if_skill")
                .and_then(|m| m.get(skill_name))
                .copied()
                .flatten(),
            Some(true),
            "expected 1.0 skill predicate if_skill[{skill_name:?}] = Some(true)"
        );
    }

    // Setting multiplierBoltsReloadedPer4Seconds in <Config> overrides Rapid Clip's 4s count.
    let rapid_xml = |cfg: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="70" className="Mercenary" mainSocketGroup="1"/>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true">
    <Gem skillId="ArmourPiercingBoltsPlayer" level="20" enabled="true"/>
    <Gem skillId="SupportFreshClipPlayerTwo" level="1" enabled="true"/>
  </Skill>
</SkillSet></Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: NORMAL
Makeshift Crossbow
</Item>
  <ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet>
</Items>
<Config>{cfg}</Config>
</PathOfBuilding2>"#
        )
    };
    let mut opts = DataOrchestratorOptions::default();
    opts.mode_effective = true;
    let zero_build = parse_build(&rapid_xml(
        r#"<Input name="multiplierBoltsReloadedPer4Seconds" number="0"/>"#,
    ))
    .unwrap();
    let many_build = parse_build(&rapid_xml(
        r#"<Input name="multiplierBoltsReloadedPer4Seconds" number="25"/>"#,
    ))
    .unwrap();
    let zero_out = pobr_build::calculate_with_data(&zero_build, data, &opts).unwrap();
    let many_out = pobr_build::calculate_with_data(&many_build, data, &opts).unwrap();
    let ratio = many_out.total_hit_avg / zero_out.total_hit_avg;
    assert!(
        (ratio - 1.50).abs() < 0.02,
        "25 bolts at 2% MORE each via multiplierBoltsReloadedPer4Seconds should give ~1.50x hit avg, got {ratio:.4} ({} vs {})",
        many_out.total_hit_avg,
        zero_out.total_hit_avg
    );
}

#[test]
fn config_context_exposes_1_0_flag_and_read_gate_options_without_pre_enabling_them() {
    use pobr_build::api::config_context::{self, ConfigContext};
    use pobr_build::{BuildData, DataOrchestratorOptions, diagnose, parse_build};
    use pobr_gamedata::{GameData, data_version, repo_data_root};

    let data = crate::test_data();
    let game = GameData::new(repo_data_root().join(data_version()));
    let ui_rows = game.effective_config_rows().expect("effective_config_rows");

    // Mirror web/src/lib/configVisibility.ts `configApplicability`:
    // alternatives within a predicate family are OR; separate families are AND.
    let applicability = |data: &BuildData, ctx: &ConfigContext, var: &str| -> &'static str {
        let option = data
            .config_catalog
            .as_ref()
            .expect("config catalog loaded")
            .options
            .iter()
            .find(|option| option.var == var)
            .unwrap_or_else(|| panic!("missing catalog option {var}"));
        let visibility = serde_json::to_value(&option.visibility).expect("visibility serializes");
        let ui_row = ui_rows
            .iter()
            .find(|row| row["var"] == var)
            .unwrap_or_else(|| panic!("missing effective_config_rows entry for {var}"));
        assert_eq!(
            ui_row["visibility"], visibility,
            "UI effective_config_rows visibility drifted from calculation catalog for {var}"
        );
        let mut unknown = false;
        for (family, args) in visibility.as_object().expect("visibility object") {
            let args = args.as_array().expect("visibility list");
            if args.is_empty() {
                continue;
            }
            let mut any_true = false;
            let mut any_unknown = false;
            for arg in args.iter().filter_map(|v| v.as_str()) {
                match ctx
                    .predicates
                    .get(family)
                    .and_then(|map| map.get(arg))
                    .copied()
                    .flatten()
                {
                    Some(true) => any_true = true,
                    Some(false) => {}
                    None => any_unknown = true,
                }
            }
            if any_true {
                continue;
            }
            if any_unknown {
                unknown = true;
            } else {
                return "not_applicable";
            }
        }
        if unknown { "unknown" } else { "applicable" }
    };

    let base_xml = r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items/>
<Config/>
</PathOfBuilding2>"#;

    let companion_xml = r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills>
  <Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill>
  <Skill enabled="true"><Gem skillId="WolfPackPlayer" level="19" enabled="true"/></Skill>
</Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: NORMAL
Ultimate Life Flask
Implicits: 0
</Item>
  <ItemSet id="1"><Slot name="Flask 1" itemId="1" active="false"/></ItemSet>
</Items>
<Config/>
</PathOfBuilding2>"#;

    let collect_context = |xml: &str, mods: &[&str]| -> (ConfigContext, usize) {
        let build = parse_build(xml).expect("parse visibility build");
        let mut opts = DataOrchestratorOptions::against_reference_enemy();
        opts.extra_modifier_texts = mods.iter().map(|s| (*s).to_owned()).collect();
        let diag = diagnose(&build, data, &opts).expect("diagnose");
        let ctx = config_context::collect(&build, data, &diag.session);
        (ctx, diag.session.output().minions.len())
    };

    // Baseline build without any of these modifiers: all tested options must be not_applicable.
    let (plain_ctx, plain_minions) = collect_context(base_xml, &[]);
    assert_eq!(plain_minions, 0);

    // Every 1.0 option from M2 (all 9 options + multi-modifier alternatives),
    // Sands of Time (if_cond -> if_flag), and Abyssal Wasting (enemy mod + ReadGate rider).
    let cases: &[(&str, &str, &[&str])] = &[
        (
            "multiplierDruidicProwess",
            base_xml,
            &["Gain 1 Druidic Prowess for every 20 total Rage spent"],
        ),
        (
            "timeSinceEnemyArmourBreak",
            base_xml,
            &["Enemies you Fully Armour Break are Maimed"],
        ),
        (
            "timeSinceEnemyArmourBreak",
            base_xml,
            &["Enemies you Fully Armour Break cannot Regenerate Life"],
        ),
        (
            "conditionEnemyIgnitedByYou",
            base_xml,
            &["Withered does not expire on Enemies Ignited by you"],
        ),
        (
            "conditionSelectedTotemSummonedRecently",
            base_xml,
            &["Your Totems cannot die if they have been Summoned Recently"],
        ),
        (
            "conditionCompanionReachedLowLife",
            companion_xml,
            &["Your Companions use your Life Flasks when reaching Low Life"],
        ),
        (
            "companionLifeFlaskCharges",
            companion_xml,
            &["Your Companions use your Life Flasks when reaching Low Life"],
        ),
        (
            "conditionEnemyParalysedByNeurotoxin",
            base_xml,
            &["Chaos area damage dealt when Extracting Impales inflicts Neurotoxin"],
        ),
        (
            "conditionSelectedOfferingCreatedRecently",
            base_xml,
            &["Offerings cannot be damaged if they have been created Recently"],
        ),
        (
            "powerChargeMaximumElapsedSeconds",
            base_xml,
            &["Lose all Power Charges on reaching maximum Power Charges"],
        ),
        (
            "powerChargeMaximumElapsedSeconds",
            base_xml,
            &["Shocks you when you reach maximum Power Charges"],
        ),
        (
            "multiplierSandsOfTimeSkillSpeed",
            base_xml,
            &["Grants Sands of Time"],
        ),
        (
            "multiplierSandsOfTimeAreaOfEffect",
            base_xml,
            &["Grants Sands of Time"],
        ),
        (
            "timeSinceAbyssalWasting",
            base_xml,
            &["Inflict Abyssal Wasting on Hit"],
        ),
        (
            "timeSinceAbyssalWasting",
            base_xml,
            &["Abyssal Wasting also applies -15% to Fire Resistance"],
        ),
    ];

    for &(var, xml, mods) in cases {
        assert_eq!(
            applicability(data, &plain_ctx, var),
            "not_applicable",
            "{var} must be not_applicable without its modifier"
        );
        let (with_mod_ctx, _) = collect_context(xml, mods);
        assert_eq!(
            applicability(data, &with_mod_ctx, var),
            "applicable",
            "{var} must be applicable when the build grants {mods:?} without pre-enabling the option"
        );
    }

    // Companion build without Emergency Aid still has active minions, yet absent player-only
    // companion flask flags must remain not_applicable rather than degrading to unknown.
    let (companion_plain_ctx, companion_minions) = collect_context(companion_xml, &[]);
    assert!(
        companion_minions > 0,
        "expected Companion build to model active minions"
    );
    for var in [
        "conditionCompanionReachedLowLife",
        "companionLifeFlaskCharges",
    ] {
        assert_eq!(
            applicability(data, &companion_plain_ctx, var),
            "not_applicable",
            "{var} must stay not_applicable on a Companion build without Emergency Aid"
        );
    }
}
