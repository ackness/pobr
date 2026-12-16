//! Regression tests for generic passive/equipment modifiers (mods23-A):
//! two-handed weapon condition, melee strike range, terrain chain, unravelling,
//! enemy accuracy distance penalty, fractional granted skill levels, exclusive
//! movement speed, overkill/decay on kill, unmerged charm ledger, Lord of the
//! Wilds, Full Salvo ammo types, detonation time, deflected maim immunity,
//! glove requirement exemption, remnant reappearance, Price of Power, global
//! ignite spread, non-fire taken as fire, Sacrificial Flame, build-derived
//! multiplier gates, and S0/unmodelled classifications.

use pobr_build::{
    DataOrchestratorOptions, calculate_with_data_session, diagnose, parse_build,
    usage::{LineStatus, ModifierStatus, line_usage},
};

use crate::test_data;

fn run_xml(xml: &str, options: &DataOrchestratorOptions) -> pobr_build::Diagnosis {
    let data = test_data();
    let build = parse_build(xml).expect("parse build XML");
    diagnose(&build, &data, options).expect("diagnose build")
}

#[test]
fn using_two_handed_weapon_gates_two_handed_melee_area_of_effect() {
    let line = "20% increased Area of Effect while wielding a Two Handed Melee Weapon";
    let two_handed = run_xml(
        r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="MeleePlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Corroded Longsword
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec![line.into()],
            ..Default::default()
        },
    );
    let one_handed = run_xml(
        r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="MeleePlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Shortsword
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec![line.into()],
            ..Default::default()
        },
    );
    assert!((two_handed.session.output().aoe_area_mod - 1.2).abs() < 1e-6);
    assert!((one_handed.session.output().aoe_area_mod - 1.0).abs() < 1e-6);
}

#[test]
fn melee_strike_range_uses_weapon_base_and_weapon_scoped_bonuses() {
    let mods = vec![
        "+0.2 metres to Melee Strike Range with Daggers".to_string(),
        "+0.3 metres to Melee Strike Range".to_string(),
    ];
    let dagger = run_xml(
        r#"<PathOfBuilding2>
<Build level="80" className="Shadow" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="MeleePlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Ethereal Blade
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#,
        &DataOrchestratorOptions {
            extra_modifier_texts: mods.clone(),
            ..Default::default()
        },
    );
    let sword = run_xml(
        r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="MeleePlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Shortsword
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#,
        &DataOrchestratorOptions {
            extra_modifier_texts: mods.clone(),
            ..Default::default()
        },
    );
    let spell = run_xml(
        r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#,
        &DataOrchestratorOptions {
            extra_modifier_texts: mods,
            ..Default::default()
        },
    );
    assert!((dagger.session.output().melee_strike_range - 1.9).abs() < 1e-6);
    assert!((sword.session.output().melee_strike_range - 1.6).abs() < 1e-6);
    assert_eq!(spell.session.output().melee_strike_range, 0.0);
}

#[test]
fn terrain_chain_chance_applies_to_projectiles_and_caps_at_100() {
    let diag = run_xml(
        r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "Projectiles have 60% chance to Chain an additional time from terrain".into(),
                "Projectiles have 70% chance to Chain an additional time from terrain".into(),
            ],
            ..Default::default()
        },
    );
    assert_eq!(diag.session.output().terrain_chain_chance, 100.0);

    let non_proj = run_xml(
        r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="IceNovaPlayer" level="20" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "Projectiles have 60% chance to Chain an additional time from terrain".into(),
            ],
            ..Default::default()
        },
    );
    assert_eq!(non_proj.session.output().terrain_chain_chance, 0.0);
}

