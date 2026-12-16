//! Behavioral regression tests for mods24 Part 1 and Part 2 mechanics:
//! Runic Meridians `<RuneSlot>`, Way of the Stonefist gloves base transform,
//! Guided Shrines, Sands of Time, Prized Pain hit Thorns, Decimating Strike,
//! Kingsguard charge-consume recovery, The Natural Order `<BeastCompanion>`,
//! and Part 2 unique modifiers / wrapped joins / `Source:` metadata skipping.

use pobr_build::{
    DataOrchestratorOptions, calculate_with_data_session, diagnose, display_value, parse_build,
    usage::{LineStatus, line_usage},
};

use crate::test_data;

fn run_xml(xml: &str, opts: &DataOrchestratorOptions) -> pobr_build::Diagnosis {
    let build = parse_build(xml).expect("parse xml");
    diagnose(&build, test_data(), opts).expect("diagnose")
}

#[test]
fn runic_meridians_applies_tattoo_runes_with_capacity_limit_and_bonded_gating() {
    // Node 39552 = Runic Meridians (1 Helmet, 2 Body Armour, 1 Gloves, 1 Boots).
    // Without 39552, <RuneSlot> entries do nothing.
    let xml = |nodes: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Monk" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec nodes="{nodes}"/></Tree>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1">
  <ItemSet id="1">
    <RuneSlot runeName="Greater Glacial Rune" slotName="Body Armour Rune #1"/>
    <RuneSlot runeName="Craiceann&apos;s Rune of Warding" slotName="Body Armour Rune #2"/>
    <RuneSlot runeName="Greater Desert Rune" slotName="Gloves Rune #1"/>
    <RuneSlot runeName="Greater Glacial Rune" slotName="Boots Rune #1"/>
    <RuneSlot runeName="Greater Desert Rune" slotName="Boots Rune #2"/>
    <RuneSlot runeName="Saqawal&apos;s Rune of Memory" slotName="Helmet Rune #1"/>
  </ItemSet>
</Items>
</PathOfBuilding2>"#
        )
    };
    let opts = DataOrchestratorOptions::default();
    let without =
        calculate_with_data_session(&parse_build(&xml("")).unwrap(), test_data(), &opts).unwrap();
    let with_meridians =
        calculate_with_data_session(&parse_build(&xml("39552")).unwrap(), test_data(), &opts)
            .unwrap();

    // Two Greater Glacial Runes (+18% Cold each = +36%), one Greater Desert Rune (+18% Fire).
    // Boots Rune #2 exceeds the 1 Boots socket capacity and must be ignored.
    assert!(
        (with_meridians.output().cold_resistance_total
            - without.output().cold_resistance_total
            - 36.0)
            .abs()
            < 1e-6
    );
    assert!(
        (with_meridians.output().fire_resistance_total
            - without.output().fire_resistance_total
            - 18.0)
            .abs()
            < 1e-6
    );
    // Without gains_all_bonded, Bonded +20 Life / +20 Mana lines stay inactive.
    assert!((with_meridians.output().life - without.output().life).abs() < 1e-6);

    // With gains_all_bonded passive (node 42253 = Wisdom of the Maji), Bonded lines apply:
    // Saqawal (+10% all ele res) + 3x Greater Glacial/Desert (+20 Life/Mana each = +60).
    let with_bonded = calculate_with_data_session(
        &parse_build(&xml("39552,42253")).unwrap(),
        test_data(),
        &opts,
    )
    .unwrap();
    let only_bonded =
        calculate_with_data_session(&parse_build(&xml("42253")).unwrap(), test_data(), &opts)
            .unwrap();
    assert!(
        (with_bonded.output().cold_resistance_total
            - only_bonded.output().cold_resistance_total
            - 46.0)
            .abs()
            < 1e-6
    );
    assert!(
        (with_bonded.output().fire_resistance_total
            - only_bonded.output().fire_resistance_total
            - 28.0)
            .abs()
            < 1e-6
    );
    // Default campaign quest rewards grant +5% increased maximum Life / Mana,
    // so +60 flat Bonded Life from the 3 elemental runes adds 60 * 1.05 = 63.0 Life.
    let life_diff = with_bonded.output().life - only_bonded.output().life;
    assert!(
        (life_diff - 63.0).abs() < 1e-6,
        "expected +63 bonded life (+60 * 1.05 quest), got diff={life_diff} (with={}, only={})",
        with_bonded.output().life,
        only_bonded.output().life
    );
}

