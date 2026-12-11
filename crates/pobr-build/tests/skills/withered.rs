//! Withered on the enemy: 5% increased Chaos Damage taken per stack, at most
//! 10 stacks, for a character that can inflict it.
//!
//! The stack count is the player's statement (`multiplierWitheredStackCount`).
//! It counts when one of the character's skills, its Presence or one of its
//! minions can inflict Withered, and for nobody else.

use pobr_build::{
    Build, BuildData, DataOrchestratorOptions, calculate_with_data, calculate_with_data_session,
    parse_build,
};
use pobr_data::constants::DamageType;

/// A spell whose hit is Chaos damage only.
const HEXBLAST: &str = r#"<Gem gemId="Metadata/Items/Gems/SkillGemHexblast" skillId="HexblastPlayer" nameSpec="Hexblast" level="20" quality="0" enabled="true"/>"#;
const FIREBALL: &str = r#"<Gem gemId="Metadata/Items/Gem/SkillGemFireball" skillId="FireballPlayer" nameSpec="Fireball" level="20" quality="0" enabled="true"/>"#;
/// "Every 1.42 seconds, inflicts Withered on enemies in your Presence".
const WITHERING_PRESENCE: &str = r#"<Gem gemId="Metadata/Items/Gem/SkillGemWitheringPresence" skillId="WitheringPresencePlayer" nameSpec="Withering Presence" level="20" quality="0" enabled="true"/>"#;

const INFLICTS: &str = "25% chance to inflict Withered for 2 seconds on Hit";

use crate::test_data as data;

