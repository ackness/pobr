//! Stacking player buffs must retain their data-driven stack limit: the cap is
//! a `Multiplier:<X>Limit` BASE in the buff payload, read back as the per-stack
//! MORE tag's `limitVar`.
//!
//! - Wind Dancer (PoB2 act_dex.lua:11042-11053): 10% more Evasion per stage,
//!   capped by `wind_dancer_maximum_number_of_stages` (3).
//! - Scavenged Plating (PoB2 act_str.lua:16685-16703): 4% more Armour per
//!   stack, capped by `scavenged_plating_maximum_stacks_display` (10).

use pobr_build::{DataOrchestratorOptions, calculate_with_data, parse_build};
use pobr_calc::calc::OutputTable;

struct StackingBuff {
    gem_id: &'static str,
    skill_id: &'static str,
    name: &'static str,
    config_input: &'static str,
    base_modifier: &'static str,
    stat: fn(&OutputTable) -> f64,
}

/// Each case is `(stacks, group enabled, gem enabled, expected stat)`.
fn assert_stacking_buff(buff: &StackingBuff, cases: &[(u32, bool, bool, f64)]) {
    let data = crate::test_data();
    let options = DataOrchestratorOptions {
        inject_character_base: false,
        mode_effective: true,
        extra_modifier_texts: vec![buff.base_modifier.into()],
        ..Default::default()
    };
    let StackingBuff {
        gem_id,
        skill_id,
        name,
        config_input,
        ..
    } = buff;
    for &(stacks, group_enabled, gem_enabled, expected) in cases {
        let xml = format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Monk" ascendClassName="None" mainSocketGroup="1"/>
<Skills defaultGemLevel="20" activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" mainActiveSkill="1">
    <Gem gemId="Metadata/Items/Gem/SkillGemFireball" skillId="FireballPlayer" nameSpec="Fireball" level="20" quality="0" enabled="true"/>
  </Skill>
  <Skill enabled="{group_enabled}" mainActiveSkill="1">
    <Gem gemId="{gem_id}" skillId="{skill_id}" nameSpec="{name}" level="20" quality="0" enabled="{gem_enabled}"/>
  </Skill>
</SkillSet></Skills>
<Config><Input name="{config_input}" number="{stacks}"/></Config>
</PathOfBuilding2>"#
        );
        let build = parse_build(&xml).expect("parse synthetic build");
        assert_eq!(build.socket_groups.len(), 2);
        assert_eq!(build.socket_groups[1].gem_skills[0].enabled, gem_enabled);
        let output = calculate_with_data(&build, &data, &options).expect("calculate");
        let actual = (buff.stat)(&output);
        assert!(
            (actual - expected).abs() < 1e-8,
            "{name}: stacks={stacks}, group={group_enabled}, gem={gem_enabled}: expected {expected}, got {actual}"
        );
    }
}

#[test]
fn wind_dancer_evasion_uses_stack_limit_and_enabled_state() {
    assert_stacking_buff(
        &StackingBuff {
            gem_id: "Metadata/Items/Gem/SkillGemWindDancer",
            skill_id: "WindDancerPlayer",
            name: "Wind Dancer",
            config_input: "windDancerStacks",
            base_modifier: "+1000 to Evasion Rating",
            stat: |output| output.evasion,
        },
        &[
            (0, true, true, 1000.0),
            (1, true, true, 1100.0),
            (3, true, true, 1300.0),
            (10, true, true, 1300.0),
            (3, false, true, 1000.0),
            (3, true, false, 1000.0),
        ],
    );
}

#[test]
fn scavenged_plating_armour_uses_stack_limit_and_enabled_state() {
    assert_stacking_buff(
        &StackingBuff {
            gem_id: "Metadata/Items/Gem/SkillGemScavengedPlating",
            skill_id: "ScavengedPlatingPlayer",
            name: "Scavenged Plating",
            config_input: "scavengedPlatingStacks",
            base_modifier: "+1000 to Armour",
            stat: |output| output.armour,
        },
        &[
            (0, true, true, 1000.0),
            (1, true, true, 1040.0),
            (10, true, true, 1400.0),
            (25, true, true, 1400.0),
            (10, false, true, 1000.0),
            (10, true, false, 1000.0),
        ],
    );
}

