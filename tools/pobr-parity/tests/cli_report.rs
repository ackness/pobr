//! Offline calculation report contracts.
use pobr_build::encode_pob_code as encode_code;
use pobr_data::monster::EnemyTier;
use pobr_parity::calculate::{
    BuildDetail, CalculateBuildRequest, calculate_build, calculate_build_detailed,
    render_breakdowns,
};

const ICE_SHOT_CODE: &str = include_str!(
    "../../../examples/reference-builds/current/builds/user-2026-12-14-shadow-assassin-ice-shot-0ddd08bf0789/code.txt"
);
const PLAGUE_HARVESTER_CODE: &str = include_str!(
    "../../../examples/reference-builds/current/builds/user-2026-12-14-duelist-knight-companion-plague-harvester-8dcc778b0251/code.txt"
);

// Synthetic exporter inputs: Comet's 2.4 s cast time and Rain of Arrows'
// 0.12 s hit cooldown give the reference rates.
const COMET_CAST_RATE: f64 = 1.0 / 2.4;
const RAIN_REFERENCE_RATE: f64 = 1.0 / 0.12;

fn triggered_comet_code() -> String {
    encode_code(&format!(
        r#"<PathOfBuilding2>
<Build level="90" className="Sorceress" mainSocketGroup="1">
  <PlayerStat stat="Speed" value="{COMET_CAST_RATE}"/>
</Build>
<Skills>
  <Skill enabled="true" mainActiveSkill="2">
    <Gem skillId="MetaCastOnCritPlayer" level="20" enabled="true"/>
    <Gem skillId="CometPlayer" level="20" enabled="true"/>
  </Skill>
  <Skill enabled="true"><Gem skillId="SparkPlayer" level="20" enabled="true"/></Skill>
</Skills>
<Config activeConfigSet="1"><ConfigSet id="1">
  <CustomModifierBlock title="Test">100% increased Spell Damage</CustomModifierBlock>
</ConfigSet></Config>
</PathOfBuilding2>"#
    ))
    .unwrap()
}

fn rain_of_arrows_code() -> String {
    encode_code(&format!(
        r#"<PathOfBuilding2>
<Build level="90" className="Ranger" mainSocketGroup="1">
  <PlayerStat stat="Speed" value="{RAIN_REFERENCE_RATE}"/>
</Build>
<Skills><Skill mainActiveSkill="1"><Gem skillId="RainOfArrowsPlayer" level="20"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Crude Bow
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Config activeConfigSet="1"><ConfigSet id="1">
  <CustomModifierBlock title="Test">188% increased Projectile Speed</CustomModifierBlock>
</ConfigSet></Config>
</PathOfBuilding2>"#
    ))
    .unwrap()
}

fn repo_data_dir() -> std::path::PathBuf {
    pobr_gamedata::repo_data_root().join(pobr_gamedata::data_version())
}

/// The code's own exported stats are compared only under the conditions they
/// were exported with.
#[test]
fn calculate_build_compares_with_the_reference_the_code_carries() {
    let exported = CalculateBuildRequest {
        code: ICE_SHOT_CODE.to_string(),
        data_dir: repo_data_dir(),
        enemy_level: 0,
        enemy_tier: EnemyTier::Pinnacle,
        mode_effective: true,
    };
    let reference = calculate_build(&exported)
        .unwrap()
        .reference
        .expect("the code carries PlayerStat values");
    assert!(reference.compared > 20, "{}", reference.compared);
    assert_eq!(
        reference.agreeing + reference.differing.len(),
        reference.compared
    );
    assert!(
        reference
            .differing
            .iter()
            .all(|row| row.pobr != row.reference)
    );

    for other in [
        CalculateBuildRequest {
            mode_effective: false,
            ..exported.clone()
        },
        CalculateBuildRequest {
            enemy_level: 80,
            ..exported.clone()
        },
        CalculateBuildRequest {
            enemy_tier: EnemyTier::Boss,
            ..exported.clone()
        },
    ] {
        assert!(calculate_build(&other).unwrap().reference.is_none());
    }
}

