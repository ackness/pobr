//! A shield's block chance.
//!
//! The game's modifiers, by stat id:
//!
//! - `local_additional_block_chance_%`, "+N% to Block chance", and
//!   `local_block_chance_+%`, "N% increased Block chance": local to the
//!   shield they are on, like its base type's block chance. The item shows
//!   `floor((base + added) × (1 + increased))`.
//! - "N% increased Block chance" anywhere else, Magma Barrier's "Grants {0}%
//!   increased Block chance" (`skill_igneous_shield_grants_block_chance_+%`,
//!   25 plus 0.25 per quality) among them: multiplies the shield's block
//!   chance.

use pobr_build::{BuildData, DataOrchestratorOptions, calculate_with_data, parse_build};

const SHIELD: &str = "Crucible Tower Shield";

const MAGMA_BARRIER: &str = r#"<Skill enabled="true" mainActiveSkill="1"><Gem gemId="Metadata/Items/Gem/SkillGemMagmaBarrier" skillId="MagmaBarrierPlayer" nameSpec="Magma Barrier" level="18" quality="20" enabled="true"/></Skill>"#;

use crate::test_data as data;

/// The block chance of the shield's base type.
fn base_block(data: &BuildData) -> f64 {
    data.armour_base(SHIELD)
        .and_then(|armour| armour.block_chance)
        .expect("a shield base with block chance")
}

/// The character's block chance with a shield carrying `modifiers`, the
/// given skill groups and `extra` modifiers from elsewhere.
fn block_chance(data: &BuildData, modifiers: &[&str], skills: &str, extra: &[&str]) -> f64 {
    let mut shield = format!("<Item id=\"1\">Rarity: RARE\nTest Shield\n{SHIELD}\nImplicits: 0\n");
    for modifier in modifiers {
        shield.push_str(modifier);
        shield.push('\n');
    }
    shield.push_str("</Item>");
    let xml = format!(
        r#"<PathOfBuilding2>
<Build level="80" className="Warrior" ascendClassName="None" mainSocketGroup="1"/>
<Skills defaultGemLevel="20" activeSkillSet="1"><SkillSet id="1">{skills}</SkillSet></Skills>
<Items activeItemSet="1">{shield}<ItemSet id="1"><Slot name="Weapon 2" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#
    );
    let build = parse_build(&xml).expect("parse synthetic build");
    let options = DataOrchestratorOptions {
        extra_modifier_texts: extra.iter().map(|text| (*text).to_string()).collect(),
        ..Default::default()
    };
    calculate_with_data(&build, data, &options)
        .expect("calculate")
        .block_chance
}

#[test]
fn a_shields_own_block_chance_is_multiplied_by_the_characters() {
    let data = data();
    let base = base_block(&data);
    let increased = "30% increased Block chance";
    let shield = ((base * 1.3).floor() * 1.3).round();
    // Not added together: base x (1 + 0.3 + 0.3).
    assert_ne!(shield, (base * 1.6).round());
    assert_eq!(block_chance(&data, &[increased], "", &[increased]), shield);
    // Only the shield's own, and only the character's.
    assert_eq!(
        block_chance(&data, &[increased], "", &[]),
        (base * 1.3).floor()
    );
    assert_eq!(
        block_chance(&data, &[], "", &[increased]),
        (base * 1.3).round()
    );
    // "+N% to Block chance" on the shield adds to its base.
    assert_eq!(
        block_chance(&data, &["+5% to Block chance", increased], "", &[]),
        ((base + 5.0) * 1.3).floor()
    );
}

#[test]
fn magma_barrier_increases_block_chance() {
    let data = data();
    let base = base_block(&data);
    // 25 + 0.25 x 20 quality = 30% increased.
    assert_eq!(
        block_chance(&data, &[], MAGMA_BARRIER, &[]),
        (base * 1.3).round()
    );
}

