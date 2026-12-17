//! Buffs that scale by the charges their skill consumes.
//!
//! Pinnacle of Power (the game's `PinnacleOfPowerPlayer`, constant stat
//! `elemental_power_elemental_damage_+%_final_per_power_charge = 15`): "15%
//! more Elemental Damage per Power Charge Consumed". It consumes every Power
//! Charge the character has, so a character using Power Charges gains 15% per
//! charge, and one without charges gains nothing.

use pobr_build::{
    BuildData, DataOrchestratorOptions, calculate_with_data, calculate_with_data_session,
    parse_build,
};

const FIREBALL: &str = r#"<Gem gemId="Metadata/Items/Gem/SkillGemFireball" skillId="FireballPlayer" nameSpec="Fireball" level="20" quality="0" enabled="true"/>"#;
const BONESTORM: &str = r#"<Gem gemId="Metadata/Items/Gem/SkillGemBonestorm" skillId="BonestormPlayer" nameSpec="Bonestorm" level="20" quality="0" enabled="true"/>"#;
const PINNACLE: &str = r#"<Gem gemId="Metadata/Items/Gem/SkillGemPinnacleOfPower" skillId="PinnacleOfPowerPlayer" nameSpec="Pinnacle of Power" level="20" quality="0" enabled="true"/>"#;
/// "Benefits from consuming Charges for Supported Skill have 25% chance to be
/// doubled" (`chance_%_to_double_effect_of_removing_charges = 25`).
const HEIGHTENED_CHARGES: &str = r#"<Gem gemId="Metadata/Items/Gem/SupportGemTwofold" skillId="SupportHeightenedChargesPlayer" nameSpec="Heightened Charges" level="1" quality="0" enabled="true"/>"#;
const INHIBITOR: &str = r#"<Gem gemId="Metadata/Items/Gem/SupportGemInhibitor" skillId="SupportChargeInhibitionPlayer" nameSpec="Inhibitor" level="1" quality="0" enabled="true"/>"#;
const SPIRAL_VOLLEY: &str = r#"<Gem gemId="Metadata/Items/Gems/SkillGemSpiralVolley" skillId="SpiralVolleyPlayer" nameSpec="Spiral Volley" level="20" quality="0" enabled="true"/>"#;
const LIGHTNING_ARROW: &str = r#"<Gem gemId="Metadata/Items/Gems/SkillGemLightningArrow" skillId="LightningArrowPlayer" nameSpec="Lightning Arrow" level="20" quality="0" enabled="true"/>"#;
const FEROCITY: &str = r#"<Gem gemId="Metadata/Items/Gem/SupportGemFerocity" skillId="SupportFerocityPlayer" nameSpec="Ferocity" level="1" quality="0" enabled="true"/>"#;

/// The average hit of `main_gem` beside a socket group holding `buff_gems`.
fn average_hit(
    data: &BuildData,
    main_gem: &str,
    buff_gems: &[&str],
    use_power_charges: bool,
    modifiers: &[&str],
) -> f64 {
    let buff_group = if buff_gems.is_empty() {
        String::new()
    } else {
        format!(
            r#"<Skill enabled="true" mainActiveSkill="1">{}</Skill>"#,
            buff_gems.concat()
        )
    };
    let xml = format!(
        r#"<PathOfBuilding2>
<Build level="80" className="Sorceress" ascendClassName="None" mainSocketGroup="1"/>
<Skills defaultGemLevel="20" activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" mainActiveSkill="1">{main_gem}</Skill>
  {buff_group}
</SkillSet></Skills>
<Config><Input name="usePowerCharges" boolean="{use_power_charges}"/></Config>
</PathOfBuilding2>"#
    );
    let build = parse_build(&xml).expect("parse synthetic build");
    let options = DataOrchestratorOptions {
        mode_effective: true,
        extra_modifier_texts: modifiers.iter().map(|text| text.to_string()).collect(),
        ..Default::default()
    };
    let output = calculate_with_data(&build, data, &options).expect("calculate");
    assert!(output.total_hit_avg > 0.0, "{main_gem} deals no damage");
    output.total_hit_avg
}

use crate::test_data as data;

/// How much the buff of `buff_gems` multiplies the average hit by.
fn gain_from(
    data: &BuildData,
    main_gem: &str,
    buff_gems: &[&str],
    use_power_charges: bool,
    modifiers: &[&str],
) -> f64 {
    average_hit(data, main_gem, buff_gems, use_power_charges, modifiers)
        / average_hit(data, main_gem, &[], use_power_charges, modifiers)
}