#[test]
fn grants_unravelling_enables_selected_chaos_elemental_ailment() {
    let base_xml = |choice: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Monk" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="IceNovaPlayer" level="20" enabled="true"/></Skill></Skills>
<Config><Input name="conditionUnravelling" string="{choice}"/></Config>
</PathOfBuilding2>"#
        )
    };
    let opts = DataOrchestratorOptions {
        mode_effective: true,
        extra_modifier_texts: vec![
            "Grants Unravelling".into(),
            "Adds 500 to 500 Chaos Damage to Spells".into(),
            "100% chance to Ignite on Hit".into(),
            "100% chance to Shock".into(),
        ],
        ..Default::default()
    };
    let fire = run_xml(&base_xml("Fire"), &opts);
    let cold = run_xml(&base_xml("Cold"), &opts);
    let lightning = run_xml(&base_xml("Lightning"), &opts);
    assert!(
        fire.session
            .mod_db()
            .flag(fire.session.config(), "ChaosCanIgnite")
    );
    assert!(
        cold.session
            .mod_db()
            .flag(cold.session.config(), "ChaosCanFreeze")
    );
    assert!(
        lightning
            .session
            .mod_db()
            .flag(lightning.session.config(), "ChaosCanShock")
    );
    assert!(fire.session.output().ignite_dps > cold.session.output().ignite_dps);
}

#[test]
fn enemy_accuracy_distance_penalty_raises_evade_and_deflect_at_range() {
    let xml = |distance: i32| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Ranger" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="IceShotPlayer" level="20" enabled="true"/></Skill></Skills>
<Config><Input name="enemyDistance" number="{distance}"/></Config>
</PathOfBuilding2>"#
        )
    };
    let opts = DataOrchestratorOptions {
        mode_effective: true,
        extra_modifier_texts: vec![
            "+2000 to Evasion Rating".into(),
            "Gain Deflection Rating equal to 40% of Evasion Rating".into(),
            "Enemies have an Accuracy Penalty against you based on Distance".into(),
        ],
        ..Default::default()
    };
    let close = run_xml(&xml(10), &opts);
    let far = run_xml(&xml(90), &opts);
    assert!(far.session.output().evade_chance > close.session.output().evade_chance);
    assert!(far.session.output().deflect_chance > close.session.output().deflect_chance);
}

#[test]
fn fractional_grants_skill_level_rounds_and_synthesizes_group() {
    let xml = r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: UNIQUE
Guiding Palm
Rattling Sceptre
Implicits: 1
{range:0.5}Grants Skill: Level (1-20) Malice
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#;
    let diag = run_xml(
        xml,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec!["+200 to all Attributes".into()],
            ..Default::default()
        },
    );
    let data = test_data();
    let build = parse_build(xml).unwrap();
    let ledger = line_usage(&diag, &build, &data);
    let malice = ledger
        .skills
        .iter()
        .find(|s| s.skill_id == "MalicePlayer")
        .expect("synthesized MalicePlayer skill group");
    assert_eq!(malice.level, 11);
    assert!(
        !diag
            .session
            .unsupported_modifier_texts()
            .iter()
            .any(|t| t.contains("Malice"))
    );
}