/// A spell in a Cast on Critical is reported at the rate the gem triggers it,
/// and compared with the code's reference at its own rate of use: the
/// exporter has no Energy model.
#[test]
fn calculate_build_reports_a_triggered_spell_at_the_rate_of_triggers() {
    let report = calculate_build(&CalculateBuildRequest {
        code: triggered_comet_code(),
        data_dir: repo_data_dir(),
        enemy_level: 0,
        enemy_tier: EnemyTier::Pinnacle,
        mode_effective: true,
    })
    .unwrap();
    let trigger = report
        .output
        .energy_trigger
        .as_ref()
        .expect("the main skill is in a Cast on Critical");
    // Comet has a 2.4 s base cast time and stores 10 Energy per 0.1 s.
    assert_eq!(trigger.maximum_energy, 240.0);
    assert_eq!(trigger.source_skill.as_deref(), Some("SparkPlayer"));
    assert!(trigger.energy_per_critical_hit > 0.0);
    assert!(trigger.triggers_per_second > 0.0);
    assert_eq!(report.output.action_rate, trigger.triggers_per_second);

    let reference = report
        .reference
        .expect("the code carries PlayerStat values");
    assert!(reference.at_own_rate_of_use);
    assert!((trigger.triggers_per_second - COMET_CAST_RATE).abs() > 0.05);
    assert_eq!(reference.compared, 1);
    assert_eq!(reference.agreeing, 1, "{:?}", reference.differing);

    // A skill used by hand is compared as it is reported.
    let by_hand = calculate_build(&CalculateBuildRequest {
        code: ICE_SHOT_CODE.to_string(),
        data_dir: repo_data_dir(),
        enemy_level: 0,
        enemy_tier: EnemyTier::Pinnacle,
        mode_effective: true,
    })
    .unwrap();
    assert!(by_hand.output.energy_trigger.is_none());
    assert!(!by_hand.reference.unwrap().at_own_rate_of_use);
}

#[test]
fn calculate_build_compares_unmodelled_meta_triggers_at_their_own_rate() {
    let xml = r#"<PathOfBuilding2>
<Build level="90" className="Sorceress" ascendClassName="None" mainSocketGroup="1">
  <PlayerStat stat="TotalDPS" value="231.65"/>
  <PlayerStat stat="Speed" value="0.416666667"/>
</Build>
<Skills><Skill enabled="true" mainActiveSkill="2">
  <Gem skillId="MetaCastWhenStunnedPlayer" level="20" quality="0" enabled="true"/>
  <Gem skillId="CometPlayer" level="20" quality="0" enabled="true"/>
</Skill></Skills>
</PathOfBuilding2>"#;
    let report = calculate_build(&CalculateBuildRequest {
        code: encode_code(xml).unwrap(),
        data_dir: repo_data_dir(),
        enemy_level: 0,
        enemy_tier: EnemyTier::Pinnacle,
        mode_effective: true,
    })
    .unwrap();
    assert_eq!(report.output.dps, 0.0);
    assert_eq!(report.output.action_rate, 0.0);
    assert!(report.output.energy_trigger.is_none());
    assert!(
        report
            .unsupported_modifiers
            .iter()
            .any(|limit| limit.starts_with("MetaTrigger:MetaCastWhenStunnedPlayer:"))
    );
    let reference = report.reference.as_ref().expect("exported reference rows");
    assert_eq!(reference.compared, 2);
    assert_eq!(reference.agreeing, 2, "{:?}", reference.differing);
    assert!(reference.differing.is_empty());
    assert_eq!(json(&report)["reference"]["at_own_rate_of_use"], true);
}

#[test]
fn calculate_build_reports_zero_dps_for_missing_energy_source_and_compares_at_own_rate() {
    let xml = r#"<PathOfBuilding2>
<Build level="90" className="Sorceress" ascendClassName="None" mainSocketGroup="1">
  <PlayerStat stat="TotalDPS" value="231.65"/>
  <PlayerStat stat="Speed" value="0.416666667"/>
</Build>
<Skills><Skill enabled="true" mainActiveSkill="2">
  <Gem skillId="MetaCastOnDodgePlayer" level="20" quality="0" enabled="true"/>
  <Gem skillId="CometPlayer" level="20" quality="0" enabled="true"/>
</Skill></Skills>
</PathOfBuilding2>"#;
    let report = calculate_build(&CalculateBuildRequest {
        code: encode_code(xml).unwrap(),
        data_dir: repo_data_dir(),
        enemy_level: 0,
        enemy_tier: EnemyTier::Pinnacle,
        mode_effective: true,
    })
    .unwrap();
    assert_eq!(report.output.dps, 0.0);
    assert_eq!(report.output.action_rate, 0.0);
    assert!(report.output.total_hit_avg > 0.0);
    let trigger = report
        .output
        .energy_trigger
        .as_ref()
        .expect("missing-source energy trigger");
    assert_eq!(trigger.triggers_per_second, 0.0);
    assert_eq!(
        trigger.terms.as_ref().and_then(|t| t.missing_source),
        Some("EnergyNeedsDodgeRolls")
    );
    let reference = report.reference.as_ref().expect("exported reference rows");
    assert!(reference.at_own_rate_of_use);
    assert_eq!(reference.compared, 2);
    assert_eq!(reference.agreeing, 2, "{:?}", reference.differing);
}

