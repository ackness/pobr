//! Integration tests for offline PoB2 exporter-rule pruning, reference-basis
//! exclusion, and per-rule impact isolation in `pobr-parity`.

use std::sync::Arc;

use pobr_build::display_value;
use pobr_build::{DataOrchestratorOptions, ImportReport, calculate_with_data_session, parse_build};
use pobr_calc::calc::combo;
use pobr_calc::calc::remnant_pickup;
use pobr_data::prelude::ModType;
use pobr_gamedata::{data_version, repo_data_root};
use pobr_parity::{
    ExporterCoverage, ParityData, cached_parity_data, exporter_rule_impacts, on_reference_basis,
    reference_conditions,
};

fn parity() -> Arc<ParityData> {
    cached_parity_data(&repo_data_root().join(data_version())).unwrap()
}

fn close(a: f64, b: f64) {
    assert!(
        (a - b).abs() < 1e-7 * a.abs().max(b.abs()).max(1.0),
        "{a} != {b}"
    );
}

#[test]
fn guard_compares_fresh_selected_flasks_without_inventing_live_uptime() {
    let parity = ParityData::for_comparison(&repo_data_root().join(data_version()), true).unwrap();
    let run = |active, charm, input, reference| {
        let build = parse_build(&format!(
            r#"<PathOfBuilding2>
<Build level="95" className="Duelist" ascendClassName="Master at Arms"/>
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes="49874"/></Tree>
<Config>{input}</Config>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Ultimate Mana Flask
Implicits: 0
</Item><Item id="2">Rarity: MAGIC
Thawing Charm
Implicits: 0
Also grants 100 Guard
</Item><Item id="3">Rarity: NORMAL
Rawhide Belt
Implicits: 1
Has 1 Charm Slot
</Item><ItemSet id="1"><Slot name="Belt" itemId="3"/><Slot name="Flask 2" itemId="1" active="{active}"/>
<Slot name="Charm 1" itemId="2" active="{charm}"/></ItemSet></Items>
</PathOfBuilding2>"#
        ))
        .unwrap();
        let (data, options) = if reference {
            (
                parity.reference_data(),
                parity.reference_options(DataOrchestratorOptions::against_reference_enemy()),
            )
        } else {
            (
                parity.full_data(),
                DataOrchestratorOptions::against_reference_enemy(),
            )
        };
        let session = calculate_with_data_session(&build, data, &options).unwrap();
        session.output().clone()
    };
    let baseline = run(false, false, "", false);
    let live = run(true, false, "", false);
    let grant = live.utility_stats["Flask2GuardOnUse"];
    assert!(grant > 100.0);
    close(baseline.physical_max_hit, live.physical_max_hit);
    let fresh = run(true, false, "", true);
    let inactive = run(false, false, "", true);
    let both = run(true, true, "", true);
    assert!(fresh.physical_max_hit > inactive.physical_max_hit);
    close(fresh.physical_max_hit, both.physical_max_hit);
    let charm = run(false, true, "", true);
    assert!(charm.physical_max_hit > inactive.physical_max_hit);
    let remaining = r#"<Input name="guardAmount" number="100"/>"#;
    for reference in [true, false] {
        close(
            run(
                true,
                false,
                r#"<Input name="guardAmount" number="0"/>"#,
                reference,
            )
            .physical_max_hit,
            baseline.physical_max_hit,
        );
        close(
            run(
                true,
                false,
                r#"<Input name="guardAmount" boolean="true"/>"#,
                reference,
            )
            .physical_max_hit,
            baseline.physical_max_hit,
        );
        close(
            run(true, false, remaining, reference).physical_max_hit,
            charm.physical_max_hit,
        );
    }
    let placeholder = r#"<Placeholder name="guardAmount" number="100"/>"#;
    close(
        run(false, false, placeholder, false).physical_max_hit,
        baseline.physical_max_hit,
    );
    close(
        run(
            false,
            false,
            r#"<Input name="guardAmount" number="-5"/>"#,
            false,
        )
        .physical_max_hit,
        baseline.physical_max_hit,
    );
}