/// The DPS of `main_gem` against an enemy stated to hold `stacks` Withered,
/// for a character with `modifiers` and the gems of `other_group`.
fn dps(
    data: &BuildData,
    main_gem: &str,
    other_group: &str,
    stacks: u32,
    modifiers: &[&str],
) -> f64 {
    let other = if other_group.is_empty() {
        String::new()
    } else {
        format!(r#"<Skill enabled="true" mainActiveSkill="1">{other_group}</Skill>"#)
    };
    let xml = format!(
        r#"<PathOfBuilding2>
<Build level="80" className="Witch" ascendClassName="None" mainSocketGroup="1"/>
<Skills defaultGemLevel="20" activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" mainActiveSkill="1">{main_gem}</Skill>
  {other}
</SkillSet></Skills>
<Config><Input name="multiplierWitheredStackCount" number="{stacks}"/></Config>
</PathOfBuilding2>"#
    );
    let build = parse_build(&xml).expect("parse synthetic build");
    let options = DataOrchestratorOptions {
        mode_effective: true,
        extra_modifier_texts: modifiers.iter().map(|text| text.to_string()).collect(),
        ..Default::default()
    };
    let output = calculate_with_data(&build, data, &options).expect("calculate");
    assert!(output.dps > 0.0, "{main_gem} deals no damage");
    output.dps
}

/// How much `stacks` stated Withered multiply the DPS by.
fn gain(data: &BuildData, main_gem: &str, other: &str, stacks: u32, modifiers: &[&str]) -> f64 {
    dps(data, main_gem, other, stacks, modifiers) / dps(data, main_gem, other, 0, modifiers)
}

fn legacy_data() -> BuildData {
    let mut d = data().clone();
    std::sync::Arc::make_mut(&mut d.constants).poe_1_0_enemy_rules = false;
    d
}

#[test]
fn each_stack_makes_the_enemy_take_five_percent_more_chaos_damage() {
    let data = legacy_data();
    assert!((gain(&data, HEXBLAST, "", 4, &[INFLICTS]) - 1.20).abs() < 1e-9);
    assert!((gain(&data, HEXBLAST, "", 10, &[INFLICTS]) - 1.50).abs() < 1e-9);
}

#[test]
fn stacks_beyond_ten_do_nothing() {
    let data = legacy_data();
    assert!((gain(&data, HEXBLAST, "", 15, &[INFLICTS]) - 1.50).abs() < 1e-9);
}

#[test]
fn stated_stacks_do_nothing_for_a_character_that_cannot_inflict_withered() {
    let data = data();
    assert!((gain(&data, HEXBLAST, "", 10, &[]) - 1.0).abs() < 1e-9);
}

/// The chance belongs to the minions, and this character has none.
#[test]
fn a_chance_for_minions_to_inflict_withered_needs_minions() {
    let data = data();
    let minions_only = ["Minions have 10% chance to inflict Withered on Hit"];
    assert!((gain(&data, HEXBLAST, "", 10, &minions_only) - 1.0).abs() < 1e-9);
}

/// Any of the character's skills can put the stacks on the enemy the
/// calculated skill hits.
#[test]
fn another_skill_of_the_build_can_inflict_the_withered() {
    let data = legacy_data();
    assert!((gain(&data, HEXBLAST, WITHERING_PRESENCE, 10, &[]) - 1.50).abs() < 1e-9);
}

/// "Spells have a 25% chance to inflict Withered" is about the spells.
#[test]
fn a_chance_for_spells_counts_for_a_spell() {
    let data = legacy_data();
    let spells = ["Spells have a 25% chance to inflict Withered for 4 seconds on Hit"];
    assert!((gain(&data, HEXBLAST, "", 10, &spells) - 1.50).abs() < 1e-9);
}

#[test]
fn withered_changes_chaos_damage_only() {
    let data = data();
    assert!((gain(&data, FIREBALL, "", 10, &[INFLICTS]) - 1.0).abs() < 1e-9);
    let mut modern = data.clone();
    std::sync::Arc::make_mut(&mut modern.constants).poe_1_0_enemy_rules = true;
    for skill in [HEXBLAST, FIREBALL] {
        assert!((gain(&modern, skill, "", 10, &[INFLICTS]) - 1.0).abs() < 1e-9);
    }
}

pub(super) const BLACKFLAME_OLD_LINE: &str =
    "Withered you inflict also increases Fire Damage taken";
pub(super) const WITHERING_DISINTEGRATION_LINE: &str =
    "Withered you inflict also increases Chaos Hit Damage Taken";

pub(super) fn blackflame_build(
    text: &str,
    source: Option<&str>,
    equipped: bool,
    stacks: u32,
) -> Build {
    let source = source.unwrap_or(WITHERING_PRESENCE);
    let active = if equipped { 1 } else { 2 };
    // Use the actual affix without the ring's unrelated Ignite-to-Chaos line.
    parse_build(&format!(
        r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true">{FIREBALL}</Skill><Skill enabled="true">{source}</Skill></Skills>
<Items activeItemSet="{active}"><Item id="1">Rarity: UNIQUE
Blackflame
Amethyst Ring
Implicits: 0
{text}
</Item><ItemSet id="1"><Slot name="Ring 1" itemId="1"/></ItemSet><ItemSet id="2"/></Items>
<Config><Input name="multiplierWitheredStackCount" number="{stacks}"/></Config>
</PathOfBuilding2>"#
    ))
    .unwrap()
}

#[test]
fn blackflame_extends_only_player_inflicted_withered_to_fire_hits_in_1_0() {
    let old = BLACKFLAME_OLD_LINE;
    const NEW_LINE: &str = "Withered you inflict also increases Fire Hit damage taken by enemies";
    // Withering Touch can support the warrior's attack, not the summoning skill itself.
    const MINION_ONLY: &str = r#"<Gem skillId="SummonSkeletalWarriorsPlayer" level="20" enabled="true"/><Gem gemId="Metadata/Items/Gems/SupportGemWitheringTouch" skillId="SupportWitheringTouchPlayer" level="1" enabled="true"/>"#;
    let mut snapshot = data().clone();
    for (modern, equipped, source, effective, text, hit, ignite) in [
        (true, true, None, true, old, 1.5, 1.5),
        (true, true, None, true, NEW_LINE, 1.5, 1.5),
        (true, false, None, true, old, 1.0, 1.5),
        (true, true, Some(MINION_ONLY), true, old, 1.0, 1.5),
        (true, true, Some(""), true, old, 1.0, 1.0),
        (true, true, None, false, old, 1.0, 1.0),
        (false, true, None, true, old, 1.0, 1.0),
    ] {
        std::sync::Arc::make_mut(&mut snapshot.constants).poe_1_0_enemy_rules = modern;
        let run = |stacks| {
            let build = blackflame_build(text, source, equipped, stacks);
            let session = calculate_with_data_session(
                &build,
                &snapshot,
                &DataOrchestratorOptions {
                    mode_effective: effective,
                    extra_modifier_texts: vec![
                        "100% chance to Ignite".into(),
                        "Minions gain 20% of Physical Damage as Chaos Damage".into(),
                    ],
                    ..Default::default()
                },
            )
            .unwrap();
            assert!(
                !session
                    .unsupported_modifier_texts()
                    .iter()
                    .any(|line| line == text)
            );
            assert_eq!(
                session
                    .hit_mitigation_mods(0, &[DamageType::Fire])
                    .iter()
                    .flat_map(|(_, lines)| &lines.taken)
                    .any(|line| line.active
                        && line.modifier.origin.as_ref().is_some_and(|origin| {
                            origin.source_id.id == "item.ring1.explicit"
                                && origin.raw_text.as_deref() == Some(text)
                        })),
                hit > 1.0 && stacks > 0
            );
            let output = session.output();
            assert!(output.dps > 0.0 && output.ignite_dps > 0.0);
            [output.dps, output.ignite_dps]
        };
        let base = run(0);
        let withered = run(10);
        for (index, expected) in [hit, ignite].into_iter().enumerate() {
            assert!(
                (withered[index] / base[index] - expected).abs() < 1e-8,
                "modern={modern} equipped={equipped} source={source:?} effective={effective} index={index}: {base:?} -> {withered:?} (expected ×{expected})"
            );
        }
    }
}

#[test]
fn withering_disintegration_extends_player_inflicted_withered_to_chaos_hits_in_1_0() {
    let mut modern = data().clone();
    std::sync::Arc::make_mut(&mut modern.constants).poe_1_0_enemy_rules = true;
    assert!((gain(&modern, HEXBLAST, WITHERING_PRESENCE, 10, &[]) - 1.0).abs() < 1e-9);
    assert!(
        (gain(
            &modern,
            HEXBLAST,
            WITHERING_PRESENCE,
            10,
            &[WITHERING_DISINTEGRATION_LINE],
        ) - 1.50)
            .abs()
            < 1e-9
    );
}

/// 20% increased magnitude makes a stack 6%; 10% leaves it at a whole 5%.
#[test]
fn withered_magnitude_scales_each_stack() {
    let data = legacy_data();
    let with = |magnitude: &str| gain(&data, HEXBLAST, "", 10, &[INFLICTS, magnitude]);
    assert!((with("20% increased Withered Magnitude") - 1.60).abs() < 1e-9);
    assert!((with("10% increased Withered Magnitude") - 1.50).abs() < 1e-9);
}