/// A rain is reported at the hits its landing arrows give, and compared with
/// the code's reference by the exporter's count: a hit whenever the enemy can
/// be hit again.
#[test]
fn calculate_build_reports_a_rain_by_its_landing_arrows() {
    let report = calculate_build(&CalculateBuildRequest {
        code: rain_of_arrows_code(),
        data_dir: repo_data_dir(),
        enemy_level: 0,
        enemy_tier: EnemyTier::Pinnacle,
        mode_effective: true,
    })
    .unwrap();
    let rain = report
        .output
        .rain
        .as_ref()
        .expect("the main skill is a rain");
    // At 188% increased Projectile Speed, the fifth arrow is the first
    // to land at least 0.12 s after the preceding hit.
    assert!((rain.landing_interval - 0.08 / 2.88).abs() < 1e-9);
    assert_eq!(rain.hit_interval, 0.12);
    assert_eq!(rain.arrows_per_hit, 5.0);
    assert_eq!(report.output.action_rate, rain.hits_per_second);

    let reference = report
        .reference
        .expect("the code carries PlayerStat values");
    assert!(reference.rain_hits_whenever_allowed);
    assert!(!reference.at_own_rate_of_use);
    assert!((rain.hits_per_second - RAIN_REFERENCE_RATE).abs() > 0.05);
    assert_eq!(reference.compared, 1);
    assert_eq!(reference.agreeing, 1, "{:?}", reference.differing);
}

/// `--breakdown` lists the stats asked for in that order, each with the
/// steps and lines of the calculation behind the output; the default report
/// carries none.
#[test]
fn calculate_build_breaks_down_the_stats_asked_for() {
    let request = CalculateBuildRequest {
        code: ICE_SHOT_CODE.to_string(),
        data_dir: repo_data_dir(),
        enemy_level: 0,
        enemy_tier: EnemyTier::Pinnacle,
        mode_effective: true,
    };
    let detail = BuildDetail {
        breakdown: vec![
            "TotalDPS".into(),
            "Life".into(),
            "NothingIsNamedThis".into(),
        ],
        ..BuildDetail::default()
    };
    let report = calculate_build_detailed(&request, &detail).unwrap();

    let stats: Vec<&str> = report
        .breakdowns
        .iter()
        .map(|entry| entry.stat.as_str())
        .collect();
    assert_eq!(stats, ["TotalDPS", "Life", "NothingIsNamedThis"]);

    let life = &report.breakdowns[1];
    assert_eq!(life.value, Some(report.output.life));
    assert_eq!(life.pob_key.as_deref(), Some("Life"));
    // The code carries the exporter's Life and the report compares with it.
    assert!(life.reference.is_some());
    let breakdown = life.breakdown.as_ref().expect("Life has lines");
    let formula = breakdown.formula.as_ref().expect("Life has steps");
    assert!(
        (formula.value - report.output.life).abs() <= 1e-6 * report.output.life.max(1.0),
        "steps end at {} for Life {}",
        formula.value,
        report.output.life
    );
    // The lines that apply are the totals the steps use.
    let active_base: f64 = breakdown
        .mods
        .iter()
        .filter(|line| line.active && line.mod_type == "BASE")
        .filter_map(|line| line.value)
        .sum();
    assert!((active_base - breakdown.base_total).abs() < 1e-6);

    let dps = &report.breakdowns[0];
    assert_eq!(dps.value, Some(report.output.dps));
    assert_eq!(dps.pob_key.as_deref(), Some("TotalDPS"));

    let unknown = &report.breakdowns[2];
    assert!(unknown.value.is_none());
    assert!(unknown.pob_key.is_none());
    assert!(unknown.breakdown.is_none());

    let main = report
        .main_skill
        .as_ref()
        .expect("the build has a main skill");
    assert!(!main.skill_id.is_empty());
    assert_eq!(main.hit_dps, report.output.dps);

    let text = render_breakdowns(&report);
    assert!(
        text.contains(&format!("main skill: {}", main.skill_id)),
        "{text}"
    );
    for stat in &stats {
        assert!(text.contains(&format!("== {stat}")), "{text}");
    }
    assert!(
        text.contains("no modifier lines or steps for this stat"),
        "{text}"
    );
    if breakdown.mods.iter().any(|line| !line.active) {
        assert!(text.contains("inactive"), "{text}");
    }

    // The default report is as before: no breakdowns, no main skill.
    let plain = calculate_build(&request).unwrap();
    assert!(plain.breakdowns.is_empty());
    assert!(plain.main_skill.is_none());
    assert_eq!(plain.output.life, report.output.life);
    let json = serde_json::to_value(&plain).unwrap();
    for key in ["breakdowns", "main_skill", "reference_basis"] {
        assert!(json.get(key).is_none(), "{key}");
    }
}