#[test]
fn ordinary_buff_copies_keep_strongest_quality_and_source() {
    use pobr_build::{Build, SocketGroup, calculate_with_data_session};
    use pobr_data::{passive_tree::NodeId, source::SourceKind};

    let coc = |quality| {
        let mut group = SocketGroup::new().with_gem_skill("MetaCastOnCritPlayer", 20);
        group.gem_skills[0].quality = quality;
        group
    };
    let mut group_disabled = coc(50);
    group_disabled.enabled = false;
    let mut gem_disabled = coc(50);
    gem_disabled.gem_skills[0].enabled = false;
    let mut alternate_only = coc(50);
    alternate_only.weapon_set = Some(2);
    let mut alternate_disabled = alternate_only.clone();
    alternate_disabled.enabled = false;
    let cases = [
        (vec![coc(22), coc(50)], 25.0),
        (vec![coc(50), coc(22)], 25.0),
        (vec![coc(50), coc(50)], 25.0),
        (vec![group_disabled, coc(22)], 11.0),
        (vec![coc(22), gem_disabled], 11.0),
        // Ordinary global buffs already include enabled alternate-set sources;
        // weapon-set binding alone does not disable their persistent buff.
        (vec![alternate_only, coc(22)], 25.0),
        (vec![alternate_disabled, coc(22)], 11.0),
    ];
    for (case, (copies, expected)) in cases.into_iter().enumerate() {
        let mut build = Build::new()
            .add_socket_group(SocketGroup::new().with_gem_skill("SparkPlayer", 20))
            .with_main_socket_group(1);
        // Advanced Thaumaturgy enables CoC's additional quality effect:
        // 0.5% increased global critical hit chance per quality.
        build.tree.allocated_nodes.push(NodeId(14429));
        build.socket_groups.extend(copies);
        let result = calculate_with_data_session(
            &build,
            crate::test_data(),
            &DataOrchestratorOptions::against_reference_enemy(),
        )
        .unwrap();
        assert!(
            (result.output().crit_chance - 0.09 * (1.0 + expected / 100.0)).abs() < 1e-9,
            "case {case}: crit={}, expected buff={expected}",
            result.output().crit_chance
        );
        let applied: Vec<_> = result
            .all_mods()
            .into_iter()
            .filter(|modifier| {
                modifier.origin.as_ref().is_some_and(|origin| {
                    origin.source_id.id
                        == "buff.MetaCastOnCritPlayer.cast_on_crit_global_critical_hit_chance_granted_+%"
                })
            })
            .collect();
        assert_eq!(applied.len(), 1, "same-name buff copies must not stack");
        assert_eq!(applied[0].value.as_number(), Some(expected));
        let origin = applied[0].origin.as_ref().unwrap();
        assert_eq!(origin.source_id.kind, SourceKind::SkillGem);
        assert_eq!(
            origin.raw_text.as_deref(),
            Some(
                format!(
                    "buff MetaCastOnCritPlayer cast_on_crit_global_critical_hit_chance_granted_+% ({expected})"
                )
                .as_str()
            )
        );
    }
}