#[test]
fn way_of_the_stonefist_transforms_regular_gloves_and_leaves_fists_of_stone_intact() {
    // Node 39595 = Way of the Stonefist.
    let xml = |nodes: &str, gloves_block: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Monk" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec nodes="{nodes}"/></Tree>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1">
  <Item id="1">{gloves_block}</Item>
  <ItemSet id="1"><Slot name="Gloves" itemId="1"/></ItemSet>
</Items>
</PathOfBuilding2>"#
        )
    };
    let regular_gloves = "Rarity: NORMAL\nSuede Bracers\nArmour: 10\nEvasion: 20\nImplicits: 0";
    let already_fists = "Rarity: RARE\nStone Grip\nFists of Stone\nImplicits: 2\nHas +3 to Evasion Rating per 2 player levels\nHas +1 to maximum Energy Shield per 2 player levels";
    let opts = DataOrchestratorOptions::default();

    let transformed = calculate_with_data_session(
        &parse_build(&xml("39595", regular_gloves)).unwrap(),
        test_data(),
        &opts,
    )
    .unwrap();
    let baseline_fists = calculate_with_data_session(
        &parse_build(&xml("39595", already_fists)).unwrap(),
        test_data(),
        &opts,
    )
    .unwrap();
    // Level 80 => 40 steps * (+3 Evasion, +1 ES) = 120 Evasion, 40 ES base; old Suede Bracers base cleared.
    assert!((transformed.output().evasion - baseline_fists.output().evasion).abs() < 1e-6);
    assert!(
        (transformed.output().energy_shield - baseline_fists.output().energy_shield).abs() < 1e-6
    );
    assert_eq!(transformed.output().armour, baseline_fists.output().armour);
}

#[test]
fn guided_shrine_and_sands_of_time_and_kingsguard_and_decimating_strike() {
    let xml = |config_xml: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Sorceress" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config>{config_xml}</Config>
</PathOfBuilding2>"#
        )
    };
    let base_opts = DataOrchestratorOptions {
        mode_effective: true,
        extra_modifier_texts: vec![
            "Grants effect of Guided Freezing Shrine".into(),
            "Grants Sands of Time".into(),
            "Decimating Strike".into(),
            "Recover 5% of maximum Life for each Endurance Charge consumed".into(),
            "Recover 2% of maximum Mana when you consume a Power Charge".into(),
        ],
        ..Default::default()
    };

    let default_run = run_xml(&xml(""), &base_opts);
    let out = default_run.session.output();
    assert_eq!(display_value(out, "HasShrineEffect"), 1.0);
    assert_eq!(display_value(out, "DecimatingStrikeActive"), 0.0);
    assert_eq!(
        display_value(out, "EnduranceChargeConsumeLifeRecovery"),
        (out.life * 0.05).floor()
    );
    assert_eq!(
        display_value(out, "PowerChargeConsumeManaRecovery"),
        (out.mana * 0.02).floor()
    );

    let configured = run_xml(
        &xml(r#"<Input name="conditionEnemyFullLife" boolean="true"/>
<Input name="multiplierSandsOfTimeSkillSpeed" number="30"/>
<Input name="multiplierSandsOfTimeAreaOfEffect" number="40"/>"#),
        &base_opts,
    );
    let cfg_out = configured.session.output();
    assert_eq!(display_value(cfg_out, "DecimatingStrikeActive"), 1.0);
    assert!(cfg_out.action_rate > out.action_rate * 1.25);
    assert!(
        cfg_out.aoe_area_mod > out.aoe_area_mod,
        "expected Sands of Time AoE mod increase: cfg={} vs base={}",
        cfg_out.aoe_area_mod,
        out.aoe_area_mod
    );
}

