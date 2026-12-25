//! End-to-end regressions for item range rounding, campaign quest choice
//! VariantOverrides, Rally weapon damage sharing, Electrocute/Archon defences,
//! and newly modelled PoE2 1.0 / PoB2 parity modifiers.

use pobr_build::{DataOrchestratorOptions, diagnose, parse_build};
use pobr_calc::calc::OutputTable;

use crate::test_data;

fn run(xml: &str, opts: DataOrchestratorOptions) -> OutputTable {
    let build = parse_build(xml).expect("valid test build XML");
    diagnose(&build, test_data(), &opts)
        .expect("diagnosis succeeds")
        .session
        .output()
        .clone()
}

#[test]
fn six_digit_range_rolls_round_to_integers_and_parse_cleanly() {
    let xml = r#"<PathOfBuilding2>
<Build level="96" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="MeleePlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Test Ring
Iron Ring
Implicits: 0
{range:0.999999}Adds (1-1) to (18-21) Lightning Damage to Attacks
{range:0.499999}(6-10)% increased Rarity of Items found
</Item><Item id="2">Rarity: MAGIC
Test Stone Charm
Implicits: 0
{range:0.749999}Also grants (350-450) Guard
{range:0.500001}(40-60)% increased Charges gained
{range:0.250003}(30-70)% increased maximum Charges
</Item><ItemSet id="1"><Slot name="Ring 1" itemId="1"/><Slot name="Charm 1" itemId="2" active="true"/></ItemSet></Items>
</PathOfBuilding2>"#;
    let build = parse_build(xml).unwrap();
    let diag = diagnose(&build, test_data(), &DataOrchestratorOptions::default()).unwrap();
    assert!(
        diag.unparsed_lines.is_empty(),
        "rounded range lines must parse cleanly, got: {:?}",
        diag.unparsed_lines
    );
    let out = diag.session.output();
    assert!(
        (out.effective_loot_rarity_mod - 1.08).abs() < 1e-6,
        "expected +8% rarity (1.08x), got {}",
        out.effective_loot_rarity_mod
    );
}

#[test]
fn quest_choice_variant_overrides_apply_without_double_counting_config() {
    let with_override = |extra_config: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="90" className="Warrior" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes="7855,61559,30762,52660,61963,22820,64768"><Overrides>
  <VariantOverride nodeId="7855" effectId="47471"/>
  <VariantOverride nodeId="61559" effectId="37405"/>
  <VariantOverride nodeId="30762" effectId="24890"/>
  <VariantOverride nodeId="52660" effectId="51539"/>
  <VariantOverride nodeId="61963" effectId="53541"/>
  <VariantOverride nodeId="22820" effectId="59392"/>
  <VariantOverride nodeId="64768" effectId="37114"/>
</Overrides></Spec></Tree>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config>{extra_config}</Config>
</PathOfBuilding2>"#
        )
    };
    let baseline = run(
        r#"<PathOfBuilding2>
<Build level="90" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#,
        DataOrchestratorOptions::default(),
    );

    let b_override = parse_build(&with_override("")).unwrap();
    let diag = diagnose(
        &b_override,
        test_data(),
        &DataOrchestratorOptions::default(),
    )
    .unwrap();
    assert!(
        diag.unparsed_lines.is_empty(),
        "all 7 campaign quest VariantOverrides must resolve cleanly: {:?}",
        diag.unparsed_lines
    );
    let out = diag.session.output();
    assert!(
        (out.fire_resistance - baseline.fire_resistance - 5.0).abs() < 1e-6,
        "7855=47471 grants +5% Fire Resist ({} vs {})",
        out.fire_resistance,
        baseline.fire_resistance
    );
    assert!(
        (out.cold_resistance - baseline.cold_resistance - 5.0).abs() < 1e-6,
        "61559=37405 grants +5% Cold Resist"
    );
    assert!(
        (out.lightning_resistance - baseline.lightning_resistance - 5.0).abs() < 1e-6,
        "30762=24890 grants +5% Lightning Resist"
    );
    assert!(
        (out.stun_threshold - baseline.stun_threshold * 1.25).abs() < 1.0,
        "52660=51539 grants 25% increased Stun Threshold ({} vs {})",
        out.stun_threshold,
        baseline.stun_threshold
    );
    assert!(
        (out.limit_views.charm_limit - baseline.limit_views.charm_limit - 1.0).abs() < 1e-6,
        "22820=59392 grants +1 Charm Slot"
    );

    // Selecting the same quest choices in legacy <Config> must NOT double-count.
    let with_both = run(
        &with_override(
            r#"<Input name="questAct 4Halls Of The DeadNgamahu's Test" string="+5% to Fire Resistance"/>
<Input name="questAct 4Halls Of The DeadTasalio's Test" string="+5% to Cold Resistance"/>
<Input name="questAct 4Halls Of The DeadTawhoa's Test" string="+5% to Lightning Resistance"/>"#,
        ),
        DataOrchestratorOptions::default(),
    );
    assert!((with_both.fire_resistance - out.fire_resistance).abs() < 1e-6);
    assert!((with_both.cold_resistance - out.cold_resistance).abs() < 1e-6);
    assert!((with_both.lightning_resistance - out.lightning_resistance).abs() < 1e-6);

    // When 1.0.1+ passive_tree.json includes the quest parent node with
    // variant_effects, VariantOverride takes ChoiceResolution::Matched and must
    // still deduplicate against legacy <Config>.
    let mut tree_with_quest = test_data().clone();
    tree_with_quest
        .passive_nodes
        .entry(7855)
        .or_insert_with(|| pobr_data::catalog::PassiveNodeDef {
            skill: 7855,
            id: "QuestFlagRewardPassiveTattoo3".into(),
            name: Some("Tattoo of Ngamahu".into()),
            kind: pobr_data::catalog::PassiveNodeKind::Notable,
            stats: Vec::new(),
            native_stats: None,
            group: None,
            orbit: None,
            orbit_index: None,
            x: None,
            y: None,
            connections: Vec::new(),
            ascendancy_id: None,
            unlock_constraint: None,
            variants: Vec::new(),
            variant_effects: vec![pobr_data::catalog::PassiveVariantEffect {
                effect: 47471,
                id: Some("QuestFlagRewardPassiveTattoo3_2Used_".into()),
                name: Some("Fire Tattoo of Ngamahu".into()),
                stats: vec!["+5% to [Resistances|Fire Resistance]".into()],
            }],
            icon: None,
            apply_to_armour: false,
        });
    let both_build = parse_build(&with_override(
        r#"<Input name="questAct 4Halls Of The DeadNgamahu's Test" string="+5% to Fire Resistance"/>"#,
    ))
    .unwrap();
    let matched_both = diagnose(
        &both_build,
        &tree_with_quest,
        &DataOrchestratorOptions::default(),
    )
    .unwrap()
    .session
    .output()
    .clone();
    assert!(
        (matched_both.fire_resistance - out.fire_resistance).abs() < 1e-6,
        "Matched quest VariantOverride must not double-count legacy <Config> ({} vs {})",
        matched_both.fire_resistance,
        out.fire_resistance
    );
}

