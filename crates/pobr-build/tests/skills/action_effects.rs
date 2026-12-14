use pobr_build::{Build, DataOrchestratorOptions, calculate_with_data_session, parse_build};
use pobr_rules::rules::config_interpreter::ConfigInputValue;
use pobr_rules::session::CompletedCalculationSession;

fn fixture(skill: &str, nodes: &str, ordinal: u32) -> Build {
    let weapon = if skill.contains("Trap") {
        "Basket Trap"
    } else {
        "Felled Greatclub"
    };
    parse_build(&format!(r#"<PathOfBuilding2>
<Build level="80" className="Duelist" mainSocketGroup="1"/>
<Skills><Skill mainActiveSkill="{ordinal}" enabled="true"><Gem skillId="{skill}" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
{weapon}
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Tree activeSpec="1"><Spec nodes="{nodes}" treeVersion="1_0"/></Tree>
</PathOfBuilding2>"#)).unwrap()
}

fn run(build: &Build, lines: &[&str]) -> CompletedCalculationSession {
    calculate_with_data_session(
        build,
        crate::test_data(),
        &DataOrchestratorOptions {
            extra_modifier_texts: lines.iter().map(|line| line.to_string()).collect(),
            ..Default::default()
        },
    )
    .unwrap()
}

#[test]
fn warcry_and_presence_recovery_use_final_pools_without_leaking_into_regeneration() {
    let lines = [
        "50% increased maximum Life",
        "20% increased maximum Mana",
        "Recover 3% of your maximum Life when an Enemy dies in your Presence",
    ];
    let warcry = fixture("SeismicCryPlayer", "1169", 1);
    let session = run(&warcry, &lines);
    let out = session.output();
    assert_eq!(
        out.action_effects.warcry_life_recovery,
        (out.life * 0.02).floor()
    );
    assert_eq!(
        out.action_effects.warcry_mana_recovery,
        (out.mana * 0.02).floor()
    );
    assert_eq!(
        out.action_effects.presence_death_life_recovery,
        (out.life * 0.03).floor()
    );
    let control = run(&fixture("FireballPlayer", "1169", 1), &lines);
    assert_eq!(control.output().action_effects.warcry_life_recovery, 0.0);
    assert_eq!(control.output().life_regen, out.life_regen);
    let prohibited = run(&warcry, &["Cannot gain Life"]);
    assert_eq!(prohibited.output().action_effects.warcry_life_recovery, 0.0);
}

#[test]
fn planted_banner_uses_the_linked_glory_cost_and_the_reservation_never_refunds_it() {
    let mut banner = fixture(
        "WarBannerReservationPlayer",
        "53367,43791,62455,39210,47490",
        1,
    );
    let lines = [
        "Skills generate 5 Glory when you Warcry",
        "20% increased Glory generation for Banner Skills",
        "10% increased Glory generation",
    ];
    let result = run(&banner, &lines);
    let out = result.output();
    let effects = &out.action_effects;
    assert_eq!(effects.banner_life_recovery, (out.life * 0.08).floor());
    assert_eq!(effects.banner_mana_recovery, (out.mana * 0.08).floor());
    assert_eq!(effects.banner_linger, 2.0);
    assert_eq!(effects.banner_expiry_glory, 15.0);
    assert_eq!(effects.valour_per_glory_use, 40.0);
    assert_eq!(effects.glory_per_warcry, 6.5);
    assert_eq!(effects.glory_per_boosted_skill, 1.3);
    banner.socket_groups[0]
        .gem_skills
        .push(pobr_build::build::GemSkillRef {
            skill_id: "SupportDaressosPassionPlayer".into(),
            gem_level: 1,
            enabled: true,
            ..Default::default()
        });
    let linked = run(&banner, &lines);
    assert_eq!(linked.output().action_effects.banner_expiry_glory, 7.5);
    assert_eq!(linked.output().action_effects.valour_per_glory_use, 20.0);
    banner.socket_groups[0].main_active_skill = Some(2);
    let reserved = run(&banner, &lines);
    assert_eq!(reserved.output().action_effects.banner_expiry_glory, 0.0);
    assert_eq!(reserved.output().action_effects.banner_life_recovery, 0.0);
    assert_eq!(reserved.output().action_effects.glory_per_warcry, 0.0);
}

#[test]
fn boosted_hit_and_aggravate_chances_never_set_enemy_state() {
    let mut attack = fixture("SunderPlayer", "1718,16981,22200,52028", 1);
    let control = run(&attack, &[]);
    assert_eq!(
        control.output().action_effects.boosted_intimidate_chance,
        0.0
    );
    assert_eq!(
        control.output().action_effects.attack_aggravate_chance,
        10.0
    );
    attack.config.raw_inputs.values.insert(
        "conditionSkillIsBoosted".into(),
        ConfigInputValue::Bool(true),
    );
    let active = run(
        &attack,
        &["Boosted Skills have a 50% chance to Intimidate on hit"],
    );
    assert_eq!(
        active.output().action_effects.boosted_intimidate_chance,
        100.0
    );
    assert_eq!(
        active.output().action_effects.boosted_intimidate_magnitude,
        13.0
    );
    assert!(!active.config().condition("EnemyIntimidated"));
    assert!(!active.config().condition("EnemyBleedAggravated"));
    let spell = run(&fixture("FireballPlayer", "1718", 1), &[]);
    assert_eq!(spell.output().action_effects.attack_aggravate_chance, 0.0);
}

#[test]
fn trap_order_inherits_hazard_and_trap_chances_without_stacking_positions() {
    let lines = [
        "Hazards have 15% Surpassing Chance to Rearm",
        "Traps have 50% Surpassing Chance to Rearm",
    ];
    let run_for = |id, n| run(&fixture(id, "37688,55114", n), &lines);
    let trap = run_for("FreezingTrapThrowPlayer", 1);
    let v = &trap.output().action_effects;
    // Specialty Sapper adds another 10% to Hazards.
    assert_eq!(v.rearm_chance, 75.0);
    assert_eq!(
        [
            v.first_stealth_trap_rearm_chance,
            v.second_stealth_trap_rearm_chance,
            v.third_stealth_trap_rearm_chance
        ],
        [85.0, 95.0, 115.0]
    );
    let hazard = run_for("ConductiveRunesPlayer", 1);
    assert_eq!(hazard.output().action_effects.rearm_chance, 25.0);
    assert_eq!(
        hazard
            .output()
            .action_effects
            .first_stealth_trap_rearm_chance,
        0.0
    );
    assert_eq!(
        hazard.output().action_effects.additional_hazard_freeze_uses,
        1.0
    );
    assert_eq!(
        hazard
            .output()
            .action_effects
            .additional_hazard_electrocute_uses,
        1.0
    );
    let payload = run_for("FreezingTrapThrowPlayer", 2);
    assert_eq!(payload.output().action_effects.rearm_chance, 0.0);
    assert_eq!(
        payload
            .output()
            .action_effects
            .third_stealth_trap_rearm_chance,
        0.0
    );
}

#[test]
fn spell_and_charge_chances_follow_the_selected_skill_without_granting_a_repeat() {
    let lines = [
        "50% chance to gain an additional random Charge when you gain a Charge",
        "Skills have 13% chance to not remove Charges but still count as consuming them",
    ];
    let fireball = run(&fixture("FireballPlayer", "10987", 1), &lines);
    let nova = run(&fixture("IceNovaPlayer", "10987", 1), &lines);
    let warcry = run(&fixture("SeismicCryPlayer", "10987", 1), &lines);
    let normal = run(&fixture("FireballPlayer", "", 1), &lines);
    assert_eq!(
        fireball.output().action_effects.extra_spell_repeat_chance,
        20.0
    );
    assert_eq!(
        fireball
            .output()
            .action_effects
            .cascadable_spell_echo_chance,
        0.0
    );
    assert_eq!(
        nova.output().action_effects.cascadable_spell_echo_chance,
        20.0
    );
    assert_eq!(
        warcry.output().action_effects.extra_spell_repeat_chance,
        0.0
    );
    assert_eq!(
        warcry.output().action_effects.charge_preservation_chance,
        13.0
    );
    assert_eq!(
        fireball.output().action_effects.charge_preservation_chance,
        0.0
    );
    assert_eq!(
        fireball.output().action_effects.extra_random_charge_chance,
        50.0
    );
    assert_eq!(fireball.output().repeats, normal.output().repeats);
    assert_eq!(fireball.output().dps, normal.output().dps);
}