#[test]
fn prized_pain_melee_hit_thorns_and_cat_o_nine_tails_and_serles_grit() {
    let xml = |skill_id: &str, config_xml: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="{skill_id}" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: NORMAL
Wooden Club
Implicits: 0</Item>
  <ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet>
</Items>
<Config>{config_xml}</Config>
</PathOfBuilding2>"#
        )
    };
    let opts = DataOrchestratorOptions {
        extra_modifier_texts: vec![
            "20% chance to deal your Thorns Damage to Enemies you Hit with Melee Attacks".into(),
            "100 to 200 Physical Thorns damage".into(),
            "40 to 80 added Physical Thorns damage per Runic Plate".into(),
            "Gain Physical Thorns damage equal to 8% - 12% of maximum Life".into(),
        ],
        ..Default::default()
    };

    let melee_zero = run_xml(&xml("RollingSlamPlayer", ""), &opts);
    let out0 = melee_zero.session.output();
    assert_eq!(display_value(out0, "HitThornsChance"), 20.0);
    // Base 150 + Cat O' Nine Tails 10% of Life; Runic Plate = 0.
    let life_thorns = ((out0.life * 0.08).ceil() + (out0.life * 0.12).ceil()) / 2.0;
    let expected0 = ((150.0 + life_thorns) * 0.20 * 100.0).round() / 100.0;
    assert!(
        (display_value(out0, "HitThornsAverageDamage") - expected0).abs() < 0.2,
        "got {}, expected {expected0}",
        display_value(out0, "HitThornsAverageDamage")
    );

    // Runic Plates clamped to max 4 (even if user enters 10): 4 * avg(40..80) = +240 Thorns -> +48 expected at 20%.
    let melee_plates = run_xml(
        &xml(
            "RollingSlamPlayer",
            r#"<Input name="multiplierRunicPlates" number="10"/>"#,
        ),
        &opts,
    );
    assert!(
        (display_value(melee_plates.session.output(), "HitThornsAverageDamage")
            - display_value(out0, "HitThornsAverageDamage")
            - 48.0)
            .abs()
            < 0.2
    );

    // Non-melee Spell must not get Melee-only HitThornsChance.
    let spell = run_xml(&xml("FireballPlayer", ""), &opts);
    assert_eq!(
        display_value(spell.session.output(), "HitThornsChance"),
        0.0
    );
    assert_eq!(
        display_value(spell.session.output(), "HitThornsAverageDamage"),
        0.0
    );
}

#[test]
fn the_natural_order_uses_beast_companion_and_sets_unique_limit_and_speed() {
    let xml = r#"<PathOfBuilding2>
<Build level="60" className="Huntress" mainSocketGroup="1">
  <BeastCompanion id="Metadata/Monsters/Quadrilla/QuadrillaBossMinion1"/>
</Build>
<Tree activeSpec="1"><Spec nodes="39887"/></Tree>
<Skills><Skill enabled="true"><Gem skillId="SummonBeastPlayer" level="10" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#;
    let build = parse_build(xml).unwrap();
    assert_eq!(
        build.beast_companion.as_deref(),
        Some("Metadata/Monsters/Quadrilla/QuadrillaBossMinion1")
    );
    let diag = diagnose(&build, test_data(), &DataOrchestratorOptions::default()).unwrap();
    let out = diag.session.output();
    assert_eq!(display_value(out, "UniqueTamedBeastLimit"), 1.0);
    assert_eq!(out.minions.len(), 1);
    assert_eq!(
        out.minions[0].minion_id,
        "Metadata/Monsters/Quadrilla/QuadrillaBossMinion1"
    );
    assert!((out.minions[0].stats["MovementSpeedMod"] - 1.3).abs() < 1e-6);
    let ledger = line_usage(&diag, &build, test_data());
    let move_line = ledger
        .lines
        .iter()
        .find(|l| {
            l.text.as_deref().is_some_and(|t| {
                t.to_ascii_lowercase()
                    .contains("tamed beasts have 30% increased movement speed")
            })
        })
        .expect("movement speed line");
    assert_eq!(move_line.status, LineStatus::Applied);
}