/// How much Pinnacle of Power multiplies the average hit by.
fn gain(data: &BuildData, main_gem: &str, use_power_charges: bool, modifiers: &[&str]) -> f64 {
    gain_from(data, main_gem, &[PINNACLE], use_power_charges, modifiers)
}

#[test]
fn pinnacle_of_power_grants_more_elemental_damage_per_power_charge() {
    let data = data();
    // Three Power Charges by default.
    assert!((gain(&data, FIREBALL, true, &[]) - 1.45).abs() < 1e-9);
    let four = ["+1 to Maximum Power Charges"];
    assert!((gain(&data, FIREBALL, true, &four) - 1.60).abs() < 1e-9);
}

#[test]
fn pinnacle_of_power_without_power_charges_has_nothing_to_consume() {
    let data = data();
    assert!((gain(&data, FIREBALL, false, &[]) - 1.0).abs() < 1e-9);
}

/// "more Elemental Damage" is by the type of the damage, not of the skill: a
/// physical spell gains nothing, and the fire damage it is given gains in full.
#[test]
fn pinnacle_of_power_scales_elemental_damage_whatever_the_skill() {
    let data = data();
    assert!((gain(&data, BONESTORM, true, &[]) - 1.0).abs() < 1e-9);
    // Equal parts physical and fire: (1 + 1.45) / 2.
    let as_fire = ["Gain 100% of Damage as Extra Fire Damage"];
    assert!((gain(&data, BONESTORM, true, &as_fire) - 1.225).abs() < 1e-9);
}

/// Heightened Charges gives the benefit of each consumed charge a 25% chance
/// to be doubled: on average 15% x 1.25 per charge (56.25% rounded to 1.56).
/// It supports the skill that consumes the charges, so it does nothing from
/// another socket group.
#[test]
fn a_chance_to_double_consumed_charge_benefits_applies_to_the_supported_skill() {
    let data = data();
    let supported = gain_from(&data, FIREBALL, &[PINNACLE, HEIGHTENED_CHARGES], true, &[]);
    assert!((supported - 1.56).abs() < 1e-9, "{supported}");

    let beside_the_main_skill = average_hit(
        &data,
        &[FIREBALL, HEIGHTENED_CHARGES].concat(),
        &[PINNACLE],
        true,
        &[],
    ) / average_hit(&data, FIREBALL, &[], true, &[]);
    assert!(
        (beside_the_main_skill - 1.45).abs() < 1e-9,
        "{beside_the_main_skill}"
    );
}

#[test]
fn inhibitor_blocks_pinnacle_of_power_only_when_linked_to_pinnacle() {
    let data = data();
    // Case A: Inhibitor on Pinnacle of Power prevents it from consuming Power Charges.
    let inhibited_buff = gain_from(&data, FIREBALL, &[PINNACLE, INHIBITOR], true, &[]);
    assert!((inhibited_buff - 1.0).abs() < 1e-9, "{inhibited_buff}");

    // Case B: Inhibitor on Fireball does not disable uninhibited Pinnacle of Power,
    // while Fireball itself still gains Inhibitor's 15% more damage while holding a charge.
    let main_inhibited_with_buff = average_hit(
        &data,
        &[FIREBALL, INHIBITOR].concat(),
        &[PINNACLE],
        true,
        &[],
    );
    let main_inhibited_no_buff =
        average_hit(&data, &[FIREBALL, INHIBITOR].concat(), &[], true, &[]);
    let main_plain_no_buff = average_hit(&data, FIREBALL, &[], true, &[]);
    assert!(
        (main_inhibited_no_buff / main_plain_no_buff - 1.15).abs() < 1e-9,
        "Inhibitor 15% more damage while holding a charge must remain active"
    );
    assert!(
        (main_inhibited_with_buff / main_inhibited_no_buff - 1.45).abs() < 1e-9,
        "Inhibitor on main skill must not suppress uninhibited Pinnacle of Power"
    );
}

fn weapon_output(
    data: &BuildData,
    weapon_base: &str,
    gems: &str,
    use_frenzy_charges: bool,
) -> pobr_calc::calc::OutputTable {
    weapon_session(data, weapon_base, gems, use_frenzy_charges, "", false)
        .output()
        .clone()
}

