use pobr_build::{
    DataOrchestratorOptions, SessionDetailExt, calculate_with_data_session, extract_display_values,
    parse_build,
};
use pobr_rules::session::CompletedCalculationSession;

fn calculate(
    skill: &str,
    weapon: &str,
    (selected, stat_set): (u32, u32),
    nodes: &str,
    affixes: &[&str],
) -> CompletedCalculationSession {
    let build = parse_build(&format!(
        r#"<PathOfBuilding2>
<Build level="80" className="Shadow" ascendClassName="Infiltrator" mainSocketGroup="1"/>
<Skills><Skill enabled="true" mainActiveSkill="{selected}"><Gem skillId="{skill}" level="20" statSetIndex="{stat_set}" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
{weapon}
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes="{nodes}"/></Tree>
</PathOfBuilding2>"#
    ))
    .unwrap();
    calculate_with_data_session(
        &build,
        crate::test_data(),
        &DataOrchestratorOptions {
            extra_modifier_texts: affixes.iter().map(|line| (*line).into()).collect(),
            ..Default::default()
        },
    )
    .unwrap()
}

fn displayed(session: &CompletedCalculationSession, id: &str) -> Option<f64> {
    extract_display_values(session.output())
        .into_iter()
        .find(|stat| stat.id.as_str() == id)
        .map(|stat| stat.value)
}

#[test]
fn traps_share_the_character_limit_without_changing_cooldown_stock() {
    let run = |selected, nodes, lines| {
        calculate(
            "FreezingTrapThrowPlayer",
            "Basket Trap",
            (selected, 1),
            nodes,
            lines,
        )
    };
    // TrapBaseLimit comes from GameConstants.datc64 (5 in 1.0.0, 7 in 1.0.1+).
    // Clever Construction (63659) and a trap affix each add one.
    let base_limit = crate::test_data().constants.game().trap_base_limit;
    let base = run(3, "", &[]);
    let lines: &[&str] = &["+1 to Trap Limit"];
    let increased = run(3, "63659", lines);
    let payload = run(1, "63659", lines);
    assert_eq!(displayed(&base, "TrapLimit"), Some(base_limit));
    assert_eq!(displayed(&increased, "TrapLimit"), Some(base_limit + 2.0));
    assert_eq!(displayed(&payload, "TrapLimit"), Some(base_limit + 2.0));
    assert_eq!(
        increased.output().cooldown_stored_uses,
        base.output().cooldown_stored_uses
    );
    assert_eq!(increased.detail_sources("TrapLimit")[0].totals.0, 2.0);
}

#[test]
fn orb_limit_uses_the_selected_stat_set_and_keeps_cooldown_stock_separate() {
    // The Orb of Storms and Solar Orb stat sets each give a base cap of one.
    // Secrets of the Orb (52229) adds one to the cap of Orb skills.
    for (skill, stat_set) in [
        ("OrbOfStormsPlayer", 1),
        ("SolarOrbPlayer", 1),
        ("SolarOrbPlayer", 2),
    ] {
        let base = calculate(skill, "Wooden Club", (1, stat_set), "", &[]);
        let increased = calculate(skill, "Wooden Club", (1, stat_set), "52229", &[]);
        assert_eq!(
            displayed(&base, "OrbLimit"),
            Some(1.0),
            "{skill}/{stat_set}"
        );
        assert_eq!(
            displayed(&increased, "OrbLimit"),
            Some(2.0),
            "{skill}/{stat_set}"
        );
        assert_eq!(displayed(&increased, "AdditionalOrbLimit"), None);
        assert_eq!(increased.output().dps, base.output().dps);
    }

    let base = calculate("FrostBombPlayer", "Wooden Club", (1, 1), "", &[]);
    let increased = calculate("FrostBombPlayer", "Wooden Club", (1, 1), "52229", &[]);
    assert_eq!(displayed(&increased, "OrbLimit"), None);
    assert_eq!(displayed(&increased, "AdditionalOrbLimit"), Some(1.0));
    assert_eq!(base.output().cooldown_stored_uses, 1);
    assert_eq!(increased.output().cooldown_stored_uses, 1);

    let unrelated = calculate("SparkPlayer", "Wooden Club", (1, 1), "52229", &[]);
    assert_eq!(displayed(&unrelated, "OrbLimit"), None);
    assert_eq!(displayed(&unrelated, "AdditionalOrbLimit"), None);
}

#[test]
fn shades_report_shared_limit_and_lifetime_alongside_selected_shade_life() {
    let run = |skill, nodes, lines| calculate(skill, "Glass Shank", (1, 1), nodes, lines);
    // GameConstants gives 3 Shades and 6000 ms. Dissimulation adds one Shade
    // and 25% Life. Shade Duration (7207) adds 15% duration.
    let base = run("ShroudPlayer", "", &[]);
    let lines: &[&str] = &["12% increased Shade duration"];
    let increased = run("ShroudPlayer", "5207,7207", lines);
    assert_eq!(displayed(&base, "ShadeLimit"), Some(3.0));
    assert_eq!(displayed(&base, "ShadeDuration"), Some(6.0));
    assert_eq!(displayed(&increased, "ShadeLimit"), Some(4.0));
    assert_eq!(displayed(&increased, "ShadeDuration"), Some(7.62));
    assert_eq!(displayed(&increased, "ShadeLife"), Some(2184.0));
    assert_eq!(increased.detail_sources("ShadeDuration")[0].totals.1, 27.0);

    let follow_up = run("ShadowAssaultShadeStabPlayer", "5207,7207", lines);
    for stat in ["ShadeLimit", "ShadeDuration", "ShadeLife"] {
        assert_eq!(displayed(&follow_up, stat), None, "{stat}");
    }
}

#[test]
fn two_different_companions_is_a_character_allowance_that_does_not_stack() {
    let run = |nodes, lines| calculate("SparkPlayer", "Wooden Club", (1, 1), nodes, lines);
    let base = run("", &[]);
    let trusted_kinship = run("41861", &[]);
    let both = run("41861", &["You can have two Companions of different types"]);
    assert_eq!(displayed(&base, "DifferentCompanionAllowance"), None);
    assert_eq!(
        displayed(&trusted_kinship, "DifferentCompanionAllowance"),
        Some(2.0)
    );
    assert_eq!(displayed(&both, "DifferentCompanionAllowance"), Some(2.0));
    assert_eq!(
        both.detail_sources("DifferentCompanionAllowance")[0]
            .totals
            .0,
        2.0
    );
    assert_eq!(
        both.output().active_minion_limit,
        base.output().active_minion_limit
    );
    assert_eq!(both.output().spirit, base.output().spirit);
}