#[test]
fn part2_uniques_end_to_end_mechanics_and_wrapped_joins() {
    // 1. Source: metadata line skipped.
    let item = pobr_rules::ingest::item_text::parse_pob_xml_item(
        "Rarity: UNIQUE\nAb Aeterno\nIron Greaves\nSource: Drops from unique{Arbiter of Ash} in normal{The Burning Monolith}\nImplicits: 0\n20% increased Movement Speed",
    )
    .unwrap();
    assert_eq!(item.modifier_texts, ["20% increased Movement Speed"]);

    // 2. Waveshaper (wrapped Mana Regen -> ES Recharge) + Celestial Concoction (Mana Regen -> Mana Flask)
    //    + Blood of the Warrior + The Lethal Draw + Killjoy + Igniferis + Couture of Crimson.
    let flask_xml = |extra_item_mods: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: UNIQUE
Test Chest
Energy Shield: 200
Implicits: 0
+100 to maximum Energy Shield
50% increased Mana Regeneration Rate
{extra_item_mods}</Item>
  <Item id="2">Rarity: NORMAL
Ultimate Life Flask
Implicits: 0
Effect is not removed when Unreserved Life is Filled</Item>
  <Item id="3">Rarity: NORMAL
Ultimate Mana Flask
Implicits: 0</Item>
  <ItemSet id="1">
    <Slot name="Body Armour" itemId="1"/>
    <Slot name="Flask 1" itemId="2" active="true"/>
    <Slot name="Flask 2" itemId="3" active="true"/>
  </ItemSet>
</Items>
</PathOfBuilding2>"#
        )
    };
    let base = run_xml(&flask_xml(""), &DataOrchestratorOptions::default());
    let modded = run_xml(
        &flask_xml(
            "Increases and Reductions to Mana Regeneration Rate also\n\
             apply to Energy Shield Recharge Rate\n\
             Increases and Reductions to Mana Regeneration Rate also\n\
             apply to amount of Mana Recovered by Flasks\n\
             Bow Attacks consume 10% of your maximum Life Flask Charges if possible to deal added Physical damage equal to 10% of Flask's Life Recovery amount\n\
             Life Leech can Overflow Maximum Life",
        ),
        &DataOrchestratorOptions::default(),
    );
    assert!(modded.session.output().es_recharge_rate > base.session.output().es_recharge_rate);
    assert!(
        display_value(modded.session.output(), "Flask2Recovery")
            > display_value(base.session.output(), "Flask2Recovery")
    );
    assert_eq!(
        display_value(modded.session.output(), "Flask1EffectNotRemovedAtFullLife"),
        1.0
    );
    assert!(
        display_value(
            modded.session.output(),
            "Flask1BowAttackAddedPhysicalDamage"
        ) > 0.0
    );
    assert!(
        display_value(
            modded.session.output(),
            "Flask1BowAttackLifeFlaskChargesConsumed"
        ) > 0.0
    );
    assert_eq!(
        display_value(modded.session.output(), "LifeLeechCanOverflow"),
        1.0
    );

    // Killjoy zeroes Life Flask recovery.
    let killjoy = run_xml(
        &flask_xml("Flasks do not recover Life"),
        &DataOrchestratorOptions::default(),
    );
    assert_eq!(
        display_value(killjoy.session.output(), "Flask1Recovery"),
        0.0
    );

    // Igniferis suppresses continuous Life Regen and outputs 4s burst recovery.
    let igniferis = run_xml(
        &flask_xml(
            "10 Life Regeneration per second\n\
             Life Recovery from Regeneration is not applied\n\
             Every 4 seconds, Recover 1 Life for every 0.2 Life Recovery per second from Regeneration",
        ),
        &DataOrchestratorOptions::default(),
    );
    assert_eq!(igniferis.session.output().net_life_regen, 0.0);
    assert!(igniferis.session.output().life_regen > 0.0);
    assert_eq!(
        display_value(igniferis.session.output(), "PeriodicRegenBurstInterval"),
        4.0
    );
    assert!(
        (display_value(igniferis.session.output(), "PeriodicRegenBurstLifeRecovery") - 50.0).abs()
            < 1e-6
    );
}

