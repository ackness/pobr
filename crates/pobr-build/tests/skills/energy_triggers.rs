//! How often a meta gem triggers the spell socketed in it.
//!
//! Cast on Critical "gains 1 Energy per Power of enemies you Critically Hit
//! with Skills, modified by the percentage of the enemy's Ailment Threshold
//! the Critical Hit will deal" and "triggers all Socketed Spells and loses all
//! Energy on reaching maximum Energy", which is "10 maximum Energy per 0.1
//! seconds of base cast time of Socketed Spells". Comet's 1.0.0.1 base cast
//! time is 2.4 seconds: 240 Energy. `pobr_calc::calc::energy` has the rules
//! and their sources.

use pobr_build::SessionDetailExt;
use pobr_build::{BuildData, DataOrchestratorOptions, calculate_with_data, parse_build};
use pobr_calc::calc::OutputTable;
use pobr_calc::calc::trigger::EVENT_RATE_UNMODELLED;
use pobr_data::monster::EnemyTier;

/// Enemy level of every calculation here: the lowest a Pinnacle boss has.
const ENEMY_LEVEL: u32 = 82;
/// What every character here has besides its gems, so that a critical hit of
/// a level 20 spell is a visible share of that enemy's Ailment Threshold.
const SPELL_DAMAGE: &str = "10000% increased Spell Damage";
/// Level 20 Cast on Critical: 57% increased Energy gained.
const GEM_GAIN: f64 = 1.57;
/// A unique enemy's Power, and an ordinary monster's.
const BOSS: (EnemyTier, f64) = (EnemyTier::Pinnacle, 20.0);
const MONSTER: (EnemyTier, f64) = (EnemyTier::None, 1.0);

use crate::test_data as data;

#[test]
fn channel_time_to_trigger_uses_the_meta_gems_energy_capacity_and_continuous_gain() {
    let data = data();
    let xml = build_xml(&[], &[], COMET)
        .replace("MetaCastOnCritPlayer", "MetaCastWhileChannellingPlayer")
        .replace("Cast on Critical", "Cast while Channelling");
    let options = options(EnemyTier::None, &[]);
    let out = calculate(&data, &xml, &options);
    // Comet's 2.4 s base cast time = 240 Energy;
    // cast_while_channelling_gain_X_energy_per_second_while_channelling = 60.
    assert_eq!(out.channel_time_to_trigger, 4.0);
    let faster = calculate(
        &data,
        &xml,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec![
                SPELL_DAMAGE.into(),
                "Meta Skills gain 100% increased Energy".into(),
            ],
            ..options.clone()
        },
    );
    assert_eq!(faster.channel_time_to_trigger, 2.0);
    assert_eq!(out.dps, faster.dps);
    let two_spells = xml.replace("</Skill>", &format!("{}</Skill>", spark()));
    assert_eq!(
        calculate(&data, &two_spells, &options).channel_time_to_trigger,
        (310.0_f64 / 60.0 * 1e9).round() / 1e9
    );
    assert_eq!(
        comet(&data, EnemyTier::None, &[]).channel_time_to_trigger,
        0.0
    );
}

fn gem(skill_id: &str, name: &str) -> String {
    format!(
        r#"<Gem skillId="{skill_id}" nameSpec="{name}" level="20" quality="0" enabled="true"/>"#
    )
}

fn spark() -> String {
    gem("SparkPlayer", "Spark")
}