#[test]
fn ordinary_buff_copies_preserve_wind_dancer_stack_limit() {
    use pobr_build::{Build, SocketGroup};
    use pobr_rules::rules::config_interpreter::ConfigInputValue;

    let mut build = Build::new()
        .add_socket_group(SocketGroup::new().with_gem_skill("SparkPlayer", 20))
        .with_main_socket_group(1);
    build
        .config
        .raw_inputs
        .values
        .insert("windDancerStacks".into(), ConfigInputValue::Number(10.0));
    for _ in 0..2 {
        build
            .socket_groups
            .push(SocketGroup::new().with_gem_skill("WindDancerPlayer", 20));
    }
    let output = calculate_with_data(
        &build,
        crate::test_data(),
        &DataOrchestratorOptions {
            inject_character_base: false,
            extra_modifier_texts: vec!["+1000 to Evasion Rating".into()],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(output.evasion, 1300.0, "three stages, one strongest buff");
}

#[test]
fn ice_bite_on_ice_nova_grants_conditional_cold_damage_to_frost_darts_once() {
    use pobr_build::{Build, SocketGroup, calculate_with_data_session};
    use pobr_data::source::SourceKind;
    use pobr_rules::rules::config_interpreter::ConfigInputValue;

    // Ice Bite II's game stats grant 30% of Damage as Cold for 6000 ms
    // on freezing with a supported skill. The configured recent freeze
    // selects that snapshot; Elemental Focus on the recipient cannot grant
    // the buff itself, but must not prevent another skill's buff benefiting it.
    let host = |skill, support| {
        SocketGroup::new()
            .with_gem_skill(skill, 20)
            .with_gem_skill(support, 1)
    };
    let nova = host("IceNovaPlayer", "SupportIceBitePlayerTwo");
    let frostbolt = host("FrostboltPlayer", "SupportIceBitePlayerTwo");
    let weaker = host("IceNovaPlayer", "SupportIceBitePlayer");
    let main = SocketGroup::new()
        .with_gem_skill("FrostDartsPlayer", 20)
        .with_gem_skill("SupportElementalFocusPlayer", 1);
    let base = Build::new()
        .add_socket_group(main)
        .with_main_socket_group(1);
    let calculate = |build: &Build| {
        calculate_with_data_session(
            build,
            crate::test_data(),
            &DataOrchestratorOptions::against_reference_enemy(),
        )
        .unwrap()
    };
    let baseline = calculate(&base);
    assert!(baseline.output().total_hit_avg > 0.0);
    let mut group_disabled = nova.clone();
    group_disabled.enabled = false;
    let mut skill_disabled = nova.clone();
    skill_disabled.gem_skills[0].enabled = false;
    let mut support_disabled = nova.clone();
    support_disabled.gem_skills[1].enabled = false;
    for (groups, gain) in [
        (vec![], 0.0),
        (
            vec![SocketGroup::new().with_gem_skill("IceNovaPlayer", 20)],
            0.0,
        ),
        (
            vec![SocketGroup::new().with_gem_skill("SupportIceBitePlayerTwo", 1)],
            0.0,
        ),
        (vec![group_disabled], 0.0),
        (vec![skill_disabled], 0.0),
        (vec![support_disabled], 0.0),
        (
            vec![host("ChargeRegulationPlayer", "SupportIceBitePlayerTwo")],
            0.0,
        ),
        (vec![weaker.clone()], 25.0),
        (vec![nova.clone()], 30.0),
        (vec![nova.clone(), nova.clone()], 30.0),
        (vec![nova, frostbolt.clone()], 30.0),
        (vec![weaker.clone(), frostbolt.clone()], 30.0),
        (vec![frostbolt, weaker], 30.0),
    ] {
        for frozen in [None, Some(false), Some(true)] {
            let mut build = base.clone();
            build.socket_groups.extend(groups.clone());
            if let Some(value) = frozen {
                build.config.raw_inputs.values.insert(
                    "conditionFrozenEnemyRecently".into(),
                    ConfigInputValue::Bool(value),
                );
            }
            let session = calculate(&build);
            let expected = if frozen == Some(true) { gain } else { 0.0 };
            assert_eq!(
                session.base_sum("DamageGainAsCold"),
                expected,
                "{frozen:?}, gain={gain}"
            );
            assert!(
                (session.output().total_hit_avg / baseline.output().total_hit_avg
                    - (1.0 + expected / 100.0))
                    .abs()
                    < 1e-8,
                "{frozen:?}, gain={gain}: {} vs {}",
                session.output().total_hit_avg,
                baseline.output().total_hit_avg
            );
            assert_eq!(session.output().action_rate, baseline.output().action_rate);
            let rows = session.evaluated_stat_mods("DamageGainAsCold");
            assert_eq!(
                rows.len(),
                usize::from(gain > 0.0),
                "one named buff, not one per skill"
            );
            if let Some(row) = rows.first() {
                assert_eq!(
                    row.active,
                    frozen == Some(true),
                    "keep inactive conditional diagnostics"
                );
                let origin = row.modifier.origin.as_ref().expect("support buff source");
                assert_eq!(origin.source_id.kind, SourceKind::SkillGem);
                assert!(origin.source_id.id.starts_with("buff.SupportIceBitePlayer"));
                assert!(
                    origin
                        .source_id
                        .id
                        .ends_with("support_ice_bite_buff_grant_%_added_cold_attack_damage")
                );
            }
        }
    }
}

#[test]
fn ice_bite_native_buff_identity_deduplicates_without_a_catalog_and_respects_buff_mode() {
    use pobr_build::{Build, SocketGroup};
    use pobr_calc::CalcConfig;
    use pobr_calc::calc::MinimalInput;
    use pobr_rules::session::CalculationSession;
    use pobr_rules::skill_env::{StatMapCtx, support_buff_specs};

    let build = Build::new()
        .add_socket_group(
            SocketGroup::new()
                .with_gem_skill("IceNovaPlayer", 20)
                .with_gem_skill("SupportIceBitePlayer", 1),
        )
        .add_socket_group(
            SocketGroup::new()
                .with_gem_skill("FrostboltPlayer", 20)
                .with_gem_skill("SupportIceBitePlayerTwo", 1),
        );
    let specs = support_buff_specs(
        &mut StatMapCtx::data(None),
        &build,
        crate::test_data(),
        false,
    );
    assert_eq!(specs.len(), 2);
    assert!(specs.iter().all(|spec| spec.name == "Ice Bite"));
    for mode_buffs in [false, true] {
        for frozen in [false, true] {
            let mut session = CalculationSession::new(MinimalInput::default()).with_config(
                CalcConfig::spell()
                    .with_mode_buffs(mode_buffs)
                    .with_condition("FrozenEnemyRecently", frozen),
            );
            for spec in &specs {
                session.add_buff_skill(spec.clone());
            }
            session.perform_minimal().unwrap();
            assert_eq!(
                session.base_sum("DamageGainAsCold"),
                if mode_buffs && frozen { 30.0 } else { 0.0 },
                "buffs={mode_buffs}, frozen={frozen}"
            );
            assert_eq!(
                session.mods_named("DamageGainAsCold").len(),
                usize::from(mode_buffs)
            );
        }
    }
}

#[test]
fn mana_remnants_persistent_regen_does_not_scale_with_remnant_effect() {
    use pobr_build::{Build, SocketGroup, calculate_with_data_session};
    use pobr_calc::calc::MinimalInput;
    use pobr_calc::{CalcConfig, Modifier};
    use pobr_data::{modifier::ModType, passive_tree::NodeId, source::SourceKind};
    use pobr_rules::session::CalculationSession;
    use pobr_rules::skill_env::{StatMapCtx, buff_skill_specs};

    const SOURCE: &str =
        "buff.ManaRemnantsPlayer.mana_remnants_global_mana_regeneration_rate_granted_+%";
    let remnants = |quality, support: Option<&str>| {
        let mut group = SocketGroup::new().with_gem_skill("ManaRemnantsPlayer", 20);
        group.gem_skills[0].quality = quality;
        if let Some(support) = support {
            group = group.with_gem_skill(support, 1);
        }
        group
    };
    let data = crate::test_data();
    // The real Gemling quality path grants 2% permanent ManaRegen per quality.
    // Interlude III increases the Remnants themselves, not this active buff.
    let mut build = Build::new()
        .add_socket_group(SocketGroup::new().with_gem_skill("SparkPlayer", 20))
        .add_socket_group(remnants(41, Some("SupportInterludePlayerThree")))
        .with_main_socket_group(1);
    build.tree.allocated_nodes.push(NodeId(14429));
    let result = calculate_with_data_session(&build, data, &Default::default()).unwrap();
    let expected = (result.output().mana * 0.04 * 1.82 * 10.0).round() / 10.0;
    assert_eq!(result.output().mana_regen, expected);

    // Exercise both scaling zones with typed global modifiers, retaining real
    // game stats/support eligibility and the ordinary strongest-buff merger.
    let run = |groups: Vec<SocketGroup>, remnant_effect: bool, buff_effect: bool| {
        let mut build = Build::new();
        build.socket_groups = groups;
        let specs = buff_skill_specs(
            &mut StatMapCtx::data(data.stat_map_catalog.as_deref()),
            &build,
            data,
            &[],
            true,
        );
        let mut session = CalculationSession::new(MinimalInput::default()).with_config(
            CalcConfig::spell()
                .with_mode_buffs(true)
                .with_multiplier("PurpleFlamesCount", 3.0),
        );
        session.add_modifiers([Modifier::number("ManaRegen", ModType::Base, 10.0)]);
        if remnant_effect {
            session.add_modifiers([
                Modifier::number("RemnantEffect", ModType::Inc, 60.0),
                Modifier::number("RemnantEffect", ModType::More, 100.0),
            ]);
        }
        if buff_effect {
            session.add_modifiers([
                Modifier::number("BuffEffect", ModType::Inc, 50.0),
                Modifier::number("BuffEffect", ModType::More, 20.0),
            ]);
        }
        for spec in specs {
            session.add_buff_skill(spec);
        }
        session.perform_minimal().unwrap();
        session
    };
    let weak = remnants(41, Some("SupportInterludePlayerThree"));
    let strong = remnants(50, None);
    let cases = [
        (vec![remnants(41, None)], false, false, 82.0, 82),
        (
            vec![remnants(41, Some("SupportInterludePlayer"))],
            false,
            false,
            82.0,
            82,
        ),
        (vec![weak.clone()], false, false, 82.0, 82),
        (vec![remnants(41, None)], true, false, 82.0, 82),
        (vec![weak.clone()], true, true, 147.0, 82),
        (vec![weak.clone(), strong.clone()], false, false, 100.0, 100),
        (vec![strong.clone(), weak], false, false, 100.0, 100),
        (vec![strong.clone(), strong], true, false, 100.0, 100),
    ];
    for (groups, remnant_effect, buff_effect, expected, unscaled) in cases {
        let session = run(groups, remnant_effect, buff_effect);
        let applied: Vec<_> = session
            .all_mods()
            .into_iter()
            .filter(|modifier| {
                modifier
                    .origin
                    .as_ref()
                    .is_some_and(|origin| origin.source_id.id == SOURCE)
            })
            .collect();
        assert_eq!(applied.len(), 1, "keep one strongest, source-bearing copy");
        assert_eq!(applied[0].value.as_number(), Some(expected));
        let origin = applied[0].origin.as_ref().unwrap();
        assert_eq!(origin.source_id.kind, SourceKind::SkillGem);
        assert!(origin.raw_text.as_deref().unwrap().contains(&format!(
            "mana_remnants_global_mana_regeneration_rate_granted_+% ({unscaled})"
        )));
        assert!((session.output().mana_regen - (10.0 + expected / 10.0)).abs() < 1e-9);
    }

    // A Purple Flame really is a Remnant buff. At level 1 its own effect
    // increase is zero: (7 * (1 + .4 + .6 + .5) * 2 * 1.2) = 42 per flame.
    let breach = SocketGroup::new()
        .with_gem_skill("IntoTheBreachPlayer", 1)
        .with_gem_skill("SupportInterludePlayerThree", 1);
    let session = run(vec![breach], true, true);
    let applied: Vec<_> = session
        .all_mods()
        .into_iter()
        .filter(|modifier| {
            modifier.origin.as_ref().is_some_and(|origin| {
                origin.source_id.id == "buff.IntoTheBreachPlayer.breach_flame_chaos_addition_%"
            })
        })
        .collect();
    assert_eq!(applied.len(), 1);
    assert_eq!(applied[0].value.as_number(), Some(42.0));
    assert_eq!(session.base_sum("DamageGainAsChaos"), 126.0);
}

#[test]
fn inhibitor_blocks_barrage_and_flicker_strike_charge_consumption() {
    let data = crate::test_data();
    let options = DataOrchestratorOptions {
        mode_effective: true,
        ..Default::default()
    };
    let spear_calc = |main_inhibited: bool, barrage_enabled: bool, barrage_inhibited: bool| {
        let main_sup = if main_inhibited {
            r#"<Gem gemId="Metadata/Items/Gem/SupportGemInhibitor" skillId="SupportChargeInhibitionPlayer" nameSpec="Inhibitor" level="1" quality="0" enabled="true"/>"#
        } else {
            ""
        };
        let barrage_group = if barrage_enabled {
            let barrage_sup = if barrage_inhibited {
                r#"<Gem gemId="Metadata/Items/Gem/SupportGemInhibitor" skillId="SupportChargeInhibitionPlayer" nameSpec="Inhibitor" level="1" quality="0" enabled="true"/>"#
            } else {
                ""
            };
            format!(
                r#"<Skill enabled="true"><Gem gemId="Metadata/Items/Gems/SkillGemBarrage" skillId="BarragePlayer" nameSpec="Barrage" level="20" quality="0" enabled="true"/>{barrage_sup}</Skill>"#
            )
        } else {
            String::new()
        };
        let xml = format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Ranger" ascendClassName="None" mainSocketGroup="1"/>
<Skills defaultGemLevel="20" activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" mainActiveSkill="1">
    <Gem gemId="Metadata/Items/Gems/SkillGemLightningSpear" skillId="LightningSpearPlayer" nameSpec="Lightning Spear" level="20" quality="0" enabled="true"/>
    {main_sup}
  </Skill>
  {barrage_group}
</SkillSet></Skills>
<Items activeItemSet="1"><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet><Item id="1">Rarity: Normal
Hardwood Spear
</Item></Items>
<Config><Input name="useFrenzyCharges" boolean="true"/><Input name="overrideFrenzyCharges" number="3"/></Config>
</PathOfBuilding2>"#
        );
        let build = parse_build(&xml).expect("parse build");
        calculate_with_data(&build, &data, &options).expect("calculate")
    };

    let plain = spear_calc(false, false, false);
    assert!(plain.dps > 0.0);

    // Barrage without Inhibitor adds 2 base repeats + 3 Frenzy-consumed repeats.
    let with_barrage = spear_calc(false, true, false);
    assert!(with_barrage.dps > plain.dps);

    // Case A: Inhibitor on Barrage suppresses Barrage's 3 Frenzy-consumed repeats (keeps 2 base
    // repeats).
    let with_inhibited_barrage = spear_calc(false, true, true);
    assert!(
        with_inhibited_barrage.dps > plain.dps && with_inhibited_barrage.dps < with_barrage.dps,
        "inhibited Barrage ({}) should keep base repeats (> {}) without Frenzy-consumed repeats (< {})",
        with_inhibited_barrage.dps,
        plain.dps,
        with_barrage.dps,
    );

    // Case B: Inhibitor on Lightning Spear keeps uninhibited Barrage's Frenzy repeats intact
    // while retaining Inhibitor's 15% MORE damage while holding a charge.
    let main_inhibited_no_barrage = spear_calc(true, false, false);
    let main_inhibited_with_barrage = spear_calc(true, true, false);
    let barrage_multiplier = with_barrage.dps / plain.dps;
    let inhibited_barrage_multiplier =
        main_inhibited_with_barrage.dps / main_inhibited_no_barrage.dps;
    assert!(
        (inhibited_barrage_multiplier - barrage_multiplier).abs() < 1e-3,
        "Inhibitor on main skill must not suppress uninhibited Barrage: {inhibited_barrage_multiplier} vs {barrage_multiplier}"
    );
    assert!(
        (main_inhibited_no_barrage.total_hit_avg / plain.total_hit_avg - 1.15).abs() < 1e-2,
        "Inhibitor held-charge 15% MORE damage must stay active ({} vs {})",
        main_inhibited_no_barrage.total_hit_avg,
        plain.total_hit_avg
    );

    // Case C: Flicker Strike + Inhibitor loses RemovablePowerCharge flicker burst (7 -> 1)
    // while keeping Inhibitor's 15% MORE while holding a charge.
    let flicker_calc = |with_inhibitor: bool| {
        let sup = if with_inhibitor {
            r#"<Gem gemId="Metadata/Items/Gem/SupportGemInhibitor" skillId="SupportChargeInhibitionPlayer" nameSpec="Inhibitor" level="1" quality="0" enabled="true"/>"#
        } else {
            ""
        };
        let xml = format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Monk" ascendClassName="None" mainSocketGroup="1"/>
<Skills defaultGemLevel="20" activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" mainActiveSkill="1">
    <Gem gemId="Metadata/Items/Gems/SkillGemFlickerStrike" skillId="FlickerStrikePlayer" nameSpec="Flicker Strike" level="20" quality="0" enabled="true"/>
    {sup}
  </Skill>
</SkillSet></Skills>
<Items activeItemSet="1"><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet><Item id="1">Rarity: Normal
Wrapped Quarterstaff
</Item></Items>
<Config><Input name="usePowerCharges" boolean="true"/><Input name="overridePowerCharges" number="3"/></Config>
</PathOfBuilding2>"#
        );
        let build = parse_build(&xml).expect("parse build");
        calculate_with_data(&build, &data, &options).expect("calculate")
    };
    let flicker_plain = flicker_calc(false);
    let flicker_inhibited = flicker_calc(true);
    assert_eq!(flicker_plain.average_burst_hits, 7.0);
    assert_eq!(flicker_inhibited.average_burst_hits, 1.0);
    assert!(
        (flicker_inhibited.total_hit_avg / flicker_plain.total_hit_avg - 1.15).abs() < 1e-2,
        "Flicker Strike with Inhibitor ({}) should keep 1.15x held MORE over baseline ({})",
        flicker_inhibited.total_hit_avg,
        flicker_plain.total_hit_avg
    );
}