#[test]
fn rally_weapon_damage_adds_attack_damage_to_minions_in_presence() {
    let build_xml = |implicit: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="WolfPackPlayer" level="19" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Rally Blade
Shortsword
Implicits: 1
{implicit}
Adds 100 to 200 Fire Damage
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#
        )
    };
    let run_with_presence = |implicit: &str, presence: f64| {
        let mut build = parse_build(&build_xml(implicit)).unwrap();
        build
            .config
            .multipliers
            .insert("MinionPresenceCount".into(), presence);
        diagnose(&build, test_data(), &DataOrchestratorOptions::default())
            .unwrap()
            .session
            .output()
            .clone()
    };
    let base = run_with_presence("", 1.0);
    let rallied = run_with_presence("Rallies for 10% of Weapon Damage", 1.0);
    let out_of_presence = run_with_presence("Rallies for 10% of Weapon Damage", 0.0);
    let base_dps = base.minions[0].dps;
    let rallied_dps = rallied.minions[0].dps;
    let oop_dps = out_of_presence.minions[0].dps;
    assert!(
        rallied_dps > base_dps,
        "Rally should raise minion DPS ({rallied_dps} vs {base_dps})"
    );
    assert!(
        (oop_dps - base_dps).abs() < 1e-6,
        "Rally must not apply when MinionPresenceCount=0"
    );
}

#[test]
fn electrocute_immunity_unaffected_by_bleeding_and_archon_bonuses() {
    let xml = |archon: bool| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config><Input name="conditionAffectedByArchon" boolean="{archon}"/></Config>
</PathOfBuilding2>"#
        )
    };
    let extras = vec![
        "You cannot be Electrocuted".to_string(),
        "Unaffected by Bleeding".to_string(),
        "Archon Buffs also grant 30% increased Critical Damage Bonus".to_string(),
        "Immune to Freeze and Chill while affected by an Archon Buff".to_string(),
        "Immune to Shock while affected by an Archon Buff".to_string(),
        "Immune to Bleeding while affected by an Archon Buff".to_string(),
    ];
    let off = run(
        &xml(false),
        DataOrchestratorOptions {
            extra_modifier_texts: extras.clone(),
            ..Default::default()
        },
    );
    let on = run(
        &xml(true),
        DataOrchestratorOptions {
            extra_modifier_texts: extras,
            ..Default::default()
        },
    );
    assert_eq!(off.avoid_electrocute, 100.0);
    assert_eq!(off.self_bleed_effect, 0.0);
    assert_eq!(off.avoid_freeze, 0.0);
    assert_eq!(off.avoid_chill, 0.0);
    assert_eq!(off.avoid_shock, 0.0);
    assert_eq!(off.avoid_bleeding, 0.0);
    assert_eq!(on.avoid_freeze, 100.0);
    assert_eq!(on.avoid_chill, 100.0);
    assert_eq!(on.avoid_shock, 100.0);
    assert_eq!(on.avoid_bleeding, 100.0);
    assert!(
        on.crit_multiplier > off.crit_multiplier + 0.25,
        "Archon crit damage bonus should raise crit_multiplier ({} vs {})",
        on.crit_multiplier,
        off.crit_multiplier
    );
}

#[test]
fn cowards_legacy_low_life_threshold_and_quecholli_local_crit_override() {
    let low_life_at = |reserved_pct: u32, with_mod: bool| {
        let mut extras = vec![
            format!("Reserves {reserved_pct}% of Life"),
            "100% increased Spell Damage when on Low Life".to_string(),
        ];
        if with_mod {
            extras.push(
                "You are considered on Low Life while at 75% of maximum Life or below instead"
                    .to_string(),
            );
        }
        run(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#,
            DataOrchestratorOptions {
                extra_modifier_texts: extras,
                ..Default::default()
            },
        )
    };
    // 40% reserved -> 60% unreserved: not Low Life at default 35%, IS Low Life at 75%.
    let at_60_base = low_life_at(40, false);
    let at_60_coward = low_life_at(40, true);
    // 20% reserved -> 80% unreserved: NOT Low Life even at 75%.
    let at_80_coward = low_life_at(20, true);
    assert_eq!(at_60_coward.limit_views.low_life_percentage, 75.0);
    assert!(
        at_60_coward.dps > at_60_base.dps * 1.5,
        "60% life must count as Low Life with 75% override"
    );
    assert!(
        (at_80_coward.dps - at_60_base.dps).abs() < 1e-6,
        "80% life must NOT count as Low Life with 75% override"
    );

    // Quecholli local crit override
    let crit_build = parse_build(
        r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="MeleePlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: UNIQUE
Quecholli
Crumbling Maul
Implicits: 0
This Weapon's Critical Hit Chance is 100%
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let diag = diagnose(
        &crit_build,
        test_data(),
        &DataOrchestratorOptions::default(),
    )
    .unwrap();
    assert!(
        diag.unparsed_lines.is_empty(),
        "Quecholli crit override must not be unsupported: {:?}",
        diag.unparsed_lines
    );
    let crit_out = diag.session.output();
    assert!(
        (crit_out.pre_effective_crit_chance - 1.0).abs() < 1e-6,
        "Quecholli should set weapon base crit to 100% (1.0), got pre_effective={} effective={}",
        crit_out.pre_effective_crit_chance,
        crit_out.crit_chance
    );
}

#[test]
fn safrin_zaida_carrion_call_rage_minions_pinned_pdr_wither_and_impale_cap() {
    // 1. Safrin's Resolve + Zaida's Longevity item-count resistance scaling
    let res_build = r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Fire Ring
Iron Ring
Implicits: 0
+20% to Fire Resistance
</Item><Item id="2">Rarity: RARE
Cold Ring
Iron Ring
Implicits: 0
+20% to Cold Resistance
</Item><ItemSet id="1"><Slot name="Ring 1" itemId="1"/><Slot name="Ring 2" itemId="2"/></ItemSet></Items>
</PathOfBuilding2>"#;
    let base_res = run(res_build, DataOrchestratorOptions::default());
    let scaled_res = run(
        res_build,
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "+5% to Cold and Lightning Resistances per Equipped Item with a Fire Resistance Modifier".into(),
                "+5% to Fire and Lightning Resistances per Equipped Item with a Cold Resistance Modifier".into(),
            ],
            ..Default::default()
        },
    );
    assert!((scaled_res.fire_resistance - base_res.fire_resistance - 5.0).abs() < 1e-6);
    assert!((scaled_res.cold_resistance - base_res.cold_resistance - 5.0).abs() < 1e-6);
    assert!((scaled_res.lightning_resistance - base_res.lightning_resistance - 10.0).abs() < 1e-6);

    // 2. Carrion Call (Minions' Resistances are equal to yours) & Rage-to-Minion
    let minion_xml = r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="WolfPackPlayer" level="19" enabled="true"/></Skill></Skills>