/// Comet in a Cast on Critical, with `socketed` more gems in the same meta
/// gem, and `others` as further skill groups. `main` is the 1-based group and
/// the active skill in it that the build calculates.
fn build_xml(socketed: &[String], others: &[String], main: (usize, usize)) -> String {
    let meta = format!(
        r#"<Skill enabled="true" mainActiveSkill="{}">{}{}{}</Skill>"#,
        if main.0 == 1 { main.1 } else { 1 },
        gem("MetaCastOnCritPlayer", "Cast on Critical"),
        gem("CometPlayer", "Comet"),
        socketed.concat(),
    );
    let others: String = others
        .iter()
        .enumerate()
        .map(|(index, gems)| {
            let active = if main.0 == index + 2 { main.1 } else { 1 };
            format!(r#"<Skill enabled="true" mainActiveSkill="{active}">{gems}</Skill>"#)
        })
        .collect();
    format!(
        r#"<PathOfBuilding2>
<Build level="90" className="Sorceress" ascendClassName="None" mainSocketGroup="{}"/>
<Skills defaultGemLevel="20" activeSkillSet="1"><SkillSet id="1">{meta}{others}</SkillSet></Skills>
</PathOfBuilding2>"#,
        main.0
    )
}

/// The Comet of the build above, in the first group.
const COMET: (usize, usize) = (1, 2);
/// The first skill of the group after the meta gem's.
const OTHER: (usize, usize) = (2, 1);

fn options(tier: EnemyTier, extra: &[&str]) -> DataOrchestratorOptions {
    DataOrchestratorOptions {
        enemy_level: ENEMY_LEVEL,
        enemy_tier: tier,
        mode_effective: true,
        extra_modifier_texts: std::iter::once(SPELL_DAMAGE)
            .chain(extra.iter().copied())
            .map(str::to_string)
            .collect(),
        ..Default::default()
    }
}

fn calculate(data: &BuildData, xml: &str, options: &DataOrchestratorOptions) -> OutputTable {
    let build = parse_build(xml).expect("parse synthetic build");
    calculate_with_data(&build, data, options).expect("calculate")
}

/// The Comet triggered by a Cast on Critical that Spark fills.
fn comet(data: &BuildData, tier: EnemyTier, extra: &[&str]) -> OutputTable {
    calculate(
        data,
        &build_xml(&[], &[spark()], COMET),
        &options(tier, extra),
    )
}

/// Spark itself, in the same build.
fn spark_by_hand(data: &BuildData, tier: EnemyTier) -> OutputTable {
    calculate(
        data,
        &build_xml(&[], &[spark()], OTHER),
        &options(tier, &[]),
    )
}

/// A rate the calculation rounds to nine decimal places.
fn assert_rate(actual: f64, expected: f64) {
    assert!(
        expected > 1e-4,
        "{expected}: too small for the rounding to tell"
    );
    assert!((actual - expected).abs() < 1e-9, "{actual} != {expected}");
}

/// The game's monster ailment threshold at the enemy level
/// (`base/monster_scaling.json`).
fn enemy_ailment_threshold() -> f64 {
    f64::from(
        data()
            .constants
            .monster_scaling
            .ailment_threshold_at(ENEMY_LEVEL),
    )
}

/// Energy one critical hit of `source` gives a gem.
fn energy_per_hit(source: &OutputTable, enemy_power: f64, gain: f64) -> f64 {
    assert!(source.crit_hit_avg > 0.0);
    let threshold = enemy_ailment_threshold();
    enemy_power * source.crit_hit_avg / threshold * gain
}

fn critical_hits_per_second(source: &OutputTable) -> f64 {
    source.effective_action_rate * source.hit_chance * source.crit_chance
}

/// What the gem's rule gives from the source skill's own numbers: its
/// critical hits per second over the whole number of them that fills the gem.
fn expected_rate(source: &OutputTable, enemy_power: f64, gain: f64, maximum: f64) -> f64 {
    let hits_to_fill = (maximum / energy_per_hit(source, enemy_power, gain)).ceil();
    critical_hits_per_second(source) / hits_to_fill
}

#[test]
fn the_gem_holds_ten_energy_per_tenth_of_a_second_of_its_spells() {
    let data = data();
    let options = options(BOSS.0, &[]);
    let comet = calculate(&data, &build_xml(&[], &[spark()], COMET), &options);
    assert_eq!(comet.energy_trigger_maximum, 240.0);
    // Spark's base cast time is 0.7 seconds.
    let both = calculate(&data, &build_xml(&[spark()], &[spark()], COMET), &options);
    assert_eq!(both.energy_trigger_maximum, 310.0);
}

#[test]
fn the_spell_is_used_as_often_as_critical_hits_fill_the_gem() {
    let data = data();
    for (tier, power) in [BOSS, MONSTER] {
        let source = spark_by_hand(&data, tier);
        let build = parse_build(&build_xml(&[], &[spark()], COMET)).unwrap();
        let session =
            pobr_build::calculate_with_data_session(&build, &data, &options(tier, &[])).unwrap();
        let triggered = session.output();
        assert!(!session.has_flag(EVENT_RATE_UNMODELLED));
        assert!(
            session
                .unsupported_modifier_texts()
                .iter()
                .all(|limit| !limit.starts_with("MetaTrigger:MetaCastOnCritPlayer:"))
        );
        let own = calculate(
            &data,
            &build_xml(&[], &[spark()], COMET),
            &DataOrchestratorOptions {
                energy_triggers: false,
                ..options(tier, &[])
            },
        );

        // It takes several critical hits: the rule's rounding up is in play.
        let energy = energy_per_hit(&source, power, GEM_GAIN);
        assert!(energy < 150.0, "{tier:?}: {energy}");
        assert_rate(triggered.energy_per_trigger_event, energy);
        let rate = expected_rate(&source, power, GEM_GAIN, 240.0);
        assert_rate(triggered.skill_trigger_rate, rate);
        assert_rate(triggered.effective_action_rate, rate);
        assert_eq!(
            triggered.energy_trigger_source.as_deref(),
            Some("SparkPlayer")
        );
        // The damage of one Comet stands; it happens at the other rate.
        let dps = own.dps * rate / own.effective_action_rate;
        assert!(
            (triggered.dps / dps - 1.0).abs() < 1e-6,
            "{tier:?}: {} != {dps}",
            triggered.dps
        );
        assert_eq!(triggered.total_hit_avg, own.total_hit_avg);
        // Off, the gem is left out: nothing of it is reported.
        assert_eq!(own.skill_trigger_rate, 0.0, "{tier:?}");
        assert_eq!(own.energy_trigger_maximum, 0.0);
        assert_eq!(own.energy_trigger_source, None);
    }
}

#[test]
fn an_ordinary_monster_fills_the_gem_more_slowly_than_a_unique_one() {
    let data = data();
    let boss = comet(&data, BOSS.0, &[]);
    let monster = comet(&data, MONSTER.0, &[]);
    assert!(
        monster.skill_trigger_rate < boss.skill_trigger_rate / 10.0,
        "{} against {}",
        monster.skill_trigger_rate,
        boss.skill_trigger_rate
    );
}

#[test]
fn a_hit_that_fills_the_gem_triggers_it_once() {
    let data = data();
    // A hundred times the damage again: one critical hit gives more than the
    // gem holds, and what is over is lost.
    let more = ["9900% more Spell Damage"];
    let source = calculate(
        &data,
        &build_xml(&[], &[spark()], OTHER),
        &options(BOSS.0, &more),
    );
    assert!(energy_per_hit(&source, BOSS.1, GEM_GAIN) > 600.0);
    let triggered = comet(&data, BOSS.0, &more);
    assert_rate(
        triggered.skill_trigger_rate,
        critical_hits_per_second(&source),
    );
}

#[test]
fn modifiers_to_energy_gained_fill_the_gem_sooner() {
    let data = data();
    let source = spark_by_hand(&data, BOSS.0);
    let plain = expected_rate(&source, BOSS.1, GEM_GAIN, 240.0);
    for (line, gain) in [
        // 57% from the gem's level and 100%: increases add.
        ("Meta Skills gain 100% increased Energy", 2.57),
        ("Meta Skills gain 20% reduced Energy", 1.37),
        ("Meta Skills gain 50% more Energy", GEM_GAIN * 1.5),
        ("Energy Generation is doubled", GEM_GAIN * 2.0),
        // The Energy comes with a critical hit, so the condition holds
        // without the build's configuration saying so.
        (
            "Meta Skills gain 100% increased Energy if you've dealt a Critical Hit Recently",
            2.57,
        ),
    ] {
        let rate = expected_rate(&source, BOSS.1, gain, 240.0);
        assert!((rate / plain - 1.0).abs() > 0.05, "{line}: {rate}");
        assert_rate(comet(&data, BOSS.0, &[line]).skill_trigger_rate, rate);
    }
}

/// "25% chance for Trigger skills to refund half of Energy Spent": a quarter
/// of the rounds start with the gem half full.
#[test]
fn a_refund_of_half_the_energy_spent_shortens_the_next_round() {
    let data = data();
    let source = spark_by_hand(&data, BOSS.0);
    let energy = energy_per_hit(&source, BOSS.1, GEM_GAIN);
    let hits_to_gain = |target: f64| (target / energy).ceil();
    let hits_to_fill = 0.75 * hits_to_gain(240.0) + 0.25 * hits_to_gain(120.0);
    let with = comet(
        &data,
        BOSS.0,
        &["25% chance for Trigger skills to refund half of Energy Spent"],
    );
    assert_rate(
        with.skill_trigger_rate,
        critical_hits_per_second(&source) / hits_to_fill,
    );
    assert!(with.skill_trigger_rate > comet(&data, BOSS.0, &[]).skill_trigger_rate);
}

#[test]
fn the_source_is_the_skill_that_fills_the_gem_most_often() {
    let data = data();
    let fireball = gem("FireballPlayer", "Fireball");
    let others = [spark(), fireball];
    let by_hand = |group: usize| {
        calculate(
            &data,
            &build_xml(&[], &others, (group, 1)),
            &options(BOSS.0, &[]),
        )
    };
    let rates = [
        (
            "SparkPlayer",
            expected_rate(&by_hand(2), BOSS.1, GEM_GAIN, 240.0),
        ),
        (
            "FireballPlayer",
            expected_rate(&by_hand(3), BOSS.1, GEM_GAIN, 240.0),
        ),
    ];
    assert!((rates[0].1 / rates[1].1 - 1.0).abs() > 0.01, "{rates:?}");
    let best = if rates[0].1 > rates[1].1 {
        rates[0]
    } else {
        rates[1]
    };
    let triggered = calculate(
        &data,
        &build_xml(&[], &others, COMET),
        &options(BOSS.0, &[]),
    );
    assert_eq!(triggered.energy_trigger_source.as_deref(), Some(best.0));
    assert_rate(triggered.skill_trigger_rate, best.1);
}

#[test]
fn a_spell_with_nothing_to_fill_its_gem_reports_zero_dps_and_keeps_hit_damage() {
    let data = data();
    let options = options(BOSS.0, &[]);
    let xml = build_xml(&[], &[], COMET);
    let alone = calculate(&data, &xml, &options);
    let own = calculate(
        &data,
        &xml,
        &DataOrchestratorOptions {
            energy_triggers: false,
            ..options.clone()
        },
    );
    assert_eq!(alone.energy_trigger_maximum, 240.0);
    assert_eq!(alone.skill_trigger_rate, 0.0);
    assert_eq!(alone.energy_trigger_source, None);
    assert_eq!(alone.dps, 0.0);
    assert_eq!(alone.effective_action_rate, 0.0);
    assert_eq!(alone.total_hit_avg, own.total_hit_avg);
    assert!(alone.total_hit_avg > 0.0);
    let terms = alone.energy_trigger.as_ref().unwrap();
    assert!(!terms.at_own_rate);
    assert_eq!(terms.missing_source, Some("EnergyNeedsCriticalHits"));
}

/// "Energy cannot be gained from direct effects of Triggered Skills."
#[test]
fn a_spell_in_another_meta_gem_is_not_a_source() {
    let data = data();
    // Triggered spells cannot fill another gem, including unsupported event sources.
    for meta in [
        "MetaCastOnCritPlayer",
        "MetaCastOnDodgePlayer",
        "MetaCastWhenStunnedPlayer",
    ] {
        let other_meta = format!("{}{}", gem(meta, meta), spark());
        let comet = calculate(
            &data,
            &build_xml(&[], &[other_meta], COMET),
            &options(BOSS.0, &[]),
        );
        assert_eq!(comet.energy_trigger_source, None, "{meta}");
        assert_eq!(comet.skill_trigger_rate, 0.0, "{meta}");
    }
    // Nor is the Spark socketed next to the Comet.
    let together = calculate(
        &data,
        &build_xml(&[spark()], &[], COMET),
        &options(BOSS.0, &[]),
    );
    assert_eq!(together.energy_trigger_maximum, 310.0);
    assert_eq!(together.energy_trigger_source, None);
}

#[test]
fn a_skill_outside_a_meta_gem_is_untouched() {
    let data = data();
    let options = options(BOSS.0, &[]);
    let xml = build_xml(&[], &[spark()], OTHER);
    let by_hand = calculate(&data, &xml, &options);
    let off = calculate(
        &data,
        &xml,
        &DataOrchestratorOptions {
            energy_triggers: false,
            ..options.clone()
        },
    );
    assert_eq!(by_hand.energy_trigger_maximum, 0.0);
    assert_eq!(by_hand, off);
}

fn meta_xml(meta: &str, others: &[String], inputs: &[(&str, f64)]) -> String {
    let config: String = inputs
        .iter()
        .map(|(key, value)| format!(r#"<Input name="{key}" number="{value}"/>"#))
        .collect();
    build_xml(&[], others, COMET)
        .replace("MetaCastOnCritPlayer", meta)
        .replace(
            "</PathOfBuilding2>",
            &format!("<Config>{config}</Config></PathOfBuilding2>"),
        )
}

#[test]
fn unmodelled_meta_gems_report_their_gain_stats_instead_of_self_casting() {
    let data = data();
    for (meta, gain_stats) in [
        (
            "MetaReapersInvocationPlayer",
            &["melee_kill_invocation_gain_X_centienergy_per_monster_power_on_melee_kill"][..],
        ),
        (
            "MetaCastOnMeleeStunPlayer",
            &[
                "cast_on_melee_stun_gain_X_centienergy_per_monster_power_on_heavy_stun",
                "cast_on_melee_stun_gain_X_centienergy_per_monster_power_on_stun",
            ][..],
        ),
        (
            // This meta gem has Meta + Triggers, without GeneratesEnergy.
            "MetaCastWhenDamageTakenPlayer",
            &["cast_on_damage_taken_gain_X_centienergy_when_hit"][..],
        ),
        (
            // Its support half carries the trigger marker; the meta lacks Triggers.
            "MetaCastWhenStunnedPlayer",
            &["cast_when_stunned_gain_X_centienergy_when_stunned"][..],
        ),
        (
            // This support half has no cast-time-based Energy capacity stat.
            "MetaCastOnDeathPlayer",
            &["cast_on_death_gain_X_centienergy_on_death"][..],
        ),
        (
            "MetaCastOnCharmUsePlayer",
            &["cast_on_using_charm_gain_X_centienergy_per_charm_charge_used_on_using_charm"][..],
        ),
        (
            "MetaBarrierInvocationPlayer",
            &["barrier_invocation_gain_1_energy_per_X_energy_shield_damage_taken_when_hit"][..],
        ),
        (
            "MetaCastFireSpellOnHitPlayer",
            &["cast_fire_spell_on_hit_gain_X_centienergy_per_monster_power_on_hit"][..],
        ),
        (
            "MetaCastLightningSpellOnHitPlayer",
            &["cast_lightning_spell_on_hit_gain_X_centienergy_per_monster_power_on_hit"][..],
        ),
        (
            "MetaCastOnMeleeKillPlayer",
            &["cast_on_melee_kill_gain_X_centienergy_per_monster_power_on_melee_kill"][..],
        ),
    ] {
        let host = match meta {
            "MetaCastFireSpellOnHitPlayer" => "FireballPlayer",
            "MetaCastLightningSpellOnHitPlayer" => "SparkPlayer",
            _ => "CometPlayer",
        };
        let build = parse_build(&meta_xml(meta, &[], &[]).replace("CometPlayer", host)).unwrap();
        let session = pobr_build::calculate_with_data_session(
            &build,
            &data,
            &DataOrchestratorOptions::default(),
        )
        .unwrap();
        assert!(session.has_flag(EVENT_RATE_UNMODELLED), "{meta}");
        let output = session.output();
        assert!(output.total_hit_avg > 0.0, "{meta}");
        assert_eq!(output.action_rate, 0.0, "{meta}");
        assert_eq!(output.effective_action_rate, 0.0, "{meta}");
        assert_eq!(output.skill_trigger_rate, 0.0, "{meta}");
        assert_eq!(output.dps, 0.0, "{meta}");
        assert!(session.unsupported_modifier_texts().contains(&format!(
            "MetaTrigger:{meta}:stat={}:host={host}: Energy trigger event rate is not modelled",
            gain_stats.join(", "),
        )));

        // With the Energy trigger model disabled, the spell uses its own rate.
        let own_rate_options = DataOrchestratorOptions {
            energy_triggers: false,
            ..DataOrchestratorOptions::against_reference_enemy()
        };
        let reference =
            pobr_build::calculate_with_data_session(&build, &data, &own_rate_options).unwrap();
        assert!(!reference.has_flag(EVENT_RATE_UNMODELLED), "{meta}");
        assert!(
            reference
                .unsupported_modifier_texts()
                .iter()
                .all(|limit| !limit.starts_with("MetaTrigger:"))
        );
        let mut own_data = data.clone();
        own_data
            .granted_effects
            .get_mut(meta)
            .unwrap()
            .skill_types
            .retain(|kind| kind != "Meta");
        let own =
            pobr_build::calculate_with_data_session(&build, &own_data, &own_rate_options).unwrap();
        assert!(reference.output().dps > 0.0, "{meta}");
        assert_eq!(reference.output(), own.output(), "{meta}");
    }
}

#[test]
fn a_meta_gem_without_energy_mechanics_does_not_report_an_energy_trigger() {
    let data = data();
    // Called Shots has Meta + Triggers but only modifies socketed Marks.
    let xml = meta_xml("MetaDeadeyeMarksPlayer", &[], &[])
        .replace("CometPlayer", "SnipersMarkPlayer")
        .replace("Comet", "Sniper's Mark");
    let build = parse_build(&xml).unwrap();
    let session =
        pobr_build::calculate_with_data_session(&build, &data, &DataOrchestratorOptions::default())
            .unwrap();
    assert!(!session.has_flag(EVENT_RATE_UNMODELLED));
    assert!(
        session
            .unsupported_modifier_texts()
            .iter()
            .all(|limit| !limit.starts_with("MetaTrigger:"))
    );
}

#[test]
fn incompatible_or_disabled_meta_gems_do_not_hide_self_cast_damage() {
    let data = data();
    for (meta, enabled, active) in [
        // The fire-only meta gem cannot trigger the cold Comet.
        ("MetaCastFireSpellOnHitPlayer", true, 2),
        ("MetaCastOnDodgePlayer", false, 1),
    ] {
        let mut build = parse_build(&meta_xml(meta, &[], &[])).unwrap();
        build.socket_groups[0].gem_skills[0].enabled = enabled;
        build.socket_groups[0].main_active_skill = Some(active);
        let session = pobr_build::calculate_with_data_session(
            &build,
            &data,
            &DataOrchestratorOptions::default(),
        )
        .unwrap();
        assert!(!session.has_flag(EVENT_RATE_UNMODELLED), "{meta}");
        assert!(session.output().effective_action_rate > 0.0, "{meta}");
        assert!(session.output().dps > 0.0, "{meta}");
        assert!(
            session
                .unsupported_modifier_texts()
                .iter()
                .all(|limit| !limit.starts_with("MetaTrigger:"))
        );
    }
}

#[test]
fn reference_meta_selection_skips_newly_recognized_gems_before_cast_on_crit() {
    let data = data();
    for first in ["MetaCastWhenStunnedPlayer", "MetaCastWhenDamageTakenPlayer"] {
        let xml = build_xml(&[], &[spark()], COMET).replace(
            r#"mainActiveSkill="2">"#,
            &format!(r#"mainActiveSkill="3">{}"#, gem(first, first)),
        );
        let build = parse_build(&xml).unwrap();
        let own_rate_options = DataOrchestratorOptions {
            energy_triggers: false,
            ..DataOrchestratorOptions::against_reference_enemy()
        };
        let reference =
            pobr_build::calculate_with_data_session(&build, &data, &own_rate_options).unwrap();
        assert!(!reference.has_flag(EVENT_RATE_UNMODELLED), "{first}");
        assert!(!reference.has_flag("TriggerSourceGlobal"), "{first}");
        assert!(
            reference
                .unsupported_modifier_texts()
                .iter()
                .all(|limit| !limit.starts_with("MetaTrigger:"))
        );
        let original = calculate(&data, &build_xml(&[], &[spark()], COMET), &own_rate_options);
        assert_eq!(reference.output().dps, original.dps, "{first}");
        assert_eq!(
            reference.output().action_rate,
            original.action_rate,
            "{first}"
        );
        assert_eq!(
            reference.output().total_hit_avg,
            original.total_hit_avg,
            "{first}"
        );
    }
}

#[test]
fn cast_on_block_uses_25_energy_per_block_and_configured_incoming_hits() {
    let data = data();
    let xml = meta_xml(
        "MetaCastOnBlockPlayer",
        &[],
        &[("energyIncomingHitRate", 8.0)],
    );
    let options = options(BOSS.0, &["+50% to Block chance"]);
    let out = calculate(&data, &xml, &options);
    assert_eq!(out.effective_block_chance, 50.0);
    assert_eq!(out.energy_trigger_maximum, 240.0);
    assert_eq!(out.energy_per_trigger_event, 25.0 * 1.57);
    // 8 incoming hits/s × 50% block / ceil(240 / 39.25) = 4 / 7.
    assert_rate(out.skill_trigger_rate, 4.0 / 7.0);
    assert_eq!(out.trigger_rate_cap, 4.0);
    let zero = calculate(
        &data,
        &xml.replace("number=\"8\"", "number=\"0\""),
        &options,
    );
    assert_eq!(zero.dps, 0.0);
    assert_eq!(zero.skill_trigger_rate, 0.0);
    assert!(!zero.energy_trigger.as_ref().unwrap().at_own_rate);
    let speed = xml
        .replace("energyIncomingHitRate", "enemySpeed")
        .replace("number=\"8\"", "number=\"125\"");
    assert_rate(
        calculate(&data, &speed, &options).skill_trigger_rate,
        4.0 / 7.0,
    );
    let both = meta_xml(
        "MetaCastOnBlockPlayer",
        &[],
        &[("energyIncomingHitRate", 0.0), ("enemySpeed", 125.0)],
    );
    assert_eq!(calculate(&data, &both, &options).dps, 0.0);
    let both = both.replace(
        "energyIncomingHitRate\" number=\"0",
        "energyIncomingHitRate\" number=\"4",
    );
    assert_rate(
        calculate(&data, &both, &options).skill_trigger_rate,
        2.0 / 7.0,
    );
    let stopped = meta_xml("MetaCastOnBlockPlayer", &[], &[("enemySpeed", 0.0)]);
    assert_eq!(calculate(&data, &stopped, &options).dps, 0.0);
    let no_block = calculate(
        &data,
        &xml,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec![SPELL_DAMAGE.into()],
            ..options
        },
    );
    assert!(!no_block.energy_trigger.as_ref().unwrap().at_own_rate);
    assert_eq!(no_block.skill_trigger_rate, 0.0);
    assert_eq!(no_block.dps, 0.0);
    assert!(no_block.total_hit_avg > 0.0);
    assert_eq!(
        no_block.energy_trigger.as_ref().unwrap().missing_source,
        Some("EnergyNeedsBlockChance")
    );
}

#[test]
fn cast_on_minion_death_uses_50_energy_times_killed_minion_power() {
    let data = data();
    let xml = meta_xml(
        "MetaCastOnMinionDeathPlayer",
        &[],
        &[
            ("energyMinionDeathsPerSecond", 6.0),
            ("energyMinionPower", 2.0),
        ],
    );
    let out = calculate(&data, &xml, &options(BOSS.0, &[]));
    assert_eq!(out.energy_trigger_maximum, 240.0);
    // 100 / stat value 2 = 50; 2 Power × 57% increased = 157 Energy.
    assert_eq!(out.energy_per_trigger_event, 157.0);
    assert_eq!(out.skill_trigger_rate, 3.0);
    let refund = calculate(
        &data,
        &xml,
        &options(
            BOSS.0,
            &["25% chance for Trigger skills to refund half of Energy Spent"],
        ),
    );
    assert_rate(refund.skill_trigger_rate, 6.0 / 1.75);
    let unset = calculate(
        &data,
        &meta_xml("MetaCastOnMinionDeathPlayer", &[], &[]),
        &options(BOSS.0, &[]),
    );
    assert_eq!(unset.dps, 0.0);
    assert!(unset.total_hit_avg > 0.0);
    assert!(!unset.energy_trigger.as_ref().unwrap().at_own_rate);
    assert_eq!(
        unset.energy_trigger.as_ref().unwrap().missing_source,
        Some("EnergyNeedsMinionDeaths")
    );
    let stopped = meta_xml(
        "MetaCastOnMinionDeathPlayer",
        &[],
        &[("energyMinionDeathsPerSecond", 0.0)],
    );
    let stopped = calculate(&data, &stopped, &options(BOSS.0, &[]));
    assert_eq!(stopped.dps, 0.0);
    assert!(!stopped.energy_trigger.as_ref().unwrap().at_own_rate);
}

#[test]
fn cast_on_elemental_ailment_uses_shocks_from_the_source_skill() {
    let data = data();
    let xml = meta_xml("MetaCastOnElementalAilmentPlayer", &[spark()], &[]);
    let options = options(BOSS.0, &["100% chance to Shock"]);
    let out = calculate(&data, &xml, &options);
    let source = calculate(&data, &build_xml(&[], &[spark()], OTHER), &options);
    assert_eq!(out.energy_trigger_maximum, 240.0);
    // 100 centienergy / 100 × unique Power 20 × 1.57 = 31.4/shock; ceil(240 / 31.4) = 8.
    assert_eq!(out.energy_per_trigger_event, 31.4);
    assert_rate(out.skill_trigger_rate, source.effective_action_rate / 8.0);
    assert_eq!(out.energy_trigger_source.as_deref(), Some("SparkPlayer"));
}

#[test]
fn spellslinger_stores_500_but_spends_300_on_comet_and_gains_14_per_spark() {
    let data = data();
    let xml = meta_xml("MetaSpellslingerPlayer", &[spark()], &[]);
    let options = options(BOSS.0, &[]);
    let out = calculate(&data, &xml, &options);
    let source = calculate(&data, &build_xml(&[], &[spark()], OTHER), &options);
    let terms = out.energy_trigger.as_ref().unwrap();
    assert_eq!(out.energy_trigger_maximum, 500.0);
    assert_eq!(terms.energy_per_trigger, 240.0);
    // 20 centienergy per 10 ms = 14 per 700 ms cast, then 57% increased.
    assert_eq!(out.energy_per_trigger_event, 21.98);
    assert_rate(
        out.skill_trigger_rate,
        source.effective_action_rate * 21.98 / 240.0,
    );
    assert!(terms.invocation);
    let stopped = meta_xml(
        "MetaSpellslingerPlayer",
        &[spark()],
        &[("energyInvocationUsesPerSecond", 0.0)],
    );
    assert_eq!(calculate(&data, &stopped, &options).dps, 0.0);
}

#[test]
fn spellslinger_counts_casts_while_critical_triggers_count_periodic_hits() {
    let data = data();
    let ball = gem("BallLightningPlayer", "Ball Lightning");
    for (extra, casts) in [(vec![], 1.0), (vec!["100% increased Cast Speed"], 2.0)] {
        let opts = options(BOSS.0, &extra);
        let source = calculate(&data, &build_xml(&[], &[ball.clone()], OTHER), &opts);
        // A 1000 ms base cast, but a hit every 200 ms while in range.
        assert_rate(source.action_rate, 5.0);
        let out = calculate(
            &data,
            &meta_xml("MetaSpellslingerPlayer", &[ball.clone()], &[]),
            &opts,
        );
        let terms = out.energy_trigger.as_ref().unwrap();
        assert_eq!(terms.source.as_deref(), Some("BallLightningPlayer"));
        assert_rate(terms.events_per_second, casts);
        assert_rate(terms.energy_per_event, 20.0 * GEM_GAIN);
        assert_rate(out.skill_trigger_rate, casts * 20.0 * GEM_GAIN / 240.0);

        let critical = calculate(
            &data,
            &meta_xml("MetaCastOnCritPlayer", &[ball.clone()], &[]),
            &opts,
        );
        assert_rate(
            critical.energy_trigger.as_ref().unwrap().events_per_second,
            critical_hits_per_second(&source),
        );
    }
}

#[test]
fn energy_triggered_periodic_payloads_keep_their_hit_cadence() {
    let data = data();
    for (skill, duration, active_rate, duration_modifier) in [
        ("SolarOrbPlayer", Some(10.0), 1.0 / 1.4, None),
        ("FirestormPlayer", Some(6.0), 5.0, None),
        ("BallLightningPlayer", None, 5.0, None),
        (
            "SolarOrbPlayer",
            Some(0.1),
            1.0 / 1.4,
            Some("99% reduced Skill Effect Duration"),
        ),
    ] {
        let mut opts = options(BOSS.0, &["+50% to Block chance"]);
        opts.extra_modifier_texts
            .extend(duration_modifier.map(str::to_string));
        let xml = meta_xml("MetaCastOnBlockPlayer", &[], &[]).replace("CometPlayer", skill);
        let unknown = calculate(&data, &xml, &opts);
        assert!(!unknown.energy_trigger.as_ref().unwrap().at_own_rate);
        assert_eq!(
            unknown.energy_trigger.as_ref().unwrap().missing_source,
            Some("EnergyNeedsIncomingHits")
        );
        let own = calculate(
            &data,
            &xml,
            &DataOrchestratorOptions {
                energy_triggers: false,
                ..opts.clone()
            },
        );
        assert_eq!(unknown.action_rate, 0.0);
        assert_eq!(unknown.dps, 0.0);
        assert_eq!(unknown.total_hit_avg, own.total_hit_avg);
        assert!(unknown.total_hit_avg > 0.0);
        // With energy_triggers disabled, the Energy cadence is skipped even with an explicit zero.
        let reference = calculate(
            &data,
            &meta_xml(
                "MetaCastOnBlockPlayer",
                &[],
                &[("energyIncomingHitRate", 0.0)],
            )
            .replace("CometPlayer", skill),
            &DataOrchestratorOptions {
                energy_triggers: false,
                periodic_uptime: false,
                ..opts.clone()
            },
        );
        assert_eq!(reference.energy_trigger, None);
        assert_rate(reference.action_rate, active_rate);

        for incoming in [100.0, 0.06, 0.0] {
            let xml = meta_xml(
                "MetaCastOnBlockPlayer",
                &[],
                &[("energyIncomingHitRate", incoming)],
            )
            .replace("CometPlayer", skill);
            let build = parse_build(&xml).unwrap();
            let session = pobr_build::calculate_with_data_session(&build, &data, &opts).unwrap();
            let out = session.output();
            let terms = out.energy_trigger.as_ref().unwrap();
            assert!(!terms.at_own_rate);
            let uptime = if incoming == 0.0 {
                0.0
            } else {
                duration.map_or(1.0, |seconds| {
                    (seconds * terms.triggers_per_second).min(1.0)
                })
            };
            let expected = active_rate * uptime;
            assert!(
                (out.action_rate - expected).abs() < 1e-9,
                "{skill}: {} != {expected}",
                out.action_rate
            );
            assert_eq!(out.effective_action_rate, out.action_rate);
            assert_eq!(
                out.skill_use_time.as_ref().unwrap().effective_rate,
                out.action_rate
            );
            assert!((out.dps - own.dps * expected / own.action_rate).abs() < 1e-6);
            for (stat, value) in [("ActionRate", out.action_rate), ("TotalDPS", out.dps)] {
                assert_eq!(
                    session.stat_formula(stat).unwrap().value,
                    value,
                    "{skill}: {stat}"
                );
            }
            assert_eq!(
                session
                    .derived_detail("EffectiveActionRate")
                    .unwrap()
                    .inputs,
                vec![("ActionRate".into(), out.action_rate)],
            );
            if incoming == 0.0 {
                let sustained = calculate(
                    &data,
                    &xml,
                    &DataOrchestratorOptions {
                        periodic_uptime: false,
                        ..opts.clone()
                    },
                );
                assert_eq!(sustained.action_rate, 0.0);
                assert_eq!(sustained.dps, 0.0);
            }
        }
    }
}

#[test]
fn energy_trigger_cadence_reuses_rain_limits_and_summary() {
    use pobr_calc::calc::{MinimalInput, energy, rain};
    use pobr_calc::{CalcConfig, Modifier};
    use pobr_data::prelude::ModType;
    use pobr_rules::session::CalculationSession;

    // Exercise the shared rain conversion directly; this does not assert that
    // a particular attack can be socketed in a spell-only meta gem.
    for reference_hits in [false, true] {
        for rate in [10.0, 0.5, 0.0] {
            let mut session = CalculationSession::new(MinimalInput {
                base_action_rate: 2.0,
                base_hit_min: 100.0,
                base_hit_max: 100.0,
                ..Default::default()
            })
            .with_config(
                CalcConfig::spell()
                    .with_multiplier("EnergyMinionDeathsPerSecond", rate)
                    .with_rain_hits_whenever_allowed(reference_hits),
            );
            session.add_modifiers([
                Modifier::number(energy::MAXIMUM_ENERGY, ModType::Base, 100.0),
                Modifier::number(energy::ENERGY_PER_MINION_POWER, ModType::Base, 100.0),
                Modifier::number(rain::LANDING_INTERVAL, ModType::Base, 80.0),
                Modifier::number(rain::HIT_INTERVAL, ModType::Base, 120.0),
                Modifier::number("ProjectileCount", ModType::Base, 5.0),
            ]);
            session.perform_minimal().unwrap();
            let out = session.output();
            let expected = if rate == 0.0 {
                0.0
            } else if reference_hits {
                1.0 / 0.12
            } else {
                (3.0 * rate).min(6.25)
            };
            assert!((out.action_rate - expected).abs() < 1e-9);
            assert_eq!(out.effective_action_rate, out.action_rate);
            assert_eq!(session.rain().unwrap().hits_per_second, out.action_rate);
            assert_eq!(
                session.stat_formula("ActionRate").unwrap().value,
                out.action_rate
            );
            assert_eq!(session.stat_formula("TotalDPS").unwrap().value, out.dps);
        }
    }
}

#[test]
fn elemental_invocation_spends_cast_time_energy_instead_of_its_500_storage() {
    let data = data();
    let xml = meta_xml("MetaElementalInvocationPlayer", &[spark()], &[]);
    let options = options(BOSS.0, &["100% chance to Shock"]);
    let out = calculate(&data, &xml, &options);
    let source = calculate(&data, &build_xml(&[], &[spark()], OTHER), &options);
    assert_eq!(out.energy_trigger_maximum, 500.0);
    assert_eq!(
        out.energy_trigger.as_ref().unwrap().energy_per_trigger,
        240.0
    );
    // 1 Energy × Power 20 × 68% increased at level 20 = 33.6.
    assert_eq!(out.energy_per_trigger_event, 33.6);
    assert_rate(
        out.skill_trigger_rate,
        source.effective_action_rate * 33.6 / 240.0,
    );
    let quality = xml.replace(
        "MetaElementalInvocationPlayer\" nameSpec=\"Cast on Critical\" level=\"20\" quality=\"0",
        "MetaElementalInvocationPlayer\" nameSpec=\"Cast on Critical\" level=\"20\" quality=\"20",
    );
    assert_eq!(
        calculate(&data, &quality, &options).energy_trigger_maximum,
        600.0
    );
}

#[test]
fn meta_supports_modify_energy_without_changing_the_payloads_own_rate() {
    let data = data();
    let xml = meta_xml(
        "MetaCastOnBlockPlayer",
        &[],
        &[("energyIncomingHitRate", 8.0)],
    )
    .replace(
        "</Skill>",
        &format!(
            "{}{}{}{}",
            gem("SupportBoundlessEnergyPlayerTwo", "Boundless Energy II"),
            gem("SupportEnergyRetentionPlayer", "Energy Retention"),
            "",
            "</Skill>"
        ),
    );
    let options = options(BOSS.0, &["+50% to Block chance"]);
    let out = calculate(&data, &xml, &options);
    // 25 × (1 + 0.57 + 0.45) = 50.5; 5 events from empty (240), 3 from half (120);
    // Energy Retention refunds half in 35% of cycles.
    assert_eq!(out.energy_per_trigger_event, 50.5);
    assert_rate(out.skill_trigger_rate, 4.0 / (0.65 * 5.0 + 0.35 * 3.0));
    let own = calculate(
        &data,
        &xml,
        &DataOrchestratorOptions {
            energy_triggers: false,
            ..options
        },
    );
    let expected = own.dps * out.energy_trigger.as_ref().unwrap().triggers_per_second
        / own.effective_action_rate;
    assert!((out.dps / expected - 1.0).abs() < 1e-9);
    assert_eq!(own.energy_trigger, None);
}

#[test]
fn ailment_energy_counts_ignite_damage_and_freeze_buildup_but_not_chill() {
    let data = data();
    let options = options(BOSS.0, &["100% chance to Ignite"]);
    let fireball = gem("FireballPlayer", "Fireball");
    let xml = meta_xml("MetaCastOnElementalAilmentPlayer", &[fireball.clone()], &[]);
    let build = parse_build(&build_xml(&[], &[fireball], OTHER)).unwrap();
    let source = pobr_build::calculate_with_data_session(&build, &data, &options).unwrap();
    let stats = source.energy_source_ailments();
    assert_eq!(stats.ignite_chance, 1.0);
    assert!(stats.ignite_damage > 0.0);
    let out = calculate(&data, &xml, &options);
    assert_rate(
        out.energy_per_trigger_event,
        20.0 * 1.57 * stats.ignite_damage / enemy_ailment_threshold(),
    );
    assert!(out.skill_trigger_rate > 0.0);

    let cold = gem("FrostboltPlayer", "Frostbolt");
    let xml = meta_xml("MetaCastOnElementalAilmentPlayer", &[cold], &[]);
    let frozen = calculate(&data, &xml, &options);
    assert_eq!(frozen.energy_per_trigger_event, 314.0); // 10 × 20 × 1.57.
    assert!(frozen.skill_trigger_rate > 0.0);
    let chilled = calculate(
        &data,
        &xml,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec![SPELL_DAMAGE.into(), "Cannot immobilise enemies".into()],
            ..options
        },
    );
    assert_eq!(chilled.skill_trigger_rate, 0.0);
    assert_eq!(chilled.dps, 0.0);
    assert!(chilled.total_hit_avg > 0.0);
    assert!(!chilled.energy_trigger.as_ref().unwrap().at_own_rate);
    assert_eq!(
        chilled.energy_trigger.as_ref().unwrap().missing_source,
        Some("EnergyNeedsAilments")
    );
    assert_eq!(chilled.energy_trigger_source, None);
}

#[test]
fn energy_meta_rates_and_dps_formulas_use_the_trigger_source() {
    let data = data();
    let fireball = gem("FireballPlayer", "Fireball");
    for (meta, spell, sources, inputs, extra) in [
        (
            "MetaCastOnElementalAilmentPlayer",
            "CometPlayer",
            vec![fireball],
            vec![],
            vec!["100% chance to Ignite"],
        ),
        (
            "MetaCastOnBlockPlayer",
            "IceNovaPlayer",
            vec![],
            vec![("energyIncomingHitRate", 8.0)],
            vec!["+50% to Block chance"],
        ),
        (
            "MetaSpellslingerPlayer",
            "LivingBombPlayer",
            vec![spark()],
            vec![],
            vec![],
        ),
        (
            "MetaCastOnMinionDeathPlayer",
            "CometPlayer",
            vec![],
            vec![
                ("energyMinionDeathsPerSecond", 6.0),
                ("energyMinionPower", 2.0),
            ],
            vec![],
        ),
    ] {
        let xml = meta_xml(meta, &sources, &inputs).replace("CometPlayer", spell);
        let mut build = parse_build(&xml).unwrap();
        assert_eq!(
            pobr_build::resolve_main_skill_selection(&build, &data)
                .unwrap()
                .2,
            spell
        );
        let options = options(BOSS.0, &extra);
        let session = pobr_build::calculate_with_data_session(&build, &data, &options).unwrap();
        let game = session.output();
        let own = calculate_with_data(
            &build,
            &data,
            &DataOrchestratorOptions {
                energy_triggers: false,
                ..options.clone()
            },
        )
        .unwrap();
        assert!(game.energy_trigger.is_some(), "{meta}");
        assert!(!game.energy_trigger.as_ref().unwrap().at_own_rate, "{meta}");
        assert!(
            game.skill_trigger_rate > 0.0,
            "{meta}: {:?}",
            game.energy_trigger
        );
        assert!(game.dps != own.dps, "{meta}");
        assert_eq!(own.energy_trigger, None);
        if matches!(
            meta,
            "MetaCastOnBlockPlayer" | "MetaCastOnMinionDeathPlayer"
        ) {
            for key in [
                "energyIncomingHitRate",
                "enemySpeed",
                "energyMinionDeathsPerSecond",
            ] {
                build.config.raw_inputs.values.remove(key);
            }
            let unset = calculate_with_data(&build, data, &options).unwrap();
            assert!(
                !unset.energy_trigger.as_ref().unwrap().at_own_rate,
                "{meta}"
            );
            assert!(
                unset
                    .energy_trigger
                    .as_ref()
                    .unwrap()
                    .missing_source
                    .is_some(),
                "{meta}"
            );
            assert_eq!(unset.energy_trigger_source, None, "{meta}");
            assert_eq!(unset.dps, 0.0, "{meta}");
            assert_eq!(unset.total_hit_avg, own.total_hit_avg, "{meta}");
        }
        assert!(session.derived_detail("SkillTriggerRate").is_some());
        let steps = session.stat_formula("TotalDPS").expect("trigger DPS steps");
        assert_eq!(steps.value, game.dps);
        assert!(
            steps
                .steps
                .iter()
                .any(|step| step.op == pobr_calc::calc::FormulaOp::EnergyTrigger)
        );
        eprintln!(
            "{meta} {spell}: game TotalDPS={} own-rate TotalDPS={}, maximum={}, energy/event={}, rate={}",
            game.dps,
            own.dps,
            game.energy_trigger_maximum,
            game.energy_per_trigger_event,
            game.skill_trigger_rate
        );
    }
}

#[test]
fn meta_gems_zero_rate_and_dps_and_explain_missing_energy_sources() {
    let data = data();
    for meta in [
        "MetaCastOnCritPlayer",
        "MetaCastOnElementalAilmentPlayer",
        "MetaCastOnBlockPlayer",
        "MetaCastOnDodgePlayer",
        "MetaSpellslingerPlayer",
        "MetaCastOnMinionDeathPlayer",
        "MetaElementalInvocationPlayer",
    ] {
        let xml = meta_xml(meta, &[], &[]).replace("CometPlayer", "FireballPlayer");
        let build = parse_build(&xml).unwrap();
        let session =
            pobr_build::calculate_with_data_session(&build, &data, &options(BOSS.0, &[])).unwrap();
        let game = session.output();
        let own = calculate(
            &data,
            &xml,
            &DataOrchestratorOptions {
                energy_triggers: false,
                ..options(BOSS.0, &[])
            },
        );
        assert!(own.dps > 0.0, "{meta}");
        assert_eq!(own.energy_trigger, None, "{meta}");
        assert_eq!(game.dps, 0.0, "{meta}");
        assert_eq!(game.ignite_dps, 0.0, "{meta}");
        assert_eq!(game.combined_dps, 0.0, "{meta}");
        assert_eq!(game.action_rate, 0.0, "{meta}");
        assert_eq!(game.effective_action_rate, 0.0, "{meta}");
        assert_eq!(game.total_hit_avg, own.total_hit_avg, "{meta}");
        assert!(game.total_hit_avg > 0.0, "{meta}");
        let terms = game.energy_trigger.as_ref().unwrap();
        assert!(!terms.at_own_rate, "{meta}");
        assert_eq!(terms.source, None, "{meta}");
        assert_eq!(terms.rate_multiplier, 0.0, "{meta}");
        let rate_detail = session.derived_detail("SkillTriggerRate").unwrap();
        assert_eq!(rate_detail.formula, "0 * EnergyEventRate", "{meta}");
        assert!(
            rate_detail
                .context
                .iter()
                .any(|(id, value)| Some(id.as_str()) == terms.missing_source && *value == 1.0),
            "{meta}: {:?}",
            rate_detail.context
        );
        let cap_detail = session.derived_detail("TriggerRateCap").unwrap();
        assert_eq!(cap_detail.formula, "EnergyTriggerRateCap", "{meta}");
        assert!(
            cap_detail
                .context
                .iter()
                .any(|(id, value)| Some(id.as_str()) == terms.missing_source && *value == 1.0),
            "{meta}: {:?}",
            cap_detail.context
        );
        let detail = session.derived_detail("EffectiveActionRate").unwrap();
        assert_eq!(
            detail.inputs,
            vec![("SkillTriggerRate".into(), 0.0)],
            "{meta}"
        );
    }
}

#[test]
fn cast_on_dodge_uses_dodge_roll_distance_and_supports_zero_and_cannot_dodge() {
    let data = data();
    // Base DodgeRollPlayer travel distance = 46 decimetres (4.6 m).
    // Cast on Dodge L20: 2 Energy/m * 4.6 m * (1 + 57%) = 14.444 Energy/roll.
    // Comet requires 240 Energy -> ceil(240 / 14.444) = 17 rolls/trigger.
    // At 2.0 rolls/s -> 2.0 / 17.0 triggers/s.
    let base_xml = meta_xml(
        "MetaCastOnDodgePlayer",
        &[],
        &[("energyDodgeRollsPerSecond", 2.0)],
    );
    let base = calculate(&data, &base_xml, &options(BOSS.0, &[]));
    let terms = base.energy_trigger.as_ref().unwrap();
    assert!(!terms.at_own_rate);
    assert_eq!(terms.source.as_deref(), Some("DodgeRoll"));
    assert!((terms.energy_per_event - 2.0 * 4.6 * 1.57).abs() < 1e-6);
    assert!((terms.triggers_per_second - 2.0 / 17.0).abs() < 1e-6);
    assert!(base.dps > 0.0);

    // Bonus Dodge Roll distance from equipment/runes (+0.3 m -> 4.9 m):
    // 2 * 4.9 * 1.57 = 15.386 Energy/roll -> ceil(240 / 15.386) = 16 rolls/trigger.
    let extended = calculate(
        &data,
        &base_xml,
        &options(BOSS.0, &["+0.3 metres to Dodge Roll distance"]),
    );
    let ext_terms = extended.energy_trigger.as_ref().unwrap();
    assert!((ext_terms.energy_per_event - 2.0 * 4.9 * 1.57).abs() < 1e-6);
    assert!((ext_terms.triggers_per_second - 2.0 / 16.0).abs() < 1e-6);
    assert!(extended.dps > base.dps);

    // Gemling alt quality (Advanced Thaumaturgy, node 14429) on Cast on Dodge
    // (20% Q * 0.25 = 5 decimetres = +0.5 m -> 5.1 m):
    // 2 * 5.1 * 1.57 = 16.014 Energy/roll -> ceil(240 / 16.014) = 15 rolls/trigger.
    let mut gemling_build = parse_build(&base_xml).unwrap();
    gemling_build.socket_groups[0].gem_skills[0].quality = 20;
    gemling_build
        .tree
        .allocated_nodes
        .push(pobr_data::passive_tree::NodeId(14429));
    let gemling = calculate_with_data(&gemling_build, &data, &options(BOSS.0, &[])).unwrap();
    let gemling_terms = gemling.energy_trigger.as_ref().unwrap();
    assert!((gemling_terms.energy_per_event - 2.0 * 5.1 * 1.57).abs() < 1e-6);
    assert!((gemling_terms.triggers_per_second - 2.0 / 15.0).abs() < 1e-6);

    // Explicit 0 stops triggering.
    let zero_xml = meta_xml(
        "MetaCastOnDodgePlayer",
        &[],
        &[("energyDodgeRollsPerSecond", 0.0)],
    );
    let zero = calculate(&data, &zero_xml, &options(BOSS.0, &[]));
    assert!(!zero.energy_trigger.as_ref().unwrap().at_own_rate);
    assert_eq!(zero.dps, 0.0);
    assert_eq!(zero.skill_trigger_rate, 0.0);

    // Cannot Dodge Roll (Unwavering Stance) reports 0 trigger rate / 0 DPS with EnergyNeedsDodgeRoll.
    let no_dodge = calculate(
        &data,
        &base_xml,
        &options(BOSS.0, &["Cannot Dodge Roll or Sprint"]),
    );
    let no_dodge_terms = no_dodge.energy_trigger.as_ref().unwrap();
    assert!(!no_dodge_terms.at_own_rate);
    assert_eq!(no_dodge_terms.missing_source, Some("EnergyNeedsDodgeRoll"));
    assert_eq!(no_dodge.dps, 0.0);
    assert!(no_dodge.total_hit_avg > 0.0);
}

#[test]
fn explicit_zero_invocation_use_stops_even_without_an_energy_source() {
    let data = data();
    for meta in ["MetaSpellslingerPlayer", "MetaElementalInvocationPlayer"] {
        let xml = meta_xml(meta, &[], &[("energyInvocationUsesPerSecond", 0.0)])
            .replace("CometPlayer", "FireballPlayer");
        let out = calculate(&data, &xml, &options(BOSS.0, &[]));
        assert_eq!(out.dps, 0.0, "{meta}");
        assert_eq!(out.ignite_dps, 0.0, "{meta}");
        assert_eq!(out.combined_dps, 0.0, "{meta}");
        assert!(!out.energy_trigger.as_ref().unwrap().at_own_rate, "{meta}");
    }
}

#[test]
fn manual_invocation_cadence_caps_energy_throughput() {
    let data = data();
    let xml = meta_xml(
        "MetaSpellslingerPlayer",
        &[spark()],
        &[("energyInvocationUsesPerSecond", 0.1)],
    );
    let out = calculate(
        &data,
        &xml,
        &options(BOSS.0, &["Meta Skills gain 10000% increased Energy"]),
    );
    assert_eq!(out.energy_trigger_maximum, 500.0);
    assert_eq!(out.trigger_rate_cap, 0.2); // two 240-Energy cycles per activation fit in 500.
    assert_eq!(out.skill_trigger_rate, 0.2);
    assert!(out.energy_trigger.as_ref().unwrap().energy_limited_rate > 0.1);
}

#[test]
fn ritual_cadence_caps_invoked_spells_without_assuming_energy() {
    use pobr_build::diagnose;
    use pobr_build::usage::{LineStatus, line_usage};

    // PassiveSkills node 11230 carries keystone_auto_invocation. Its two-second
    // interval and 50% less spent apply to spells invoked by the meta gem.
    let allocate = |xml: &str| {
        xml.replace(
            "</PathOfBuilding2>",
            r#"<Tree activeSpec="1"><Spec nodes="11230" treeVersion="1_0"/></Tree></PathOfBuilding2>"#,
        )
    };
    let data = data();
    let meta = "MetaElementalInvocationPlayer";
    let xml = meta_xml(meta, &[spark()], &[]);
    let low = options(MONSTER.0, &["100% chance to Shock"]);
    let plain = calculate(data, &xml, &low);
    let automatic = calculate(data, &allocate(&xml), &low);
    let terms = automatic.energy_trigger.as_ref().unwrap();
    assert_eq!(terms.maximum_energy, 500.0);
    assert_eq!(terms.energy_per_trigger, 120.0);
    assert_eq!(automatic.energy_per_trigger_event, 1.68);
    assert_eq!(
        automatic.energy_per_trigger_event,
        plain.energy_per_trigger_event
    );
    assert_eq!(automatic.trigger_rate_cap, 2.0);
    assert!(2.0 * plain.skill_trigger_rate < 0.5);
    assert!((automatic.skill_trigger_rate - 2.0 * plain.skill_trigger_rate).abs() <= 2e-9);
    assert_eq!(automatic.total_hit_avg, plain.total_hit_avg);
    assert!((automatic.dps / plain.dps - 2.0).abs() < 1e-8);

    // keystone_auto_invocation pauses only gain. At 75% paused time,
    // a quarter of qualified events still grant the same Energy per event.
    for pause in [75.0, 100.0] {
        let paused_xml = meta_xml(
            meta,
            &[spark()],
            &[("invocationEnergyPausedPercent", pause)],
        );
        let paused = calculate(data, &allocate(&paused_xml), &low);
        let paused_terms = paused.energy_trigger.as_ref().unwrap();
        assert_eq!(paused_terms.energy_per_event, terms.energy_per_event);
        assert_eq!(paused_terms.trigger_rate_cap, terms.trigger_rate_cap);
        assert!(
            (paused_terms.events_per_second / terms.events_per_second - (1.0 - pause / 100.0))
                .abs()
                < 1e-8
        );
        assert!((paused.dps / automatic.dps - (1.0 - pause / 100.0)).abs() < 1e-8);

        let without_keystone = calculate(data, &paused_xml, &low);
        assert_eq!(without_keystone.energy_trigger, plain.energy_trigger);
    }

    let high = options(
        BOSS.0,
        &[
            "100% chance to Shock",
            "Meta Skills gain 10000% increased Energy",
        ],
    );
    let manual_zero = meta_xml(meta, &[spark()], &[("energyInvocationUsesPerSecond", 0.0)]);
    let high_xml = allocate(&manual_zero);
    let capped = calculate(data, &high_xml, &high);
    assert!(capped.energy_trigger.as_ref().unwrap().energy_limited_rate > 2.0);
    // Elemental Invocation's description permits repeated spells per use.
    // Four 120-Energy cycles fit in 500 Energy at each two-second opportunity.
    assert_eq!(capped.trigger_rate_cap, 2.0);
    assert_eq!(capped.skill_trigger_rate, 2.0);
    assert_eq!(capped.effective_action_rate, 2.0);

    // Keep the same Energy supply and cost to isolate a synthetic single-cycle
    // Invocation. The Invocation type and capacity alone cannot grant repeats.
    let mut single_cycle_data = data.clone();
    single_cycle_data
        .granted_effects
        .get_mut(meta)
        .unwrap()
        .active_skill = Some("test_single_cycle_invocation".into());
    let single = calculate(&single_cycle_data, &high_xml, &high);
    assert_eq!(single.trigger_rate_cap, 0.5);
    assert_eq!(single.skill_trigger_rate, 0.5);
    assert!((capped.dps / single.dps - 4.0).abs() < 1e-8);

    let no_source = allocate(&meta_xml(meta, &[], &[]));
    let build = parse_build(&no_source).unwrap();
    let missing = calculate(data, &no_source, &high);
    let terms = missing.energy_trigger.as_ref().unwrap();
    assert_eq!(terms.missing_source, Some("EnergyNeedsAilments"));
    assert!(!terms.at_own_rate);
    assert_eq!(missing.skill_trigger_rate, 0.0);
    assert_eq!(missing.combined_dps, 0.0);
    assert!(missing.total_hit_avg > 0.0);
    let diagnosis = diagnose(&build, data, &high).unwrap();
    assert!(
        line_usage(&diagnosis, &build, data)
            .lines
            .iter()
            .any(|line| {
                line.source_id.as_deref() == Some("node.11230")
                    && line
                        .text
                        .as_deref()
                        .is_some_and(|text| text.contains("cannot gain"))
                    && line.status == LineStatus::Applied
            })
    );

    for xml in [
        build_xml(&[], &[spark()], COMET),
        build_xml(&[], &[gem("CometPlayer", "Comet")], OTHER),
    ] {
        let unrelated = calculate(data, &xml, &high);
        let allocated = calculate(data, &allocate(&xml), &high);
        assert_eq!(allocated.energy_trigger, unrelated.energy_trigger);
        assert_eq!(allocated.dps, unrelated.dps);
    }
}

#[test]
fn invocation_spell_crit_damage_and_damage_require_both_invocation_and_spell() {
    use pobr_build::calculate_with_data_session;

    let data = data();
    let crit_line = "Invocation Spells have 50% increased Critical Damage Bonus";
    let dmg_line = "Invocated Spells deal 15% increased Damage";
    let calc_sess = |xml: &str, extra: &[&str]| {
        let build = parse_build(xml).unwrap();
        let opts = DataOrchestratorOptions {
            enemy_level: ENEMY_LEVEL,
            enemy_tier: BOSS.0,
            mode_effective: true,
            extra_modifier_texts: extra.iter().map(|s| (*s).to_string()).collect(),
            ..Default::default()
        };
        calculate_with_data_session(&build, &data, &opts).unwrap()
    };

    // 1. Invoked Comet in Elemental Invocation receives both Invocation + Spell bonuses.
    let invoked_xml = meta_xml("MetaElementalInvocationPlayer", &[spark()], &[]);
    let invoked_plain = calc_sess(&invoked_xml, &[]);
    let invoked_crit = calc_sess(&invoked_xml, &[crit_line]);
    let invoked_dmg = calc_sess(&invoked_xml, &[dmg_line]);
    assert!(invoked_crit.unsupported_modifier_texts().is_empty());
    assert!(invoked_dmg.unsupported_modifier_texts().is_empty());
    assert!(invoked_plain.config().condition("InvocationSkill"));
    let plain_extra_crit = invoked_plain.output().crit_multiplier - 1.0;
    let buffed_extra_crit = invoked_crit.output().crit_multiplier - 1.0;
    assert!(
        (buffed_extra_crit / plain_extra_crit - 1.5).abs() < 1e-6,
        "expected 1.5x extra crit mult on invoked Comet: {plain_extra_crit} -> {buffed_extra_crit}"
    );
    assert!(
        (invoked_dmg.output().total_hit_avg / invoked_plain.output().total_hit_avg - 1.15).abs()
            < 1e-6,
        "expected 1.15x hit avg on invoked Comet: {} -> {}",
        invoked_plain.output().total_hit_avg,
        invoked_dmg.output().total_hit_avg
    );

    // 2. Hand-cast Comet receives neither bonus.
    let hand_xml = build_xml(&[], &[gem("CometPlayer", "Comet")], OTHER);
    let hand_plain = calc_sess(&hand_xml, &[]);
    let hand_buffed = calc_sess(&hand_xml, &[crit_line, dmg_line]);
    assert!(!hand_plain.config().condition("InvocationSkill"));
    assert_eq!(
        hand_buffed.output().crit_multiplier,
        hand_plain.output().crit_multiplier
    );
    assert_eq!(
        hand_buffed.output().total_hit_avg,
        hand_plain.output().total_hit_avg
    );

    // 3. Comet triggered by a non-Invocation meta (Cast on Critical) receives neither bonus.
    let coc_xml = build_xml(&[], &[spark()], COMET);
    let coc_plain = calc_sess(&coc_xml, &[]);
    let coc_buffed = calc_sess(&coc_xml, &[crit_line, dmg_line]);
    assert!(!coc_plain.config().condition("InvocationSkill"));
    assert_eq!(
        coc_buffed.output().crit_multiplier,
        coc_plain.output().crit_multiplier
    );
    assert_eq!(
        coc_buffed.output().total_hit_avg,
        coc_plain.output().total_hit_avg
    );

    // 4. An Invocation meta gem itself has SkillType:Invocation without ModFlags::SPELL,
    // so the Spell-guarded Critical Damage Bonus modifier must remain inactive.
    let meta_self_xml = invoked_xml.replace("mainActiveSkill=\"2\"", "mainActiveSkill=\"1\"");
    let meta_self = calc_sess(&meta_self_xml, &[crit_line]);
    assert!(meta_self.config().condition("InvocationSkill"));
    assert!(
        meta_self
            .evaluated_stat_mods("CritMultiplier")
            .iter()
            .filter(|m| {
                m.modifier
                    .origin
                    .as_ref()
                    .and_then(|o| o.raw_text.as_deref())
                    == Some(crit_line)
            })
            .all(|m| !m.active)
    );
}

#[test]
fn contagion_without_melee_kills_has_zero_damage_in_dot_breakdowns() {
    let xml =
        meta_xml("MetaCastOnMeleeKillPlayer", &[], &[]).replace("CometPlayer", "ContagionPlayer");
    let build = parse_build(&xml).unwrap();
    let session =
        pobr_build::calculate_with_data_session(&build, data(), &Default::default()).unwrap();
    let out = session.output();
    assert!(session.has_flag(EVENT_RATE_UNMODELLED));
    assert_eq!(out.skill_dot_instance, 0.0);
    assert_eq!(out.total_dot_dps, 0.0);
    assert_eq!(out.combined_dps, 0.0);
    for stat in ["TotalDotDPS", "CombinedDPS"] {
        assert_eq!(session.stat_formula(stat).expect(stat).value, 0.0);
    }
    for (stat, input) in [
        ("TotalDot", "SkillDotInstance"),
        ("WithDotDPS", "SkillDotBeforeRound"),
        ("CullingDPS", "DotDPSBeforeCull"),
        ("ReservationDPS", "DotDPSBeforeCull"),
    ] {
        let detail = session.derived_detail(stat).expect(stat);
        assert!(
            detail.inputs.contains(&(input.into(), 0.0)),
            "{stat}: {:?}",
            detail.inputs
        );
    }
}