#[test]
fn shield_passives_use_final_attack_block_and_the_shield_skill_type() {
    let run = |skill, nodes, event, extra: &[&str]| {
        let xml = format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="{skill}" level="20" enabled="true"/></Skill></Skills>
<Tree activeSpec="1"><Spec nodes="{nodes}" treeVersion="1_0"/></Tree>
<Config><Input name="{event}" boolean="true"/></Config>
<Items activeItemSet="1">
<Item id="1">Rarity: NORMAL
Splintered Tower Shield
Implicits: 0
</Item>
<Item id="2">Rarity: NORMAL
Wooden Club
Implicits: 0
</Item>
<ItemSet id="1"><Slot name="Weapon 1" itemId="2"/><Slot name="Weapon 2" itemId="1"/></ItemSet>
</Items>
</PathOfBuilding2>"#
        );
        let build = parse_build(&xml).unwrap();
        let options = DataOrchestratorOptions {
            extra_modifier_texts: extra.iter().map(|text| (*text).to_owned()).collect(),
            ..Default::default()
        };
        let output = calculate_with_data(&build, data(), &options).unwrap();
        let damage: f64 = output.damage_components.iter().map(|part| part.avg()).sum();
        assert!(damage > 0.0, "{skill}");
        (output.block_chance, damage)
    };

    let shield_skill = "ShieldChargePlayer";
    let active_block = "conditionActiveBlockedRecently";
    let ordinary_block = "conditionBlockedAttackRecently";
    let (_, base_damage) = run(shield_skill, "", "", &[]);
    let (block, damage) = run(shield_skill, "45751", "", &[]);
    assert_eq!(block, 26.0);
    assert!((damage / base_damage - 1.50).abs() < 1e-9);

    // The shield has 26% base block. Towering Shield raises it to 33% after
    // rounding, and Mighty Tower grants 3% damage for every complete 2%.
    for (event, extra, expected_block, expected_factor) in [
        ("", &[][..], 26.0, 1.39),
        (ordinary_block, &[][..], 26.0, 1.39),
        (active_block, &[][..], 33.0, 1.48),
        (active_block, &["+1% to Block chance"][..], 34.0, 1.51),
        (
            active_block,
            &["100% increased Block Chance"][..],
            50.0,
            1.75,
        ),
    ] {
        let (block, damage) = run(shield_skill, "10500,53823", event, extra);
        assert_eq!(block, expected_block, "{event} {extra:?}");
        assert!((damage / base_damage - expected_factor).abs() < 1e-9);
    }

    // Boneshatter is an attack with the same shield equipped and no ShieldSkill type.
    let (_, base_damage) = run("BoneshatterPlayer", "", "", &[]);
    let (block, damage) = run("BoneshatterPlayer", "10500,45751,53823", active_block, &[]);
    assert_eq!(block, 33.0);
    assert_eq!(damage, base_damage);
}

