//! Conditional offence uses the selected skill and explicit enemy state.
//! Sources: game stats damage_+%_vs_frozen_enemies,
//! bleeding_magnitude_+%_against_pinned_enemies, triggered_spell_spell_damage_+%,
//! and Coming Calamity's three 40% Herald bonuses (passive 28044).

use pobr_build::{Build, BuildData, DataOrchestratorOptions, calculate_with_data, parse_build};
use pobr_calc::calc::OutputTable;

use crate::test_data as data;

fn gem(id: &str) -> String {
    format!(r#"<Gem skillId="{id}" level="20" quality="0" enabled="true"/>"#)
}

fn build(skill: &str, other_groups: &str, config: &str) -> Build {
    parse_build(&format!(
        r#"<PathOfBuilding2>
<Build level="80" className="Sorceress" ascendClassName="None" mainSocketGroup="1"/>
<Skills><Skill enabled="true" mainActiveSkill="1">{}</Skill>{other_groups}</Skills>
<Config>{config}</Config>
</PathOfBuilding2>"#,
        gem(skill)
    ))
    .unwrap()
}

fn calc(build: &Build, data: &BuildData, lines: &[&str]) -> OutputTable {
    calculate_with_data(
        build,
        data,
        &DataOrchestratorOptions {
            mode_effective: true,
            extra_modifier_texts: lines.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        },
    )
    .unwrap()
}

fn close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-6, "{actual} != {expected}");
}