fn weapon_session(
    data: &BuildData,
    weapon_base: &str,
    gems: &str,
    use_frenzy_charges: bool,
    nodes: &str,
    consumed_frenzy_recently: bool,
) -> pobr_rules::session::CompletedCalculationSession {
    let xml = format!(
        r#"<PathOfBuilding2>
<Build level="80" className="Ranger" ascendClassName="Deadeye" mainSocketGroup="1"/>
<Skills defaultGemLevel="20" activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" mainActiveSkill="1">{gems}</Skill>
</SkillSet></Skills>
<Items activeItemSet="1"><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet><Item id="1">Rarity: Normal
{weapon_base}
</Item></Items>
<Tree activeSpec="1"><Spec nodes="{nodes}" treeVersion="1_0"/></Tree>
<Config><Input name="useFrenzyCharges" boolean="{use_frenzy_charges}"/>
<Input name="conditionConsumedFrenzyChargePast8Seconds" boolean="{consumed_frenzy_recently}"/></Config>
</PathOfBuilding2>"#
    );
    let build = parse_build(&xml).expect("parse synthetic attack build");
    calculate_with_data_session(&build, data, &DataOrchestratorOptions::default())
        .expect("calculate")
}

#[test]
fn quench_uses_one_removable_frenzy_charge_for_the_triggering_hit() {
    use pobr_data::prelude::DamageType::{Cold, Physical};

    const PLUNGE: &str = r#"<Gem skillId="BladePlungePlayer" level="20" enabled="true"/>"#;
    const QUENCH: &str = r#"<Gem skillId="SupportQuenchPlayer" level="1" enabled="true"/>"#;
    let data = data();
    let run = |gems: &str, use_charges| weapon_output(data, "Greatsword", gems, use_charges);
    let damage = |out: &pobr_calc::calc::OutputTable, kind| {
        out.damage_components
            .iter()
            .filter(|damage| damage.damage_type == kind)
            .map(|damage| damage.avg())
            .sum::<f64>()
    };
    let cold = |out: &pobr_calc::calc::OutputTable| damage(out, Cold);
    let linked = format!("{PLUNGE}{QUENCH}");
    let base = run(PLUNGE, true);
    let physical = damage(&base, Physical);
    assert!(physical > 0.0);
    assert_eq!(cold(&base), 0.0);
    assert_eq!(cold(&run(&linked, false)), 0.0);

    let charged = run(&linked, true);
    assert!(
        (cold(&charged) - physical * 0.20).abs() < 1e-8,
        "Quench cold: {}, base physical: {physical}",
        cold(&charged)
    );
    assert_eq!(cold(&run(&format!("{linked}{INHIBITOR}"), true)), 0.0);

    const FIREBALL: &str = r#"<Gem skillId="FireballPlayer" level="20" enabled="true"/>"#;
    assert_eq!(cold(&run(&format!("{FIREBALL}{QUENCH}"), true)), 0.0);
}

#[test]
fn spiral_volley_scales_with_frenzy_charges_heightened_charges_and_inhibitor() {
    let data = data();
    let base = weapon_output(&data, "Crude Bow", SPIRAL_VOLLEY, false);
    assert_eq!(base.chain_max, 0.0);

    let charged = weapon_output(&data, "Crude Bow", SPIRAL_VOLLEY, true);
    assert!(
        (charged.chain_max - 6.0).abs() < 1e-9,
        "{}",
        charged.chain_max
    );
    assert!(
        (charged.total_hit_avg / base.total_hit_avg - 5.6).abs() < 1e-6,
        "{} vs {}",
        charged.total_hit_avg,
        base.total_hit_avg
    );

    let heightened = weapon_output(
        &data,
        "Crude Bow",
        &format!("{SPIRAL_VOLLEY}{HEIGHTENED_CHARGES}"),
        true,
    );
    assert!(
        (heightened.chain_max - 7.5).abs() < 1e-9,
        "{}",
        heightened.chain_max
    );
    assert!(
        (heightened.total_hit_avg / base.total_hit_avg - 7.31).abs() < 1e-6,
        "{} vs {}",
        heightened.total_hit_avg,
        base.total_hit_avg
    );

    let inhibited = weapon_output(
        &data,
        "Crude Bow",
        &format!("{SPIRAL_VOLLEY}{INHIBITOR}"),
        true,
    );
    assert_eq!(inhibited.chain_max, 0.0);
    assert!(
        (inhibited.total_hit_avg / base.total_hit_avg - 1.15).abs() < 1e-6,
        "Inhibitor suppresses consumed charge bonuses while keeping 15% held MORE: {} vs {}",
        inhibited.total_hit_avg,
        base.total_hit_avg
    );
}