/// On the reference's basis the whole report leaves out the models the
/// exporter lacks: a Comet in a Cast on Critical is at its own rate of use,
/// in the output and in its breakdown.
#[test]
fn calculate_build_on_the_reference_basis_answers_the_exporters_question() {
    let request = CalculateBuildRequest {
        code: triggered_comet_code(),
        data_dir: repo_data_dir(),
        enemy_level: 0,
        enemy_tier: EnemyTier::Pinnacle,
        mode_effective: true,
    };
    let triggered = calculate_build(&request).unwrap();
    let report = calculate_build_detailed(
        &request,
        &BuildDetail {
            breakdown: vec!["ActionRate".into()],
            reference_basis: true,
            ..BuildDetail::default()
        },
    )
    .unwrap();
    assert!(report.reference_basis);
    assert!(report.output.energy_trigger.is_none());
    assert_ne!(report.output.action_rate, triggered.output.action_rate);
    let reference = report
        .reference
        .as_ref()
        .expect("the code carries PlayerStat values");
    assert!(!reference.at_own_rate_of_use);
    assert!((report.output.action_rate - COMET_CAST_RATE).abs() < 1e-8);
    assert_eq!(reference.compared, 1);
    assert_eq!(reference.agreeing, 1, "{:?}", reference.differing);
    assert_eq!(report.breakdowns[0].value, Some(report.output.action_rate));
}

/// `--usage` adds what the calculation did with each line of the build and
/// changes nothing else. On the reference's basis the ledger is still of the
/// calculation with every model on, whose readers of lines that basis lacks.
#[test]
fn calculate_build_reports_what_became_of_each_line() {
    let request = CalculateBuildRequest {
        code: triggered_comet_code(),
        data_dir: repo_data_dir(),
        enemy_level: 0,
        enemy_tier: EnemyTier::Pinnacle,
        mode_effective: true,
    };
    let plain = calculate_build(&request).unwrap();
    assert!(plain.usage.is_none());
    let usage = BuildDetail {
        usage: true,
        ..BuildDetail::default()
    };
    let report = calculate_build_detailed(&request, &usage).unwrap();
    assert_eq!(json(&report.output), json(&plain.output));
    let ledger = report.usage.as_ref().expect("asked for");
    assert!(
        ledger.lines.iter().any(|line| {
            line.status == pobr_build::usage::LineStatus::Applied
                && line.used_in.contains(&"TotalHitAvg")
        }),
        "no line reaches the average hit"
    );
    let text = render_breakdowns(&report);
    assert!(text.contains("== line usage"), "{text}");

    let on_basis = calculate_build_detailed(
        &request,
        &BuildDetail {
            usage: true,
            reference_basis: true,
            ..BuildDetail::default()
        },
    )
    .unwrap();
    assert_ne!(json(&on_basis.output), json(&report.output));
    assert_eq!(json(&on_basis.usage), json(&report.usage));
}

/// A value as the JSON report carries it, for comparing.
fn json<T: serde::Serialize>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).unwrap()
}

/// A build whose main skill summons a minion: its minions are in the output,
/// the code's `<MinionStat>` values are compared with the main skill's
/// minion, and `Minion:<stat>` breaks down that minion's stat.
#[test]
fn calculate_build_reports_the_minion_of_the_main_skill() {
    let request = CalculateBuildRequest {
        code: PLAGUE_HARVESTER_CODE.trim().to_string(),
        data_dir: repo_data_dir(),
        enemy_level: 0,
        enemy_tier: EnemyTier::Pinnacle,
        mode_effective: true,
    };
    let report = calculate_build_detailed(
        &request,
        &BuildDetail {
            breakdown: vec![
                "Minion:Life".into(),
                "Minion:FireResist".into(),
                "MinionLife".into(),
                "MinionTotalDPS".into(),
                "Minion:TotalDPS".into(),
            ],
            ..BuildDetail::default()
        },
    )
    .unwrap();
    let beast = "Metadata/Monsters/PlagueBringer/PlagueBringer";
    let minion = report
        .output
        .minions
        .iter()
        .find(|minion| minion.minion_id == beast)
        .expect("the main skill's beast");
    assert_eq!(minion.summoned_by, "SummonBeastPlayer");
    for id in pobr_calc::calc::minion::MINION_RESISTANCE_STATS {
        assert!(
            minion.stats.contains_key(id),
            "missing CLI minion stat {id}"
        );
    }
    let resistance = &report.breakdowns[1];
    assert_eq!(resistance.value, Some(minion.stats["FireResist"]));
    assert_eq!(
        resistance
            .breakdown
            .as_ref()
            .unwrap()
            .formula
            .as_ref()
            .unwrap()
            .value,
        minion.stats["FireResist"]
    );

    let entry = &report.breakdowns[0];
    assert_eq!(entry.stat, "Minion:Life");
    assert_eq!(entry.pob_key.as_deref(), Some("Minion:Life"));
    assert_eq!(entry.value, Some(minion.life));
    // Triage asks for the row ID. A manual comparison can use the PoB2 key.
    for (row, key, value) in [(2, 0, minion.life), (3, 4, minion.dps)] {
        let by_id = &report.breakdowns[row];
        let by_key = &report.breakdowns[key];
        assert_eq!(by_id.value, Some(value));
        assert_eq!(by_id.value, by_key.value);
        assert_eq!(by_id.pob_key, by_key.pob_key);
        assert_eq!(by_id.reference, by_key.reference);
        assert_eq!(json(&by_id.breakdown), json(&by_key.breakdown));
    }
    assert!(
        entry.reference.is_some(),
        "the code carries the minion's Life"
    );
    let breakdown = entry.breakdown.as_ref().expect("the minion's Life lines");
    assert!(breakdown.formula.is_some());
    assert!(
        breakdown
            .mods
            .iter()
            .any(|line| line.origin_id.as_deref() == Some("minion.base.life")),
        "{breakdown:#?}"
    );
    let reference = report.reference.as_ref().expect("compared");
    assert!(
        reference
            .differing
            .iter()
            .all(|row| row.stat != "MinionLife"),
        "the beast's Life agrees: {reference:#?}"
    );
}