<Config><Input name="multiplierRage" number="20"/></Config>
</PathOfBuilding2>"#;
    let m_base = run(
        minion_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec!["Gain 2 Rage on Melee Hit".into()],
            ..Default::default()
        },
    );
    let m_rage = run(
        minion_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "Gain 2 Rage on Melee Hit".into(),
                "Every Rage also grants you 1% increased Minion Damage".into(),
                "Every five Rage also grants you 2% increased Minion Attack Speed".into(),
            ],
            ..Default::default()
        },
    );
    assert!(
        m_rage.minions[0].dps > m_base.minions[0].dps * 1.1,
        "Player Rage should scale minion damage and attack speed ({} vs {})",
        m_rage.minions[0].dps,
        m_base.minions[0].dps
    );

    let m_carrion = run(
        minion_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "+70% to Fire Resistance".into(),
                "Minions' Resistances are equal to yours".into(),
            ],
            ..Default::default()
        },
    );
    let minion_fire = m_carrion.minions[0]
        .stats
        .get("FireResist")
        .copied()
        .unwrap_or_default();
    assert!(
        (minion_fire - m_carrion.fire_resistance).abs() < 1e-6,
        "Carrion Call should copy player Fire Resist ({minion_fire} vs {}, keys={:?})",
        m_carrion.fire_resistance,
        m_carrion.minions[0].stats.keys().collect::<Vec<_>>()
    );

    // 3. Pinned ignores enemy PDR + Lightning cannot Shock + Withered reduces enemy damage + ActionSpeed floor
    let phys_xml = r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="MeleePlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Shortsword
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Config><Input name="conditionEnemyPinned" boolean="true"/><Input name="enemyPhysicalReduction" number="50"/></Config>
</PathOfBuilding2>"#;
    let pdr_base = run(phys_xml, DataOrchestratorOptions::against_reference_enemy());
    let pdr_ignored = run(
        phys_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "Hits ignore Physical Damage Reduction of Pinned Enemy Monsters".into(),
            ],
            ..DataOrchestratorOptions::against_reference_enemy()
        },
    );
    assert!(
        pdr_ignored.dps > pdr_base.dps * 1.5,
        "Ignoring 50% PDR on Pinned enemy should substantially raise physical DPS ({} vs {})",
        pdr_ignored.dps,
        pdr_base.dps
    );

    let shock_xml = r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="ArcPlayer" level="20" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#;
    let shock_base = run(
        shock_xml,
        DataOrchestratorOptions::against_reference_enemy(),
    );
    let no_shock = run(
        shock_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "Lightning damage from Hits does not Contribute to Shock Chance".into(),
            ],
            ..DataOrchestratorOptions::against_reference_enemy()
        },
    );
    assert!(shock_base.shock_chance > 0.0);
    assert_eq!(no_shock.shock_chance, 0.0);

    let wither_xml = r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config><Input name="multiplierWitheredStackCount" number="10"/></Config>
</PathOfBuilding2>"#;
    let wither_base = run(
        wither_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "25% chance to inflict Withered for 2 seconds on Hit".into(),
            ],
            ..DataOrchestratorOptions::against_reference_enemy()
        },
    );
    let wither_reduced = run(
        wither_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "25% chance to inflict Withered for 2 seconds on Hit".into(),
                "Withered also causes enemies to deal 1% reduced Damage".into(),
            ],
            ..DataOrchestratorOptions::against_reference_enemy()
        },
    );
    assert!(
        wither_reduced.total_ehp > wither_base.total_ehp * 1.05,
        "Withered enemy reduced damage should raise EHP ({} vs {})",
        wither_reduced.total_ehp,
        wither_base.total_ehp
    );

    // 4. Action Speed cannot be modified to below base value
    let slow_base = run(
        shock_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec!["30% reduced Action Speed".into()],
            ..Default::default()
        },
    );
    let slow_floored = run(
        shock_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "30% reduced Action Speed".into(),
                "Action Speed cannot be modified to below base value".into(),
            ],
            ..Default::default()
        },
    );
    assert!(slow_base.limit_views.action_speed_mod < 0.8);
    assert!((slow_floored.limit_views.action_speed_mod - 1.0).abs() < 1e-6);

    // 5. limitTotal caps final total contribution (15% * 5 stacks -> capped at 45%, not 75%)
    let impale_at = |stacks: u32| {
        run(
            &format!(
                r#"<PathOfBuilding2>
<Build level="80" className="Monk" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="MeleeDaggerPlayer" level="20" enabled="true"/>
<Gem skillId="SupportImpalePlayer" level="1" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Glass Shank
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Config><Input name="multiplierNecroticPoisonsOnEnemy" number="{stacks}"/></Config>
</PathOfBuilding2>"#
            ),
            DataOrchestratorOptions {
                extra_modifier_texts: vec![
                    "15% increased Impale Magnitude per Necrotic Poison on target, up to a maximum of 45%".into(),
                ],
                ..Default::default()
            },
        )
    };
    let at_0 = impale_at(0);
    let at_2 = impale_at(2);
    let at_5 = impale_at(5);
    assert!(at_2.effect_terms.impale.stored_per_stack > at_0.effect_terms.impale.stored_per_stack);
    assert!(at_5.effect_terms.impale.stored_per_stack > at_2.effect_terms.impale.stored_per_stack);
    let ratio =
        at_5.effect_terms.impale.stored_per_stack / at_0.effect_terms.impale.stored_per_stack;
    assert!(
        (ratio - 1.45).abs() < 1e-3,
        "Impale Magnitude should cap at +45% (1.45x), got {ratio}"
    );
}