#[test]
fn spiral_volley_applies_thrilling_chase_once_to_damage_and_chains() {
    use pobr_data::modifier::ModType;

    let data = data();
    let run = |gems, use_charges, nodes, recent| {
        weapon_session(data, "Crude Bow", gems, use_charges, nodes, recent)
    };
    let linked = format!("{SPIRAL_VOLLEY}{HEIGHTENED_CHARGES}");
    let idle = run(&linked, false, "23508", false);
    let charged = run(&linked, true, "23508", false);
    let inhibited = format!("{linked}{INHIBITOR}");
    let inhibited = run(&inhibited, true, "23508", false);

    // Three spendable charges, with the 50% passive and 25% support chances.
    let expected_more = (1.0 + 1.75) * (1.0 + 0.60 * 3.0 * 1.75);
    let expected_more = (expected_more * 100.0_f64).round() / 100.0;
    assert!(
        (charged.output().total_hit_avg / idle.output().total_hit_avg - expected_more).abs() < 1e-9,
        "charged hit {}, idle hit {}, chains {}, charges {}",
        charged.output().total_hit_avg,
        idle.output().total_hit_avg,
        charged.output().chain_max,
        charged.config().multiplier("RemovableFrenzyCharge"),
    );
    assert_eq!(charged.output().chain_max, 2.0 * 3.0 * 1.75);
    assert_eq!(idle.output().chain_max, 0.0);
    assert_eq!(inhibited.output().chain_max, 0.0);
    assert!((inhibited.output().total_hit_avg / idle.output().total_hit_avg - 1.15).abs() < 1e-9);
    assert_eq!(idle.output().projectile_count, 25.0);
    assert_eq!(charged.output().projectile_count, 25.0);

    let inc = |session: &pobr_rules::session::CompletedCalculationSession| {
        session
            .mod_db()
            .sum_by_name(ModType::Inc, session.config(), &["Damage"])
    };
    let nodes = "23508,11472,19880,40270";
    assert_eq!(inc(&run(&linked, true, nodes, false)), inc(&charged));
    assert_eq!(inc(&run(&linked, true, nodes, true)), inc(&charged) + 65.0);
}

#[test]
fn lightning_spear_and_ferocity_scale_with_frenzy_charges_and_respect_heightened_and_inhibitor() {
    const LIGHTNING_SPEAR: &str = r#"<Gem gemId="Metadata/Items/Gems/SkillGemLightningSpear" skillId="LightningSpearPlayer" nameSpec="Lightning Spear" level="20" quality="0" enabled="true"/>"#;
    let data = data();

    // Lightning Spear consumes Frenzy Charges to gain additional Splits (+3 base, +3.75 with Heightened Charges, 0 with Inhibitor).
    let spear_idle = weapon_output(&data, "Hardwood Spear", LIGHTNING_SPEAR, false);
    assert_eq!(spear_idle.split_count, 0.0);

    let spear_charged = weapon_output(&data, "Hardwood Spear", LIGHTNING_SPEAR, true);
    assert!(
        (spear_charged.split_count - 3.0).abs() < 1e-9,
        "{}",
        spear_charged.split_count
    );

    let spear_heightened = weapon_output(
        &data,
        "Hardwood Spear",
        &format!("{LIGHTNING_SPEAR}{HEIGHTENED_CHARGES}"),
        true,
    );
    assert!(
        (spear_heightened.split_count - 3.75).abs() < 1e-9,
        "{}",
        spear_heightened.split_count
    );

    let spear_inhibited = weapon_output(
        &data,
        "Hardwood Spear",
        &format!("{LIGHTNING_SPEAR}{INHIBITOR}"),
        true,
    );
    assert_eq!(spear_inhibited.split_count, 0.0);

    // Ferocity supports Attack skills that do not already consume Frenzy Charges (Lightning Arrow) and adds ConsumesCharges so Heightened Charges scales it.
    let arrow_base = weapon_output(&data, "Crude Bow", LIGHTNING_ARROW, true);
    let arrow_ferocity_idle = weapon_output(
        &data,
        "Crude Bow",
        &format!("{LIGHTNING_ARROW}{FEROCITY}"),
        false,
    );
    assert!(
        (arrow_ferocity_idle.action_rate - arrow_base.action_rate).abs() < 1e-6,
        "{} vs {}",
        arrow_ferocity_idle.action_rate,
        arrow_base.action_rate
    );

    let arrow_ferocity = weapon_output(
        &data,
        "Crude Bow",
        &format!("{LIGHTNING_ARROW}{FEROCITY}"),
        true,
    );
    assert!(
        (arrow_ferocity.action_rate / arrow_base.action_rate - 1.4).abs() < 1e-6,
        "{} vs {}",
        arrow_ferocity.action_rate,
        arrow_base.action_rate
    );

    let arrow_heightened = weapon_output(
        &data,
        "Crude Bow",
        &format!("{LIGHTNING_ARROW}{FEROCITY}{HEIGHTENED_CHARGES}"),
        true,
    );
    assert!(
        (arrow_heightened.action_rate / arrow_base.action_rate - 1.50).abs() < 1e-6,
        "{} vs {}",
        arrow_heightened.action_rate,
        arrow_base.action_rate
    );

    let arrow_inhibited = weapon_output(
        &data,
        "Crude Bow",
        &format!("{LIGHTNING_ARROW}{FEROCITY}{INHIBITOR}"),
        true,
    );
    assert!(
        (arrow_inhibited.action_rate - arrow_base.action_rate).abs() < 1e-6,
        "{} vs {}",
        arrow_inhibited.action_rate,
        arrow_base.action_rate
    );
}