#[test]
fn part2_combat_and_facebreaker_and_dreadfist_and_classifications() {
    // Facebreaker unarmed base damage + configBossFaceBroken.
    let unarmed_xml = |faces: u32| {
        format!(
            r#"<PathOfBuilding2>
<Build level="50" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="MeleePlayer" level="1" enabled="true"/></Skill></Skills>
<Config><Input name="configBossFaceBroken" number="{faces}"/></Config>
</PathOfBuilding2>"#
        )
    };
    let fb_opts = DataOrchestratorOptions {
        extra_modifier_texts: vec![
            "Has 8 to 12 Physical damage, +3 to +4 per Boss's Face Broken".into(),
            "Unarmed Attacks that would use an Equipped One Hand Mace's damage use this Item's damage".into(),
        ],
        ..Default::default()
    };
    let fb0 = run_xml(&unarmed_xml(0), &fb_opts);
    let fb10 = run_xml(&unarmed_xml(10), &fb_opts);
    assert!(fb10.session.output().total_hit_avg > fb0.session.output().total_hit_avg * 2.0);

    // Dreadfist: Critical Hits cannot Extract Impale reduces ImpalesExtractedPerHit at 50% crit.
    let impale_xml = r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="MeleePlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: NORMAL
Wooden Club
Implicits: 0</Item>
  <ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet>
</Items>
<Config><Input name="multiplierImpalesOnEnemy" number="5"/></Config>
</PathOfBuilding2>"#;
    let base_impale = run_xml(
        impale_xml,
        &DataOrchestratorOptions {
            mode_effective: true,
            extra_modifier_texts: vec!["+45% to Critical Hit Chance".into()],
            ..Default::default()
        },
    );
    let dreadfist = run_xml(
        impale_xml,
        &DataOrchestratorOptions {
            mode_effective: true,
            extra_modifier_texts: vec![
                "+45% to Critical Hit Chance".into(),
                "Critical Hits cannot Extract Impale".into(),
            ],
            ..Default::default()
        },
    );
    let base_ext = display_value(base_impale.session.output(), "ImpalesExtractedPerHit");
    let df_ext = display_value(dreadfist.session.output(), "ImpalesExtractedPerHit");
    assert!(
        base_ext > 0.0 && df_ext < base_ext * 0.75,
        "base={base_ext}, df={df_ext}"
    );

    // Single-event & utility outputs + S0/Unmodelled classifications.
    let misc_xml = r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: RARE
Test Ring
Iron Ring
Implicits: 0
50% chance to Avoid Death from Hits
Lightning damage from Hits Contributes to Electrocution Buildup
Warcries Explode Corpses dealing 25% of their Life as Physical Damage
Enemies take 20% increased Damage for each Elemental Ailment type among
your Ailments on them
Enemies you kill have a 10% chance to explode, dealing a quarter of their maximum Life as Chaos damage
25% chance to gain a Power Charge on Critical Hit
Inflict Corrupted Blood for 5 seconds on Block, dealing 50% of
your maximum Life as Physical damage per second
15% chance to Maim on Hit
Causes Enemies to Explode on Critical kill, for 10% of their Life as Physical Damage
25% chance to Intimidate Enemies for 4 seconds on Hit
Gain 1 Fragile Regrowth each second
Projectiles Split towards +2 targets
50% reduced Projectile Range
Can Allocate Passive Skills from the Warrior's starting point
When you reload, triggers Gemini Surge to alternately
gain 2 Cold Surges or 2 Fire Surges
</Item>
  <ItemSet id="1"><Slot name="Ring 1" itemId="1"/></ItemSet>
</Items>
<Config>
  <Input name="conditionEnemyShocked" boolean="true"/>
  <Input name="conditionEnemyIgnited" boolean="true"/>
</Config>
</PathOfBuilding2>"#;
    let diag = run_xml(
        misc_xml,
        &DataOrchestratorOptions {
            mode_effective: true,
            ..Default::default()
        },
    );
    let out = diag.session.output();
    assert_eq!(display_value(out, "AvoidDeathFromHitsChance"), 50.0);
    assert_eq!(display_value(out, "WarcryExplodeCorpsePercent"), 25.0);
    assert_eq!(display_value(out, "ExplodeChance"), 10.0);
    assert_eq!(display_value(out, "PowerChargeOnCritChance"), 25.0);
    assert_eq!(display_value(out, "CritKillExplodeLifePercent"), 10.0);
    assert_eq!(display_value(out, "IntimidateOnHitChance"), 25.0);
    assert!(display_value(out, "IntimidateOnHitMagnitude") > 0.0);
    assert_eq!(display_value(out, "FragileRegrowthPerSecond"), 1.0);
    assert_eq!(display_value(out, "SplitCount"), 2.0);
    assert_eq!(display_value(out, "BlockCorruptedBloodDuration"), 5.0);
    assert!((display_value(out, "BlockCorruptedBloodDPS") - (out.life * 0.5)).abs() < 1.0);

    let build = parse_build(misc_xml).unwrap();
    let ledger = line_usage(&diag, &build, test_data());
    let find_row = |text: &str| {
        ledger
            .lines
            .iter()
            .find(|l| l.text.as_deref() == Some(text))
            .unwrap_or_else(|| panic!("missing line {text:?}"))
    };
    let find = |text: &str| find_row(text).status;
    assert_eq!(find("50% reduced Projectile Range"), LineStatus::NoEffect);
    assert_eq!(
        find("Can Allocate Passive Skills from the Warrior's starting point"),
        LineStatus::NoEffect
    );
    assert_eq!(
        find(
            "When you reload, triggers Gemini Surge to alternately\ngain 2 Cold Surges or 2 Fire Surges"
        ),
        LineStatus::Unmodelled
    );
    // The Unborn Lich and Quecholli must not emit unread CanExplode / EnemyExplodeAmount modifiers.
    for explode_line in [
        "Enemies you kill have a 10% chance to explode, dealing a quarter of their maximum Life as Chaos damage",
        "Causes Enemies to Explode on Critical kill, for 10% of their Life as Physical Damage",
    ] {
        let row = find_row(explode_line);
        assert_eq!(row.status, LineStatus::Applied, "{row:?}");
        assert!(
            row.modifiers
                .iter()
                .all(|m| m.status == pobr_build::usage::ModifierStatus::Applied),
            "unexpected unread modifier on {explode_line}: {row:?}"
        );
    }
}