#[test]
fn repeated_ignite_reference_is_reported_without_changing_the_first_hit() {
    let xml = r#"<PathOfBuilding2>
<Build level="90" className="Sorceress" mainSocketGroup="1">
  <PlayerStat stat="IgniteDPS" value="0"/>
</Build>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#;
    let request = CalculateBuildRequest {
        code: encode_code(xml).unwrap(),
        data_dir: repo_data_dir(),
        enemy_level: 0,
        enemy_tier: EnemyTier::Pinnacle,
        mode_effective: true,
    };
    let run = |reference_basis| {
        calculate_build_detailed(
            &request,
            &BuildDetail {
                breakdown: vec!["IgniteDPS".into()],
                reference_basis,
                ..Default::default()
            },
        )
        .unwrap()
    };
    let first = run(false);
    let sustained = run(true);
    assert!(sustained.output.ignite_dps > first.output.ignite_dps);
    assert_eq!(first.output.dps, sustained.output.dps);
    for report in [&first, &sustained] {
        let comparison = report.reference.as_ref().unwrap();
        assert!(comparison.sustained_flammability);
        assert_eq!(comparison.differing[0].pobr, sustained.output.ignite_dps);
    }
    let prior = |report: &pobr_parity::calculate::CalculateBuildReport| {
        report.breakdowns[0]
            .breakdown
            .as_ref()
            .unwrap()
            .ailment
            .as_ref()
            .unwrap()
            .prior_flammability
    };
    assert_eq!(prior(&first), None);
    assert!(prior(&sustained).unwrap() > 0.0);
}