fn active_stacks(skill: &str, variable: &str, count: Option<f64>, lines: &[&str]) -> OutputTable {
    let input = count
        .map(|n| format!(r#"<Input name="{variable}" number="{n}"/>"#))
        .unwrap_or_default();
    let build = parse_build(&format!(r#"<PathOfBuilding2>
<Build level="90" className="Witch" mainSocketGroup="1"/>
<Skills><Skill><Gem skillId="{skill}" level="20"/></Skill></Skills>
<Config><Input name="enemyIsBoss" string="Pinnacle"/><Input name="conditionInStealth" boolean="true"/>{input}</Config>
</PathOfBuilding2>"#)).unwrap();
    let mut options = DataOrchestratorOptions::against_reference_enemy();
    options.extra_modifier_texts = lines.iter().map(|s| s.to_string()).collect();
    calculate_with_data(&build, crate::test_data(), &options).unwrap()
}

#[test]
fn stealth_tailwind_uses_one_configured_stack_count_even_with_two_sources() {
    // BodyArmourImplictTailwindOnStealth1 and AssassinCoinGatheringWinds1.
    // The Tailwind keyword caps movement / skill speed / evasion / prevention at 10 stacks.
    let line = "Gain 1 Tailwind when you enter Stealth";
    let evasion = "+1000 to Evasion Rating";
    let run = |n, lines: &[&str]| active_stacks("FireballPlayer", "multiplierTailwind", n, lines);
    let base = run(None, &[line, evasion]);
    assert_eq!(base.evasion, run(Some(10.0), &[evasion]).evasion);
    assert!(base.action_rate > 0.0 && base.evasion > 0.0);
    for (n, stacks) in [
        (-1.0, 0.0),
        (1.5, 0.0),
        (0.0, 0.0),
        (3.0, 3.0),
        (12.0, 10.0),
    ] {
        let out = run(Some(n), &[line, line, evasion]);
        assert!(
            (out.effective_movement_speed_mod - base.effective_movement_speed_mod - stacks * 0.01)
                .abs()
                < 1e-8
        );
        assert!((out.action_rate / base.action_rate - 1.0 - stacks * 0.02).abs() < 1e-7);
        assert!((out.evasion / base.evasion - 1.0 - stacks * 0.10).abs() < 0.001);
        assert_eq!(out.deflect_effect, base.deflect_effect + stacks);
    }
}

#[test]
fn fear_incarnate_scales_an_existing_cull_and_dark_whispers_scale_curses() {
    // grant_fear_incarnate_stack_on_culling_enemies and
    // curse_effect_+%_per_dark_whispers_stack, see the Fear Incarnate and
    // Dark Whispers keywords for the bonuses and caps.
    let fear = "Gain 1 Fear Incarnate when you Cull a target";
    let whisper = "Gain 1 Dark Whisper every second there is a Cursed Enemy in your Presence";
    let cull = |count, lines: &[&str]| {
        active_stacks("FireballPlayer", "multiplierFearIncarnate", count, lines).cull_multiplier
    };
    let curse = |count, lines: &[&str]| {
        active_stacks("DespairPlayer", "multiplierDarkWhispers", count, lines).curse_effect_mod
    };
    assert_eq!(cull(Some(20.0), &[fear]), 1.0);
    assert_eq!(curse(Some(10.0), &[]), 1.0);
    for (n, stacks) in [
        (None, 0.0),
        (Some(-1.0), 0.0),
        (Some(1.5), 0.0),
        (Some(3.0), 3.0),
        (Some(25.0), 25.0_f64),
    ] {
        let threshold = 5.0 * (1.0 + stacks.min(20.0) * 0.1);
        assert!((cull(n, &[fear, "Culling Strike"]) - 100.0 / (100.0 - threshold)).abs() < 1e-8);
        assert!((curse(n, &[whisper]) - (1.0 + stacks.min(10.0) * 0.04)).abs() < 1e-8);
    }
}