#[test]
fn exclusive_movement_speed_excludes_other_mods_but_keeps_sprinting() {
    let xml = |sprinting: bool, item_mods: &str| {
        let sprint_xml = if sprinting {
            r#"<Config><Input name="conditionSprinting" boolean="true"/></Config>"#
        } else {
            ""
        };
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Test Boots
Lattice Sandals
Implicits: 0
30% increased Movement Speed
{item_mods}
</Item><ItemSet id="1"><Slot name="Boots" itemId="1"/></ItemSet></Items>
{sprint_xml}</PathOfBuilding2>"#
        )
    };
    let amanamu_lines = "{rune}1% increased Movement Speed per 15 Spirit, up to a maximum of 40%\n{rune}Other Modifiers to Movement Speed except for Sprinting do not apply";
    let opts = DataOrchestratorOptions {
        extra_modifier_texts: vec!["+150 to Spirit".into()],
        ..Default::default()
    };
    // 100 base + 150 added = 250 Spirit -> floor(250/15) = 16% (ignores +30% explicit boots).
    let amanamu_xml = xml(false, amanamu_lines);
    let walk = run_xml(&amanamu_xml, &opts);
    let sprint = run_xml(&xml(true, amanamu_lines), &opts);
    assert!((walk.session.output().limit_views.movement_speed_mod - 1.16).abs() < 1e-6);
    assert!((sprint.session.output().limit_views.movement_speed_mod - 1.66).abs() < 1e-6);

    // B1 regression: overridden Movement Speed lines report Inactive + state-gated
    // exclusive read_gate (never dropped with "another context").
    let data = test_data();
    let walk_build = parse_build(&amanamu_xml).unwrap();
    let walk_ledger = line_usage(&walk, &walk_build, &data);
    let overridden = walk_ledger
        .lines
        .iter()
        .find(|l| l.text.as_deref() == Some("30% increased Movement Speed"))
        .expect("boots Movement Speed line");
    assert_eq!(overridden.status, LineStatus::Inactive);
    let ms_mod = &overridden.modifiers[0];
    assert_eq!(ms_mod.status, ModifierStatus::Inactive);
    let gate = ms_mod
        .read_gate
        .as_ref()
        .expect("expected exclusive Movement Speed read_gate");
    assert!(gate.config_option.is_none());
    assert!(gate.state.contains("exclusive Movement Speed"));
    assert!(
        !ms_mod
            .reason
            .as_deref()
            .unwrap_or_default()
            .contains("another context")
    );

    // S1 regression: scaled Amanamu's Gaze (e.g. Darkness Enthroned doubling 1% -> 2%)
    // still caps total Movement Speed bonus at 40%, not 40 steps * 2% = 80%.
    let scaled_amanamu = "{rune}2% increased Movement Speed per 15 Spirit, up to a maximum of 40%\n{rune}Other Modifiers to Movement Speed except for Sprinting do not apply";
    let scaled_mid = run_xml(
        &xml(false, scaled_amanamu),
        &DataOrchestratorOptions {
            extra_modifier_texts: vec!["+50 to Spirit".into()],
            ..Default::default()
        },
    );
    // 150 Spirit -> 10 steps * 2% = 20%.
    assert!((scaled_mid.session.output().limit_views.movement_speed_mod - 1.20).abs() < 1e-6);
    let scaled_cap = run_xml(
        &xml(false, scaled_amanamu),
        &DataOrchestratorOptions {
            extra_modifier_texts: vec!["+500 to Spirit".into()],
            ..Default::default()
        },
    );
    // 600 Spirit -> 40 steps * 2% = 80%, clamped to 40% total.
    assert!((scaled_cap.session.output().limit_views.movement_speed_mod - 1.40).abs() < 1e-6);

    // Queen of the Forest: 25% + 1% per 500 Evasion, capped at 75%.
    let qotf_lines = "Increases Movement Speed by 25%, plus 1% per 500 Evasion Rating, up to a maximum of 75%\nOther Modifiers to Movement Speed except for Sprinting do not apply";
    let qotf_xml = xml(false, qotf_lines);
    let qotf = run_xml(
        &qotf_xml,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec!["+10000 to Evasion Rating".into()],
            ..Default::default()
        },
    );
    assert!((qotf.session.output().limit_views.movement_speed_mod - 1.45).abs() < 1e-6);
    let qotf_build = parse_build(&qotf_xml).unwrap();
    let qotf_ledger = line_usage(&qotf, &qotf_build, &data);
    let qotf_overridden = qotf_ledger
        .lines
        .iter()
        .find(|l| l.text.as_deref() == Some("30% increased Movement Speed"))
        .expect("boots Movement Speed line under Queen of the Forest");
    assert_eq!(qotf_overridden.status, LineStatus::Inactive);
    assert!(
        qotf_overridden.modifiers[0].read_gate.as_ref().is_some_and(
            |g| g.config_option.is_none() && g.state.contains("exclusive Movement Speed")
        )
    );

    let qotf_capped = run_xml(
        &qotf_xml,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec!["+100000 to Evasion Rating".into()],
            ..Default::default()
        },
    );
    assert!((qotf_capped.session.output().limit_views.movement_speed_mod - 1.75).abs() < 1e-6);
}

#[test]
fn overkill_and_decay_killing_blow_outputs_follow_configured_inputs() {
    let xml = r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config>
<Input name="killingBlowOverkillDamage" number="1000"/>
<Input name="killingBlowEnemyDecay" number="500"/>
</Config>
</PathOfBuilding2>"#;
    let diag = run_xml(
        xml,
        &DataOrchestratorOptions {
            mode_effective: true,
            extra_modifier_texts: vec![
                "Deal 30% of Overkill damage to enemies within 2 metres of the enemy killed".into(),
                "Enemies you Kill inflict 20% of their Decay on another enemy within 3 metres"
                    .into(),
            ],
            ..Default::default()
        },
    );
    assert!((diag.session.output().combat_effects.overkill_nearby_damage - 300.0).abs() < 1e-6);
    assert!(
        (diag
            .session
            .output()
            .combat_effects
            .decay_transferred_on_kill
            - 100.0)
            .abs()
            < 1e-6
    );
}

