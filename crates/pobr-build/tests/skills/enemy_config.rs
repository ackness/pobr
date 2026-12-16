//! Explicit enemy inputs replace presets and selected states reach damage/EHP output.
use pobr_build::SessionDetailExt;
use pobr_build::breakdown::detail::{DetailKind, stat_detail};
use pobr_build::breakdown::stat_breakdown;
use pobr_build::{BuildData, DataOrchestratorOptions, calculate_with_data_session, parse_build};
use pobr_calc::calc::MinimalInput;
use pobr_rules::session::{CalculationSession, CompletedCalculationSession};

use crate::test_data as data;

fn calc(data: &BuildData, inputs: &str, extra: &[&str]) -> CompletedCalculationSession {
    let xml = format!(
        r#"<PathOfBuilding2><Build level="80" className="Warrior"/>
<Config><Input name="resistancePenalty" number="0"/>{inputs}</Config></PathOfBuilding2>"#
    );
    calculate_with_data_session(
        &parse_build(&xml).unwrap(),
        data,
        &DataOrchestratorOptions {
            inject_character_base: false,
            base_input: MinimalInput {
                base_life: 10000.0,
                ..Default::default()
            },
            extra_modifier_texts: extra.iter().map(|s| (*s).into()).collect(),
            ..Default::default()
        },
    )
    .unwrap()
}

fn single_hit(kind: &str, damage: f64) -> String {
    let mut inputs = String::from(r#"<Input name="enemyCritChance" number="0"/>"#);
    for name in ["Physical", "Fire", "Cold", "Lightning", "Chaos"] {
        let value = if name == kind { damage } else { 0.0 };
        inputs += &format!(r#"<Input name="enemy{name}Damage" number="{value}"/>"#);
    }
    inputs
}

fn close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 0.01, "{actual} != {expected}");
}

#[test]
fn presence_physical_as_fire_changes_the_enemy_hit() {
    let inputs = single_hit("Physical", 1000.0);
    let options = DataOrchestratorOptions {
        mode_effective: true,
        extra_modifier_texts: vec![
            "Enemies in your Presence Gain 10% of their Physical Damage as Extra Fire Damage"
                .into(),
        ],
        ..Default::default()
    };
    for present in [false, true] {
        let mut build = parse_build(&format!(
            r#"<PathOfBuilding2><Build level="80" className="Warrior"/>
<Config>{inputs}</Config></PathOfBuilding2>"#
        ))
        .unwrap();
        build
            .config
            .conditions
            .insert("EnemyInPresence".into(), present);
        let result = calculate_with_data_session(&build, data(), &options).unwrap();
        assert!(result.unsupported_modifier_texts().is_empty());
        let damage = result.ehp_terms().unwrap().enemy_damage;
        close(damage[0], 1000.0);
        close(damage[1], if present { 100.0 } else { 0.0 });
        close(damage[2..].iter().sum(), 0.0);
        close(result.stat_totals("PhysicalDamageGainAsFire").0, 0.0);
    }
}

#[test]
fn original_sin_overrides_enemy_chaos_resistance_only_in_presence() {
    let data = data();
    let text = "Chaos Resistance of Enemies in your Presence is 0";
    let options = DataOrchestratorOptions {
        mode_effective: true,
        ..Default::default()
    };
    for (present, resistance) in [(false, 40.0), (true, 40.0), (true, -30.0)] {
        let xml = format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Sorceress" mainSocketGroup="1"/>
<Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true">
  <Gem skillId="FireballPlayer" level="20" enabled="true"/>
</Skill></SkillSet></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: UNIQUE
Original Sin
Amethyst Ring
Implicits: 1
+10% to Chaos Resistance
100% of Elemental Damage Converted to Chaos Damage
{text}
</Item><ItemSet id="1"><Slot name="Ring 1" itemId="1"/></ItemSet></Items>
<Config><Input name="enemyChaosResist" number="{resistance}"/></Config>
</PathOfBuilding2>"#
        );
        let mut build = parse_build(&xml).unwrap();
        build
            .config
            .conditions
            .insert("EnemyInPresence".into(), present);
        let result = calculate_with_data_session(&build, data, &options).unwrap();
        let mut unmodified = parse_build(&xml.replace(text, "")).unwrap();
        unmodified.config = build.config;
        let baseline = calculate_with_data_session(&unmodified, data, &options).unwrap();
        assert!(result.unsupported_modifier_texts().is_empty());
        assert!(baseline.output().dps > 0.0);
        close(
            result.output().dps / baseline.output().dps,
            if present {
                1.0 / (1.0 - resistance / 100.0)
            } else {
                1.0
            },
        );
        close(
            result.output().chaos_resistance,
            baseline.output().chaos_resistance,
        );
    }
}

fn offensive_build(inputs: &str, support: &str) -> pobr_build::Build {
    // An inactive old config set must not provide either a resistance or Shock.
    // The secondary Spark can supply the selected state independently of the
    // main skill; no skill's presence alone asserts that it actually did.
    parse_build(&format!(
        r#"<PathOfBuilding2>
<Build level="85" className="Sorceress" mainSocketGroup="1"/>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true">
    <Gem skillId="FireballPlayer" level="20" quality="0" enabled="true"/>
    <Gem skillId="{support}" level="1" quality="0" enabled="true"/>
  </Skill>
  <Skill enabled="true"><Gem skillId="SparkPlayer" level="20" enabled="true"/></Skill>
</SkillSet></Skills>
<Config activeConfigSet="2">
  <ConfigSet id="1">
    <Input name="enemyFireResist" number="75"/>
    <Input name="conditionEnemyShocked" boolean="true"/>
    <Input name="conditionShockEffect" number="80"/>
  </ConfigSet>
  <ConfigSet id="2">{inputs}</ConfigSet>
</Config>
</PathOfBuilding2>"#
    ))
    .expect("synthetic enemy state build")
}