#[test]
fn archon_absent_rules_are_excluded_on_reference_basis() {
    let parity = parity();
    let build = parse_build(
        r#"<PathOfBuilding2>
<Build level="80" className="Witch"/>
<Config><Input name="conditionAffectedByArchon" boolean="true"/></Config>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let plain = calculate_with_data_session(
        &build,
        parity.reference_data(),
        &on_reference_basis(DataOrchestratorOptions::default()),
    )
    .unwrap();
    let options = DataOrchestratorOptions {
        extra_modifier_texts: [
            "Archon Buffs also grant 10% increased Movement Speed",
            "Archon Buffs also grant +20% to all Elemental Resistances",
            "10% increased effect of Archon Buffs on you",
            "30% increased Archon Buff duration",
            "Archon recovery period expires 10% faster",
        ]
        .into_iter()
        .map(str::to_string)
        .collect(),
        ..Default::default()
    };
    let game = calculate_with_data_session(&build, parity.full_data(), &options).unwrap();
    let reference = calculate_with_data_session(
        &build,
        parity.reference_data(),
        &on_reference_basis(options),
    )
    .unwrap();
    close(
        display_value(game.output(), "EffectiveMovementSpeedMod"),
        1.11,
    );
    close(
        display_value(reference.output(), "EffectiveMovementSpeedMod"),
        1.0,
    );
    assert_eq!(display_value(game.output(), "ArchonDuration"), 13.0);
    assert_eq!(display_value(reference.output(), "ArchonDuration"), 10.0);
    for stat in ["FireResist", "ColdResist", "LightningResist"] {
        assert_eq!(
            display_value(reference.output(), stat),
            display_value(plain.output(), stat)
        );
    }
}

#[test]
fn war_banner_native_attack_speed_is_excluded_on_reference_basis() {
    let parity = parity();
    let build = parse_build(
        r#"<PathOfBuilding2>
<Build level="90" className="Mercenary" mainSocketGroup="1"/>
<Skills>
  <Skill><Gem skillId="Melee1HMacePlayer" level="20"/></Skill>
  <Skill><Gem skillId="WolfPackPlayer" level="19"/></Skill>
  <Skill enabled="true"><Gem skillId="WarBannerReservationPlayer" level="18"/>
  <Gem skillId="SupportMagnifiedAreaPlayerTwo" level="1"/></Skill>
</Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Wooden Club
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Config><Input name="bannerPlanted" boolean="true"/></Config>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let options = DataOrchestratorOptions {
        extra_modifier_texts: vec![
            "Banner Skills have 39% increased Aura Magnitudes".into(),
            "Aura Skills have 121% increased Magnitudes".into(),
        ],
        ..Default::default()
    };
    let game = calculate_with_data_session(&build, parity.full_data(), &options).unwrap();
    let reference = calculate_with_data_session(
        &build,
        parity.reference_data(),
        &on_reference_basis(options),
    )
    .unwrap();
    assert_eq!(game.minion_stat_totals(0, "AttackSpeed").1, 76.0);
    assert_eq!(reference.minion_stat_totals(0, "AttackSpeed").1, 0.0);
    assert!(
        parity
            .detected_exporter_rules(&game)
            .iter()
            .any(|r| r.id == "base_skill_buff_banner_attack_speed_+%_to_apply")
    );
}

#[test]
fn cadiro_arrows_are_neutral_on_reference_basis() {
    let parity = parity();
    let make_build = |arrow: Option<u8>| {
        let input = arrow
            .map(|n| format!(r#"<Input name="cadiroArrow" string="{n}"/>"#))
            .unwrap_or_default();
        parse_build(&format!(
            r#"<PathOfBuilding2>
<Build level="90" className="Ranger" mainSocketGroup="1"/>
<Skills><Skill mainActiveSkill="1"><Gem skillId="IceShotPlayer" level="20"/></Skill></Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: NORMAL
Crude Bow
</Item>
  <Item id="2">Rarity: UNIQUE
Cadiro's Gambit
Visceral Quiver
Implicits: 0
Fires one of six random Arrows when you fire an Arrow
</Item>
  <ItemSet id="1"><Slot name="Weapon 1" itemId="1"/><Slot name="Weapon 2" itemId="2"/></ItemSet>
</Items>
<Config>{input}</Config>
</PathOfBuilding2>"#
        ))
        .unwrap()
    };
    let neutral = calculate_with_data_session(
        &make_build(None),
        parity.reference_data(),
        &on_reference_basis(DataOrchestratorOptions::default()),
    )
    .unwrap();
    for arrow in 1..=6 {
        let reference = calculate_with_data_session(
            &make_build(Some(arrow)),
            parity.reference_data(),
            &on_reference_basis(DataOrchestratorOptions::default()),
        )
        .unwrap();
        close(reference.output().dps, neutral.output().dps);
        close(reference.output().cadiro_arrow_kill_rarity, 0.0);
        close(reference.output().cadiro_arrow_return, 0.0);
    }
}

#[test]
fn conduit_keystone_is_excluded_on_reference_basis() {
    let parity = parity();
    let make_build = |conduit: bool| {
        let nodes = if conduit { "33979" } else { "" };
        parse_build(&format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Sorceress" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec nodes="{nodes}"/></Tree>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config>
<Input name="usePowerCharges" boolean="true"/><Input name="overridePowerCharges" number="3"/>
</Config></PathOfBuilding2>"#
        ))
        .unwrap()
    };
    let opts = DataOrchestratorOptions {
        extra_modifier_texts: vec!["+1% Critical Hit Chance per Power Charge".into()],
        ..Default::default()
    };
    let baseline =
        calculate_with_data_session(&make_build(false), parity.full_data(), &opts).unwrap();
    let game_conduit =
        calculate_with_data_session(&make_build(true), parity.full_data(), &opts).unwrap();
    let ref_conduit = calculate_with_data_session(
        &make_build(true),
        parity.reference_data(),
        &on_reference_basis(opts),
    )
    .unwrap();
    assert_eq!(
        display_value(game_conduit.output(), "ChargePowerCurrent"),
        0.0
    );
    assert_eq!(
        display_value(ref_conduit.output(), "ChargePowerCurrent"),
        3.0
    );
    close(
        ref_conduit.output().crit_chance,
        baseline.output().crit_chance,
    );
}

#[test]
fn combo_absent_rules_exclude_combo_maximum_but_retain_culmination_stacks_max() {
    let parity = parity();
    let bell = parse_build(
        r#"<PathOfBuilding2>
<Build level="90" className="Monk" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="TempestBellPlayer" level="20" enabled="true"/></Skill></Skills>
<Config><CustomModifierBlock enabled="true">50% chance to build an additional Combo on Hit</CustomModifierBlock></Config>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let game_bell = calculate_with_data_session(
        &bell,
        parity.full_data(),
        &DataOrchestratorOptions::default(),
    )
    .unwrap();
    let ref_bell = calculate_with_data_session(
        &bell,
        parity.reference_data(),
        &on_reference_basis(DataOrchestratorOptions::default()),
    )
    .unwrap();
    assert_eq!(display_value(game_bell.output(), "ComboMaximum"), 4.0);
    assert_eq!(display_value(ref_bell.output(), "ComboMaximum"), 0.0);
    assert_eq!(
        display_value(ref_bell.output(), "ComboGainPerEligibleEvent"),
        0.0
    );

    let culmination = parse_build(
        r#"<PathOfBuilding2>
<Build level="90" className="Monk" mainSocketGroup="1"/>
<Skills><Skill enabled="true">
  <Gem skillId="TempestFlurryPlayer" level="20" enabled="true"/>
  <Gem skillId="SupportCulminationPlayer" level="1" enabled="true"/>
</Skill></Skills>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let ref_culmination = calculate_with_data_session(
        &culmination,
        parity.reference_data(),
        &on_reference_basis(DataOrchestratorOptions::default()),
    )
    .unwrap();
    assert_eq!(display_value(ref_culmination.output(), "ComboMaximum"), 0.0);
    assert_eq!(
        ref_culmination.mod_db().sum(
            ModType::Base,
            ref_culmination.config(),
            &["Multiplier:ComboStacksMax".into()]
        ),
        10.0
    );
    let _ = combo::MAXIMUM;
}

#[test]
fn slowing_potency_sanguis_beira_prevented_recoup_and_remnant_pickup_are_reference_pruned() {
    let parity = parity();

    // Slowing potency on self.
    let slow_build = parse_build(
        r#"<PathOfBuilding2><Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config><Input name="conditionChilled" boolean="true"/><Input name="conditionChilledEffect" number="50"/></Config></PathOfBuilding2>"#,
    )
    .unwrap();
    let mut opts = reference_conditions();
    let ref_plain =
        calculate_with_data_session(&slow_build, parity.reference_data(), &opts).unwrap();
    opts.extra_modifier_texts = vec!["30% reduced Slowing Potency of Debuffs on You".into()];
    let ref_omitted =
        calculate_with_data_session(&slow_build, parity.reference_data(), &opts).unwrap();
    assert_eq!(
        ref_omitted.output().action_rate,
        ref_plain.output().action_rate
    );
    assert_eq!(
        ref_omitted.output().effective_movement_speed_mod,
        ref_plain.output().effective_movement_speed_mod
    );

    // Sanguis Consecrated Ground charm & Beira's Anguish charm.
    let charms_build = parse_build(
        r#"<PathOfBuilding2><Build level="80" className="Warrior"/>
<Items activeItemSet="1">
  <Item id="1">Rarity: UNIQUE
Forsaken Bangle
Sanguis Charm
Implicits: 0
Creates Consecrated Ground on use
</Item>
  <Item id="2">Rarity: UNIQUE
Beira's Anguish
Dousing Charm
Implicits: 0
Creates Ignited Ground for 4 seconds when used, Igniting enemies as though dealing Fire damage equal to 500% of your maximum Life
</Item>
  <ItemSet id="1">
    <Slot name="Charm 1" itemId="1" active="false"/>
    <Slot name="Charm 2" itemId="2" active="false"/>
  </ItemSet>
</Items>
<Config><Input name="conditionBeiraIgniteActive" boolean="true"/></Config>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let game_charms = calculate_with_data_session(
        &charms_build,
        parity.full_data(),
        &DataOrchestratorOptions::default(),
    )
    .unwrap();
    let ref_charms = calculate_with_data_session(
        &charms_build,
        parity.reference_data(),
        &on_reference_basis(DataOrchestratorOptions::default()),
    )
    .unwrap();
    assert!(display_value(game_charms.output(), "BeiraIgniteDPS") > 0.0);
    assert_eq!(display_value(ref_charms.output(), "BeiraIgniteDPS"), 0.0);
    let detected = parity.detected_exporter_rules(&game_charms);
    assert!(
        detected
            .iter()
            .any(|r| r.id == "sanguis_consecrated_ground_on_use")
    );
    assert!(
        detected
            .iter()
            .any(|r| r.id == "beira_ignited_ground_on_use")
    );

    // Prevented recoup.
    let recoup_build = parse_build(
        r#"<PathOfBuilding2><Build level="80" className="Warrior"/></PathOfBuilding2>"#,
    )
    .unwrap();
    let recoup_opts = DataOrchestratorOptions {
        extra_modifier_texts: vec![
            "+10000 to Armour".into(),
            "50% of Physical Damage prevented Recouped as Life".into(),
        ],
        ..Default::default()
    };
    let game_recoup =
        calculate_with_data_session(&recoup_build, parity.full_data(), &recoup_opts).unwrap();
    let ref_recoup = calculate_with_data_session(
        &recoup_build,
        parity.reference_data(),
        &on_reference_basis(recoup_opts),
    )
    .unwrap();
    assert!(game_recoup.output().life_recoup_rate > 0.0);
    assert_eq!(ref_recoup.output().life_recoup_rate, 0.0);

    // Remnant pickup passives.
    let remnant_build = parse_build(
        r#"<PathOfBuilding2>
<Build level="90" className="Sorceress" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec nodes="46124,40985" treeVersion="1_0"/></Tree>
<Skills><Skill mainActiveSkill="1"><Gem skillId="FireballPlayer" level="20"/></Skill></Skills>
<Config><Input name="remnantPickupsPerSecond" number="2"/><Input name="createdRemnantPickupsPerSecond" number="4"/></Config>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let ref_remnant = calculate_with_data_session(
        &remnant_build,
        parity.reference_data(),
        &on_reference_basis(DataOrchestratorOptions::default()),
    )
    .unwrap();
    for id in remnant_pickup::STATS {
        close(display_value(ref_remnant.output(), id), 0.0);
    }
}

#[test]
fn exporter_rule_impacts_isolates_absent_spell_mana_cost_efficiency() {
    let parity = parity();
    let build = parse_build(
        r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: RARE
Test Ring
Sapphire Ring
Implicits: 0
39% increased Mana Cost Efficiency of Spells
</Item>
  <ItemSet id="1"><Slot name="Ring 1" itemId="1"/></ItemSet>
</Items>
</PathOfBuilding2>"#,
    )
    .unwrap();

    let full_opts = DataOrchestratorOptions::against_reference_enemy();
    let ref_opts = reference_conditions();
    let full_rules_session =
        calculate_with_data_session(&build, parity.full_data(), &full_opts).unwrap();
    let reference_session =
        calculate_with_data_session(&build, parity.reference_data(), &ref_opts).unwrap();
    close(full_rules_session.stat_totals("ManaCostEfficiency").1, 39.0);
    close(reference_session.stat_totals("ManaCostEfficiency").1, 0.0);

    let detected = parity.detected_exporter_rules(&full_rules_session);
    assert!(detected.iter().any(|r| {
        r.id == "spell_mana_cost_efficiency" && r.exporter == ExporterCoverage::Absent
    }));

    let report = ImportReport {
        reference_stats: [("ManaCost".into(), 139.0), ("Life".into(), 100.0)].into(),
        ..Default::default()
    };
    let impacts = exporter_rule_impacts(
        &build,
        &parity,
        &full_opts,
        &report,
        &full_rules_session,
        &reference_session,
    )
    .unwrap();
    let eff = impacts
        .iter()
        .find(|i| i.rule_id == "spell_mana_cost_efficiency")
        .expect("spell_mana_cost_efficiency impact");
    assert_eq!(eff.exporter, ExporterCoverage::Absent);
    assert_eq!(eff.changed_rows, 1, "efficiency changes ManaCost, not Life");
}

#[test]
fn dodge_roll_distance_builtin_rule_is_detected_and_pruned_on_reference_basis() {
    let parity = parity();
    let build = parse_build(
        r#"<PathOfBuilding2>
<Build level="80" className="Ranger" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let opts = DataOrchestratorOptions {
        extra_modifier_texts: vec!["+0.5 metres to Dodge Roll distance".into()],
        ..Default::default()
    };
    let game = calculate_with_data_session(&build, parity.full_data(), &opts).unwrap();
    let reference =
        calculate_with_data_session(&build, parity.reference_data(), &on_reference_basis(opts))
            .unwrap();
    close(game.stat_totals("DodgeRollDistance").0, 0.5);
    close(reference.stat_totals("DodgeRollDistance").0, 0.0);
    assert!(
        parity
            .detected_exporter_rules(&game)
            .iter()
            .any(|r| r.id == pobr_parity::DODGE_ROLL_DISTANCE_RULE_ID)
    );
}

#[test]
fn tectonic_slams_absent_skill_stats_are_excluded_on_reference_basis() {
    let parity = parity();
    let build = parse_build(
        r#"<PathOfBuilding2>
<Build level="90" className="Warrior" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes="42275"/></Tree>
<Skills><Skill enabled="true">
  <Gem skillId="LeapSlamPlayer" level="1" enabled="true"/>
  <Gem skillId="SupportSlamAftershocksPlayer" level="1" enabled="true"/>
</Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Felled Greatclub
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let base_build = parse_build(
        r#"<PathOfBuilding2>
<Build level="90" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true">
  <Gem skillId="LeapSlamPlayer" level="1" enabled="true"/>
</Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Felled Greatclub
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let opts = DataOrchestratorOptions::default();
    let game = calculate_with_data_session(&build, parity.full_data(), &opts).unwrap();
    let reference = calculate_with_data_session(
        &build,
        parity.reference_data(),
        &on_reference_basis(opts.clone()),
    )
    .unwrap();
    let base_ref = calculate_with_data_session(
        &base_build,
        parity.reference_data(),
        &on_reference_basis(opts),
    )
    .unwrap();
    assert!((game.output().action_rate / reference.output().action_rate - 0.85).abs() < 1e-6);
    close(
        reference.output().action_rate,
        base_ref.output().action_rate,
    );
    close(display_value(reference.output(), "DpsMultiplier"), 1.0);
    close(
        display_value(game.output(), "DpsMultiplier"),
        1.0 + 1.35 * 0.65,
    );
}