#[test]
fn periodic_spells_compare_on_continuous_exposure_despite_short_duration() {
    let xml = r#"<PathOfBuilding2>
<Build level="90" className="Sorceress" ascendClassName="None" mainSocketGroup="1">
  <PlayerStat stat="Speed" value="1.25"/>
  <PlayerStat stat="HitSpeed" value="0.7142857142857143"/>
</Build>
<Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true" mainActiveSkill="1">
  <Gem gemId="Metadata/Items/Gem/SkillGemSolarOrb" skillId="SolarOrbPlayer" level="20" quality="0" enabled="true"/>
</Skill></SkillSet></Skills>
<Config><Input name="customMods" string="99% reduced Skill Effect Duration"/></Config>
</PathOfBuilding2>"#;
    let request = CalculateBuildRequest {
        code: encode_code(xml).unwrap(),
        data_dir: repo_data_dir(),
        enemy_level: 0,
        enemy_tier: EnemyTier::Pinnacle,
        mode_effective: true,
    };
    let game = calculate_build(&request).unwrap();
    assert!((game.output.action_rate - 0.125 / 1.4).abs() < 1e-6);
    let reference = game.reference.as_ref().unwrap();
    assert!(reference.periodic_hits_assume_sustained);
    assert!(reference.compared > 0);
    assert!(
        reference
            .differing
            .iter()
            .all(|row| row.stat != "ActionRate")
    );
    let on_basis = calculate_build_detailed(
        &request,
        &BuildDetail {
            reference_basis: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!((on_basis.output.action_rate - 1.0 / 1.4).abs() < 1e-6);
    assert!(render_breakdowns(&game).contains("exporter's basis"));
}

#[test]
fn exporter_absent_rules_are_reported_without_changing_reference_agreement() {
    // Level 20 Fireball costs 104 Mana before the ring's modifier.
    let xml = r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1">
  <PlayerStat stat="ManaCost" value="104"/>
</Build>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Test Ring
Sapphire Ring
Implicits: 0
39% increased Mana Cost Efficiency of Spells
</Item><ItemSet id="1"><Slot name="Ring 1" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#;
    let request = CalculateBuildRequest {
        code: encode_code(xml).unwrap(),
        data_dir: repo_data_dir(),
        enemy_level: 0,
        enemy_tier: EnemyTier::Pinnacle,
        mode_effective: true,
    };
    let report = calculate_build_detailed(
        &request,
        &BuildDetail {
            usage: true,
            reference_basis: true,
            ..BuildDetail::default()
        },
    )
    .unwrap();
    let reference = report.reference.as_ref().unwrap();
    assert!(reference.exporter_absent_rules_omitted);
    assert_eq!(reference.compared, 1);
    assert_eq!(reference.agreeing, 1, "{:?}", reference.differing);
    assert!(
        report
            .beyond_pob2
            .iter()
            .any(|rule| rule.rule_id == "spell_mana_cost_efficiency" && rule.changed_rows > 0)
    );
    let usage = serde_json::to_string(report.usage.as_ref().unwrap()).unwrap();
    assert!(
        usage.contains("ManaCostEfficiency"),
        "game-mode usage keeps the absent rule"
    );
    let text = render_breakdowns(&report);
    assert!(text.contains("== beyond PoB2"), "{text}");
    assert!(text.contains("spell_mana_cost_efficiency"), "{text}");
}

#[test]
fn combo_maximum_is_omitted_while_culmination_retains_combo_stacks_max() {
    let run = |config_xml: &str, reference_basis: bool| {
        let xml = format!(
            r#"<PathOfBuilding2><Build level="80" className="Monk" mainSocketGroup="1"/>
<Skills><Skill mainActiveSkill="1"><Gem skillId="TempestFlurryPlayer" level="20"/><Gem skillId="SupportCulminationPlayer" level="1"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Wrapped Quarterstaff
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Config>{config_xml}</Config></PathOfBuilding2>"#
        );
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_pobr-parity"));
        command.args([
            "calculate-build",
            "--breakdown",
            "ComboMaximum,Multiplier:ComboStacksMax",
            "--json",
        ]);
        if reference_basis {
            command.arg("--reference-basis");
        }
        let result = command.arg(encode_code(&xml).unwrap()).output().unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap()
    };

    // 1. Without manual Multiplier:ComboStacksMax override: Culmination emits
    //    both ComboMaximum=10 and Multiplier:ComboStacksMax=10 in native mode;
    //    on --reference-basis ComboMaximum is omitted (0.0) while
    //    Multiplier:ComboStacksMax=10 is preserved in ModDb.
    let native = run(r#"<Input name="multiplierCombo" number="10"/>"#, false);
    let reference = run(r#"<Input name="multiplierCombo" number="10"/>"#, true);
    assert_eq!(native["breakdowns"][0]["value"].as_f64(), Some(10.0));
    assert_eq!(
        native["breakdowns"][1]["breakdown"]["base_total"].as_f64(),
        Some(10.0)
    );
    assert_eq!(reference["breakdowns"][0]["value"].as_f64(), Some(0.0));
    assert!(reference["breakdowns"][0]["breakdown"].is_null());
    assert_eq!(
        reference["breakdowns"][1]["breakdown"]["base_total"].as_f64(),
        Some(10.0),
        "reference-basis must keep Multiplier:ComboStacksMax BASE 10 for Culmination"
    );
    assert_eq!(
        reference["output"]["dps"].as_f64(),
        native["output"]["dps"].as_f64()
    );

    // 2. When Multiplier:ComboStacksMax caps Culmination damage scaling, DPS is
    //    strictly higher than 0 stacks and remains identical on --reference-basis.
    let zero_dps = run("", false)["output"]["dps"].as_f64().unwrap();
    let capped_cfg = r#"<Input name="multiplierCombo" number="20"/><Input name="multiplierComboStacksMax" number="10"/>"#;
    let native_capped = run(capped_cfg, false);
    let reference_capped = run(capped_cfg, true);
    let capped_dps = native_capped["output"]["dps"].as_f64().unwrap();
    assert!(capped_dps > zero_dps, "{capped_dps} <= {zero_dps}");
    assert_eq!(reference_capped["output"]["dps"].as_f64(), Some(capped_dps));
    assert_eq!(
        reference_capped["breakdowns"][0]["value"].as_f64(),
        Some(0.0)
    );
}

#[test]
fn reference_check_uses_full_reference_options_for_slam_aftershocks_and_affinities() {
    // 1. Slam aftershocks via Aftershock II (`SupportAftershockChancePlayerTwo`),
    //    whose `slam_aftershock_chance_%` stat is mapped by PoB2 without counting
    //    aftershock hits — so no absent exporter rules and none of the legacy
    //    trigger/rain/periodic/ignite/guard flags are set.
    let slam_xml = |ref_dps: Option<f64>| {
        let stat = ref_dps
            .map(|dps| format!(r#"<PlayerStat stat="TotalDPS" value="{dps}"/>"#))
            .unwrap_or_default();
        format!(
            r#"<PathOfBuilding2>
<Build level="90" className="Warrior" mainSocketGroup="1">{stat}</Build>
<Skills><Skill enabled="true" mainActiveSkill="1">
  <Gem skillId="LeapSlamPlayer" level="1" enabled="true"/>
  <Gem skillId="SupportAftershockChancePlayerTwo" level="1" enabled="true"/>
</Skill></Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: NORMAL
Felled Greatclub
Implicits: 0
</Item>
  <ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet>
</Items>
</PathOfBuilding2>"#
        )
    };
    let slam_ref_dps = calculate_build_detailed(
        &CalculateBuildRequest {
            code: encode_code(&slam_xml(None)).unwrap(),
            data_dir: repo_data_dir(),
            enemy_level: 0,
            enemy_tier: EnemyTier::Pinnacle,
            mode_effective: true,
        },
        &BuildDetail {
            reference_basis: true,
            ..Default::default()
        },
    )
    .unwrap()
    .output
    .dps;
    let slam_native = calculate_build(&CalculateBuildRequest {
        code: encode_code(&slam_xml(Some(slam_ref_dps))).unwrap(),
        data_dir: repo_data_dir(),
        enemy_level: 0,
        enemy_tier: EnemyTier::Pinnacle,
        mode_effective: true,
    })
    .unwrap();
    assert!(
        (slam_native.output.dps / slam_ref_dps - 1.35).abs() < 1e-6,
        "native DPS {} should include 35% aftershocks over ref {}",
        slam_native.output.dps,
        slam_ref_dps
    );
    let slam_ref = slam_native.reference.as_ref().expect("reference check");
    assert!(!slam_ref.at_own_rate_of_use);
    assert!(!slam_ref.rain_hits_whenever_allowed);
    assert!(!slam_ref.periodic_hits_assume_sustained);
    assert!(!slam_ref.sustained_flammability);
    assert!(!slam_ref.fresh_flask_guard);
    assert!(!slam_ref.exporter_absent_rules_omitted);
    assert_eq!(slam_ref.compared, 1);
    assert_eq!(slam_ref.agreeing, 1, "{:?}", slam_ref.differing);

    // 2. Affinity jewel (Pale Sovereign's Demand with Lesser Impact Affinity)
    //    unlocked at 2 physical items (bonus #1: 12% increased Global Physical
    //    Damage — generic parser rule, so no absent exporter rules are triggered).
    let affinity_xml = |ref_dps: Option<f64>| {
        let stat = ref_dps
            .map(|dps| format!(r#"<PlayerStat stat="TotalDPS" value="{dps}"/>"#))
            .unwrap_or_default();
        format!(
            r#"<PathOfBuilding2>
<Build level="90" className="Warrior" mainSocketGroup="1">{stat}</Build>
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes="40415"><Sockets><Socket nodeId="40415" itemId="2"/></Sockets></Spec></Tree>
<Skills><Skill enabled="true" mainActiveSkill="1">
  <Gem skillId="LeapSlamPlayer" level="1" enabled="true"/>
</Skill></Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: RARE
Test Club
Felled Greatclub
Implicits: 0
Adds 6 to 11 Physical Damage
</Item>
  <Item id="2">Rarity: UNIQUE
Pale Sovereign's Demand
Diamond
Limited to: 1
Implicits: 0
Grants Lesser Impact Affinity
</Item>
  <Item id="3">Rarity: RARE
Test Ring
Gold Ring
Implicits: 0
Adds 6 to 11 Physical Damage to Attacks
</Item>
  <ItemSet id="1">
    <Slot name="Weapon 1" itemId="1"/>
    <Slot name="Ring 1" itemId="3"/>
  </ItemSet>
</Items>
</PathOfBuilding2>"#
        )
    };
    let aff_ref_dps = calculate_build_detailed(
        &CalculateBuildRequest {
            code: encode_code(&affinity_xml(None)).unwrap(),
            data_dir: repo_data_dir(),
            enemy_level: 0,
            enemy_tier: EnemyTier::Pinnacle,
            mode_effective: true,
        },
        &BuildDetail {
            reference_basis: true,
            ..Default::default()
        },
    )
    .unwrap()
    .output
    .dps;
    let aff_native = calculate_build(&CalculateBuildRequest {
        code: encode_code(&affinity_xml(Some(aff_ref_dps))).unwrap(),
        data_dir: repo_data_dir(),
        enemy_level: 0,
        enemy_tier: EnemyTier::Pinnacle,
        mode_effective: true,
    })
    .unwrap();
    assert!(
        aff_native.output.dps > aff_ref_dps * 1.05,
        "native DPS {} should reflect Affinity bonus over ref {}",
        aff_native.output.dps,
        aff_ref_dps
    );
    let aff_ref = aff_native.reference.as_ref().expect("reference check");
    assert!(!aff_ref.at_own_rate_of_use);
    assert!(!aff_ref.rain_hits_whenever_allowed);
    assert!(!aff_ref.periodic_hits_assume_sustained);
    assert!(!aff_ref.sustained_flammability);
    assert!(!aff_ref.fresh_flask_guard);
    assert!(!aff_ref.exporter_absent_rules_omitted);
    assert_eq!(aff_ref.compared, 1);
    assert_eq!(aff_ref.agreeing, 1, "{:?}", aff_ref.differing);
}

#[test]
fn reference_check_gates_fresh_flask_guard_on_1_0_enemy_rules() {
    fn copy_dir(src: &std::path::Path, dst: &std::path::Path) {
        std::fs::create_dir_all(dst).unwrap();
        for entry in std::fs::read_dir(src).unwrap() {
            let entry = entry.unwrap();
            let dest_path = dst.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy_dir(&entry.path(), &dest_path);
            } else {
                std::fs::copy(entry.path(), dest_path).unwrap();
            }
        }
    }

    let tmp = std::env::temp_dir().join(format!("pobr-fresh-guard-gate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let src_pack =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/synthetic-pack");
    let data_dir = tmp.join("0.5.5.0");
    copy_dir(&src_pack, &data_dir);

    // Add a Mana Flask base item and ManaFlaskGuardOnUsePercent special rule so
    // the build produces non-zero `Flask2GuardOnUse` on a non-1.0 pack.
    let base_items_path = data_dir.join("base/base_items.json");
    let mut base_items: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&base_items_path).unwrap()).unwrap();
    base_items.as_array_mut().unwrap().push(serde_json::json!({
        "id": "Synthetic/Flasks/UltimateMana",
        "name": "Ultimate Mana Flask",
        "item_class": "ManaFlask",
        "drop_level": 60,
        "width": 1,
        "height": 2,
        "tags": ["default", "flask", "mana_flask"],
        "implicits": [],
        "mod_domain": 2,
        "utility": {
            "duration": 3.0,
            "charges_max": 75.0,
            "charges_used": 10.0,
            "life": 0.0,
            "mana": 310.0
        }
    }));
    let base_items_bytes = serde_json::to_vec(&base_items).unwrap();
    std::fs::write(&base_items_path, &base_items_bytes).unwrap();

    let special_path = data_dir.join("overlay/special_mods.json");
    let mut special: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&special_path).unwrap()).unwrap();
    special["entries"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "id": "mana_flask_grants_guard_on_use",
            "pattern": "using a mana flask grants guard equal to (\\d+(?:\\.\\d+)?)% of flask's recovery amount for 4 seconds",
            "mods": [{
                "name": "ManaFlaskGuardOnUsePercent",
                "type": "BASE",
                "value": "$1"
            }],
            "verified": false,
            "batch": "test",
            "examples": []
        }));
    let special_bytes = serde_json::to_vec(&special).unwrap();
    std::fs::write(&special_path, &special_bytes).unwrap();

    // Update manifest version to 0.5.5.0 (non-1.0 rules) and refresh modified file digests.
    let manifest_path = data_dir.join("manifest.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&manifest_path).unwrap()).unwrap();
    manifest["poe_version"] = serde_json::json!("0.5.5.0");
    manifest["files"]["base/base_items.json"] =
        serde_json::json!(pobr_gamedata::sha256_hex(&base_items_bytes));
    manifest["files"]["overlay/special_mods.json"] =
        serde_json::json!(pobr_gamedata::sha256_hex(&special_bytes));
    std::fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();

    let parity = pobr_parity::ParityData::for_comparison(&data_dir, true).unwrap();
    assert!(
        !parity.fresh_guard(),
        "non-1.0 pack must gate fresh_guard off"
    );

    let xml = r#"<PathOfBuilding2>
<Build level="80" className="Witch">
  <PlayerStat stat="Life" value="1000"/>
</Build>
<Items activeItemSet="1">
  <Item id="1">Rarity: NORMAL
Ultimate Mana Flask
Implicits: 0
</Item>
  <Item id="2">Rarity: RARE
Test Guard Ring
Moonstone Loop
Implicits: 0
Using a Mana Flask grants Guard equal to 100% of Flask's recovery amount for 4 seconds
</Item>
  <ItemSet id="1">
    <Slot name="Flask 2" itemId="1" active="true"/>
    <Slot name="Ring 1" itemId="2"/>
  </ItemSet>
</Items>
</PathOfBuilding2>"#;
    let report = calculate_build_detailed(
        &CalculateBuildRequest {
            code: encode_code(xml).unwrap(),
            data_dir: data_dir.clone(),
            enemy_level: 0,
            enemy_tier: EnemyTier::Pinnacle,
            mode_effective: true,
        },
        &BuildDetail {
            fresh_guard: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        report
            .output
            .utility_stats
            .get("Flask2GuardOnUse")
            .is_some_and(|grant| *grant > 0.0),
        "expected Flask2GuardOnUse > 0 in utility_stats: {:?}",
        report.output.utility_stats
    );
    let reference = report.reference.as_ref().expect("reference check");
    assert!(
        !reference.fresh_flask_guard,
        "fresh_flask_guard must be gated by parity_data.fresh_guard() on non-1.0 data"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}