#[test]
fn sustained_flammability_is_a_separate_same_target_assumption() {
    let data = data();
    let run = |input: &str| calc(&build("FireballPlayer", "", input), &data, &[]);
    let first = run("");
    let ignited = run(r#"<Input name="conditionEnemyIgnited" boolean="true"/>"#);
    let repeated = run(r#"<Input name="conditionSustainedFlammability" boolean="true"/>"#);
    let disabled = run(r#"<Input name="conditionSustainedFlammability" boolean="false"/>"#);
    let ignite = |out: &OutputTable| {
        out.ailment_terms
            .iter()
            .find(|(kind, _)| *kind == pobr_data::prelude::AilmentType::Ignite)
            .unwrap()
            .1
            .passes[0]
            .1
    };
    let single = ignite(&first);
    assert!(single.apply_chance > 0.0 && single.apply_chance < 1.0);
    close(ignite(&disabled).apply_chance, single.apply_chance);
    close(ignite(&ignited).apply_chance, single.apply_chance);
    let sustained = ignite(&repeated);
    assert!(sustained.apply_chance > single.apply_chance);
    close(single.prior_flammability, 0.0);
    close(
        sustained.prior_flammability,
        (single.hits_per_second * single.hit_chance * 8.0 - 1.0) * single.apply_chance * 100.0,
    );
    let placeholder = run(r#"<Placeholder name="conditionSustainedFlammability" boolean="true"/>"#);
    close(ignite(&placeholder).prior_flammability, 0.0);
    let supported = parse_build(&format!(
        r#"<PathOfBuilding2><Build level="80" className="Sorceress" mainSocketGroup="1"/>
        <Skills><Skill>{}{}</Skill></Skills>
        <Config><Input name="conditionSustainedFlammability" boolean="true"/></Config>
        </PathOfBuilding2>"#,
        gem("FireballPlayer"),
        gem("SupportElementalFocusPlayer")
    ))
    .unwrap();
    let no_ignite = calc(&supported, &data, &[]);
    assert!(no_ignite.dps > 0.0);
    close(no_ignite.ignite_dps, 0.0);
    close(sustained.duration, single.duration);
    close(first.dps, repeated.dps);
    close(first.action_rate, repeated.action_rate);
    close(first.shock_chance, repeated.shock_chance);
    assert!(repeated.ignite_dps > first.ignite_dps);
}

#[test]
fn earthshatter_quality_reads_explicit_pillars_for_hits_only() {
    use pobr_build::calculate_with_data_session;
    use pobr_rules::rules::config_interpreter::ConfigInputValue;

    let data = data();
    let options = DataOrchestratorOptions {
        extra_modifier_texts: vec!["100% chance to Poison on Hit".into()],
        ..Default::default()
    };
    for selected_set in [1, 2] {
        let mut build = parse_build(&format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill mainActiveSkill="1"><Gem skillId="EarthshatterPlayer" statSetIndex="{selected_set}" level="20" quality="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Wooden Club
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#
        ))
        .unwrap();
        let limit = data
            .effect_stats("EarthshatterPlayer", 20, 0, Some(selected_set))
            .base
            .into_iter()
            .find(|stat| stat.stat == "spike_slam_max_spikes")
            .unwrap()
            .value;
        assert!(limit > 4.0);
        let plain = calculate_with_data_session(&build, data, &options).unwrap();
        assert!(plain.output().total_hit_avg > 0.0);
        assert!(plain.output().poison_dps > 0.0);

        for (requested, count) in [(0.0, 0.0), (4.0, 4.0), (999.0, limit), (2.5, 0.0)] {
            build.config.raw_inputs.values.insert(
                "multiplierEarthshatterPillars".into(),
                ConfigInputValue::Number(requested),
            );
            let result = calculate_with_data_session(&build, data, &options).unwrap();
            close(result.config().multiplier("EarthshatterPillars"), count);
            close(
                result.output().total_hit_avg / plain.output().total_hit_avg,
                1.0 + 0.06 * count,
            );
            close(result.output().poison_dps, plain.output().poison_dps);
            close(result.output().action_rate, plain.output().action_rate);
            if count > 0.0 {
                assert!(result.hit_damage_mods(0, &[]).shared.iter().any(|row| {
                    row.modifier.name.as_str() == "EarthshatterPillarHitDamage"
                        && row.active
                        && row.value == Some(6.0 * count)
                }));
            }
        }
    }
}

#[test]
fn arc_remaining_chain_quality_scales_the_selected_hit() {
    use pobr_build::calculate_with_data_session;
    use pobr_data::passive_tree::NodeId;
    use pobr_rules::rules::config_interpreter::ConfigInputValue;

    let mut build = build("ArcPlayer", "", "");
    build.socket_groups[0].gem_skills[0].quality = 20;
    let options = DataOrchestratorOptions::against_reference_enemy();
    let plain = calculate_with_data_session(&build, data(), &options).unwrap();
    let hit = plain.output().total_hit_avg;
    let capacity = plain.output().chain_max;
    assert!(capacity > 2.0);
    build.tree.allocated_nodes.push(NodeId(14429));
    for used in [0.0, 2.0, 999.0] {
        build
            .config
            .raw_inputs
            .values
            .insert("skillChainCount".into(), ConfigInputValue::Number(used));
        let result = calculate_with_data_session(&build, data(), &options).unwrap();
        let remaining = (capacity - used).max(0.0);
        assert_eq!(result.config().stat("ChainRemaining"), remaining);
        assert_eq!(result.config().multiplier("ChainRemaining"), remaining);
        // Arc's additional quality gives 2% more projectile hit damage per
        // remaining chain at 20 quality. Chaining does not multiply hit rate.
        close(result.output().total_hit_avg / hit, 1.0 + 0.02 * remaining);
        assert_eq!(result.output().action_rate, plain.output().action_rate);
    }
}

#[test]
fn frozen_hit_bonus_requires_the_configured_enemy_state() {
    let data = data();
    let line = "50% increased Damage with Hits against Frozen Enemies";
    for frozen in [false, true] {
        let build = build(
            "FireballPlayer",
            "",
            &format!(r#"<Input name="conditionEnemyFrozen" boolean="{frozen}"/>"#),
        );
        let plain = calc(&build, &data, &[]);
        let bonus = calc(&build, &data, &[line]);
        assert!(plain.total_hit_avg > 0.0);
        close(
            bonus.total_hit_avg,
            plain.total_hit_avg * if frozen { 1.5 } else { 1.0 },
        );
    }
}

#[test]
fn glacial_cascade_1_0_consumes_configured_freeze_on_final_burst_only() {
    use pobr_data::catalog::SkillDamageStat;
    use pobr_data::prelude::{DamageKind, DamageType};

    const UNIFIED: &str = "active_skill_consume_enemy_freeze_to_gain_damage_+%_final";
    const NON_UNIQUE: &str =
        "active_skill_consume_enemy_freeze_to_gain_damage_against_non_unique_+%_final";
    const UNIQUE: &str = "active_skill_consume_enemy_freeze_to_gain_damage_against_unique_+%_final";

    let mut data = data().clone();
    let last_spike = |data: &BuildData| {
        data.effect_stats("GlacialCascadePlayer", 20, 0, Some(2))
            .base
    };
    let cold_hit = |data: &BuildData, set, enemy, frozen, effective| {
        let build = parse_build(&format!(r#"<PathOfBuilding2>
<Build level="80" className="Monk" mainSocketGroup="1"/>
<Skills><Skill enabled="true" mainActiveSkill="1"><Gem skillId="GlacialCascadePlayer" statSetIndex="{set}" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Wrapped Quarterstaff
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Config><Input name="enemyIsBoss" string="{enemy}"/><Input name="conditionEnemyFrozen" boolean="{frozen}"/></Config>
</PathOfBuilding2>"#)).unwrap();
        let out = calculate_with_data(
            &build,
            data,
            &DataOrchestratorOptions {
                mode_effective: effective,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(out.freeze_buildup_avg, 0.0);
        let damage = out
            .damage_components
            .iter()
            .filter(|row| row.kind == DamageKind::Hit && row.damage_type == DamageType::Cold)
            .map(|row| (row.min + row.max) / 2.0)
            .sum::<f64>();
        assert!(damage > 0.0);
        damage
    };

    let snapshot = data
        .skill_stat_sets
        .get_mut("GlacialCascadePlayer")
        .unwrap();
    // The modifier must stay local to the Final Burst even if the wave carries the stat.
    snapshot.sets[0].constant_stats.push(SkillDamageStat {
        stat: UNIFIED.into(),
        value: 250.0,
    });
    let final_set = snapshot
        .sets
        .iter_mut()
        .find(|set| set.set_id == "GlacialCascadeLastSpikePlayer")
        .unwrap();
    // Pin the historical stat layout so this test continues after the data lock advances.
    let is_consume_stat =
        |row: &SkillDamageStat| matches!(row.stat.as_str(), UNIFIED | NON_UNIQUE | UNIQUE);
    for level in &mut final_set.levels {
        level.stats.retain(|row| !is_consume_stat(row));
    }
    final_set.constant_stats.retain(|row| !is_consume_stat(row));
    final_set
        .constant_stats
        .extend(
            [(NON_UNIQUE, 250.0), (UNIQUE, 425.0)].map(|(stat, value)| SkillDamageStat {
                stat: stat.into(),
                value,
            }),
        );
    std::sync::Arc::make_mut(&mut data.constants).poe_1_0_enemy_rules = false;
    let legacy = last_spike(&data);
    assert!(
        legacy
            .iter()
            .any(|row| row.stat == UNIQUE && row.value == 425.0)
    );
    assert!(
        legacy
            .iter()
            .any(|row| row.stat == NON_UNIQUE && row.value == 250.0)
    );
    assert!(!legacy.iter().any(|row| row.stat == UNIFIED));

    std::sync::Arc::make_mut(&mut data.constants).poe_1_0_enemy_rules = true;
    for enemy in ["None", "Pinnacle"] {
        for (set, factor) in [(1, 1.0), (2, 3.5)] {
            let normal = cold_hit(&data, set, enemy, false, true);
            let frozen = cold_hit(&data, set, enemy, true, true);
            close(frozen / normal, factor);
        }
    }
    close(
        cold_hit(&data, 2, "Pinnacle", true, false),
        cold_hit(&data, 2, "Pinnacle", false, false),
    );

    // A distinguishable native value supersedes compatibility entries in the same set.
    let final_set = data
        .skill_stat_sets
        .get_mut("GlacialCascadePlayer")
        .unwrap()
        .sets
        .iter_mut()
        .find(|set| set.set_id == "GlacialCascadeLastSpikePlayer")
        .unwrap();
    final_set.constant_stats.push(SkillDamageStat {
        stat: UNIFIED.into(),
        value: 300.0,
    });
    close(
        cold_hit(&data, 2, "Pinnacle", true, true) / cold_hit(&data, 2, "Pinnacle", false, true),
        4.0,
    );

    // Without a compatibility mapping, a custom legacy pack does not gain the native rule.
    data.stat_map_catalog = None;
    std::sync::Arc::make_mut(&mut data.constants).poe_1_0_enemy_rules = false;
    close(
        cold_hit(&data, 2, "Pinnacle", true, true) / cold_hit(&data, 2, "Pinnacle", false, true),
        1.0,
    );
}

#[test]
fn herald_bonuses_require_the_matching_enabled_herald() {
    let data = data();
    for (skill, herald, line) in [
        (
            "FireballPlayer",
            "HeraldOfAshPlayer",
            "40% increased Fire Damage while affected by Herald of Ash",
        ),
        (
            "ArcPlayer",
            "HeraldOfThunderPlayer",
            "40% increased Lightning Damage while affected by Herald of Thunder",
        ),
    ] {
        for enabled in [false, true] {
            let groups = format!(r#"<Skill enabled="{enabled}">{}</Skill>"#, gem(herald));
            let build = build(skill, &groups, "");
            let plain = calc(&build, &data, &[]);
            let bonus = calc(&build, &data, &[line]);
            close(
                bonus.total_hit_avg,
                plain.total_hit_avg * if enabled { 1.4 } else { 1.0 },
            );
        }
    }
}

#[test]
fn triggered_spell_bonus_uses_the_selected_payload_type() {
    let data = data();
    let plain = build("CometPlayer", "", "");
    let mut triggered = plain.clone();
    triggered.socket_groups[0] = pobr_build::SocketGroup::new()
        .with_gem_skill("MetaCastOnCritPlayer", 20)
        .with_gem_skill("CometPlayer", 20)
        .with_main_active_skill(2);
    for (build, factor) in [(&plain, 1.0), (&triggered, 1.4)] {
        let base = calc(build, &data, &[]);
        let bonus = calc(
            build,
            &data,
            &["Triggered Spells deal 40% increased Spell Damage"],
        );
        assert!(base.total_hit_avg > 0.0);
        close(bonus.total_hit_avg, base.total_hit_avg * factor);
    }
}

#[test]
fn pinned_bleed_bonus_uses_config_without_assuming_pin_from_capability() {
    let data = data();
    let line = "40% increased Magnitude of Bleeding you inflict against Pinned Enemies";
    for pinned in [false, true] {
        let build = build(
            "ReapPlayer",
            "",
            &format!(r#"<Input name="conditionEnemyPinned" boolean="{pinned}"/>"#),
        );
        let plain = calc(&build, &data, &["100% chance to cause Bleeding on Hit"]);
        let bonus = calc(
            &build,
            &data,
            &["100% chance to cause Bleeding on Hit", line],
        );
        assert!(plain.bleed_dps > 0.0);
        close(
            bonus.bleed_dps,
            plain.bleed_dps * if pinned { 1.4 } else { 1.0 },
        );
        close(bonus.total_hit_avg, plain.total_hit_avg);
    }
}

#[test]
fn added_attack_damage_is_not_spell_damage_or_a_unique_condition() {
    let data = data();
    // Asphyxia's Wrath's Broadhead Quiver implicit is 1–3 Physical;
    // its Cold roll is 3–4 to 5–8. Use the low roll, 3–5 Cold.
    let lines = [
        "Adds 1 to 3 Physical Damage to Attacks",
        "Adds 3 to 5 Cold damage to Attacks",
    ];
    let spell = build("FireballPlayer", "", "");
    close(
        calc(&spell, &data, &lines).total_hit_avg,
        calc(&spell, &data, &[]).total_hit_avg,
    );
    let attack = build("MeleePlayer", "", "");
    let plain = calc(&attack, &data, &[]);
    let added = calc(&attack, &data, &lines);
    assert!(added.total_hit_avg > plain.total_hit_avg);
    let cold = added
        .damage_components
        .iter()
        .find(|c| c.damage_type == pobr_data::prelude::DamageType::Cold)
        .unwrap();
    // MeleePlayer's game level-20 damage multiplier is 3.12.
    close(cold.min, 3.0 * 3.12);
    close(cold.max, 5.0 * 3.12);
    let average = |out: &OutputTable| {
        out.damage_components
            .iter()
            .map(|c| (c.min + c.max) / 2.0)
            .sum::<f64>()
    };
    close(average(&added) - average(&plain), (2.0 + 4.0) * 3.12);
}

#[test]
fn conditional_affixes_distinguish_hit_damage_storm_resistance_and_high_alert() {
    use pobr_rules::rules::config_interpreter::ConfigInputValue;
    let data = data();
    let mut b = build("EssenceDrainPlayer", "", "");
    let base = calc(&b, data, &[]);
    let presence = ["37% increased Damage with Hits against targets in your Presence"];
    let hit = calc(&b, data, &presence);
    let mut dot = b.clone();
    dot.socket_groups[0].gem_skills[0].stat_set_index = Some(2);
    let dot_base = calc(&dot, data, &[]).skill_total_dot;
    assert!(base.dps > 0.0 && dot_base > 0.0);
    close(hit.dps / base.dps, 1.37);
    close(calc(&dot, data, &presence).skill_total_dot, dot_base);
    b.config.conditions.insert("EnemyInPresence".into(), false);
    close(calc(&b, data, &presence).dps, base.dps);

    let lines = [
        "Enemies in your Storms have -18% to all Elemental Resistances",
        "Enemies in your Storms have -25% to all Elemental Resistances",
    ];
    for (skill, elemental) in [
        ("FireballPlayer", true),
        ("IceNovaPlayer", true),
        ("SparkPlayer", true),
        ("EssenceDrainPlayer", false),
    ] {
        let mut b = build(
            skill,
            "",
            r#"<Input name="conditionEnemyInYourStorm" boolean="true"/>
        <Input name="enemyFireResist" number="0"/><Input name="enemyColdResist" number="0"/><Input name="enemyLightningResist" number="0"/>"#,
        );
        let base = calc(&b, data, &[]);
        assert!(base.dps > 0.0);
        close(
            calc(&b, data, &lines).dps / base.dps,
            if elemental { 1.43 } else { 1.0 },
        );
        b.config.raw_inputs.values.insert(
            "conditionEnemyInYourStorm".into(),
            ConfigInputValue::Bool(false),
        );
        close(calc(&b, data, &lines).dps, base.dps);
    }

    let alert = [
        "30% increased Damage against High Alert Enemies",
        "25% increased Critical Damage Bonus against High Alert Enemies",
    ];
    let off = calc(&b, data, &alert);
    close(off.dps, base.dps);
    b.config.raw_inputs.values.insert(
        "conditionEnemyHighAlert".into(),
        ConfigInputValue::Bool(true),
    );
    let on = calc(&b, data, &alert);
    dot.config.raw_inputs = b.config.raw_inputs.clone();
    close(calc(&dot, data, &alert).skill_total_dot / dot_base, 1.30);
    assert!(on.crit_multiplier > off.crit_multiplier);
}

#[test]
fn conditional_affixes_growing_peril_uses_capped_resistance_and_only_chaos_dot() {
    let b = build(
        "EssenceDrainPlayer",
        "",
        r#"<Input name="resistancePenalty" number="0"/>"#,
    );
    let mut dot = b.clone();
    dot.socket_groups[0].gem_skills[0].stat_set_index = Some(2);
    for (line, expected) in [
        ("-20% to Chaos Resistance", 0.0),
        ("+21% to Chaos Resistance", 21.0),
        ("+111% to Chaos Resistance", 75.0),
    ] {
        let base = calc(&b, data(), &[line]);
        let boosted = calc(
            &b,
            data(),
            &[
                line,
                "1% increased Chaos Damage over Time per 1% Capped Chaos Resistance",
            ],
        );
        close(base.chaos_resistance.max(0.0), expected);
        close(boosted.dps, base.dps);
        let plain = calc(&dot, data(), &[line]);
        let scaled = calc(
            &dot,
            data(),
            &[
                line,
                "1% increased Chaos Damage over Time per 1% Capped Chaos Resistance",
            ],
        );
        assert!(plain.skill_total_dot > 0.0);
        close(
            scaled.skill_total_dot / plain.skill_total_dot,
            1.0 + expected / 100.0,
        );
    }
}

#[test]
fn presence_hit_damage_uses_the_displayed_radius_and_includes_its_boundary() {
    let test = |distance, area: bool| {
        let b = build(
            "FireballPlayer",
            "",
            &format!(r#"<Input name="enemyDistance" number="{distance}"/>"#),
        );
        let base = calc(&b, data(), &[]);
        let mut lines = vec!["37% increased Damage with Hits against targets in your Presence"];
        if area {
            lines.push("100% increased Presence Area of Effect");
        }
        let out = calc(&b, data(), &lines);
        (out.presence_radius_metres, out.dps / base.dps)
    };
    close(test(40, false).1, 1.37);
    close(test(41, false).1, 1.0);
    close(test(100, false).1, 1.0);
    let (radius, extended) = test(50, true);
    assert!(radius > 5.0);
    close(extended, 1.37);
    close(test(60, true).1, 1.0);
}

#[test]
fn season_events_melting_flames_counts_only_the_targets_previous_ignited_seconds() {
    let lines = [
        "Enemies Ignited by you permanently take 1% increased Fire Damage for each second they have ever been Ignited by you, up to a maximum of 10%",
    ];
    for (skill, fire) in [("FireballPlayer", true), ("IceNovaPlayer", false)] {
        for (seconds, inc) in [
            (-1.0, 0.0),
            (0.0, 0.0),
            (4.0, 4.0),
            (10.0, 10.0),
            (15.0, 10.0),
        ] {
            let b = build(
                skill,
                "",
                &format!(
                    r#"<Input name="multiplierEnemyIgnitedByYouSeconds" number="{seconds}"/>"#
                ),
            );
            let base = calc(&b, data(), &[]);
            let out = calc(&b, data(), &lines);
            close(
                out.dps / base.dps,
                if fire { 1.0 + inc / 100.0 } else { 1.0 },
            );
            if fire && base.ignite_dps > 0.0 {
                close(out.ignite_dps / base.ignite_dps, 1.0 + inc / 100.0);
            }
        }
    }
    let b = build(
        "FireballPlayer",
        "",
        r#"<Input name="conditionEnemyIgnited" boolean="true"/>"#,
    );
    close(calc(&b, data(), &[]).dps, calc(&b, data(), &lines).dps);
}

#[test]
fn season_events_explosive_impact_requires_a_burning_kill_and_never_grants_main_skill_dps() {
    let mut b = build("FireballPlayer", "", "");
    b.tree=parse_build(r#"<PathOfBuilding2><Tree activeSpec="1"><Spec nodes="21206" treeVersion="1_0"/></Tree></PathOfBuilding2>"#).unwrap().tree;
    let base = calc(&b, data(), &[]);
    assert_eq!(base.explode_chance, 0.0);
    b.config.conditions.insert("EnemyBurning".into(), true);
    let burning = calc(&b, data(), &[]);
    close(burning.explode_chance, 5.0);
    close(burning.dps, base.dps);
    b.config.conditions.clear();
    b.config.conditions.insert("EnemyIgnited".into(), true);
    close(calc(&b, data(), &[]).explode_chance, 5.0);
}

#[test]
fn explode_mod_rules_reach_sidebar_explode_chance_and_respect_attack_and_empowered_gates() {
    let cursed_line = "Cursed Enemies killed by you, or by Allies in your Presence, have a 33% chance to explode, dealing a quarter of their maximum Life as Chaos damage";
    let empowered_line = "Enemies you kill with Empowered Attacks have a 10% chance to Explode, dealing a tenth of their maximum Life as Fire Damage";

    let mut spell = build("FireballPlayer", "", "");
    close(calc(&spell, data(), &[cursed_line]).explode_chance, 0.0);
    spell.config.conditions.insert("EnemyCursed".into(), true);
    close(calc(&spell, data(), &[cursed_line]).explode_chance, 33.0);

    // Empowered Attacks explosion must never leak to spells even with Empowered active.
    let empowered_spell = build(
        "FireballPlayer",
        "",
        r#"<Input name="conditionEmpowered" boolean="true"/>"#,
    );
    close(
        calc(&empowered_spell, data(), &[empowered_line]).explode_chance,
        0.0,
    );

    // Attack skill requires Empowered condition to receive Empowered Attacks explosion.
    let attack_xml = |config: &str| {
        parse_build(&format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Warrior" ascendClassName="None" mainSocketGroup="1"/>
<Skills><Skill enabled="true" mainActiveSkill="1"><Gem skillId="EtherealKnivesPlayer" level="20" quality="0" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Glass Shank
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Config>{config}</Config>
</PathOfBuilding2>"#
        ))
        .unwrap()
    };
    close(
        calc(&attack_xml(""), data(), &[empowered_line]).explode_chance,
        0.0,
    );
    close(
        calc(
            &attack_xml(r#"<Input name="conditionEmpowered" boolean="true"/>"#),
            data(),
            &[empowered_line],
        )
        .explode_chance,
        10.0,
    );
}