#[test]
fn frenzy_charge_consumed_extra_elemental_damage_applies_only_to_frenzy_consuming_skills() {
    use pobr_data::prelude::DamageType::{Cold, Fire, Lightning, Physical};

    // Tree nodes: 24344 (Viridi's Will: 15% Extra Lightning), 29530 (Solaris' Wrath: 15% Extra Fire),
    // 53835 (Lunaris' Despair: 15% Extra Cold).
    const NODES: &str = "24344,29530,53835";
    let data = data();
    let dmg = |s: &pobr_rules::session::CompletedCalculationSession, kind| {
        s.output()
            .damage_components
            .iter()
            .filter(|c| c.damage_type == kind)
            .map(|c| c.avg())
            .sum::<f64>()
    };

    // 1. Spiral Volley natively carries SkillConsumesFrenzyChargesOnUse.
    let sv_no_charge = weapon_session(data, "Crude Bow", SPIRAL_VOLLEY, false, NODES, false);
    assert!(sv_no_charge.unsupported_modifier_texts().is_empty());
    assert_eq!(dmg(&sv_no_charge, Fire), 0.0);
    assert_eq!(dmg(&sv_no_charge, Cold), 0.0);
    assert_eq!(dmg(&sv_no_charge, Lightning), 0.0);

    let sv_charged = weapon_session(data, "Crude Bow", SPIRAL_VOLLEY, true, NODES, false);
    assert!(sv_charged.unsupported_modifier_texts().is_empty());
    let sv_phys = dmg(&sv_charged, Physical);
    assert!(sv_phys > 0.0);
    for (label, kind) in [("Fire", Fire), ("Cold", Cold), ("Lightning", Lightning)] {
        assert!(
            (dmg(&sv_charged, kind) - sv_phys * 0.15).abs() < 1e-6,
            "Spiral Volley {label}: got {}, expected {}",
            dmg(&sv_charged, kind),
            sv_phys * 0.15
        );
    }

    // 2. Inhibitor sets CannotConsumeCharges, suppressing the extra damage.
    let sv_inhibited = weapon_session(
        data,
        "Crude Bow",
        &format!("{SPIRAL_VOLLEY}{INHIBITOR}"),
        true,
        NODES,
        false,
    );
    assert_eq!(dmg(&sv_inhibited, Fire), 0.0);
    assert_eq!(dmg(&sv_inhibited, Cold), 0.0);
    assert_eq!(dmg(&sv_inhibited, Lightning), 0.0);

    // 3. Lightning Arrow alone does NOT consume Frenzy Charges, but Ferocity adds SkillConsumesFrenzyChargesOnUse.
    let la_plain = weapon_session(data, "Crude Bow", LIGHTNING_ARROW, true, NODES, false);
    assert_eq!(dmg(&la_plain, Fire), 0.0);
    assert_eq!(dmg(&la_plain, Cold), 0.0);

    let la_ferocity = weapon_session(
        data,
        "Crude Bow",
        &format!("{LIGHTNING_ARROW}{FEROCITY}"),
        true,
        NODES,
        false,
    );
    assert!(dmg(&la_ferocity, Fire) > 0.0);
    assert!(dmg(&la_ferocity, Cold) > 0.0);
}