#[test]
fn unmerged_charm3_possession_line_is_inactive_with_utility_gate_not_no_modifier() {
    let xml = r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1">
<Item id="1">Rarity: UNIQUE
Rite of Passage
Golden Charm
Implicits: 0
Possessed by Spirit Of The Ox for 20 seconds on use
</Item>
<ItemSet id="1"><Slot name="Charm 3" itemId="1" active="true"/></ItemSet>
</Items>
</PathOfBuilding2>"#;
    let data = test_data();
    let build = parse_build(xml).unwrap();
    let diag = diagnose(&build, &data, &DataOrchestratorOptions::default()).unwrap();
    let ledger = line_usage(&diag, &build, &data);
    let ox = ledger
        .lines
        .iter()
        .find(|l| {
            l.source_id.as_deref() == Some("flask.charm3")
                && l.text
                    .as_deref()
                    .is_some_and(|t| t.contains("Spirit Of The Ox"))
        })
        .expect("charm3 possession line in ledger");
    assert_eq!(ox.status, LineStatus::Inactive);
    assert!(ox.modifiers.iter().all(|m| m.read_gate.is_some()));
}

#[test]
fn lord_of_the_wilds_gates_non_unique_sceptre_with_talisman() {
    let xml = |with_keystone: bool, rarity: &str| {
        let nodes = if with_keystone { "61942" } else { "" };
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Druid" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec nodes="{nodes}"/></Tree>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1">
<Item id="1">Rarity: NORMAL
Changeling Talisman
Implicits: 0
</Item>
<Item id="2">Rarity: {rarity}
Test Sceptre
Rattling Sceptre
Implicits: 0
+50 to maximum Life
</Item>
<ItemSet id="1"><Slot name="Weapon 1" itemId="1"/><Slot name="Weapon 2" itemId="2"/></ItemSet>
</Items>
</PathOfBuilding2>"#
        )
    };
    let without = run_xml(&xml(false, "RARE"), &DataOrchestratorOptions::default());
    let with_rare = run_xml(&xml(true, "RARE"), &DataOrchestratorOptions::default());
    let with_unique = run_xml(&xml(true, "UNIQUE"), &DataOrchestratorOptions::default());
    assert!(with_rare.session.output().life > without.session.output().life);
    assert_eq!(
        with_unique.session.output().life,
        without.session.output().life
    );
}

#[test]
fn full_salvo_caps_different_ammo_fired_by_enabled_crossbow_ammo_skills() {
    let xml = r#"<PathOfBuilding2>
<Build level="80" className="Mercenary" mainSocketGroup="1"/>
<Skills>
<Skill enabled="true"><Gem skillId="PermafrostBoltsPlayer" level="20" enabled="true"/><Gem skillId="PermafrostBoltsAmmoPlayer" level="20" enabled="true"/></Skill>
<Skill enabled="true"><Gem skillId="GalvanicRoundsAmmoPlayer" level="20" enabled="true"/></Skill>
</Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Makeshift Crossbow
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Config><Input name="multiplierDifferentAmmoFired" number="5"/></Config>
</PathOfBuilding2>"#;
    let base = run_xml(xml, &DataOrchestratorOptions::default());
    let with_salvo = run_xml(
        xml,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "25% increased Damage with Crossbows for each type of Ammunition fired in the past 10 seconds".into(),
            ],
            ..Default::default()
        },
    );
    assert_eq!(with_salvo.session.config().multiplier("AmmoTypes"), 2.0);
    // 2 ammo skills -> capped at 2 * 25% = +50% increased Damage.
    assert!(with_salvo.session.output().total_hit_avg > base.session.output().total_hit_avg * 1.4);
}