/// Shield bashes use their own attack time and each complete five points
/// of the shield's defence, never the main-hand weapon or unarmed damage.
/// Raise Shield assumes a blockable hit arrives whenever the bash can be used;
/// its 250 ms minimum raise and 35 ms release do not determine bash frequency.
#[test]
fn shield_bashes_use_the_shield_source_and_skill_attack_time() {
    let data = data();
    for (skill, base, defence, multiplier, time) in [
        (
            "ShieldBlockPlayer",
            "Splintered Tower Shield",
            "Armour",
            0.8,
            0.55,
        ),
        (
            "ParryPlayer",
            "Leather Buckler",
            "Evasion Rating",
            0.65,
            0.75,
        ),
    ] {
        let base_rating = data.armour_base(base).unwrap();
        let base_rating = if defence == "Armour" {
            base_rating.armour
        } else {
            base_rating.evasion
        };
        let calculate = |rating: u32, main_hand| {
            let local_flat = rating - base_rating;
            let xml = format!(
                r#"<PathOfBuilding2>
<Build level="90" className="Witch" mainSocketGroup="1"/>
<Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true" mainActiveSkill="1"><Gem skillId="{skill}" level="1" quality="0" enabled="true"/></Skill></SkillSet></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
{base}
{defence}: {rating}
Implicits: 0
{local_flat:+} to {defence}
</Item><Item id="2">Rarity: RARE
Test Mace
Wooden Club
Physical Damage: 100-200
Attacks per Second: 3.00
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 2" itemId="1"/>{main_hand}</ItemSet></Items>
</PathOfBuilding2>"#
            );
            let build = parse_build(&xml).expect("shield bash build");
            calculate_with_data(&build, &data, &DataOrchestratorOptions::default())
                .expect("shield bash")
        };
        let low_rating = base_rating.div_ceil(5) * 5;
        let low = calculate(low_rating, "");
        let fractional = calculate(low_rating + 4, "");
        let next = calculate(low_rating + 5, "");
        let armed = calculate(low_rating, r#"<Slot name="Weapon 1" itemId="2"/>"#);
        // 3–4 Physical per complete 5 defence, then the skill multiplier.
        let damage: f64 = low.damage_components.iter().map(|part| part.avg()).sum();
        assert!(
            (damage - 3.5 * f64::from(low_rating / 5) * multiplier).abs() < 1e-6,
            "{skill}: {damage}"
        );
        assert!((low.action_rate - 1.0 / time).abs() < 1e-6, "{skill}");
        assert!(low.off_hand.is_some() && low.main_hand.is_none(), "{skill}");
        assert_eq!(
            low.damage_components, fractional.damage_components,
            "{skill}: complete groups only"
        );
        let next_damage: f64 = next.damage_components.iter().map(|part| part.avg()).sum();
        assert!(
            (next_damage - damage - 3.5 * multiplier).abs() < 1e-6,
            "{skill}"
        );
        assert_eq!(
            low.damage_components, armed.damage_components,
            "{skill}: main hand must not supply damage"
        );
        assert_eq!(
            low.action_rate, armed.action_rate,
            "{skill}: main hand must not supply speed"
        );
    }
}

/// Shield Charge is an `ActiveBlock` skill like Raise Shield, but its release
/// does not wait for a blocked hit: one use is its 1300 ms minimum channel
/// (`base_minimum_channel_time_ms`), however fast its attack time is.
#[test]
fn shield_charge_uses_its_minimum_channel_time() {
    let data = data();
    let xml = r#"<PathOfBuilding2>
<Build level="90" className="Witch" mainSocketGroup="1"/>
<Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true" mainActiveSkill="1"><Gem skillId="ShieldChargePlayer" level="20" quality="0" enabled="true"/></Skill></SkillSet></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Splintered Tower Shield
Armour: 100
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 2" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#;
    let build = parse_build(xml).expect("shield charge build");
    let output = calculate_with_data(&build, &data, &DataOrchestratorOptions::default())
        .expect("shield charge");
    assert!(
        (output.action_rate - 1.0 / 1.3).abs() < 1e-6,
        "{}",
        output.action_rate
    );
}

#[test]
fn armour_on_all_armour_items_scales_block_chance() {
    let data = data();
    let shield_armour =
        f64::from(data.armour_base("Splintered Tower Shield").unwrap().armour) + 144.0;
    let chest_armour = f64::from(data.armour_base("Rusted Cuirass").unwrap().armour) + 200.0;
    let helm_armour = f64::from(data.armour_base("Rusted Greathelm").unwrap().armour) + 100.0;
    let shield_block = data
        .armour_base("Splintered Tower Shield")
        .unwrap()
        .block_chance
        .unwrap();
    let expected_inc = 3.0 * ((shield_armour + chest_armour + helm_armour) / 100.0).floor();
    let expected_block = (shield_block * (1.0 + expected_inc / 100.0)).round();

    let xml = r#"<PathOfBuilding2>
<Build level="90" className="Warrior" mainSocketGroup="1"/>
<Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true" mainActiveSkill="1"><Gem skillId="FireballPlayer" level="20" quality="0" enabled="true"/></Skill></SkillSet></Skills>
<Items activeItemSet="1">
<Item id="1">Rarity: RARE
Test Shield
Splintered Tower Shield
Implicits: 0
+144 to Armour
3% increased Block chance per 100 total Item Armour on Equipped Armour Items
</Item>
<Item id="2">Rarity: RARE
Test Chest
Rusted Cuirass
Implicits: 0
+200 to Armour
</Item>
<Item id="3">Rarity: RARE
Test Helm
Rusted Greathelm
Implicits: 0
+100 to Armour
</Item>
<ItemSet id="1"><Slot name="Weapon 2" itemId="1"/><Slot name="Body Armour" itemId="2"/><Slot name="Helmet" itemId="3"/></ItemSet>
</Items>
</PathOfBuilding2>"#;
    let build = parse_build(xml).unwrap();
    let baseline_xml = xml.replace(
        "3% increased Block chance per 100 total Item Armour on Equipped Armour Items\n",
        "",
    );
    let baseline = calculate_with_data(
        &parse_build(&baseline_xml).unwrap(),
        &data,
        &DataOrchestratorOptions::default(),
    )
    .unwrap();
    let output = calculate_with_data(&build, &data, &DataOrchestratorOptions::default()).unwrap();
    assert!(
        output.effective_block_chance > baseline.effective_block_chance,
        "{} should exceed {}",
        output.effective_block_chance,
        baseline.effective_block_chance
    );
    assert_eq!(output.block_chance, expected_block);
}

#[test]
fn buckler_offhand_activates_using_shield_for_shield_evasion_attack_scaling() {
    let data = data();
    // Node 27687: "4% increased Attack Damage per 75 Item Armour and Evasion on Equipped Shield"
    // requires `Condition:UsingShield` and reads `EvasionOnWeapon 2`.
    let make = |offhand: &str| {
        let xml = format!(
            r#"<PathOfBuilding2>
<Build level="90" className="Huntress" mainSocketGroup="1"/>
<Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true" mainActiveSkill="1"><Gem skillId="MeleeSpearPlayer" level="20" quality="0" enabled="true"/></Skill></SkillSet></Skills>
<Items activeItemSet="1">
<Item id="1">Rarity: NORMAL
Hardwood Spear
Implicits: 0
</Item>
<Item id="2">Rarity: RARE
Test Offhand
{offhand}
Implicits: 0
+300 to Evasion Rating
</Item>
<ItemSet id="1"><Slot name="Weapon 1" itemId="1"/><Slot name="Weapon 2" itemId="2"/></ItemSet>
</Items>
</PathOfBuilding2>"#
        );
        let build = parse_build(&xml).unwrap();
        let options = DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "4% increased Attack Damage per 75 Item Armour and Evasion on Equipped Shield"
                    .into(),
            ],
            ..Default::default()
        };
        calculate_with_data(&build, &data, &options).unwrap()
    };
    let buckler = make("Leather Buckler");
    let focus = make("Twig Focus");
    assert!(
        buckler.dps > focus.dps,
        "buckler dps {} should exceed focus dps {}",
        buckler.dps,
        focus.dps
    );
}