#[test]
fn serpents_lesson_cross_pool_low_life_low_mana_and_harmony_within_mom() {
    let base_xml = r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#;

    // 1. LowManaPercentage override: 60% reserved -> 40% unreserved Mana (Low Mana at 50%, not at 35%).
    let run_with_mana_reserved = |reserved_pct: f64, texts: &[&str]| {
        let mut session =
            pobr_rules::session::CalculationSession::new(pobr_calc::calc::MinimalInput {
                base_hit_min: 100.0,
                base_hit_max: 100.0,
                base_action_rate: 1.0,
                ..Default::default()
            })
            .with_config(
                pobr_calc::CalcConfig::new()
                    .with_flags(pobr_data::modifier::ModFlags::SPELL)
                    .with_mode_combat(true),
            );
        session.set_parser_rules(test_data().parser_rules.clone().unwrap());
        session.add_modifiers([
            pobr_calc::Modifier::number("MaximumMana", pobr_data::modifier::ModType::Base, 1000.0),
            pobr_calc::Modifier::number("MaximumLife", pobr_data::modifier::ModType::Base, 1000.0),
            pobr_calc::Modifier::number(
                "ExtraManaReserved",
                pobr_data::modifier::ModType::Base,
                reserved_pct,
            ),
        ]);
        session.add_modifier_texts(texts.iter().copied()).unwrap();
        session.bridge_low_pool_conditions();
        session.perform_minimal().unwrap().dps
    };
    let low_mana_base =
        run_with_mana_reserved(60.0, &["100% increased Spell Damage while on Low Mana"]);
    let low_mana_50 = run_with_mana_reserved(
        60.0,
        &[
            "100% increased Spell Damage while on Low Mana",
            "You are considered on Low Mana while at 50% of maximum Mana or below instead",
        ],
    );
    assert!(
        low_mana_50 > low_mana_base * 1.5,
        "40% Mana should trigger Low Mana with 50% threshold ({low_mana_50} vs {low_mana_base})"
    );

    // 2. Serpent's Lesson cross-pool: Low Mana (30% unreserved) -> counts as Low Life;
    //    Low Life (30% unreserved) -> counts as Low Mana.
    let cross_ll_off =
        run_with_mana_reserved(70.0, &["100% increased Spell Damage when on Low Life"]);
    let cross_ll_on = run_with_mana_reserved(
        70.0,
        &[
            "100% increased Spell Damage when on Low Life",
            "You count as on Low Life while at 35% of maximum Mana or below",
        ],
    );
    assert!(
        cross_ll_on > cross_ll_off * 1.5,
        "30% Mana should trigger Low Life via Serpent's Lesson ({cross_ll_on} vs {cross_ll_off})"
    );

    let cross_lm_off = run(
        base_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "Reserves 70% of Life".into(),
                "100% increased Spell Damage while on Low Mana".into(),
            ],
            ..Default::default()
        },
    );
    let cross_lm_on = run(
        base_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "Reserves 70% of Life".into(),
                "100% increased Spell Damage while on Low Mana".into(),
                "You count as on Low Mana while at 35% of maximum Life or below".into(),
            ],
            ..Default::default()
        },
    );
    assert!(
        cross_lm_on.dps > cross_lm_off.dps * 1.5,
        "30% Life should trigger Low Mana via Serpent's Lesson ({} vs {})",
        cross_lm_on.dps,
        cross_lm_off.dps
    );

    // 3. Harmony Within (passive 30904): Mana before Life only when unreserved Mana > Life.
    let mom_high_mana_off = run(
        base_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec!["+3000 to maximum Mana".into()],
            ..Default::default()
        },
    );
    let mom_high_mana_on = run(
        base_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "+3000 to maximum Mana".into(),
                "Hit damage is taken from Mana before Life if your current Mana is higher than your current Life".into(),
            ],
            ..Default::default()
        },
    );
    assert!(
        mom_high_mana_on.physical_max_hit > mom_high_mana_off.physical_max_hit * 1.5,
        "Mana > Life should activate Mana-before-Life for hits ({} vs {})",
        mom_high_mana_on.physical_max_hit,
        mom_high_mana_off.physical_max_hit
    );
    // Harmony Within redirects Hit damage only; non-hit TotalPool, ManaEffectiveLife,
    // and DotEHP must remain unchanged.
    let ehp_off = mom_high_mana_off.ehp_terms.as_ref().expect("ehp_terms");
    let ehp_on = mom_high_mana_on.ehp_terms.as_ref().expect("ehp_terms");
    assert!(
        (ehp_on.total_pool[0] - ehp_off.total_pool[0]).abs() < 1e-6,
        "Harmony Within must not inflate non-hit Physical TotalPool ({} vs {})",
        ehp_on.total_pool[0],
        ehp_off.total_pool[0]
    );
    assert!(
        (ehp_on.mom.effective_life_by_type[0] - ehp_off.mom.effective_life_by_type[0]).abs() < 1e-6,
        "Harmony Within must not inflate non-hit PhysicalManaEffectiveLife ({} vs {})",
        ehp_on.mom.effective_life_by_type[0],
        ehp_off.mom.effective_life_by_type[0]
    );
    assert!(
        (ehp_on.dot_ehp(0) - ehp_off.dot_ehp(0)).abs() < 1e-6,
        "Harmony Within must not inflate Physical DotEHP ({} vs {})",
        ehp_on.dot_ehp(0),
        ehp_off.dot_ehp(0)
    );

    let mom_low_mana_off = run(
        base_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec!["+2000 to maximum Life".into()],
            ..Default::default()
        },
    );
    let mom_low_mana_on = run(
        base_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "+2000 to maximum Life".into(),
                "Hit damage is taken from Mana before Life if your current Mana is higher than your current Life".into(),
            ],
            ..Default::default()
        },
    );
    assert!(
        (mom_low_mana_on.physical_max_hit - mom_low_mana_off.physical_max_hit).abs() < 1e-6,
        "Mana <= Life must NOT activate Mana-before-Life ({} vs {})",
        mom_low_mana_on.physical_max_hit,
        mom_low_mana_off.physical_max_hit
    );
}

#[test]
fn life_recharge_corrupted_blood_deflected_crit_recoup_and_armour_200() {
    let base_xml = r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#;

    // 1. Tetzlapokal's Desire: Life Recharges, scales with ES Recharge & Life Recovery Rate.
    let no_recharge = run(base_xml, DataOrchestratorOptions::default());
    let base_recharge = run(
        base_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec!["Life Recharges".into()],
            ..Default::default()
        },
    );
    let scaled_recharge = run(
        base_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "Life Recharges".into(),
                "50% increased Energy Shield Recharge Rate".into(),
                "20% increased Life Recovery Rate".into(),
            ],
            ..Default::default()
        },
    );
    let blocked_recharge = run(
        base_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "Life Recharges".into(),
                "Cannot Recover Life other than from Leech".into(),
            ],
            ..Default::default()
        },
    );
    assert_eq!(no_recharge.life_recharge_per_second, 0.0);
    assert!(base_recharge.life_recharge_per_second > 0.0);
    assert!(
        (scaled_recharge.life_recharge_per_second / base_recharge.life_recharge_per_second - 1.8)
            .abs()
            < 1e-3,
        "Life Recharge should scale by 1.5 * 1.2 = 1.8x, got {} / {}",
        scaled_recharge.life_recharge_per_second,
        base_recharge.life_recharge_per_second
    );
    assert_eq!(blocked_recharge.life_recharge_per_second, 0.0);

    // 2. Corrupted Blood reduced additional Life Loss (passives 27256, 29453, 9706)
    let cb_xml = r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config>
  <Input name="selfCorruptedBloodStored" number="200"/>
  <Input name="enemyPhysicalDamage" number="400"/>
  <Input name="enemyFireDamage" number="0"/>
  <Input name="enemyColdDamage" number="0"/>
  <Input name="enemyLightningDamage" number="0"/>
  <Input name="enemyChaosDamage" number="0"/>
  <Input name="enemyCritChance" number="0"/>
</Config>
</PathOfBuilding2>"#;
    let cb_base = run(
        cb_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec!["+2000 to maximum Life".into()],
            ..DataOrchestratorOptions::against_reference_enemy()
        },
    );
    let cb_reduced = run(
        cb_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "+2000 to maximum Life".into(),
                "20% reduced additional Life Loss from Corrupted Blood".into(),
            ],
            ..DataOrchestratorOptions::against_reference_enemy()
        },
    );
    let lost_base = cb_base
        .ehp_terms
        .as_ref()
        .expect("ehp_terms present")
        .corrupted_blood
        .expect("corrupted blood hit present")
        .extra_life_lost;
    let lost_reduced = cb_reduced
        .ehp_terms
        .as_ref()
        .expect("ehp_terms present")
        .corrupted_blood
        .expect("corrupted blood hit present")
        .extra_life_lost;
    assert!(lost_base > 0.0);
    assert!(
        (lost_reduced / lost_base - 0.8).abs() < 1e-3,
        "20% reduced Corrupted Blood loss should be 0.8x ({lost_reduced} vs {lost_base})"
    );

    // 3. Deflected Critical Hit extra mitigation (Brush Off) & Deflected Hit Life Recoup (Mending Deflection)
    let deflect_xml = r#"<PathOfBuilding2>
