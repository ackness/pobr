use pobr_build::{
    Build, DataOrchestratorOptions, SessionDetailExt, SocketGroup, calculate_with_data_session,
    extract_display_values,
};
use pobr_data::passive_tree::NodeId;
use pobr_rules::session::CompletedCalculationSession;

const SHADE_LIFE_AFFIX: &str = "Shades have 13% increased maximum Life";

fn calculate(
    skill: &str,
    level: u32,
    support: Option<&str>,
    passive: bool,
    affixes: &[&str],
) -> CompletedCalculationSession {
    let mut group = SocketGroup::new().with_gem_skill(skill, level);
    if let Some(support) = support {
        group = group.with_gem_skill(support, 1);
    }
    let mut build = Build::new().add_socket_group(group);
    if passive {
        // The game tree uses "[Shade|Shades] have 15% increased maximum Life".
        build.tree.allocated_nodes.push(NodeId(14715));
    }
    let result = calculate_with_data_session(
        &build,
        crate::test_data(),
        &DataOrchestratorOptions {
            extra_modifier_texts: affixes.iter().map(|line| (*line).into()).collect(),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        result.unsupported_modifier_texts().is_empty(),
        "{:?}",
        result.unsupported_modifier_texts()
    );
    result
}

#[test]
fn selected_shade_uses_its_skill_level_passive_and_support() {
    // The game stat set gives Shroud 25 base Shade Life at level 1 and
    // 1747 at level 20. Resilient Shades grants 50% more Shade Life.
    let level_one = calculate("ShroudPlayer", 1, None, false, &[]);
    let base = calculate("ShroudPlayer", 20, None, false, &[]);
    let increased = calculate("ShroudPlayer", 20, None, true, &[SHADE_LIFE_AFFIX]);
    let supported = calculate(
        "ShroudPlayer",
        20,
        Some("SupportResilientShadesPlayer"),
        true,
        &[SHADE_LIFE_AFFIX],
    );
    assert_eq!(level_one.output().shade_life, Some(25.0));
    assert_eq!(base.output().shade_life, Some(1747.0));
    assert_eq!(
        increased.output().shade_life,
        Some((1747.0_f64 * 1.28).round())
    );
    assert_eq!(
        extract_display_values(supported.output())
            .into_iter()
            .find(|stat| stat.id.as_str() == "ShadeLife")
            .unwrap()
            .value,
        (1747.0_f64 * 1.28 * 1.50).round()
    );
    let sources = supported.detail_sources("ShadeLife");
    let bonuses = sources
        .iter()
        .find(|group| group.name == "ShadeLife")
        .unwrap();
    assert_eq!(bonuses.totals.1, 28.0);
    assert_eq!(bonuses.totals.2, 1.50);
    assert_eq!(supported.output().life, base.output().life);
}

#[test]
fn shadow_assault_reports_shade_life_on_the_creating_effect() {
    let creator = calculate("ShadowAssaultPlayer", 20, None, false, &[SHADE_LIFE_AFFIX]);
    let stab = calculate(
        "ShadowAssaultShadeStabPlayer",
        20,
        None,
        false,
        &[SHADE_LIFE_AFFIX],
    );
    assert_eq!(
        creator.output().shade_life,
        Some((1533.0_f64 * 1.13).round())
    );
    assert_eq!(stab.output().shade_life, None);
}

#[test]
fn shade_life_does_not_change_minion_life() {
    let base = calculate("UnearthPlayer", 20, None, false, &[]);
    let increased = calculate("UnearthPlayer", 20, None, true, &[SHADE_LIFE_AFFIX]);
    assert!(
        extract_display_values(increased.output())
            .iter()
            .all(|stat| stat.id.as_str() != "ShadeLife")
    );
    assert!(base.output().minions[0].life > 0.0);
    assert_eq!(
        increased.output().minions[0].life,
        base.output().minions[0].life
    );
    assert_eq!(increased.output().life, base.output().life);
}