#[test]
fn detonation_time_scales_grenade_fuse_and_deflected_maim_immunity_reports() {
    let diag = run_xml(
        r#"<PathOfBuilding2>
<Build level="80" className="Mercenary" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="OilGrenadePlayer" level="20" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "20% increased Grenade Detonation Time".into(),
                "Deflected Hits cannot inflict Maim on you".into(),
            ],
            ..Default::default()
        },
    );
    assert!((diag.session.output().detonation_time - 1.92).abs() < 1e-6);
    assert!(
        diag.session
            .output()
            .action_effects
            .deflected_hit_maim_immunity
    );

    // Fragment Skills Detonation Time scales Fragment skills and ignores non-Fragment skills.
    let frag_xml = r#"<PathOfBuilding2>
<Build level="80" className="Ranger" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="IceFragmentsPlayer" level="20" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#;
    let frag_base = run_xml(frag_xml, &DataOrchestratorOptions::default())
        .session
        .output()
        .detonation_time;
    assert!(
        frag_base > 0.0,
        "IceFragmentsPlayer must have base detonation time"
    );
    let frag_inc = run_xml(
        frag_xml,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec!["Fragment Skills have 30% increased Detonation Time".into()],
            ..Default::default()
        },
    )
    .session
    .output()
    .detonation_time;
    let frag_red = run_xml(
        frag_xml,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec!["Fragment Skills have 10% reduced Detonation Time".into()],
            ..Default::default()
        },
    )
    .session
    .output()
    .detonation_time;
    assert!(
        (frag_inc - frag_base * 1.3).abs() < 1e-6,
        "{frag_inc} vs {frag_base}"
    );
    assert!(
        (frag_red - frag_base * 0.9).abs() < 1e-6,
        "{frag_red} vs {frag_base}"
    );

    let grenade_with_frag = run_xml(
        r#"<PathOfBuilding2>
<Build level="80" className="Mercenary" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="OilGrenadePlayer" level="20" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec!["Fragment Skills have 10% reduced Detonation Time".into()],
            ..Default::default()
        },
    );
    assert!((grenade_with_frag.session.output().detonation_time - 1.6).abs() < 1e-6);
}

#[test]
fn ignore_glove_attribute_requirements_skips_gloves_slot() {
    let xml = r#"<PathOfBuilding2>
<Build level="80" className="Monk" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="1" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Titan Mitts
Implicits: 0
</Item><ItemSet id="1"><Slot name="Gloves" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#;
    let normal = run_xml(xml, &DataOrchestratorOptions::default());
    let ignored = run_xml(
        xml,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec!["Ignore Attribute Requirements to equip Gloves".into()],
            ..Default::default()
        },
    );
    assert!(normal.session.output().req_str > 0.0);
    assert_eq!(ignored.session.output().req_str, 0.0);
}

#[test]
fn storms_recollection_doubles_potential_remnant_grants_per_use() {
    let xml = r#"<PathOfBuilding2>
<Build level="80" className="Sorceress" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="ManaRemnantsPlayer" level="20" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#;
    let base = run_xml(xml, &DataOrchestratorOptions::default());
    let with_reappear = run_xml(
        xml,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "Remnants you create reappear once, 3 seconds after being collected".into(),
            ],
            ..Default::default()
        },
    );
    let base_grants = base
        .session
        .output()
        .utility_stats
        .get("CreatedRemnantPotentialEffectGrantsPerUse")
        .copied()
        .unwrap_or_default();
    let reappear_grants = with_reappear
        .session
        .output()
        .utility_stats
        .get("CreatedRemnantPotentialEffectGrantsPerUse")
        .copied()
        .unwrap_or_default();
    assert!(base_grants > 0.0);
    assert!((reappear_grants - base_grants * 2.0).abs() < 1e-6);
}

#[test]
fn price_of_power_applies_to_non_consuming_spells_when_power_charges_are_usable() {
    let line = "Spells which do not already consume Power Charges consume a Power Charge if able to deal 40% more Damage";
    let xml = |skill: &str, use_charges: bool| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="{skill}" level="20" enabled="true"/></Skill></Skills>
<Config><Input name="usePowerCharges" boolean="{use_charges}"/></Config>
</PathOfBuilding2>"#
        )
    };
    let opts = DataOrchestratorOptions {
        extra_modifier_texts: vec![line.into()],
        ..Default::default()
    };
    let ice_base = run_xml(
        &xml("IceNovaPlayer", true),
        &DataOrchestratorOptions::default(),
    );
    let ice_on = run_xml(&xml("IceNovaPlayer", true), &opts);
    let ice_off = run_xml(&xml("IceNovaPlayer", false), &opts);
    let bone_base = run_xml(
        &xml("BonestormPlayer", true),
        &DataOrchestratorOptions::default(),
    );
    let bone_on = run_xml(&xml("BonestormPlayer", true), &opts);

    assert!(
        (ice_on.session.output().total_hit_avg / ice_base.session.output().total_hit_avg - 1.4)
            .abs()
            < 1e-4
    );
    assert!(
        (ice_off.session.output().total_hit_avg - ice_base.session.output().total_hit_avg).abs()
            < 1e-4
    );
    assert!(
        (bone_on.session.output().total_hit_avg - bone_base.session.output().total_hit_avg).abs()
            < 1e-4
    );
}