<Build level="80" className="Ranger" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config><Input name="enemyCritChance" number="100"/></Config>
</PathOfBuilding2>"#;
    let deflect_base = run(
        deflect_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "+5000 to Evasion Rating".into(),
                "Gain Deflection Rating equal to 100% of Evasion Rating".into(),
            ],
            ..DataOrchestratorOptions::against_reference_enemy()
        },
    );
    let deflect_crit_bonus = run(
        deflect_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "+5000 to Evasion Rating".into(),
                "Gain Deflection Rating equal to 100% of Evasion Rating".into(),
                "Prevent +15% of Damage from Deflected Critical Hits".into(),
            ],
            ..DataOrchestratorOptions::against_reference_enemy()
        },
    );
    let deflect_recoup = run(
        deflect_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "+5000 to Evasion Rating".into(),
                "Gain Deflection Rating equal to 100% of Evasion Rating".into(),
                "20% of Damage taken from Deflected Hits Recouped as Life".into(),
            ],
            ..DataOrchestratorOptions::against_reference_enemy()
        },
    );
    assert!(
        deflect_crit_bonus.total_ehp > deflect_base.total_ehp * 1.02,
        "Brush Off should raise EHP against crits ({} vs {})",
        deflect_crit_bonus.total_ehp,
        deflect_base.total_ehp
    );
    assert!(
        deflect_recoup.life_recoup_rate > deflect_base.life_recoup_rate,
        "Mending Deflection should raise life_recoup_rate ({} vs {})",
        deflect_recoup.life_recoup_rate,
        deflect_base.life_recoup_rate
    );

    // 4. 10% chance to Defend with 200% of Armour under ArmourAvg vs ArmourMax
    let armour_xml = |mode: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config><Input name="armourCalculationMode" string="{mode}"/></Config>
</PathOfBuilding2>"#
        )
    };
    let a_min = run(
        &armour_xml("MIN"),
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "+5000 to Armour".into(),
                "10% chance to Defend with 200% of Armour".into(),
            ],
            ..DataOrchestratorOptions::against_reference_enemy()
        },
    );
    let a_avg = run(
        &armour_xml("AVERAGE"),
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "+5000 to Armour".into(),
                "10% chance to Defend with 200% of Armour".into(),
            ],
            ..DataOrchestratorOptions::against_reference_enemy()
        },
    );
    let a_max = run(
        &armour_xml("MAX"),
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "+5000 to Armour".into(),
                "10% chance to Defend with 200% of Armour".into(),
            ],
            ..DataOrchestratorOptions::against_reference_enemy()
        },
    );
    assert!(
        a_max.physical_max_hit > a_avg.physical_max_hit
            && a_avg.physical_max_hit > a_min.physical_max_hit,
        "ArmourMax ({}) > ArmourAvg ({}) > ArmourMin ({})",
        a_max.physical_max_hit,
        a_avg.physical_max_hit,
        a_min.physical_max_hit
    );
}

#[test]
fn kaltenhalt_parry_freeze_buildup_and_enemy_curse_es_recharge_block() {
    // 1. Kaltenhalt: Stun Buildup applies to Freeze Buildup instead for Parry
    let parry_xml = r#"<PathOfBuilding2>
<Build level="80" className="Huntress" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="ParryPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Leather Buckler
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 2" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#;
    let parry_base = run(
        parry_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "Adds 100 to 100 Cold Damage to Attacks".into(),
                "100% increased Stun Buildup".into(),
            ],
            ..DataOrchestratorOptions::against_reference_enemy()
        },
    );
    let parry_kaltenhalt = run(
        parry_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "Adds 100 to 100 Cold Damage to Attacks".into(),
                "100% increased Stun Buildup".into(),
                "Modifiers to Stun Buildup apply to Freeze Buildup instead for Parry".into(),
            ],
            ..DataOrchestratorOptions::against_reference_enemy()
        },
    );
    assert!(
        parry_kaltenhalt.freeze_buildup_pct > parry_base.freeze_buildup_pct * 1.5,
        "Kaltenhalt should redirect 100% increased Stun Buildup to Parry Freeze Buildup ({} vs {})",
        parry_kaltenhalt.freeze_buildup_pct,
        parry_base.freeze_buildup_pct
    );
    assert_eq!(
        parry_kaltenhalt.heavy_stun_buildup_avg, 0.0,
        "Kaltenhalt should disable Heavy Stun buildup for Parry"
    );

    // 2. Fated End (passive 59214): Enemies you Curse cannot Recharge Energy Shield
    let curse_xml = |cursed: bool| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config><Input name="conditionEnemyCursed" boolean="{cursed}"/></Config>
</PathOfBuilding2>"#
        )
    };
    let uncursed = run(
        &curse_xml(false),
        DataOrchestratorOptions {
            extra_modifier_texts: vec!["Enemies you Curse cannot Recharge Energy Shield".into()],
            ..DataOrchestratorOptions::against_reference_enemy()
        },
    );
    let cursed = run(
        &curse_xml(true),
        DataOrchestratorOptions {
            extra_modifier_texts: vec!["Enemies you Curse cannot Recharge Energy Shield".into()],
            ..DataOrchestratorOptions::against_reference_enemy()
        },
    );
    assert!(!uncursed.combat_effects.enemy_es_recharge_blocked);
    assert!(cursed.combat_effects.enemy_es_recharge_blocked);
}

#[test]
fn item_disablers_and_arcane_archery_wand_scaling() {
    // 1. The Bringer of Rain disables Body Armour unless ignoreItemDisablers is true.
    let bor_xml = |ignore: bool| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: UNIQUE
The Bringer of Rain
Iron Crown
Implicits: 0
Can't use Body Armour
</Item><Item id="2">Rarity: RARE
Big Chest
Golden Plate
Implicits: 0
+200 to maximum Life
</Item><ItemSet id="1"><Slot name="Helmet" itemId="1"/><Slot name="Body Armour" itemId="2"/></ItemSet></Items>
<Config><Input name="ignoreItemDisablers" boolean="{ignore}"/></Config>
</PathOfBuilding2>"#
        )
    };
    let bor_build = parse_build(&bor_xml(false)).unwrap();
    let bor_diag = diagnose(&bor_build, test_data(), &DataOrchestratorOptions::default()).unwrap();
    assert!(
        bor_diag.unparsed_lines.is_empty(),
        "Can't use Body Armour must parse cleanly: {:?}",
        bor_diag.unparsed_lines
    );
    assert!(
        bor_diag
            .unread_modifiers
            .iter()
            .all(|m| m.name != "CanNotUseBody"),
        "CanNotUseBody must not be reported unread"
    );
    let bor_disabled = bor_diag.session.output().clone();
    let bor_ignored = run(&bor_xml(true), DataOrchestratorOptions::default());
    assert!(
        (bor_ignored.life - bor_disabled.life - 210.0).abs() < 1e-3,
        "Body Armour +200 flat Life (210 with default 5% campaign Life) should be stripped by Bringer of Rain and restored by ignoreItemDisablers ({} vs {})",
        bor_ignored.life,
        bor_disabled.life
    );

    // 2. Thief's Torment disables other Rings (cycle-safe if both slots have it).
    let tt_xml = |ignore: bool| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Ranger" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: UNIQUE
