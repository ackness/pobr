//! One curse used by two skill groups. "Debuffs of the same type do not
//! stack, and only the copy with the strongest effect applies": the enemy
//! has the stronger Despair, whichever group comes first.

use pobr_build::{
    Build, BuildData, DataOrchestratorOptions, calculate_with_data, calculate_with_data_session,
    display_value, parse_build,
};
use pobr_data::modifier::ModType;

const DESPAIR: &str = r#"<Gem gemId="Metadata/Items/Gems/SkillGemDespair" skillId="DespairPlayer" nameSpec="Despair" level="20" quality="0" enabled="true"/>"#;
const HEIGHTENED_CURSE: &str = r#"<Gem gemId="Metadata/Items/Gems/SupportGemHeightenedCurse" skillId="SupportCurseEffectPlayer" nameSpec="Heightened Curse" level="1" quality="0" enabled="true"/>"#;
const BLASPHEMY: &str = r#"<Gem skillId="SupportBlasphemyPlayer" level="20" enabled="true"/>"#;

/// Essence Drain's damage with the curse groups `groups` after it.
fn chaos_damage(data: &BuildData, groups: &[&str]) -> f64 {
    let groups: String = groups
        .iter()
        .map(|gems| format!(r#"<Skill enabled="true" mainActiveSkill="1">{gems}</Skill>"#))
        .collect();
    let xml = format!(
        r#"<PathOfBuilding2>
<Build level="80" className="Witch" ascendClassName="None" mainSocketGroup="1"/>
<Skills defaultGemLevel="20" activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" mainActiveSkill="1">
    <Gem gemId="Metadata/Items/Gems/SkillGemEssenceDrain" skillId="EssenceDrainPlayer" nameSpec="Essence Drain" level="20" quality="0" enabled="true"/>
  </Skill>
  {groups}
</SkillSet></Skills>
</PathOfBuilding2>"#
    );
    let build = parse_build(&xml).expect("parse synthetic build");
    let options = DataOrchestratorOptions::against_reference_enemy();
    calculate_with_data(&build, data, &options)
        .expect("calculate")
        .dps
}

#[test]
fn the_enemy_has_the_strongest_copy_of_a_curse() {
    let data = crate::test_data();
    let stronger = format!("{DESPAIR}{HEIGHTENED_CURSE}");
    let plain = chaos_damage(&data, &[DESPAIR]);
    let heightened = chaos_damage(&data, &[&stronger]);
    assert!(heightened > plain, "{heightened} vs {plain}");
    assert_eq!(chaos_damage(&data, &[DESPAIR, &stronger]), heightened);
    assert_eq!(chaos_damage(&data, &[&stronger, DESPAIR]), heightened);
}

const NEVER_EXPIRES: &str = "Curses you inflict have infinite Duration";
const HALF_EXPIRED: &str = "Your Curses have 20% increased Effect if 50% of Curse Duration expired";

fn elapsed_input(percent: u32) -> String {
    format!(r#"<Input name="multiplierCurseDurationExpiredOnEnemy" number="{percent}"/>"#)
}

fn effective_against_normal_enemy() -> DataOrchestratorOptions {
    DataOrchestratorOptions {
        mode_effective: true,
        enemy_tier: pobr_data::monster::EnemyTier::None,
        ..Default::default()
    }
}

fn chaos_resistance_from(
    session: &pobr_rules::session::CalculationSession,
    source_prefix: &str,
) -> f64 {
    session
        .enemy_mod_db()
        .named("ChaosResist")
        .filter(|m| {
            m.mod_type == ModType::Base
                && m.origin
                    .as_ref()
                    .is_some_and(|origin| origin.source_id.id.starts_with(source_prefix))
        })
        .filter_map(|m| m.value.as_number())
        .sum()
}

fn curse_duration_build(main_group: u32, nodes: &str, item_line: &str, config: &str) -> Build {
    let items = if item_line.is_empty() {
        String::new()
    } else {
        format!(
            r#"<Items activeItemSet="1"><Item id="1">Rarity: RARE
Test Garb
Assassin Garb
Implicits: 0
{item_line}
</Item><ItemSet id="1"><Slot name="Body Armour" itemId="1"/></ItemSet></Items>"#
        )
    };
    parse_build(&format!(
        r#"<PathOfBuilding2>
<Build level="80" className="Witch" ascendClassName="Lich" mainSocketGroup="{main_group}"/>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true"><Gem skillId="EssenceDrainPlayer" level="20" enabled="true"/></Skill>
  <Skill enabled="true">{DESPAIR}</Skill>
</SkillSet></Skills>
<Tree activeSpec="1"><Spec nodes="{nodes}"/></Tree>
{items}
<Config>{config}</Config>
</PathOfBuilding2>"#
    ))
    .unwrap()
}

#[test]
fn half_expired_curse_effect_follows_the_explicit_enemy_percentage() {
    let data = crate::test_data();
    let run = |nodes: &str, item_line: &str, input: &str, mode_effective| {
        let build = curse_duration_build(1, nodes, item_line, input);
        let options = DataOrchestratorOptions {
            mode_effective,
            ..effective_against_normal_enemy()
        };
        let session = calculate_with_data_session(&build, data, &options).unwrap();
        assert!(session.unsupported_modifier_texts().is_empty());
        (
            chaos_resistance_from(&session, "curse."),
            session.output().dps,
        )
    };
    let baseline = run("", "", "", true);
    // Level 20 Despair grants -49% chaos resistance. Scaling truncates -58.8 to -58.
    assert_eq!(baseline.0, -49.0);
    assert_eq!(run("21748", "", "", true), baseline);
    assert_eq!(run("21748", "", &elapsed_input(49), true), baseline);
    let boosted = run("21748", "", &elapsed_input(50), true);
    assert_eq!(boosted.0, -58.0);
    assert!(boosted.1 > baseline.1);
    assert_eq!(run("21748", "", &elapsed_input(99), true), boosted);
    assert_eq!(run("", HALF_EXPIRED, &elapsed_input(50), true), boosted);
    assert_eq!(run("59,21748", "", &elapsed_input(50), true), baseline);
    assert_eq!(
        run("21748", NEVER_EXPIRES, &elapsed_input(50), true),
        baseline
    );
    assert_eq!(run("21748", "", &elapsed_input(50), false).0, 0.0);

    let expired = elapsed_input(100);
    let mut unhexed = curse_duration_build(1, "21748", "", "");
    unhexed.socket_groups[1].enabled = false;
    let options = effective_against_normal_enemy();
    let no_curse = calculate_with_data(&unhexed, data, &options).unwrap();
    assert_eq!(run("21748", "", &expired, true), (0.0, no_curse.dps));
    assert_eq!(run("59,21748", "", &expired, true), baseline);
    assert_eq!(run("21748", NEVER_EXPIRES, &expired, true), baseline);

    let build = curse_duration_build(2, "21748", "", &elapsed_input(50));
    let selected = calculate_with_data_session(
        &build,
        data,
        &DataOrchestratorOptions::against_reference_enemy(),
    )
    .unwrap();
    assert_eq!(selected.output().curse_effect_mod, 1.2);
}

#[test]
fn party_curses_use_the_casters_elapsed_percentage() {
    use pobr_build::party::import_member;

    let data = crate::test_data();
    let send = |percent, nodes, support, saved| {
        let config = elapsed_input(percent);
        let xml = format!(
            r#"<PathOfBuilding2><Build level="80" className="Witch" ascendClassName="Lich"/>
<Skills><Skill enabled="true">{DESPAIR}{support}</Skill></Skills>
<Tree activeSpec="1"><Spec nodes="{nodes}"/></Tree>
<Config>{config}</Config>{saved}</PathOfBuilding2>"#
        );
        import_member(&pobr_build::encode_pob_code(&xml).unwrap(), data).unwrap()
    };
    let receive = |member, percent| {
        let mut build = curse_duration_build(1, "21748", "", &elapsed_input(percent));
        build.socket_groups[1].enabled = false;
        build.party.members.push(member);
        let session =
            calculate_with_data_session(&build, data, &effective_against_normal_enemy()).unwrap();
        chaos_resistance_from(&session, "party.")
    };
    assert_eq!(receive(send(75, "21748", "", ""), 0), -58.0);
    assert_eq!(receive(send(75, "21748", "", ""), 100), -58.0);
    assert_eq!(receive(send(0, "21748", "", ""), 75), -49.0);
    assert_eq!(receive(send(100, "59,21748", "", ""), 75), -49.0);
    let aura = receive(send(0, "21748", BLASPHEMY, ""), 0);
    assert!(aura < 0.0);
    assert_eq!(receive(send(100, "21748", BLASPHEMY, ""), 0), aura);

    let saved = r#"<Party><ExportedBuffs name="Curse">--- Curse Limit ---
2
Despair
100
false
-49|Skill:DespairPlayer|ChaosResist|BASE|-|-|type=GlobalEffect/effectType=Curse
---
Other Curse
100
false
-7|Skill:OtherCurse|FireResist|BASE|-|-|type=GlobalEffect/effectType=Curse
---</ExportedBuffs></Party>"#;
    let expired = send(100, "21748", "", saved);
    assert!(!expired.blocks["Curse"].contains("Despair"));
    assert!(expired.blocks["Curse"].starts_with("--- Curse Limit ---\n2\nOther Curse\n"));
    assert_eq!(receive(expired, 0), 0.0);

    // Replacing a sent curse also replaces the old tool's suffixed alias.
    let old = saved.replace("Despair\n100", "Despair_Debuff\n120");
    let active = send(0, "21748", "", &old);
    assert_eq!(receive(active.clone(), 75), -49.0);
    assert!(!active.blocks["Curse"].contains("Despair_Debuff"));
    assert!(active.blocks["Curse"].contains("Other Curse"));
    assert_eq!(receive(send(100, "21748", "", &old), 0), 0.0);
}

#[test]
fn permanent_curse_duration_uses_the_existing_json_representation() {
    use pobr_build::api::calculate::calculate_retained_build;
    use pobr_build::api::request::CalculateBuildRequest;

    let data = crate::test_data();
    let options = DataOrchestratorOptions::default();
    let plain = curse_duration_build(2, "", "", "");
    let finite = calculate_with_data(&plain, data, &options).unwrap();
    assert_eq!(display_value(&finite, "Duration"), 9.009);

    for (nodes, item) in [("59", ""), ("", NEVER_EXPIRES)] {
        let build = curse_duration_build(2, nodes, item, "");
        let response = calculate_retained_build(
            &build,
            data,
            || {
                Ok(Box::new(pobr_gamedata::GameData::new(
                    pobr_gamedata::current_data_dir(),
                )))
            },
            &CalculateBuildRequest {
                breakdowns: Some(vec!["Duration".into()]),
                ..Default::default()
            },
            &[],
            "test",
            str::to_owned,
        )
        .unwrap();
        let json: serde_json::Value = serde_json::from_str(&response).unwrap();
        let duration = json["stats"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == "Duration")
            .unwrap();
        assert_eq!(duration.get("value"), Some(&serde_json::Value::Null));
        let detail = &json["breakdowns"]["Duration"]["derived"]["inputs"][0];
        assert_eq!(detail["id"], "UnboundedCurseDuration");
        assert_eq!(detail.get("value"), Some(&serde_json::Value::Null));
        assert_eq!(json["unsupported_modifiers"], serde_json::json!([]));
    }

    let essence_drain = curse_duration_build(1, "59", NEVER_EXPIRES, "");
    let plain_essence_drain = curse_duration_build(1, "", "", "");
    let duration = |build| {
        display_value(
            &calculate_with_data(build, data, &options).unwrap(),
            "Duration",
        )
    };
    assert_eq!(duration(&essence_drain), duration(&plain_essence_drain));
}
