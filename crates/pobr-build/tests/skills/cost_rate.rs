//! Costs follow the game's payment event, including explicit sustained drains.

use pobr_build::{DataOrchestratorOptions, calculate_with_data, parse_build};
use pobr_calc::calc::MinimalInput;

use crate::test_data as data;

#[test]
fn oil_barrage_pays_its_explicit_drain_without_repeating_the_start_cost() {
    let build = parse_build(
        r#"<PathOfBuilding2>
<Build level="90" className="Druid" mainSocketGroup="1"/>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Ashbark Talisman
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Skills><Skill>
<Gem skillId="OilBarragePlayer" level="27"/>
<Gem skillId="SupportForkPlayer" level="1"/>
<Gem skillId="SupportRicochetPlayerTwo" level="1"/>
</Skill></Skills></PathOfBuilding2>"#,
    )
    .unwrap();
    let options = DataOrchestratorOptions::default();
    let out = calculate_with_data(&build, data(), &options).unwrap();
    // Level 27 has 69 Mana upfront and 4049 Mana/minute while channelling.
    // Fork (110%) and Ricochet II (120%) scale both payments.
    assert_eq!(out.mana_cost, (69.0_f64 * 1.32).floor());
    assert_eq!(out.mana_per_second_cost, (4049.0_f64 / 60.0 * 1.32).floor());
    let fast = calculate_with_data(
        &build,
        data(),
        &DataOrchestratorOptions {
            extra_modifier_texts: vec!["100% increased Attack Speed".into()],
            ..options
        },
    )
    .unwrap();
    assert!(fast.action_rate > out.action_rate);
    assert_eq!(fast.mana_per_second_cost, 89.0);
}

fn dark_consequences_build() -> pobr_build::Build {
    parse_build(
        r#"<PathOfBuilding2>
<Build level="90" className="Witch" mainSocketGroup="1"/>
<Skills>
<Skill mainActiveSkill="2">
<Gem skillId="ElementalWeaknessPlayer" level="20"/>
<Gem skillId="SupportDoedresUndoingPlayer" level="1"/>
<Gem skillId="SupportAtaluiBloodlettingPlayer" level="1"/>
<Gem skillId="SupportEfficiencyPlayerTwo" level="1"/>
</Skill>
<Skill><Gem skillId="ArchmagePlayer" level="20"/></Skill>
</Skills></PathOfBuilding2>"#,
    )
    .unwrap()
}

fn dark_consequences_options() -> DataOrchestratorOptions {
    DataOrchestratorOptions {
        inject_character_base: false,
        base_input: MinimalInput {
            base_mana: 1000.0,
            ..Default::default()
        },
        ..Default::default()
    }
}

#[test]
fn dark_consequences_pays_archmages_added_cost_for_each_explosion() {
    let build = dark_consequences_build();
    let options = dark_consequences_options();
    let out = calculate_with_data(&build, data(), &options).unwrap();
    // Level 20 Archmage adds 6.1% of maximum Mana. Atalui converts it to Life
    // and Efficiency II applies 40% less cost, rounded up.
    let archmage_cost = (out.mana * 0.061).ceil();
    assert_eq!(
        out.life_cost,
        (archmage_cost * 0.6).ceil(),
        "mana: {}",
        out.mana
    );
    assert_eq!(out.mana_cost, 0.0);
    // Two Cursed Ground areas each spawn once per 250 ms.
    assert_eq!(out.action_rate, 8.0);
    assert_eq!(out.life_per_second_cost, out.life_cost * 8.0);
    let fast = calculate_with_data(
        &build,
        data(),
        &DataOrchestratorOptions {
            extra_modifier_texts: vec!["100% increased Cast Speed".into()],
            ..options
        },
    )
    .unwrap();
    assert_eq!(fast.life_cost, out.life_cost);
    assert_eq!(fast.life_per_second_cost, out.life_per_second_cost);
    assert_eq!(fast.dps, out.dps);
    assert_eq!(fast.combined_dps, out.combined_dps);
}

#[test]
fn dark_consequences_applies_life_cost_efficiency_at_witchtoad_frequency() {
    let build = dark_consequences_build();
    let mut options = dark_consequences_options();
    options.extra_modifier_texts = vec![
        "15% increased Life Cost".into(),
        "40% increased Life Cost Efficiency".into(),
        "15% increased Cost Efficiency".into(),
    ];
    let out = calculate_with_data(&build, data(), &options).unwrap();
    let archmage_cost = (out.mana * 0.061).ceil();
    let increased = (archmage_cost * 1.15).floor();
    let life_cost = (increased * 0.6).ceil() / 1.55;
    assert_eq!(out.mana_cost, 0.0);
    assert!(
        (out.life_cost - life_cost).abs() < 1e-9,
        "{}",
        out.life_cost
    );
    assert_eq!(out.action_rate, 2.0 * 1000.0 / 250.0);
    assert!((out.life_per_second_cost - life_cost * 8.0).abs() < 1e-8);
    let mut fast = options.clone();
    fast.extra_modifier_texts
        .push("100% increased Cast Speed".into());
    for options in [
        fast,
        DataOrchestratorOptions {
            base_input: options.base_input,
            inject_character_base: false,
            extra_modifier_texts: options.extra_modifier_texts,
            ..DataOrchestratorOptions::against_reference_enemy()
        },
    ] {
        let other = calculate_with_data(&build, data(), &options).unwrap();
        assert_eq!(other.action_rate, out.action_rate);
        assert_eq!(other.life_cost, out.life_cost);
        assert_eq!(other.life_per_second_cost, out.life_per_second_cost);
    }
}