Thief's Torment
Emerald Ring
Implicits: 0
+100 to maximum Life
Can't use other Rings
</Item><Item id="2">Rarity: UNIQUE
Thief's Torment
Emerald Ring
Implicits: 0
+250 to maximum Life
Can't use other Rings
</Item><ItemSet id="1"><Slot name="Ring 1" itemId="1"/><Slot name="Ring 2" itemId="2"/></ItemSet></Items>
<Config><Input name="ignoreItemDisablers" boolean="{ignore}"/></Config>
</PathOfBuilding2>"#
        )
    };
    let tt_disabled = run(&tt_xml(false), DataOrchestratorOptions::default());
    let tt_ignored = run(&tt_xml(true), DataOrchestratorOptions::default());
    assert!(
        (tt_ignored.life - tt_disabled.life - 262.5).abs() < 1e-3,
        "Ring 1 Thief's Torment should keep Ring 1 (+100) and disable Ring 2 (+250 flat = 262.5 with 5% campaign Life) ({} vs {})",
        tt_ignored.life,
        tt_disabled.life
    );

    // 3. Arcane Archery (passive 55208): allows off-hand Wand with Bow and halves Wand bonuses.
    let bow_wand_xml = |nodes: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes="{nodes}"/></Tree>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="10" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Crude Bow
Implicits: 0
</Item><Item id="2">Rarity: RARE
Test Wand
Withered Wand
Implicits: 0
+200 to maximum Life
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/><Slot name="Weapon 2" itemId="2"/></ItemSet></Items>
</PathOfBuilding2>"#
        )
    };
    let no_arcane = run(&bow_wand_xml(""), DataOrchestratorOptions::default());
    let with_arcane = run(&bow_wand_xml("55208"), DataOrchestratorOptions::default());
    assert!(
        (with_arcane.life - no_arcane.life - 105.0).abs() < 1e-3,
        "Arcane Archery should unlock off-hand Wand with Bow and halve +200 Life to +100 flat (105 with 5% campaign Life) ({} vs {})",
        with_arcane.life,
        no_arcane.life
    );
}

#[test]
fn entwined_realities_and_baryanic_leylines_radius_jewel_scaling() {
    // 1. Entwined Realities (passive 32905) grants Medium-radius allocation around allocated Keystones.
    let entwined_build = parse_build(
        r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes="32905,52"/></Tree>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let jewel_state =
        pobr_build::calc_orchestrator::passive_jewel_state(&entwined_build, test_data());
    let expected_band = test_data().passive_nodes[&32905]
        .stats
        .iter()
        .find_map(|stat| {
            let lower = stat.to_ascii_lowercase();
            let rest = lower.strip_prefix("non-keystone passive skills in ")?;
            let label = rest.split(" radius ").next()?;
            test_data()
                .jewel_radii
                .tree_versions
                .values()
                .flat_map(|bands| bands.iter())
                .find(|band| band.label.eq_ignore_ascii_case(label))
        })
        .expect("Entwined Realities radius band");
    let expected_outer =
        f64::from(expected_band.outer) * test_data().jewel_radii.distance_multiplier;
    assert!(
        jewel_state.rings.iter().any(|ring| ring.source == 32905
            && ring.center == 52
            && (ring.outer - expected_outer).abs() < 1e-3),
        "Entwined Realities should emit a {} ring ({expected_outer}) around allocated Keystone 52: {:?}",
        expected_band.label,
        jewel_state.rings
    );
    let grant = jewel_state
        .allocation_grants
        .iter()
        .find(|g| g.source == 32905)
        .expect("Entwined Realities allocation grant present");
    assert!(
        !grant.nodes.is_empty(),
        "Entwined Realities should grant non-keystone passives in Medium radius"
    );
    assert!(
        grant.nodes.iter().all(|id| {
            test_data()
                .passive_nodes
                .get(id)
                .is_some_and(|n| n.kind != pobr_data::catalog::PassiveNodeKind::Keystone)
        }),
        "Entwined Realities must exclude Keystones from allocation grants"
    );

    // 1b. Entwined Realities dynamically honors the node's radius band label
    //     (e.g. PoE2 1.0.1's Very Large Radius = 1500 * 0.84 = 1260.0).
    let mut very_large_data = test_data().clone();
    very_large_data
        .passive_nodes
        .get_mut(&32905)
        .expect("Entwined Realities node 32905")
        .stats = vec![
        "Non-Keystone Passive Skills in Very Large Radius of allocated Keystone Passive Skills can be allocated without being connected to your tree".into(),
    ];
    let very_large_state =
        pobr_build::calc_orchestrator::passive_jewel_state(&entwined_build, &very_large_data);
    assert!(
        very_large_state
            .rings
            .iter()
            .any(|ring| ring.source == 32905
                && ring.center == 52
                && (ring.outer - 1260.0).abs() < 1e-3),
        "Entwined Realities should emit a Very Large ring (1260.0) when node text specifies Very Large Radius: {:?}",
        very_large_state.rings
    );

    // 2. Baryanic Leylines (passive 36891): Non-Unique Time-Lost Jewels have 40% increased radius.
    //    Socket 344 -> normal small node 3363 is at distance 965.6 (outside Small 840.0, inside 1176.0).
    let time_lost_xml = |nodes: &str, rarity: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes="{nodes}"><Sockets>
  <Socket nodeId="344" itemId="1"/>
</Sockets></Spec></Tree>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: {rarity}
Test Time-Lost
Time-Lost Ruby
Radius: Small
Implicits: 0
Small Passive Skills in Radius also grant +50 to maximum Life
</Item><ItemSet id="1"/></Items>
</PathOfBuilding2>"#
        )
    };
    let rare_base = run(
        &time_lost_xml("344,3363", "RARE"),
        DataOrchestratorOptions::default(),
    );
    let rare_expanded = run(
        &time_lost_xml("344,3363,36891", "RARE"),
        DataOrchestratorOptions::default(),
    );
    let unique_expanded = run(
        &time_lost_xml("344,3363,36891", "UNIQUE"),
        DataOrchestratorOptions::default(),
    );
    assert!(
        (rare_expanded.life - rare_base.life - 52.5).abs() < 1e-3,
        "Baryanic Leylines should expand Rare Time-Lost radius to reach node 3363 (+50 flat Life = 52.5 with 5% campaign Life): {} vs {}",
        rare_expanded.life,
        rare_base.life
    );
    assert!(
        (unique_expanded.life - rare_base.life).abs() < 1e-6,
        "Baryanic Leylines must NOT expand Unique jewel radius: {} vs {}",
        unique_expanded.life,
        rare_base.life
    );
}