#[test]
fn non_fire_damage_taken_as_fire_and_sacrificial_flame_apply() {
    let xml = r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config><Input name="multiplierSacrificialFlame" number="3"/></Config>
</PathOfBuilding2>"#;
    let base = run_xml(
        xml,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec!["+150% to Fire Resistance".into()],
            ..Default::default()
        },
    );
    let with_mods = run_xml(
        xml,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "+150% to Fire Resistance".into(),
                "16% of Non-Fire Damage is taken as Fire damage".into(),
                "Gain 10% of Damage as Extra Fire Damage per Sacrificial Flame".into(),
            ],
            ..Default::default()
        },
    );
    assert!(with_mods.session.output().physical_max_hit > base.session.output().physical_max_hit);
    assert!(
        (with_mods.session.output().total_hit_avg / base.session.output().total_hit_avg - 1.3)
            .abs()
            < 1e-3
    );
}

#[test]
fn build_derived_multipliers_and_s0_unmodelled_lines_report_expected_ledger_states() {
    let data = test_data();
    let xml = r#"<PathOfBuilding2>
<Build level="80" className="Shadow" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Test Ring
Iron Ring
Implicits: 0
10% increased Movement Speed if you have at least 10 Green Support Gems Socketed
1% increased Cast Speed per 2000 Spirit
Collect all Remnants in your Presence when Stealth breaks
For each colour of Socketed Support Gem that is most numerous, gain:
20% increased Sand Disk Travel Distance
Bejewelled
Decimating Strike
15% chance to deal your Thorns Damage to Enemies you Hit with Melee Attacks
Grants Sands of Time
Can tattoo Runes onto your body, gaining
additional Rune-only sockets:
• 1 Helmet socket
Gloves you equip have their Base Type transformed to Fists of Stone while equipped, and
their Explicit Modifiers are transformed into more powerful related Modifiers
Tame Beast can capture Unique Beasts
Can have up to one Unique Tamed Beast summoned
Unique Tamed Beasts have 30% increased movement speed
Unique Tamed Beasts are Possessed by random Azmeri Spirits, changing every 20 seconds
</Item><ItemSet id="1"><Slot name="Ring 1" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#;
    let build = parse_build(xml).unwrap();
    let opts = DataOrchestratorOptions::default();
    let diag = diagnose(&build, &data, &opts).unwrap();
    let ledger = line_usage(&diag, &build, &data);

    let find = |text: &str| {
        ledger
            .lines
            .iter()
            .find(|l| l.text.as_deref() == Some(text))
            .unwrap_or_else(|| panic!("missing line {text:?}"))
    };

    // Build-derived multiplier gates -> state-gated (config_option = None).
    for gated in [
        "10% increased Movement Speed if you have at least 10 Green Support Gems Socketed",
        "1% increased Cast Speed per 2000 Spirit",
    ] {
        let row = find(gated);
        assert_eq!(row.status, LineStatus::Inactive, "{gated}");
        let m = &row.modifiers[0];
        assert_eq!(m.status, ModifierStatus::Inactive, "{gated}");
        let gate = m.read_gate.as_ref().expect("expected state read_gate");
        assert!(gate.config_option.is_none(), "{gated}: {gate:?}");
    }

    // S0 -> NoEffect.
    for s0 in [
        "Collect all Remnants in your Presence when Stealth breaks",
        "For each colour of Socketed Support Gem that is most numerous, gain:",
        "20% increased Sand Disk Travel Distance",
        "Bejewelled",
        "additional Rune-only sockets:",
    ] {
        assert_eq!(find(s0).status, LineStatus::NoEffect, "{s0}");
    }

    // Build-structure consumers outside ModDb (Runic Meridians & Way of the Stonefist base transform).
    for outside in [
        "Can tattoo Runes onto your body, gaining",
        "• 1 Helmet socket",
        "Gloves you equip have their Base Type transformed to Fists of Stone while equipped, and",
    ] {
        assert_eq!(find(outside).status, LineStatus::Applied, "{outside}");
    }

    // Modeled Part 1 mechanics (Decimating Strike, Sands of Time, The Natural Order capture/limit).
    for applied in [
        "Decimating Strike",
        "Grants Sands of Time",
        "Tame Beast can capture Unique Beasts",
        "Can have up to one Unique Tamed Beast summoned",
    ] {
        assert_eq!(find(applied).status, LineStatus::Applied, "{applied}");
    }
    // Prized Pain (Melee Attack hit) is inactive on a bare spell build; The Natural Order
    // companion movement speed reports Unread when the build creates no minion.
    assert_eq!(
        find("15% chance to deal your Thorns Damage to Enemies you Hit with Melee Attacks").status,
        LineStatus::Inactive
    );
    assert_eq!(
        find("Unique Tamed Beasts have 30% increased movement speed").status,
        LineStatus::Unread
    );

    // Genuinely unmodelled (missing HandWraps affix rewrite table / random Azmeri Spirit rotation).
    for unmod in [
        "their Explicit Modifiers are transformed into more powerful related Modifiers",
        "Unique Tamed Beasts are Possessed by random Azmeri Spirits, changing every 20 seconds",
    ] {
        assert_eq!(find(unmod).status, LineStatus::Unmodelled, "{unmod}");
    }

    // Verify calculate_with_data_session stays callable and returns finite output.
    let session = calculate_with_data_session(&build, &data, &opts).unwrap();
    assert!(session.output().life.is_finite());
}

