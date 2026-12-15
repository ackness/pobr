use pobr_build::{Build, DataOrchestratorOptions, calculate_with_data_session, parse_build};
use pobr_data::modifier::ModType;
use pobr_rules::session::CompletedCalculationSession;

const NON_INSTANT_USE: &str = "Non-Instant Skills with Cooldowns have +1 Cooldown Use";

fn build(skill: &str, weapon: &str, selected: u32, nodes: &str) -> Build {
    parse_build(&format!(
        r#"<PathOfBuilding2>
<Build level="80" className="Shadow" ascendClassName="Infiltrator" mainSocketGroup="1"/>
<Skills><Skill enabled="true" mainActiveSkill="{selected}"><Gem skillId="{skill}" level="1" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
{weapon}
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes="{nodes}"/></Tree>
</PathOfBuilding2>"#
    ))
    .unwrap()
}

fn calculate(build: &Build, lines: &[&str]) -> CompletedCalculationSession {
    calculate_with_data_session(
        build,
        crate::test_data(),
        &DataOrchestratorOptions {
            extra_modifier_texts: lines.iter().map(|line| (*line).to_owned()).collect(),
            ..Default::default()
        },
    )
    .unwrap()
}

#[test]
fn extra_cooldown_stock_requires_a_non_instant_cooldown_skill() {
    // Frost Bomb's level 1 DAT row has a 6000 ms cooldown and one use.
    let frost_bomb = build("FrostBombPlayer", "Wooden Club", 1, "");
    let base = calculate(&frost_bomb, &[]);
    let extra = calculate(&frost_bomb, &[NON_INSTANT_USE]);
    assert_eq!(base.output().cooldown_stored_uses, 1);
    assert_eq!(extra.output().cooldown_stored_uses, 2);
    assert_eq!(extra.output().cooldown, 6.0);
    assert!(base.output().cooldown > extra.output().cooldown);
    assert!((extra.output().action_rate - 1.0 / 6.0).abs() < 1e-8);

    // Emergency Reload has the Instant type. Spark has no cooldown to store.
    for (skill, weapon, uses) in [
        ("EmergencyReloadPlayer", "Makeshift Crossbow", 1),
        ("SparkPlayer", "Wooden Club", 0),
    ] {
        let build = build(skill, weapon, 1, "");
        let base = calculate(&build, &[]);
        let extra = calculate(&build, &[NON_INSTANT_USE]);
        assert_eq!(extra.output().cooldown_stored_uses, uses, "{skill}");
        assert_eq!(extra.output().cooldown, base.output().cooldown, "{skill}");
    }
}

#[test]
fn trap_cooldown_stock_belongs_to_the_placement_action() {
    // Engineering Enigma (53287) adds a use to the ThrowsTrap effect. Freezing
    // Trap starts at two uses; Expert Planning (58418) can grant another.
    let run = |selected, nodes| {
        calculate(
            &build("FreezingTrapThrowPlayer", "Basket Trap", selected, nodes),
            &[],
        )
    };
    let base = run(3, "");
    let engineering = run(3, "53287");
    let both = run(3, "53287,58418");
    assert_eq!(base.output().cooldown_stored_uses, 2);
    assert_eq!(engineering.output().cooldown_stored_uses, 3);
    assert_eq!(engineering.output().cooldown, base.output().cooldown);
    assert_eq!(both.output().cooldown_stored_uses, 4);
    assert!((both.output().cooldown - 6.0 / 1.3).abs() < 1e-8);

    let payload = run(1, "53287");
    assert_eq!(payload.output().cooldown_stored_uses, 0);
    assert_eq!(
        payload
            .mod_db()
            .sum_by_name(ModType::Base, payload.config(), &["AdditionalCooldownUses"],),
        0.0,
    );
}

#[test]
fn spell_total_cast_time_adds_seconds_after_speed() {
    // UniqueTotalCastTime1 supplies total_cast_time_+_ms = 100. Spark's
    // cast starts at 700 ms and is shortened by the cast speed in both cases.
    let spark = build("SparkPlayer", "Wooden Club", 1, "");
    let cast_speed = "100% increased Cast Speed";
    let penalty = "Spells have +0.1 seconds to Total Cast Time";
    let base = calculate(&spark, &[cast_speed]);
    let extra = calculate(&spark, &[cast_speed, penalty]);
    let added_time = extra.output().action_rate.recip() - base.output().action_rate.recip();
    assert!((added_time - 0.1).abs() < 1e-8, "{added_time}");

    let attack = build("RollingSlamPlayer", "Wooden Club", 1, "");
    let base = calculate(&attack, &[]);
    let extra = calculate(&attack, &[penalty]);
    assert!(base.output().action_rate > 0.0);
    assert_eq!(extra.output().action_rate, base.output().action_rate);
}