#[test]
fn keeper_of_the_arc_alternating_phases_are_mutually_exclusive_and_default_off() {
    let xml = |phase_input: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: UNIQUE
Keeper of the Arc
Spiritbone Crown
Implicits: 0
Alternating every 5 seconds:
Take 40% less Damage from Hits
Take 40% less Damage over time</Item>
  <ItemSet id="1"><Slot name="Helmet" itemId="1"/></ItemSet>
</Items>
<Config>{phase_input}</Config>
</PathOfBuilding2>"#
        )
    };
    let opts = DataOrchestratorOptions::against_reference_enemy();
    let plain_xml = r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: UNIQUE
Keeper of the Arc
Spiritbone Crown
Implicits: 0</Item>
  <ItemSet id="1"><Slot name="Helmet" itemId="1"/></ItemSet>
</Items>
</PathOfBuilding2>"#;
    let plain = run_xml(plain_xml, &opts);
    let default_off = run_xml(&xml(""), &opts);
    let hits_phase = run_xml(
        &xml(r#"<Input name="configAlternatingDamageTakenPhase" string="HITS"/>"#),
        &opts,
    );
    let dot_phase = run_xml(
        &xml(r#"<Input name="configAlternatingDamageTakenPhase" string="DOT"/>"#),
        &opts,
    );

    // Default (None): neither 40% less Hits nor 40% less DoT applies.
    assert!(
        (default_off.session.output().physical_max_hit - plain.session.output().physical_max_hit)
            .abs()
            < 1e-6
    );
    assert!(
        (display_value(default_off.session.output(), "PhysicalTakenDotMult") - 1.0).abs() < 1e-6
    );
    // HITS phase: reduces Hit damage taken (raises PhysicalMaxHit by ~1/0.6 = 1.667x), DoT untouched.
    assert!(
        hits_phase.session.output().physical_max_hit
            > default_off.session.output().physical_max_hit * 1.5
    );
    assert!(
        (display_value(hits_phase.session.output(), "PhysicalTakenDotMult") - 1.0).abs() < 1e-6
    );
    // DOT phase: reduces DoT taken multiplier to 0.6, PhysicalMaxHit untouched.
    assert!(
        (dot_phase.session.output().physical_max_hit
            - default_off.session.output().physical_max_hit)
            .abs()
            < 1e-6
    );
    assert!((display_value(dot_phase.session.output(), "PhysicalTakenDotMult") - 0.6).abs() < 1e-6);

    // Line usage: default is Inactive (config-gated on configAlternatingDamageTakenPhase), never Unread.
    let build_off = parse_build(&xml("")).unwrap();
    let ledger_off = line_usage(&default_off, &build_off, test_data());
    let alt_row = ledger_off
        .lines
        .iter()
        .find(|l| {
            l.text
                .as_deref()
                .is_some_and(|t| t.starts_with("Alternating every 5 seconds:"))
        })
        .expect("joined alternating line");
    assert_eq!(alt_row.status, LineStatus::Inactive, "{alt_row:?}");
}

#[test]
fn olrovasara_scales_weapon_lightning_max_by_enemy_power_up_to_cap() {
    let xml = |skill_id: &str, power: u32| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="{skill_id}" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: UNIQUE
Olrovasara
Torment Club
Implicits: 0
On Hitting an enemy, gains maximum added Lightning damage equal to
the enemy's Power for 20 seconds, up to a total of 500</Item>
  <ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet>
</Items>
<Config><Input name="multiplierEnemiesHitPowerPast20Seconds" number="{power}"/></Config>
</PathOfBuilding2>"#
        )
    };
    let opts = DataOrchestratorOptions::default();
    let p0 = run_xml(&xml("MeleePlayer", 0), &opts);
    let p250 = run_xml(&xml("MeleePlayer", 250), &opts);
    let p500 = run_xml(&xml("MeleePlayer", 500), &opts);
    let p900 = run_xml(&xml("MeleePlayer", 900), &opts);
    let spell500 = run_xml(&xml("FireballPlayer", 500), &opts);
    let spell0 = run_xml(&xml("FireballPlayer", 0), &opts);

    assert!(p250.session.output().total_hit_avg > p0.session.output().total_hit_avg + 50.0);
    assert!(p500.session.output().total_hit_avg > p250.session.output().total_hit_avg + 50.0);
    // Capped at 500: 900 Power must equal 500 Power.
    assert!(
        (p900.session.output().total_hit_avg - p500.session.output().total_hit_avg).abs() < 1e-6
    );
    // Weapon-scoped Attack damage must not leak to Spells.
    assert!(
        (spell500.session.output().total_hit_avg - spell0.session.output().total_hit_avg).abs()
            < 1e-6
    );
}

