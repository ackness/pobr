//! Skill DoT calculation from the current granted-effect rows.

use pobr_build::{Build, DataOrchestratorOptions, SocketGroup, calculate_with_data, parse_build};

#[test]
fn essence_drain_skill_dot_uses_swift_afflictions_more_multiplier() {
    let data = super::test_data();
    let build = parse_build(
        r#"<PathOfBuilding2>
<Build className="Sorceress" level="80" mainSocketGroup="1"/>
<Skills><Skill mainActiveSkill="1">
<Gem skillId="EssenceDrainPlayer" statSetIndex="2" level="14" quality="0"/>
<Gem skillId="SupportSwiftAfflictionPlayerTwo" level="1" quality="0"/>
</Skill></Skills></PathOfBuilding2>"#,
    )
    .expect("import Essence Drain");
    let options = DataOrchestratorOptions::default();
    let out =
        calculate_with_data(&build, data, &options).expect("calculate supported Essence Drain");
    let mut unsupported = build.clone();
    unsupported.socket_groups[0].gem_skills[1].enabled = false;
    let base =
        calculate_with_data(&unsupported, data, &options).expect("calculate plain Essence Drain");

    // Level 14 has 10218 base chaos damage per minute. Swift Affliction II grants 30% more DoT.
    let damage_per_second = 10218.0 / 60.0;
    assert!(
        (base.skill_total_dot - damage_per_second).abs() < 1e-6,
        "{}",
        base.skill_total_dot
    );
    assert!(
        (out.skill_total_dot - damage_per_second * 1.3).abs() < 1e-6,
        "{}",
        out.skill_total_dot
    );
    assert!((out.with_dot_dps - (out.dps + out.skill_total_dot)).abs() < 1e-6);
    assert!(out.total_dot_dps >= out.skill_total_dot);
}

#[test]
fn non_dot_build_keeps_skill_dot_neutral() {
    let build = Build::new().add_socket_group(SocketGroup::new().with_gem_skill("CometPlayer", 20));
    let out = calculate_with_data(
        &build,
        super::test_data(),
        &DataOrchestratorOptions::default(),
    )
    .expect("calculate Comet");
    assert!(out.dps > 0.0, "Comet must deal damage");
    assert_eq!(out.skill_dot_instance, 0.0);
    assert_eq!(out.skill_total_dot, 0.0);
    assert_eq!(out.with_dot_dps, 0.0);
    assert!((out.combined_dps - (out.dps + out.total_dot_dps)).abs() < 1e-6);
}