#[test]
fn base_resistance_input_precedes_preset_exposure_and_rakiatas_hit_inversion() {
    use pobr_build::display_value;
    use pobr_data::monster::EnemyTier;

    let mut data = data().clone();
    // 1.0.0.1 reworked Rakiata's Flow to empowered skills only; restore unconditional
    // hit inversion on a cloned pack to exercise base resistance / exposure / hit inversion.
    data.skill_stat_sets
        .get_mut("SupportRakiatasFlowPlayer")
        .unwrap()
        .sets[0]
        .constant_stats
        .push(pobr_data::catalog::SkillDamageStat {
            stat: "treat_enemy_resistances_as_negated_on_elemental_damage_hit_%_chance".into(),
            value: 100.0,
        });
    // 1.0 Exposure is -30, halved by the selected boss. With explicit zero
    // resistance, the enemy has -15% for ignite and +15% for the inverted hit.
    assert!(data.constants.poe_1_0_enemy_rules);
    for (input, hit_mult, ignite_mult) in [
        (None, 1.35, 0.65),
        (Some(0.0), 0.85, 1.15),
        (Some(30.0), 1.15, 0.85),
        (Some(-20.0), 0.65, 1.35),
    ] {
        let resistance = input
            .map(|value| format!(r#"<Input name="enemyFireResist" number="{value}"/>"#))
            .unwrap_or_default();
        let build = offensive_build(
            &format!(
                r#"{resistance}<Placeholder name="enemyFireResist" number="50"/>
<Input name="conditionEnemyFireExposure" boolean="true"/>"#
            ),
            "SupportRakiatasFlowPlayer",
        );
        let mut options = DataOrchestratorOptions {
            enemy_tier: EnemyTier::Pinnacle,
            extra_modifier_texts: vec!["Inflict Fire Exposure on Hit".into()],
            ..Default::default()
        };
        let panel = calculate_with_data_session(&build, &data, &options).unwrap();
        options.mode_effective = true;
        let effective = calculate_with_data_session(&build, &data, &options).unwrap();
        assert!(panel.output().dps > 0.0 && effective.output().ignite_dps > 0.0);
        assert!(
            (effective.output().dps / panel.output().dps - hit_mult).abs() < 1e-9,
            "{input:?}: hit multiplier"
        );
        assert_eq!(
            display_value(effective.output(), "IgniteEffMult"),
            ignite_mult,
            "{input:?}: ignite multiplier"
        );
        assert_eq!(display_value(effective.output(), "CurrentShock"), 0.0);
    }
}

#[test]
fn configured_exposure_requires_a_source_of_the_same_element() {
    use pobr_build::display_value;
    use pobr_data::monster::EnemyTier;

    let data = data();
    let options = DataOrchestratorOptions {
        enemy_tier: EnemyTier::Pinnacle,
        mode_effective: true,
        extra_modifier_texts: vec![
            "15% increased duration of Ailments against enemies with Exposure".into(),
        ],
        ..Default::default()
    };
    for (support, configured, exposed) in [
        ("SupportFireExposurePlayer", true, true),
        ("SupportFireExposurePlayer", false, false),
        ("SupportColdExposurePlayer", true, false),
        ("SupportLightningExposurePlayer", true, false),
    ] {
        let build = offensive_build(
            &format!(
                r#"<Input name="enemyFireResist" number="50"/>
<Input name="conditionEnemyFireExposure" boolean="{configured}"/>"#
            ),
            support,
        );
        let session = calculate_with_data_session(&build, data, &options).unwrap();
        assert!(session.unsupported_modifier_texts().is_empty());
        close(
            display_value(session.output(), "IgniteEffMult"),
            if exposed { 0.65 } else { 0.50 },
        );
        close(
            display_value(session.output(), "IgniteDuration"),
            if exposed { 5.75 } else { 5.00 },
        );
    }
}

#[test]
fn rakiatas_flow_inverts_resistance_for_barrage_empowered_twister() {
    use pobr_data::monster::EnemyTier;

    let data = data();
    for (skill, barrage, explicit, rakiata, inverted) in [
        ("TwisterPlayer", false, false, true, false),
        ("WhirlingSlashPlayer", true, false, true, false),
        ("TwisterPlayer", true, false, false, false),
        ("TwisterPlayer", true, false, true, true),
        ("TwisterPlayer", false, true, true, true),
    ] {
        let xml = format!(
            r#"<PathOfBuilding2>
<Build level="85" className="Huntress" mainSocketGroup="1"/>
<Skills><Skill enabled="true">
  <Gem skillId="{skill}" level="20" enabled="true"/>
  <Gem skillId="SupportRakiatasFlowPlayer" level="1" enabled="{rakiata}"/>
</Skill><Skill enabled="{barrage}">
  <Gem skillId="BarragePlayer" level="20" enabled="true"/>
</Skill></Skills>
<Items activeItemSet="1"><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet>
<Item id="1">Rarity: Rare
Cold Test Spear
Hardwood Spear
Implicits: 0
Adds 100 to 100 Cold Damage
</Item></Items>
<Config><Input name="conditionEmpowered" boolean="{explicit}"/>
<Input name="enemyColdResist" number="50"/></Config>
</PathOfBuilding2>"#
        );
        let options = DataOrchestratorOptions {
            enemy_tier: EnemyTier::Pinnacle,
            mode_effective: true,
            ..Default::default()
        };
        let build = parse_build(&xml).unwrap();
        let result = calculate_with_data_session(&build, data, &options).unwrap();
        let hit = stat_breakdown(&result, "TotalDPS").unwrap();
        let cold = hit
            .mitigation
            .unwrap()
            .into_iter()
            .find(|row| row.damage_type == "Cold")
            .unwrap();
        assert!(cold.average > 0.0);
        assert_eq!(cold.resist_inverted, if inverted { 100.0 } else { 0.0 });
        close(cold.multiplier, if inverted { 1.5 } else { 0.5 });
    }
}

#[test]
fn rakiata_manual_empowerment_is_local_to_the_selected_skill() {
    use pobr_build::calc_orchestrator::{calculate_skill_metrics, full_dps};
    use pobr_rules::rules::config_interpreter::ConfigInputValue;
    let mut b = parse_build(
        r#"<PathOfBuilding2>
<Build level="85" className="Huntress" mainSocketGroup="1"/>
<Skills><Skill enabled="true">
  <Gem skillId="TwisterPlayer" level="20" enabled="true"/>
  <Gem skillId="SupportRakiatasFlowPlayer" level="1" enabled="true"/>
</Skill><Skill enabled="true">
  <Gem skillId="WhirlingSlashPlayer" level="20" enabled="true"/>
  <Gem skillId="SupportRakiatasFlowPlayer" level="1" enabled="true"/>
</Skill></Skills>
<Items activeItemSet="1"><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet>
<Item id="1">Rarity: Rare
Cold Test Spear
Hardwood Spear
Implicits: 0
Adds 100 to 100 Cold Damage
</Item></Items>
<Config><Input name="conditionEmpowered" boolean="true"/>
<Input name="enemyColdResist" number="50"/></Config>
</PathOfBuilding2>"#,
    )
    .unwrap();
    for group in &mut b.socket_groups {
        group.include_in_full_dps = true;
    }
    let options = DataOrchestratorOptions::against_reference_enemy();
    let calc = |b: &pobr_build::Build| {
        let metrics = calculate_skill_metrics(b, data(), &options).unwrap();
        let full = full_dps::calculate(b, data(), &options).unwrap();
        ["TwisterPlayer", "WhirlingSlashPlayer"].map(|id| {
            let hit = metrics
                .skills
                .iter()
                .find(|r| r.skill_id == id)
                .unwrap()
                .output
                .as_ref()
                .unwrap()
                .average_damage;
            let dps = full.skills.iter().find(|r| r.skill_id == id).unwrap().dps;
            assert!(hit > 0.0 && dps > 0.0);
            (hit, dps)
        })
    };
    let on = calc(&b);
    b.config
        .raw_inputs
        .values
        .insert("conditionEmpowered".into(), ConfigInputValue::Bool(false));
    let off = calc(&b);
    assert!(on[0].0 > off[0].0 && on[0].1 > off[0].1);
    assert_eq!(on[1], off[1]);
}

#[test]
fn enemy_encounter_outputs_without_compatibility_options() {
    use std::{collections::BTreeMap, sync::Arc};

    use pobr_data::prelude::{DamageType, EnemyTier, ModType, SourceKind};
    use pobr_gamedata::{GameData, ruleset::ConfigCatalog};
    use pobr_rules::rules::config_interpreter::ConfigInputValue;

    let replaced = [
        "enemyFireResist",
        "enemyColdResist",
        "enemyLightningResist",
        "enemyChaosResist",
        "enemyPhysicalReduction",
        "enemyBlockChance",
        "enemyIsBoss",
    ];
    let legacy = GameData::new(pobr_gamedata::current_data_dir())
        .raw_config_options()
        .unwrap();
    // Enemy encounter options are now owned by enemy_encounter_config_options.json
    // rather than duplicated in overlay/config_options.json.
    assert!(
        legacy
            .iter()
            .all(|option| !replaced.contains(&option["var"].as_str().unwrap()))
    );
    let game = GameData::from_memory(BTreeMap::from([(
        "overlay/config_options.json".into(),
        serde_json::to_vec(&serde_json::json!({ "options": legacy })).unwrap(),
    )]));
    let partial = ConfigCatalog::new(game.config_options().unwrap().options);
    let mut data = data().clone();
    let options = DataOrchestratorOptions {
        enemy_tier: EnemyTier::None,
        mode_effective: true,
        extra_modifier_texts: [
            "Adds 100000 to 100000 Physical Damage to Spells",
            "Adds 100 to 100 Cold Damage to Spells",
            "Adds 100 to 100 Lightning Damage to Spells",
            "Adds 100 to 100 Chaos Damage to Spells",
        ]
        .map(str::to_owned)
        .to_vec(),
        ..Default::default()
    };
    let no_resistances = r#"<Placeholder name="enemyFireResist" number="75"/>"#;
    let configured = r#"<Input name="enemyFireResist" number="0"/>
<Input name="enemyColdResist" number="-20"/>
<Input name="enemyLightningResist" number="15"/>
<Input name="enemyChaosResist" number="25"/>
<Input name="enemyPhysicalReduction" number="10"/>
<Input name="enemyBlockChance" number="20"/>"#;
    let build = |inputs| {
        let mut build = offensive_build(inputs, "SupportElementalFocusPlayer");
        assert_eq!(build.config.enemy_tier, None);
        build
            .config
            .raw_inputs
            .values
            .insert("enemyIsBoss".into(), ConfigInputValue::Text("Boss".into()));
        build
    };
    let reduction = |session: &CompletedCalculationSession, damage_type| {
        session
            .output()
            .hit_calcs
            .effective
            .iter()
            .find(|terms| terms.damage_type == damage_type)
            .unwrap_or_else(|| panic!("no hit mitigation for {damage_type:?}"))
            .reduction
    };
    for catalog in [None, Some(Arc::new(partial))] {
        data.config_catalog = catalog;
        let preset = calculate_with_data_session(&build(no_resistances), &data, &options).unwrap();
        let custom = calculate_with_data_session(&build(configured), &data, &options).unwrap();
        for (damage_type, name, preset_resist, custom_resist) in [
            (DamageType::Fire, "FireResist", 30.0, 0.0),
            (DamageType::Cold, "ColdResist", 30.0, -20.0),
            (DamageType::Lightning, "LightningResist", 30.0, 15.0),
            (DamageType::Chaos, "ChaosResist", 0.0, 25.0),
        ] {
            close(reduction(&preset, damage_type), preset_resist);
            close(reduction(&custom, damage_type), custom_resist);
            let rows: Vec<_> = custom.enemy_mod_db().named(name).collect();
            assert_eq!(rows.len(), 1, "{name}");
            assert_eq!(rows[0].mod_type, ModType::Base);
            let source = &rows[0].origin.as_ref().unwrap().source_id;
            assert_eq!(source.kind, SourceKind::EnemyConfig);
            assert_eq!(source.id, format!("config.enemy{name}"));
        }
        close(
            reduction(&custom, DamageType::Physical) - reduction(&preset, DamageType::Physical),
            10.0,
        );
        assert_eq!(preset.output().hit_chance, 1.0);
        assert_eq!(custom.output().hit_chance, 0.8);
    }
}

#[test]
fn selected_shock_defaults_only_without_a_supplied_effect_and_ignores_main_skill_prohibition() {
    use pobr_build::display_value;
    use pobr_rules::rules::config_interpreter::ConfigInputValue;

    let data = data();
    for (increased, default_effect) in [(0, 20.0), (25, 25.0)] {
        let mut options = DataOrchestratorOptions {
            mode_effective: true,
            extra_modifier_texts: vec![format!(
                "{increased}% increased Magnitude of Shock you inflict"
            )],
            ..Default::default()
        };
        let off = offensive_build(
            r#"<Input name="conditionEnemyShocked" boolean="false"/>
<Input name="conditionShockedEnemyRecently" boolean="true"/>
<Input name="ShockStacks" number="2"/>"#,
            "SupportElementalFocusPlayer",
        );
        let baseline = calculate_with_data_session(&off, data, &options).unwrap();
        assert_eq!(display_value(baseline.output(), "CurrentShock"), 0.0);
        for (input, expected) in [
            (None, default_effect),
            // The imported "count" field treats zero as unset, unlike a
            // native zero-valued ShockVal modifier (covered in core tests).
            (Some(0.0), default_effect),
            (Some(10.0), 10.0),
            (Some(33.0), 33.0),
        ] {
            let effect = input
                .map(|value| format!(r#"<Input name="conditionShockEffect" number="{value}"/>"#))
                .unwrap_or_default();
            let mut build = offensive_build(
                &format!(r#"<Input name="conditionEnemyShocked" boolean="true"/>{effect}"#),
                "SupportElementalFocusPlayer",
            );
            let selected = calculate_with_data_session(&build, data, &options).unwrap();
            assert_eq!(display_value(selected.output(), "CurrentShock"), expected);
            assert_eq!(selected.output().shock_effect, 0.0, "Elemental Focus");
            assert!(
                (selected.output().dps / baseline.output().dps - (1.0 + expected / 100.0)).abs()
                    < 1e-9
            );

            // A raw edit to false must retire the imported state, even when
            // a numeric magnitude remains stored in the input.
            build.config.raw_inputs.values.insert(
                "conditionEnemyShocked".into(),
                ConfigInputValue::Bool(false),
            );
            let cleared = calculate_with_data_session(&build, data, &options).unwrap();
            assert_eq!(display_value(cleared.output(), "CurrentShock"), 0.0);
            assert!((cleared.output().dps - baseline.output().dps).abs() < 1e-9);
        }
        options.mode_effective = false;
        let selected = offensive_build(
            r#"<Input name="conditionEnemyShocked" boolean="true"/>"#,
            "SupportElementalFocusPlayer",
        );
        let panel = calculate_with_data_session(&selected, data, &options).unwrap();
        let panel_off = calculate_with_data_session(&off, data, &options).unwrap();
        assert_eq!(display_value(panel.output(), "CurrentShock"), 0.0);
        assert_eq!(panel.output().dps, panel_off.output().dps);
    }
}

#[test]
fn selected_shock_adds_damage_taken_without_changing_yokes_ailment_count() {
    use pobr_build::display_value;

    let data = data();
    let mut options = DataOrchestratorOptions {
        mode_effective: true,
        ..Default::default()
    };
    let baseline = calculate_with_data_session(
        &offensive_build("", "SupportElementalFocusPlayer"),
        data,
        &options,
    )
    .unwrap();
    options.extra_modifier_texts = vec![
        "Enemies take 20% increased Damage for each Elemental Ailment type among your Ailments on them".into(),
    ];
    let selected = calculate_with_data_session(
        &offensive_build(
            r#"<Input name="conditionEnemyShocked" boolean="true"/>
<Input name="conditionEnemyChilled" boolean="true"/>"#,
            "SupportElementalFocusPlayer",
        ),
        data,
        &options,
    )
    .unwrap();
    assert_eq!(display_value(selected.output(), "CurrentShock"), 20.0);
    assert_eq!(
        selected
            .config()
            .multipliers
            .get("EnemyElementalAilmentCount"),
        Some(&2.0)
    );
    // Yoke contributes 20 + 20; Shock is a separate additive +20, not a
    // third ailment type and not a separate ×1.2 multiplier.
    assert!((selected.output().dps / baseline.output().dps - 1.6).abs() < 1e-9);
}

#[test]
fn each_damage_input_replaces_the_preset_and_zero_removes_the_type() {
    let data = data();
    for (index, kind) in ["Physical", "Fire", "Cold", "Lightning", "Chaos"]
        .iter()
        .enumerate()
    {
        let small = calc(&data, &single_hit(kind, 100.0), &[]);
        let large = calc(&data, &single_hit(kind, 200.0), &[]);
        close(small.output().total_enemy_damage_in, 100.0);
        close(large.output().total_enemy_damage_in, 200.0);
        close(
            small.output().number_of_damaging_hits,
            2.0 * large.output().number_of_damaging_hits,
        );
        let terms = small.ehp_terms().unwrap();
        close(terms.enemy_damage[index], 100.0);
        close(terms.enemy_damage.iter().sum(), 100.0);
        let detail = stat_detail(&small, "TotalEHP").unwrap();
        assert_eq!(detail.kind, DetailKind::Derived);
        assert!(detail.breakdown.mods.is_empty());
        assert_eq!(detail.breakdown.base_total, 0.0);
        let inputs = &detail.derived.unwrap().inputs;
        close(
            inputs
                .iter()
                .find(|input| input.id == "EnemyDamage")
                .unwrap()
                .value,
            100.0,
        );
        // Enemy provenance remains inspectable, separately from additive stat rows.
        let rows = small.enemy_hit_mods(true);
        let id = format!("config.enemy{kind}Damage");
        let entry = rows
            .iter()
            .find(|row| {
                row.modifier
                    .origin
                    .as_ref()
                    .is_some_and(|origin| origin.source_id.id == id)
            })
            .unwrap();
        assert!(entry.active);
        assert_eq!(
            format!(
                "{:?}",
                entry.modifier.origin.as_ref().unwrap().source_id.kind
            ),
            "EnemyConfig"
        );
        assert_eq!(entry.value, Some(100.0));
        assert!(
            entry
                .modifier
                .source
                .as_ref()
                .unwrap()
                .contains(&format!("enemy{kind}Damage = 100"))
        );
        assert!(
            rows.iter().any(
                |row| row.modifier.mod_type == pobr_data::prelude::ModType::Base && !row.active
            )
        );
    }
}

#[test]
fn each_penetration_input_lowers_the_matching_maximum_hit() {
    let data = data();
    for kind in ["Fire", "Cold", "Lightning"] {
        let plain = calc(
            &data,
            &format!(
                r#"{}<Input name="enemy{kind}Pen" number="0"/>"#,
                single_hit(kind, 100.0)
            ),
            &["+75% to all Elemental Resistances"],
        );
        let configured = calc(
            &data,
            &format!(
                r#"{}<Input name="enemy{kind}Pen" number="25"/>"#,
                single_hit(kind, 100.0)
            ),
            &["+75% to all Elemental Resistances"],
        );
        let hit = |s: &CalculationSession| match kind {
            "Fire" => s.output().fire_max_hit_pob2,
            "Cold" => s.output().cold_max_hit_pob2,
            _ => s.output().lightning_max_hit_pob2,
        };
        close(hit(&plain), 2.0 * hit(&configured));
        close(
            plain.output().number_of_damaging_hits,
            2.0 * configured.output().number_of_damaging_hits,
        );
        let stat = format!("{kind}MaximumHitTaken");
        // A non-additive enemy query must never masquerade as this stat's sum.
        assert!(stat_breakdown(&configured, &stat).is_none());
        assert!(configured.enemy_hit_mods(false).iter().any(|row| {
            row.modifier
                .origin
                .as_ref()
                .is_some_and(|origin| origin.source_id.id == format!("config.enemy{kind}Pen"))
        }));
    }
}

#[test]
fn crit_chance_and_bonus_scale_incoming_damage_separately() {
    let data = data();
    let hit = single_hit("Physical", 100.0);
    let no_crit = calc(&data, &hit, &[]);
    let crit = calc(
        &data,
        &hit.replace(
            "enemyCritChance\" number=\"0",
            "enemyCritChance\" number=\"100",
        ),
        &[],
    );
    let double = calc(
        &data,
        &format!(
            r#"{}<Input name="enemyCritDamage" number="100"/>"#,
            hit.replace(
                "enemyCritChance\" number=\"0",
                "enemyCritChance\" number=\"100"
            )
        ),
        &[],
    );
    close(
        no_crit.output().number_of_damaging_hits / crit.output().number_of_damaging_hits,
        1.3,
    );
    close(
        no_crit.output().number_of_damaging_hits / double.output().number_of_damaging_hits,
        2.0,
    );
    close(double.ehp_terms().unwrap().enemy_damage[0], 200.0);
}

#[test]
fn physical_overwhelm_reduces_armour_mitigation_and_maximum_hit() {
    let data = data();
    let hit = single_hit("Physical", 100.0);
    let plain = calc(&data, &hit, &["+10000 to Armour"]);
    let overwhelmed = calc(
        &data,
        &format!(r#"{hit}<Input name="enemyPhysicalOverwhelm" number="90"/>"#),
        &["+10000 to Armour"],
    );
    assert!(plain.output().number_of_damaging_hits > overwhelmed.output().number_of_damaging_hits);
    assert!(plain.output().physical_max_hit_pob2 > overwhelmed.output().physical_max_hit_pob2);
    close(
        overwhelmed.output().number_of_damaging_hits,
        overwhelmed.output().life / 100.0,
    );
    close(
        overwhelmed.output().physical_max_hit_pob2,
        overwhelmed.output().life,
    );
}

#[test]
fn evasion_grants_chaos_hit_reduction() {
    let data = data();
    let hit = single_hit("Chaos", 1000.0);
    let plain = calc(data, &hit, &["+10000 to Evasion Rating"]);
    let with = calc(
        data,
        &hit,
        &[
            "+10000 to Evasion Rating",
            "42% of Evasion Rating also grants Chaos Damage reduction",
        ],
    );
    let plain_terms = plain.ehp_terms().unwrap();
    let with_terms = with.ehp_terms().unwrap();
    // The local game stat contributes 4200 to Chaos hit mitigation, for 30% DR.
    close(with_terms.mitigation.effective_applied_armour[4], 4200.0);
    close(with_terms.taken_hit[4], 0.70 * plain_terms.taken_hit[4]);
    assert!(with.output().chaos_max_hit > plain.output().chaos_max_hit);
    close(
        with.output().physical_max_hit,
        plain.output().physical_max_hit,
    );
    close(
        with_terms.dot_taken[4].multiplier(),
        plain_terms.dot_taken[4].multiplier(),
    );
    close(
        with_terms.resist_taken_multi[4],
        plain_terms.resist_taken_multi[4],
    );
}

#[test]
fn hit_category_selects_attack_spell_and_untyped_evasion() {
    let data = data();
    let hit = single_hit("Physical", 100.0);
    let calc_category = |category: &str| {
        calc(
            &data,
            &format!(r#"{hit}<Input name="enemyDamageType" string="{category}"/>"#),
            &["+10000 to Evasion Rating"],
        )
    };
    let untyped = calc_category("Untyped");
    let melee = calc_category("Melee");
    let projectile = calc_category("Projectile");
    let spell = calc_category("Spell");
    let spell_projectile = calc_category("SpellProjectile");
    assert!(melee.output().total_ehp_pob2 > untyped.output().total_ehp_pob2);
    close(
        projectile.output().total_ehp_pob2,
        melee.output().total_ehp_pob2,
    );
    close(spell.output().total_ehp_pob2, melee.output().total_ehp_pob2);
    close(
        spell_projectile.output().total_ehp_pob2,
        projectile.output().total_ehp_pob2,
    );
    let average = calc_category("Average").output().total_ehp_pob2;
    close(average, melee.output().total_ehp_pob2);
}

#[test]
fn unlucky_rolls_reduce_evasion_and_ehp_without_changing_the_hit() {
    let data = data();
    let hit = format!(
        r#"{}<Input name="enemyDamageType" string="Melee"/>"#,
        single_hit("Physical", 100.0)
    );
    let plain = calc(&data, &hit, &["+10000 to Evasion Rating"]);
    let two = calc(
        &data,
        &format!(r#"{hit}<Input name="EHPUnluckyWorstOf" number="2"/>"#),
        &["+10000 to Evasion Rating"],
    );
    let four = calc(
        &data,
        &format!(r#"{hit}<Input name="EHPUnluckyWorstOf" number="4"/>"#),
        &["+10000 to Evasion Rating"],
    );
    assert!(plain.output().total_ehp_pob2 > two.output().total_ehp_pob2);
    assert!(two.output().total_ehp_pob2 > four.output().total_ehp_pob2);
    close(
        two.ehp_terms().unwrap().not_hit_chance,
        100.0 * (plain.ehp_terms().unwrap().not_hit_chance / 100.0).powi(2),
    );
    close(
        plain.output().number_of_damaging_hits,
        four.output().number_of_damaging_hits,
    );
}

#[test]
fn ehp_calcs_fields_share_stage_terms_and_details_reconstruct() {
    use pobr_build::breakdown::detail::detail_kind;
    use pobr_build::display_value;
    use pobr_calc::Modifier;
    use pobr_data::prelude::ModType;

    let kinds = ["Physical", "Fire", "Cold", "Lightning", "Chaos"];
    let mut session = CalculationSession::new(MinimalInput {
        base_life: 10_000.0,
        ..Default::default()
    });
    for (kind, damage) in kinds.into_iter().zip([1000.0, 200.0, 300.0, 400.0, 500.0]) {
        session.add_enemy_modifiers([Modifier::number(
            format!("Enemy{kind}Damage"),
            ModType::Base,
            damage,
        )]);
    }
    session.add_enemy_modifiers([
        Modifier::flag("NeverCrit"),
        Modifier::number("Damage", ModType::Inc, 20.0),
        Modifier::number("EHPUnluckyWorstOf", ModType::Override, 2.0),
    ]);
    for (name, value) in [
        ("PhysicalDamageTakenAsFire", 25.0),
        ("PhysicalDamageReduction", 10.0),
        ("FireDamageReduction", 20.0),
        ("ColdDamageReduction", 30.0),
        ("LightningDamageReduction", 40.0),
        ("PhysicalDamageTaken", 10.0),
        ("FireResist", 50.0),
        ("ColdResist", 25.0),
        ("LightningResist", 75.0),
        ("ShieldBlockChance", 40.0),
        ("SpellBlockChance", 40.0),
        ("BlockEffect", 20.0),
        ("AvoidAllDamageFromHitsChance", 20.0),
    ] {
        session.add_modifiers([Modifier::number(name, ModType::Base, value)]);
    }
    session.add_modifiers([Modifier::number("DamageTaken", ModType::More, -10.0)]);
    for (kind, bypass) in kinds.into_iter().zip([0.0, 25.0, 50.0, 75.0, 100.0]) {
        session.add_modifiers([Modifier::number(
            format!("{kind}EnergyShieldBypass"),
            ModType::Base,
            bypass,
        )]);
    }
    session.perform_minimal().unwrap();
    let t = session.ehp_terms().unwrap();
    let out = session.output();
    // 20% enemy increase, then 25% physical taken as fire. Resistances and
    // per-type reduction apply before +10 physical and the 0.9 taken multiplier.
    let expected_enemy = [1200.0, 240.0, 360.0, 480.0, 600.0];
    let expected_converted = [900.0, 540.0, 360.0, 480.0, 600.0];
    let expected_hit = [738.0, 194.4, 170.1, 64.8, 540.0];
    for (i, kind) in kinds.into_iter().enumerate() {
        for (suffix, expected) in [
            ("EnemyDamage", expected_enemy[i]),
            ("TakenDamage", expected_converted[i]),
            ("TakenHit", expected_hit[i]),
            ("TakenHitMult", expected_hit[i] / expected_converted[i]),
            ("EnergyShieldBypass", i as f64 * 25.0),
        ] {
            let stat = format!("{kind}{suffix}");
            close(display_value(out, &stat), expected);
            if matches!(suffix, "EnemyDamage" | "EnergyShieldBypass") {
                assert_eq!(detail_kind(&stat), DetailKind::None);
                assert!(stat_detail(&session, &stat).is_none());
                continue;
            }
            let detail = stat_detail(&session, &stat).unwrap();
            assert_eq!(detail.kind, DetailKind::Derived);
            let d = detail.derived.unwrap();
            let input = |id: &str| d.inputs.iter().find(|row| row.id == id).unwrap().value;
            let reconstructed = match suffix {
                "TakenDamage" => kinds
                    .into_iter()
                    .map(|src| {
                        input(&format!("{src}EnemyDamage")).max(0.0)
                            * input(&format!("{src}TakenAsFraction"))
                    })
                    .sum(),
                "TakenHit" => {
                    (input("ConvertedIncomingDamage")
                        * input("ResistTakenMultiplier")
                        * input("ReductionTakenMultiplier")
                        + input("FlatDamageTaken"))
                    .max(0.0)
                        * input("AfterReductionMultiplier")
                }
                "TakenHitMult" => input("MitigatedHit") / input("ConvertedIncomingDamage"),
                _ => unreachable!(),
            };
            close(reconstructed, expected);
        }
        close(t.enemy_damage[i], expected_enemy[i]);
        close(t.taken_damage[i], expected_converted[i]);
        close(t.taken_hit[i], expected_hit[i]);
    }
    for (stat, expected) in [
        ("totalEnemyDamage", 2880.0),
        ("totalTakenDamage", 2880.0),
        ("totalTakenHit", 1707.3),
        ("FireDamageReduction", 20.0),
        ("ColdDamageReduction", 30.0),
        ("LightningDamageReduction", 40.0),
        // Worst of two makes 40% block 16%, and 20% not-hit 4%.
        ("ConfiguredDamageChance", 87.2),
        ("ConfiguredNotHitChance", 4.0),
        ("DamageTakenOnBlock", 20.0),
    ] {
        close(display_value(out, stat), expected);
        let detail = stat_detail(&session, stat).unwrap();
        assert_eq!(detail.kind, DetailKind::Derived);
        let d = detail.derived.unwrap();
        let input = |id: &str| d.inputs.iter().find(|row| row.id == id).unwrap().value;
        let reconstructed = match stat {
            "ConfiguredDamageChance" => {
                100.0
                    * input("BlockEffectMultiplier")
                    * input("DeflectMultiplier")
                    * (1.0 - input("AverageAvoidChance") / 100.0)
            }
            "ConfiguredNotHitChance" => {
                100.0
                    * (input("NotHitBeforeUnlucky") / 100.0)
                        .clamp(0.0, 1.0)
                        .powf(input("UnluckyWorstOf"))
            }
            "DamageTakenOnBlock" => 100.0 - input("BlockEffect"),
            _ if stat.ends_with("DamageReduction") => {
                ((input("ArmourReduction") + input("FlatReduction")).min(input("ReductionCap"))
                    - input("EnemyOverwhelm"))
                .clamp(0.0, input("ReductionCap"))
            }
            _ => d.inputs.iter().map(|row| row.value).sum(),
        };
        close(reconstructed, expected);
    }
    // The existing EHP calculation still uses pre-modifier enemy damage.
    close(out.total_enemy_damage_in, 2400.0);
    close(
        display_value(out, "TotalEHP"),
        t.mitigated_hits / (1.0 - 4.0 / 100.0) * 2400.0,
    );
}

#[test]
fn ehp_zero_incoming_multiplier_is_zero_even_with_flat_damage() {
    use pobr_build::display_value;
    use pobr_calc::Modifier;
    use pobr_data::prelude::ModType;
    let mut session = CalculationSession::new(MinimalInput::default());
    session.add_modifiers([Modifier::number("FireDamageTaken", ModType::Base, 10.0)]);
    session.perform_minimal().unwrap();
    close(display_value(session.output(), "FireTakenHit"), 10.0);
    close(display_value(session.output(), "FireTakenDamage"), 0.0);
    close(display_value(session.output(), "FireTakenHitMult"), 0.0);
    let detail = session.derived_detail("FireTakenHitMult").unwrap();
    assert_eq!(detail.formula, "0 * ConvertedIncomingDamage");
    let input = detail
        .inputs
        .iter()
        .find(|(id, _)| id == "ConvertedIncomingDamage")
        .unwrap()
        .1;
    close(0.0 * input, 0.0);
}

#[test]
fn further_ehp_fields_expose_mitigation_and_pool_terms() {
    use pobr_build::breakdown::detail::detail_kind;
    use pobr_build::display_value;
    use pobr_calc::Modifier;
    use pobr_data::prelude::ModType;

    let mut session = CalculationSession::new(MinimalInput {
        base_life: 1000.0,
        base_mana: 500.0,
        ..Default::default()
    });
    session.add_enemy_modifiers([
        Modifier::flag("NeverCrit"),
        Modifier::number("EnemyFireDamage", ModType::Base, 100.0),
        Modifier::number("EnemyFirePen", ModType::Base, 10.0),
        Modifier::number("EnemyColdPen", ModType::Base, 10.0),
        Modifier::number("FireDamage", ModType::Inc, 50.0),
    ]);
    for (name, kind, value) in [
        ("FireResist", ModType::Base, 50.0),
        ("ColdResist", ModType::Base, -20.0),
        ("LightningResist", ModType::Base, 120.0),
        ("ChaosResist", ModType::Base, 30.0),
        ("AttackDamageTaken", ModType::Inc, 20.0),
        ("SpellDamageTaken", ModType::Inc, -10.0),
        ("DamageTaken", ModType::More, -10.0),
        ("DamageReductionMax", ModType::Base, 80.0),
        ("FireDamageReductionMax", ModType::Base, 50.0),
        ("FireDamageReduction", ModType::Base, 20.0),
        ("DamageTakenFromManaBeforeLife", ModType::Base, 40.0),
        ("LifeLossPrevented", ModType::Base, 20.0),
    ] {
        session.add_modifiers([Modifier::number(name, kind, value)]);
    }
    session.perform_minimal().unwrap();
    let out = session.output();
    // Attack 1.2 × 0.9 = 1.08 and spell 0.9 × 0.9 = 0.81 average to 0.945.
    // Fire: 10 penetration leaves 40% resistance (0.6) and 20% reduction (0.8).
    // Cold's negative resistance is not penetrated: 1.2. Lightning's 120 is
    // capped at 75 for the hit but its total stays 120.
    // MoM 40%: 500 Mana carries 40% of 1250 damage, Life the remaining 250
    // (1500); against the 1250 Life hit pool (20% loss prevented) it is 1750.
    let expected = [
        ("FireEnemyDamageMult", 1.5),
        ("ColdEnemyDamageMult", 1.0),
        ("FireEnemyPen", 10.0),
        ("PhysicalEnemyPen", 0.0),
        ("FireResistTakenHitMulti", 0.6),
        ("ColdResistTakenHitMulti", 1.2),
        ("LightningResistTakenHitMulti", 0.25),
        ("ChaosResistTakenHitMulti", 0.7),
        ("PhysicalResistTakenHitMulti", 1.0),
        ("FireAttackTakenHitMult", 1.08),
        ("FireSpellTakenHitMult", 0.81),
        ("FireAfterReductionTakenHitMulti", 0.945),
        ("FireBaseTakenHitMult", 0.6 * 0.8 * 0.945),
        ("DamageReductionMax", 80.0),
        ("FireDamageReductionMax", 50.0),
        ("PhysicalDamageReductionMax", 80.0),
        ("LightningResistTotal", 120.0),
        ("ColdResistTotal", -20.0),
        ("LifeHitPool", 1250.0),
        ("FireManaEffectiveLife", 1500.0),
        ("FireMoMHitPool", 1750.0),
        ("FireTotalHitPool", 1750.0),
    ];
    for (stat, value) in expected {
        close(display_value(out, stat), value);
        if stat.ends_with("EnemyDamageMult") || stat.ends_with("EnemyPen") {
            assert_eq!(detail_kind(stat), DetailKind::None);
            continue;
        }
        let detail = stat_detail(&session, stat).unwrap();
        if stat.ends_with("AttackTakenHitMult") || stat.ends_with("SpellTakenHitMult") {
            assert_eq!(detail.kind, DetailKind::Sources);
            let names: Vec<_> = detail.sources.iter().map(|s| s.name.as_str()).collect();
            // Groups with contributing modifiers: the shared 10% less and the layer.
            assert!(names.contains(&"DamageTaken"), "{names:?}");
            let layer = if stat.contains("Attack") {
                "AttackDamageTaken"
            } else {
                "SpellDamageTaken"
            };
            assert!(names.contains(&layer));
            continue;
        }
        assert_eq!(detail.kind, DetailKind::Derived, "{stat}");
        let d = detail.derived.unwrap();
        let input = |id: &str| {
            d.inputs
                .iter()
                .find(|row| row.id == id)
                .map(|row| row.value)
        };
        let get = |id: &str| input(id).unwrap();
        let reconstructed = if stat.ends_with("ResistTakenHitMulti") {
            let resist = get("Resistance");
            let after = if resist > 0.0 {
                (resist - get("EnemyPenetration")).max(0.0)
            } else {
                resist
            };
            1.0 - after / 100.0
        } else if stat.ends_with("AfterReductionTakenHitMulti") {
            get("HitDamageTakenMultiplier") * get("DeflectMultiplier")
        } else if stat.ends_with("BaseTakenHitMult") {
            get("ResistTakenMultiplier")
                * get("ReductionTakenMultiplier")
                * get("AfterReductionMultiplier")
        } else if stat.ends_with("DamageReductionMax") {
            let global = input("DamageReductionMax")
                .or(input("HighestDamageReductionMax"))
                .or(input("DamageReductionCap"))
                .unwrap();
            match input("HighestFireDamageReductionMax") {
                Some(cap) => cap.min(global),
                None => global,
            }
        } else if stat.ends_with("ResistTotal") {
            ((get("BaseResistance") + get("FlatResistance"))
                * ((1.0 + get("IncreasedResistance") / 100.0) * get("MoreResistance")).max(0.0))
            .trunc()
        } else if stat == "LifeHitPool" {
            let (life, max, prevented, below) = (
                get("Life"),
                get("MaximumLife"),
                get("LifeLossPrevented"),
                get("LifeLossBelowHalfPrevented"),
            );
            (life - max / 2.0).max(0.0) / (1.0 - prevented / 100.0)
                + life.min(max / 2.0) / (1.0 - below / 100.0) / (1.0 - prevented / 100.0)
        } else {
            // Pools add their retained stages.
            d.inputs.iter().map(|row| row.value).sum()
        };
        close(reconstructed, value);
    }
    // Reflect is not modelled.
    assert!(
        !pobr_build::display_catalog()
            .iter()
            .any(|d| d.id.as_str() == "FireTakenReflect")
    );
}

/// The defensive damage-over-time views, with hand-computed numbers:
/// resistance against damage over time (including a "+#% Chaos Resistance
/// against Damage Over Time" line, game stat
/// `additional_chaos_resistance_against_damage_over_time_%`), additional
/// damage reduction (not Armour), over-time damage taken, the non-hit pool
/// (no hit-only Life loss prevention, with Runic Ward) and the survival time.
#[test]
fn defensive_damage_over_time_views_reconstruct_from_their_terms() {
    use pobr_build::display_value;

    let data = data();
    let inputs = r#"<Input name="enemySpeed" number="1000"/>"#;
    let session = calc(
        &data,
        inputs,
        &[
            "+40% to Fire Resistance",
            "+20% to Chaos Resistance",
            "+15% Chaos Resistance against Damage Over Time",
            "20% additional Physical Damage Reduction",
            "+2000 to Armour",
            "10% increased Damage taken",
        ],
    );
    let out = session.output();
    // Fire resistance applies to damage over time as to hits (50 in this
    // fixture, no over-time-only line); Chaos adds the over-time-only 15.
    close(out.fire_resistance, 50.0);
    close(display_value(out, "FireResistOverTime"), 50.0);
    close(out.chaos_resistance, 20.0);
    close(display_value(out, "ChaosResistOverTime"), 35.0);
    // Physical: 20% additional reduction, Armour ignored, 10% increased taken.
    close(display_value(out, "PhysicalTakenDotMult"), 0.8 * 1.1);
    close(display_value(out, "FireTakenDotMult"), 0.5 * 1.1);
    close(display_value(out, "ChaosTakenDotMult"), 0.65 * 1.1);
    // Recoverable Life only: no Mana, Energy Shield or Runic Ward.
    let life = out.life_unreserved;
    close(display_value(out, "FireTotalPool"), life);
    close(display_value(out, "FireDotEHP"), life / (0.5 * 1.1));
    // 1000 ms per enemy action at full action speed.
    close(
        display_value(out, "EHPSurvivalTime"),
        out.total_number_of_hits * 1.0,
    );

    for stat in [
        "FireResistOverTime",
        "ChaosResistOverTime",
        "PhysicalTakenDotMult",
        "FireTakenDotMult",
        "ChaosTakenDotMult",
        "FireTotalPool",
        "FireDotEHP",
        "PhysicalDotEHP",
        "EHPSurvivalTime",
    ] {
        let detail = stat_detail(&session, stat).unwrap();
        assert_eq!(detail.kind, DetailKind::Derived, "{stat}");
        let d = detail.derived.unwrap();
        let get = |id: &str| {
            d.inputs
                .iter()
                .find(|row| row.id == id)
                .map(|row| row.value)
                .unwrap_or_else(|| panic!("{stat}: no {id}"))
        };
        let reconstructed = if stat.ends_with("ResistOverTime") {
            let total = ((get("BaseResistance") + get("FlatResistance"))
                * ((1.0 + get("IncreasedResistance") / 100.0) * get("MoreResistance")).max(0.0))
            .trunc();
            total.min(get("MaximumResistance")).max(get("ResistFloor"))
        } else if stat.ends_with("TakenDotMult") {
            ((1.0 - get("Resistance") / 100.0)
                * (1.0 - get("DamageReduction") / 100.0)
                * get("OverTimeDamageTaken"))
            .max(0.0)
        } else if stat.ends_with("TotalPool") {
            get("ManaEffectiveLife") + get("EnergyShieldInPool") + get("RunicWardInPool")
        } else if stat.ends_with("DotEHP") {
            get("TotalPool") / get("TakenDotMult")
        } else {
            get("TotalNumberOfHits") * get("EnemyActionTime") / 1000.0 / get("EnemyActionSpeed")
        };
        close(reconstructed, display_value(out, stat));
    }
}

/// Runic Ward is in the non-hit pool; hit-only Life loss prevention is not,
/// and Chaos Inoculation makes Chaos damage over time zero. Without a
/// configured enemy attack / cast time there is no survival time.
#[test]
fn damage_over_time_pool_has_ward_without_hit_only_layers() {
    use pobr_build::display_value;

    let data = data();
    // The exporter's 700 ms placeholder is an assumption, not a configured time.
    let plain = calc(
        &data,
        r#"<Placeholder name="enemySpeed" number="700"/>"#,
        &["+500 to maximum Runic Ward"],
    );
    let out = plain.output();
    close(out.ward, 500.0);
    close(
        display_value(out, "FireTotalPool"),
        out.life_unreserved + 500.0,
    );
    close(display_value(out, "EHPSurvivalTime"), 0.0);

    let prevented = calc(
        &data,
        "",
        &[
            "20% of Life Loss from Hits is prevented, then that much Life is lost over 4 seconds instead",
        ],
    );
    let out = prevented.output();
    // The hit pool grows by the prevented share; the non-hit pool does not.
    close(
        display_value(out, "FireTotalHitPool"),
        out.life_unreserved / 0.8,
    );
    close(display_value(out, "FireTotalPool"), out.life_unreserved);

    // "Immune to Chaos Damage": no Chaos damage over time is taken.
    let mut session = CalculationSession::new(MinimalInput {
        base_life: 1000.0,
        ..Default::default()
    });
    session.add_modifiers([pobr_calc::Modifier::flag("ChaosInoculation")]);
    session.perform_minimal().unwrap();
    close(display_value(session.output(), "ChaosTakenDotMult"), 0.0);
    assert!(display_value(session.output(), "ChaosDotEHP").is_infinite());
    close(display_value(session.output(), "FireTakenDotMult"), 1.0);
}

#[test]
fn season_events_distant_armour_uses_strict_distance_and_the_strongest_defence() {
    let run = |distance: f64, lines: &[&str]| {
        let text = format!(
            r#"{}<Input name="enemyDistance" number="{distance}"/>"#,
            single_hit("Physical", 1000.0)
        );
        let b=parse_build(&format!(r#"<PathOfBuilding2><Build level="80" className="Warrior"/><Config>{text}</Config></PathOfBuilding2>"#)).unwrap();
        let mut mods = vec!["+3000 to Armour".to_string()];
        mods.extend(lines.iter().map(|line| line.to_string()));
        let s = calculate_with_data_session(
            &b,
            data(),
            &DataOrchestratorOptions {
                mode_effective: true,
                extra_modifier_texts: mods,
                ..Default::default()
            },
        )
        .unwrap();
        s.output().physical_max_hit
    };
    let line = "Defend with 150% of Armour against Hits from Enemies that are further than 6m away";
    let base = run(60.0, &[]);
    close(run(60.0, &[line]), base);
    let far = run(61.0, &[line]);
    assert!(far > base);
    close(run(60.1, &[line]), far);
    close(far, run(61.0, &["Defend with 150% of Armour"]));
    close(
        run(61.0, &[line, "Defend with 170% of Armour"]),
        run(61.0, &["Defend with 170% of Armour"]),
    );
}

#[test]
fn season_events_recoup_requires_an_open_weakness_on_the_attacker() {
    let lines = ["100% of damage taken from enemies with an Open Weakness Recouped as Life"];
    let mut inputs = single_hit("Physical", 500.0);
    let closed = calc(data(), &inputs, &lines);
    assert_eq!(closed.output().life_recoup_rate, 0.0);
    inputs.push_str(r#"<Input name="conditionEnemyHasOpenWeakness" boolean="true"/>"#);
    let on = calc(data(), &inputs, &lines);
    assert!(on.output().life_recoup_rate > 0.0);
    let ordinary = calc(data(), &inputs, &["100% of Damage taken Recouped as Life"]);
    close(
        on.output().life_recoup_rate,
        ordinary.output().life_recoup_rate,
    );
    close(on.output().life_regen, closed.output().life_regen);
}