#[test]
fn fire_facebreaker_zeroes_default_unarmed_physical_base_damage() {
    let xml = |faces: u32| {
        format!(
            r#"<PathOfBuilding2>
<Build level="50" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="MeleePlayer" level="1" enabled="true"/></Skill></Skills>
<Config><Input name="configBossFaceBroken" number="{faces}"/></Config>
</PathOfBuilding2>"#
        )
    };
    let opts = DataOrchestratorOptions {
        extra_modifier_texts: vec![
            "Has 9 to 14 Fire damage, +3 to +5 per Boss's Face Broken".into(),
            "Unarmed Attacks that would use an Equipped One Hand Mace's damage use this Item's damage".into(),
        ],
        ..Default::default()
    };
    let bare = run_xml(&xml(0), &DataOrchestratorOptions::default());
    let f0 = run_xml(&xml(0), &opts);
    let f10 = run_xml(&xml(10), &opts);
    let phys_avg = |diag: &pobr_build::Diagnosis| {
        diag.session
            .output()
            .damage_components
            .iter()
            .find(|c| c.damage_type == pobr_data::prelude::DamageType::Physical)
            .map_or(0.0, |c| (c.min + c.max) / 2.0)
    };
    let fire_avg = |diag: &pobr_build::Diagnosis| {
        diag.session
            .output()
            .damage_components
            .iter()
            .find(|c| c.damage_type == pobr_data::prelude::DamageType::Fire)
            .map_or(0.0, |c| (c.min + c.max) / 2.0)
    };
    assert!(
        phys_avg(&bare) > 0.0,
        "bare unarmed MeleePlayer must have non-zero Physical base before Facebreaker"
    );
    assert_eq!(
        phys_avg(&f0),
        0.0,
        "Fire Facebreaker must zero default unarmed Physical base"
    );
    assert_eq!(phys_avg(&f10), 0.0);
    assert!(
        fire_avg(&f0) > 0.0 && fire_avg(&f10) > fire_avg(&f0) * 3.0,
        "fire0={} fire10={}",
        fire_avg(&f0),
        fire_avg(&f10),
    );
}