#[test]
fn item_wrapped_from_the_ashes_joins_and_sets_ignite_spread_delay() {
    let xml = r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Test Ring
Iron Ring
Implicits: 0
Ignites you inflict spread to other Enemies that
stay within 1.5 metres for 0.5 seconds
</Item><ItemSet id="1"><Slot name="Ring 1" itemId="1"/></ItemSet></Items>
<Config>
<Input name="conditionEnemyIgnitedByYou" boolean="true"/>
<Input name="nearbySecondaryEnemyCount" number="2"/>
<Input name="nearbyIgniteStayTime" number="1"/>
</Config>
</PathOfBuilding2>"#;
    let diag = run_xml(
        xml,
        &DataOrchestratorOptions {
            mode_effective: true,
            ..Default::default()
        },
    );
    let data = test_data();
    let build = parse_build(xml).unwrap();
    let ledger = line_usage(&diag, &build, &data);
    let row = ledger
        .lines
        .iter()
        .find(|l| {
            l.text.as_deref()
                == Some("Ignites you inflict spread to other Enemies that\nstay within 1.5 metres for 0.5 seconds")
        })
        .expect("joined item From the Ashes line");
    assert_eq!(row.status, LineStatus::Applied);
    assert!((diag.session.output().combat_effects.ignite_spread_delay - 0.5).abs() < 1e-6);
}

#[test]
fn offhand_two_handed_weapon_sets_using_two_handed_weapon() {
    let xml = r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="RollingSlamPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Wooden Club
Implicits: 0
</Item><Item id="2">Rarity: NORMAL
Felled Greatclub
Implicits: 0
</Item><ItemSet id="1">
<Slot name="Weapon 1" itemId="1"/>
<Slot name="Weapon 2" itemId="2"/>
</ItemSet></Items>
</PathOfBuilding2>"#;
    let with_mod = run_xml(
        xml,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "50% increased Area of Effect while wielding a Two Handed Melee Weapon".into(),
            ],
            ..Default::default()
        },
    );
    let baseline = run_xml(xml, &DataOrchestratorOptions::default());
    assert!(with_mod.session.config().condition("UsingTwoHandedWeapon"));
    assert!(with_mod.session.output().aoe_area_mod > baseline.session.output().aoe_area_mod + 0.4);
}