#[test]
fn totem_regen_action_speed_floor_explode_echo_chain_and_1_0_conditions() {
    // 1. Totem Life Regen & Totem Action Speed Floor
    let totem_xml = r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="ShockwaveTotemPlayer" level="20" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#;
    let totem_unslowed = run(totem_xml, DataOrchestratorOptions::default());
    let totem_slowed = run(
        totem_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec!["30% reduced Action Speed".into()],
            ..Default::default()
        },
    );
    let totem_out = run(
        totem_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "Totems Regenerate 2% of maximum Life per second".into(),
                "30% reduced Action Speed".into(),
                "Totems' Action Speed cannot be modified to below base value".into(),
                "Enemies killed by your Melee Totems have a 10% chance to Explode, dealing 25% of their maximum Life as Fire Damage".into(),
            ],
            ..Default::default()
        },
    );
    assert!(totem_out.totem_life > 0.0);
    assert!(
        (totem_out.totem_life_regen - totem_out.totem_life * 0.02).abs() < 1e-3,
        "Totem regen should be 2% of totem life ({} vs {})",
        totem_out.totem_life_regen,
        totem_out.totem_life * 0.02
    );
    assert!(totem_slowed.hit_speed < totem_unslowed.hit_speed * 0.8);
    assert!(
        (totem_out.hit_speed - totem_unslowed.hit_speed).abs() < 1e-6,
        "Totem action speed floor should restore Totem speed to unslowed base ({} vs {})",
        totem_out.hit_speed,
        totem_unslowed.hit_speed
    );
    assert!(
        (totem_out.explode_chance - 10.0).abs() < 1e-6,
        "Melee Totem explode chance should be 10%, got {}",
        totem_out.explode_chance
    );

    // Non-totem skill must NOT be floored by TotemActionSpeedCannotBeBelowBase.
    let spell_xml = r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#;
    let spell_unslowed = run(spell_xml, DataOrchestratorOptions::default());
    let spell_slowed = run(
        spell_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "30% reduced Action Speed".into(),
                "Totems' Action Speed cannot be modified to below base value".into(),
            ],
            ..Default::default()
        },
    );
    assert!(spell_slowed.hit_speed < spell_unslowed.hit_speed * 0.8);

    // 2. Projectile ChainChance + PoE2 1.0 conditional/multiplier passives
    let cond_off = run(
        spell_xml,
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "Projectiles have 50% additional chance to Chain".into(),
                "10% increased Critical Damage Bonus for each Enemy you've Pinned in the past 8 seconds, up to 50%".into(),
                "8% increased Skill Effect Duration per Enemy you've Frozen in the past 8 seconds, up to 40%".into(),
                "Damage Penetrates 20% Elemental Resistances for each time you've used a Skill that Requires Glory in the past 6 seconds".into(),
                "20% increased Damage for each different Warcry you've used Recently".into(),
                "Enemies in Jagged Ground you create take 10% increased Damage".into(),
                "15% more Damage against Enemies affected by Blood Boils".into(),
                "You have Onslaught while at maximum Satiated".into(),
                "40% increased Elemental Ailment Application if you have Shapeshifted to an Animal form Recently".into(),
            ],
            ..DataOrchestratorOptions::against_reference_enemy()
        },
    );
    let cond_on = run(
        r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config>
  <Input name="multiplierEnemiesPinnedPast8Seconds" number="10"/>
  <Input name="multiplierEnemiesFrozenPast8Seconds" number="10"/>
  <Input name="multiplierGlorySkillsUsedPast6Seconds" number="2"/>
  <Input name="multiplierDifferentWarcriesUsedRecently" number="3"/>
  <Input name="conditionEnemyOnJaggedGround" boolean="true"/>
  <Input name="conditionEnemyAffectedByBloodBoil" boolean="true"/>
  <Input name="conditionAtMaximumSatiated" boolean="true"/>
  <Input name="conditionShapeshiftToAnimal" boolean="true"/>
</Config>
</PathOfBuilding2>"#,
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "Projectiles have 50% additional chance to Chain".into(),
                "10% increased Critical Damage Bonus for each Enemy you've Pinned in the past 8 seconds, up to 50%".into(),
                "8% increased Skill Effect Duration per Enemy you've Frozen in the past 8 seconds, up to 40%".into(),
                "Damage Penetrates 20% Elemental Resistances for each time you've used a Skill that Requires Glory in the past 6 seconds".into(),
                "20% increased Damage for each different Warcry you've used Recently".into(),
                "Enemies in Jagged Ground you create take 10% increased Damage".into(),
                "15% more Damage against Enemies affected by Blood Boils".into(),
                "You have Onslaught while at maximum Satiated".into(),
                "40% increased Elemental Ailment Application if you have Shapeshifted to an Animal form Recently".into(),
            ],
            ..DataOrchestratorOptions::against_reference_enemy()
        },
    );
    assert!(
        cond_off.chain_max >= 0.5,
        "50% additional Chain chance should add >= 0.5 chain_max, got {}",
        cond_off.chain_max
    );
    assert!(
        (cond_on.crit_multiplier - cond_off.crit_multiplier - 0.5).abs() < 1e-3,
        "Pinned crit multiplier should cap at +50% (+0.5): {} vs {}",
        cond_on.crit_multiplier,
        cond_off.crit_multiplier
    );
    assert!(
        (cond_on.limit_views.duration_mod / cond_off.limit_views.duration_mod - 1.4).abs() < 1e-3,
        "Frozen duration should cap at +40% (1.4x): {} vs {}",
        cond_on.limit_views.duration_mod,
        cond_off.limit_views.duration_mod
    );
    assert!(
        cond_on.dps > cond_off.dps * 2.0,
        "Active Glory pen + Warcry + Jagged Ground + Blood Boils + Onslaught should strongly raise DPS ({} vs {})",
        cond_on.dps,
        cond_off.dps
    );
    // Shapeshifted Elemental Ailment Application increases Shock chance on Arc.
    let arc_off = run(
        r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="ArcPlayer" level="20" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#,
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "40% increased Elemental Ailment Application if you have Shapeshifted to an Animal form Recently".into(),
            ],
            ..DataOrchestratorOptions::against_reference_enemy()
        },
    );
    let arc_on = run(
        r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="ArcPlayer" level="20" enabled="true"/></Skill></Skills>
<Config><Input name="conditionShapeshiftToAnimal" boolean="true"/></Config>
</PathOfBuilding2>"#,
        DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "40% increased Elemental Ailment Application if you have Shapeshifted to an Animal form Recently".into(),
            ],
            ..DataOrchestratorOptions::against_reference_enemy()
        },
    );
    assert!(
        arc_on.shock_chance > arc_off.shock_chance * 1.3,
        "Shapeshifted Elemental Ailment Application should raise Shock chance ({} vs {})",
        arc_on.shock_chance,
        arc_off.shock_chance
    );
}