#[test]
fn runic_meridians_shares_limit_id_with_equipped_armour_and_reads_extra_bonded_text() {
    // Emergent Instinct & Emergent Possibility share `limit_id: "AncientAugment"` (limit 1).
    let xml = |equipped_socketed: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Monk" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec nodes="39552"/></Tree>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: NORMAL
Simple Robe
{equipped_socketed}Implicits: 0</Item>
  <ItemSet id="1">
    <Slot name="Body Armour" itemId="1"/>
    <RuneSlot runeName="Greater Glacial Rune" slotName="Boots Rune #1"/>
    <RuneSlot runeName="Emergent Possibility" slotName="Body Armour Rune #1"/>
    <RuneSlot runeName="Emergent Instinct" slotName="Body Armour Rune #2"/>
  </ItemSet>
</Items>
</PathOfBuilding2>"#
        )
    };
    let base_opts = DataOrchestratorOptions::default();
    let bonded_opts = DataOrchestratorOptions {
        extra_modifier_texts: vec![
            "Gain the benefits of Bonded modifiers on Runes and Idols".into(),
        ],
        ..Default::default()
    };
    // 1. extra_texts activates Bonded (+20 * 1.05 = +21 Life) on Boots Greater Glacial Rune.
    let without_extra = run_xml(&xml(""), &base_opts);
    let with_extra = run_xml(&xml(""), &bonded_opts);
    assert!(
        (with_extra.session.output().life - without_extra.session.output().life - 21.0).abs()
            < 1e-6
    );
    // 2. Shared limit_id (`AncientAugment`, limit 1): only the first tattoo AncientAugment rune
    //    applies; if another AncientAugment rune is already socketed on equipped armour, NEITHER applies.
    let count_tattoo_ancient = |diag: &pobr_build::Diagnosis| {
        diag.session
            .mod_db()
            .iter_mods()
            .filter(|m| {
                m.source.as_deref().is_some_and(|s| {
                    s.contains("Emergent Possibility") || s.contains("Emergent Instinct")
                })
            })
            .count()
    };
    let with_equipped_ancient =
        run_xml(&xml("Sockets: S\nRune: Emergent Protection\n"), &base_opts);
    let without_equipped_count = count_tattoo_ancient(&without_extra);
    assert!(
        without_equipped_count > 0,
        "first tattoo AncientAugment should apply when none is equipped"
    );
    // Emergent Instinct (Body Armour Rune #2) must be blocked by Emergent Possibility's shared limit_id.
    assert!(
        !without_extra.session.mod_db().iter_mods().any(|m| {
            m.source
                .as_deref()
                .is_some_and(|s| s.contains("Emergent Instinct"))
        }),
        "second tattoo AncientAugment must be blocked by shared limit_id"
    );
    assert_eq!(
        count_tattoo_ancient(&with_equipped_ancient),
        0,
        "equipped AncientAugment rune must block tattoo AncientAugment runes"
    );
}

#[test]
fn lethal_draw_respects_killjoy_and_opt_in_bow_damage_toggle() {
    let xml = |skill_id: &str, extra_quiver: &str, config_xml: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Ranger" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="{skill_id}" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: NORMAL
Crude Bow
Implicits: 0</Item>
  <Item id="2">Rarity: UNIQUE
The Lethal Draw
Sacral Quiver
Implicits: 0
Bow Attacks consume 10% of your maximum Life Flask Charges if possible to deal added Physical damage equal to 10% of Flask's Life Recovery amount
{extra_quiver}</Item>
  <Item id="3">Rarity: NORMAL
Ultimate Life Flask
Implicits: 0</Item>
  <ItemSet id="1">
    <Slot name="Weapon 1" itemId="1"/>
    <Slot name="Weapon 2" itemId="2"/>
    <Slot name="Flask 1" itemId="3" active="true"/>
  </ItemSet>
</Items>
<Config>{config_xml}</Config>
</PathOfBuilding2>"#
        )
    };
    let opts = DataOrchestratorOptions::default();
    let off = run_xml(&xml("IceShotPlayer", "", ""), &opts);
    let on = run_xml(
        &xml(
            "IceShotPlayer",
            "",
            r#"<Input name="conditionLethalDrawActive" boolean="true"/>"#,
        ),
        &opts,
    );
    let killjoy = run_xml(
        &xml(
            "IceShotPlayer",
            "Flasks do not Recover Life",
            r#"<Input name="conditionLethalDrawActive" boolean="true"/>"#,
        ),
        &opts,
    );
    let spell_on = run_xml(
        &xml(
            "FireballPlayer",
            "",
            r#"<Input name="conditionLethalDrawActive" boolean="true"/>"#,
        ),
        &opts,
    );
    let spell_off = run_xml(&xml("FireballPlayer", "", ""), &opts);

    assert!(display_value(off.session.output(), "Flask1BowAttackAddedPhysicalDamage") > 0.0);
    assert_eq!(
        display_value(
            killjoy.session.output(),
            "Flask1BowAttackAddedPhysicalDamage"
        ),
        0.0
    );
    // Opt-in toggle adds flat Physical damage to Bow Attacks, zeroed under Killjoy, ignored by Spells.
    assert!(on.session.output().total_hit_avg > off.session.output().total_hit_avg * 1.5);
    assert!(
        (killjoy.session.output().total_hit_avg - off.session.output().total_hit_avg).abs() < 1e-6
    );
    assert!(
        (spell_on.session.output().total_hit_avg - spell_off.session.output().total_hit_avg).abs()
            < 1e-6
    );
}