#[test]
fn vile_knight_enemy_presence_seconds_scales_and_caps_on_unique_targets() {
    let run_vile = |seconds: Option<u32>, tier: pobr_data::monster::EnemyTier| {
        let input = seconds
            .map(|n| format!(r#"<Input name="enemyMultiplierEnemyPresenceSeconds" number="{n}"/>"#))
            .unwrap_or_default();
        let xml = format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config>{input}</Config>
</PathOfBuilding2>"#
        );
        run(
            &xml,
            DataOrchestratorOptions {
                enemy_tier: tier,
                mode_effective: true,
                extra_modifier_texts: vec![
                    "Deal 1% increased Damage with Hits to Rare or Unique Enemies for each second they've ever been in your Presence, up to a maximum of 200%".into(),
                ],
                ..Default::default()
            },
        )
    };
    let at_none = run_vile(None, pobr_data::monster::EnemyTier::Pinnacle);
    let at_0 = run_vile(Some(0), pobr_data::monster::EnemyTier::Pinnacle);
    let at_50 = run_vile(Some(50), pobr_data::monster::EnemyTier::Pinnacle);
    let at_200 = run_vile(Some(200), pobr_data::monster::EnemyTier::Pinnacle);
    let at_300 = run_vile(Some(300), pobr_data::monster::EnemyTier::Pinnacle);
    let normal_50 = run_vile(Some(50), pobr_data::monster::EnemyTier::None);
    let normal_0 = run_vile(Some(0), pobr_data::monster::EnemyTier::None);

    assert!((at_0.dps - at_none.dps).abs() < 1e-6);
    assert!(
        (at_50.dps / at_0.dps - 1.5).abs() < 1e-3,
        "50s enemy presence should grant +50% hit damage (1.5x), got {} / {}",
        at_50.dps,
        at_0.dps
    );
    assert!(
        (at_200.dps / at_0.dps - 3.0).abs() < 1e-3,
        "200s enemy presence should grant +200% hit damage (3.0x), got {} / {}",
        at_200.dps,
        at_0.dps
    );
    assert!(
        (at_300.dps - at_200.dps).abs() < 1e-6,
        "300s enemy presence must cap at 200% ({} vs {})",
        at_300.dps,
        at_200.dps
    );
    assert!(
        (normal_50.dps - normal_0.dps).abs() < 1e-6,
        "Vile Knight bonus must not apply to Normal enemies ({} vs {})",
        normal_50.dps,
        normal_0.dps
    );
}

#[test]
fn disabled_body_armour_disables_imported_item_granted_skills_but_keeps_manual_gems() {
    let build_xml = |ignore_disablers: bool| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills>
  <Skill enabled="true" source="Item:2:Sands of Silk, Shrouded Vest" slot="Body Armour">
    <Gem skillId="BlinkReservationPlayer" level="20" enabled="true"/>
  </Skill>
  <Skill enabled="true">
    <Gem skillId="FireballPlayer" level="20" enabled="true"/>
  </Skill>
  <Skill enabled="true">
    <Gem skillId="BlinkReservationPlayer" level="19" quality="20" enabled="true"/>
  </Skill>
</Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: UNIQUE
The Bringer of Rain
Iron Crown
Implicits: 0
Can't use Body Armour
</Item>
  <Item id="2">Rarity: UNIQUE
Sands of Silk
Shrouded Vest
Implicits: 0
Grants Skill: Level 20 Blink
</Item>
  <ItemSet id="1">
    <Slot name="Helmet" itemId="1"/>
    <Slot name="Body Armour" itemId="2"/>
  </ItemSet>
</Items>
<Config><Input name="ignoreItemDisablers" boolean="{ignore_disablers}"/></Config>
</PathOfBuilding2>"#
        )
    };

    let disabled_build = parse_build(&build_xml(false)).unwrap();
    assert!(
        disabled_build.socket_groups[0].enabled,
        "editable build must retain original enabled flag on imported group"
    );
    let metrics_disabled = pobr_build::calculate_skill_metrics(
        &disabled_build,
        test_data(),
        &DataOrchestratorOptions::default(),
    )
    .unwrap();
    assert!(
        !metrics_disabled
            .skills
            .iter()
            .any(|row| row.group_index == 0),
        "disabled Body Armour's imported item skill group (index 0) must not calculate: {:?}",
        metrics_disabled
            .skills
            .iter()
            .map(|r| (r.group_index, &r.skill_id))
            .collect::<Vec<_>>()
    );
    assert!(
        metrics_disabled
            .skills
            .iter()
            .any(|row| row.group_index == 1 && row.skill_id == "FireballPlayer"),
        "manual Fireball group must keep group_index 1"
    );
    assert!(
        metrics_disabled
            .skills
            .iter()
            .any(|row| row.group_index == 2 && row.skill_id == "BlinkReservationPlayer"),
        "manually socketed Blink gem (group_index 2) must stay enabled"
    );

    // Enabling ignoreItemDisablers restores the Body Armour's imported group.
    let restored_build = parse_build(&build_xml(true)).unwrap();
    let metrics_restored = pobr_build::calculate_skill_metrics(
        &restored_build,
        test_data(),
        &DataOrchestratorOptions::default(),
    )
    .unwrap();
    assert!(
        metrics_restored
            .skills
            .iter()
            .any(|row| row.group_index == 0),
        "ignoreItemDisablers must re-enable the Body Armour's imported skill group"
    );
}

#[test]
fn greentusk_and_sanctuary_sword_parry_lines_are_recognized() {
    use pobr_build::{Build, SocketGroup, calculate_with_data_session};
    use pobr_data::item::EquipmentSlot;
    use pobr_item::calculation::parse_pob_xml_item;
    let greentusk = r#"Rarity: UNIQUE
Greentusk
Sanctuary Sword
Implicits: 1
Parried lasts for an additional +2 second
Adds 12 to 14 Physical Damage
14% increased Attack Speed
+10 to Dexterity
Engage applies Parried on Hit while in Off-hand
Hits do not remove the Parried Debuff while in your Main Hand
All Hits count as Consuming the Parried Debuff while in your Main Hand"#;
    let build = Build::new()
        .add_socket_group(SocketGroup::new().with_gem_skill("EarthrendPlayer", 18))
        .set_item(
            EquipmentSlot::Weapon1,
            parse_pob_xml_item(greentusk).unwrap(),
        );
    let session =
        calculate_with_data_session(&build, test_data(), &DataOrchestratorOptions::default())
            .expect("calculate build with Greentusk");
    assert!(
        session.unsupported_modifier_texts().is_empty(),
        "Sanctuary Sword implicit and Greentusk explicit lines must not be unsupported: {:?}",
        session.unsupported_modifier_texts()
    );
    assert_eq!(
        session.stat_totals("ParryDebuffDuration").0,
        2.0,
        "Parried lasts for an additional +2 second must emit ParryDebuffDuration BASE 2"
    );
}
