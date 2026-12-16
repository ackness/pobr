use pobr_build::{
    Build, DataOrchestratorOptions, SessionDetailExt, SocketGroup, calculate_with_data_session,
    extract_display_values, parse_build,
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

#[test]
fn shade_damage_scales_only_stat_sets_with_the_game_marker() {
    use pobr_data::prelude::DamageType;
    let run = |skill, nodes| {
        let build = parse_build(&format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Shadow" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="{skill}" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Glass Shank
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes="{nodes}"/></Tree>
</PathOfBuilding2>"#
        ))
        .unwrap();
        calculate_with_data_session(
            &build,
            crate::test_data(),
            &DataOrchestratorOptions::default(),
        )
        .unwrap()
    };
    // GrantedEffectStatSets gives apply_modifiers_to_damage_with_shades to
    // these explosions. Neither creating a Shade nor naming the attack Shade
    // Dash gives it that stat.
    for (skill, factor) in [
        ("ExplodeShadowIllusionPlayer", 1.36),
        ("ExplodeVoidIllusionPlayer", 1.36),
        ("TriggeredVolatileShadesExplosionPlayer", 1.36),
        ("ShadowAssaultPlayer", 1.0),
        ("ShadowAssaultShadeStabPlayer", 1.0),
    ] {
        let plain = run(skill, "");
        let base = plain.output().average_damage;
        let allocated = run(skill, "1022,17236,64705").output().average_damage;
        // PassiveSkills 36776 and https://poe2db.tw/us/Spectral_Shade:
        // the Shade converts 100% of its physical damage to chaos.
        let spectral = run(skill, "36776");
        let hit = |out: &pobr_calc::calc::OutputTable, kind| {
            out.damage_components
                .iter()
                .filter(|part| part.damage_type == kind)
                .map(|part| part.avg())
                .sum::<f64>()
        };
        let physical = hit(plain.output(), DamageType::Physical);
        assert!(physical > 0.0, "{skill}");
        if factor > 1.0 {
            assert_eq!(hit(spectral.output(), DamageType::Physical), 0.0, "{skill}");
            assert_eq!(
                hit(spectral.output(), DamageType::Chaos),
                physical,
                "{skill}"
            );
        } else {
            assert_eq!(
                spectral.output().damage_components,
                plain.output().damage_components
            );
        }
        assert!(base > 0.0, "{skill}");
        assert!(
            (allocated / base - factor).abs() < 1e-9,
            "{skill}: {base} -> {allocated}"
        );
    }
}

#[test]
fn perfect_crime_uses_only_the_configured_remaining_life_of_one_shade() {
    let data = crate::test_data();
    const DISABLED_SCAPEGOAT: &str = r#"<Skill enabled="false" source="Tree:1226"><Gem skillId="ScapegoatPlayer" level="1" enabled="true"/></Skill>"#;
    let run_with_sources = |char_level: u32,
                            skill: &str,
                            level: u32,
                            nodes: &str,
                            remaining: Option<u32>,
                            linked: &str,
                            other_groups: &str,
                            weapon_xml: &str,
                            extra: &[&str]| {
        let input = remaining.map_or_else(String::new, |life| {
            format!(r#"<Input name="nearestShadeLife" number="{life}"/>"#)
        });
        let build = parse_build(&format!(
            r#"<PathOfBuilding2>
<Build level="{char_level}" className="Shadow" ascendClassName="Infiltrator" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="{skill}" level="{level}" enabled="true"/>{linked}</Skill>{other_groups}</Skills>
{weapon_xml}
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes="{nodes}"/></Tree>
<Config>{input}</Config>
</PathOfBuilding2>"#
        ))
        .unwrap();
        calculate_with_data_session(
            &build,
            data,
            &DataOrchestratorOptions {
                extra_modifier_texts: extra.iter().map(|line| (*line).into()).collect(),
                ..Default::default()
            },
        )
        .unwrap()
    };
    let dagger = r#"<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Glass Shank
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>"#;
    let run_isolated = |skill, level, nodes, remaining, linked, other_groups| {
        let groups = format!("{DISABLED_SCAPEGOAT}{other_groups}");
        run_with_sources(
            80,
            skill,
            level,
            nodes,
            remaining,
            linked,
            &groups,
            dagger,
            &[],
        )
    };
    let run = |skill, level, nodes, remaining| run_isolated(skill, level, nodes, remaining, "", "");
    // Shroud's level-one stat set supplies 25 maximum Shade Life
    // (`ShroudPlayer` level 1 `skill_shade_base_maximum_life = 25`). Perfect
    // Crime (PassiveSkills 1226) grants a 20% share, capped at the strongest
    // available Shade source's maximum Life. Here Scapegoat is explicitly
    // disabled so only listed gem sources participate.
    let baseline = run("ShroudPlayer", 1, "", None);
    let max_hit = baseline.output().physical_max_hit;
    for (nodes, remaining, extra_hit) in [
        ("1226", None, 0.0),
        ("1226", Some(0), 0.0),
        ("", Some(10), 0.0),
        ("1226", Some(10), 10.0),
        ("1226", Some(999), 25.0),
    ] {
        let result = run("ShroudPlayer", 1, nodes, remaining);
        assert_eq!(result.output().shade_life, Some(25.0));
        assert_eq!(result.output().life, baseline.output().life);
        assert_eq!(result.output().physical_max_hit, max_hit + extra_hit);
    }
    // At level 20 (1747 maximum Shade Life), the 20% share is the limit.
    let funded = run("ShroudPlayer", 20, "1226", Some(1000));
    assert_eq!(funded.output().physical_max_hit, (max_hit / 0.8).round());

    // Level 20 Shadow Assault can supply 500 remaining Life while the selected
    // level 1 Shroud still shows 25. Either socket group arrangement is valid.
    let assault = r#"<Gem skillId="ShadowAssaultPlayer" level="20" enabled="true"/>"#;
    let second_group = format!(r#"<Skill enabled="true">{assault}</Skill>"#);
    for (linked, groups) in [(assault, ""), ("", second_group.as_str())] {
        let mixed = run_isolated("ShroudPlayer", 1, "1226", Some(500), linked, groups);
        assert_eq!(mixed.output().shade_life, Some(25.0));
        assert_eq!(mixed.output().physical_max_hit, (max_hit / 0.8).round());
    }
    let disabled_group = format!(r#"<Skill enabled="false">{assault}</Skill>"#);
    let disabled = run_isolated("ShroudPlayer", 1, "1226", Some(500), "", &disabled_group);
    assert_eq!(disabled.output().physical_max_hit, max_hit + 25.0);

    // Resilient Shades belongs to the source it supports. It can put a
    // different source above the selected one without changing the sidebar.
    let supported_group = r#"<Skill enabled="true"><Gem skillId="ShadowAssaultPlayer" level="1" enabled="true"/><Gem skillId="SupportResilientShadesPlayer" level="1" enabled="true"/></Skill>"#;
    let supported = run_isolated("ShroudPlayer", 1, "1226", Some(500), "", supported_group);
    assert_eq!(supported.output().shade_life, Some(25.0));
    assert_eq!(supported.output().physical_max_hit, max_hit + 30.0);

    // Passive-granted Shade source: PassiveSkills 1226 (Perfect Crime) grants
    // `Scapegoat` (`SkillGemAscendancyScapegoat` -> `CreateShadeScapegoatPlayer`,
    // `skill_shade_base_maximum_life` = 25 at L1 [char L1], 1433 at L18 [char L80]).
    // Even without an explicit `Tree:1226` socket group, Scapegoat caps the pool.
    let lvl1_base = run_with_sources(
        1,
        "SparkPlayer",
        1,
        "",
        None,
        "",
        "",
        dagger,
        &["+200 to maximum Life"],
    );
    let lvl1_scapegoat = run_with_sources(
        1,
        "SparkPlayer",
        1,
        "1226",
        Some(999),
        "",
        "",
        dagger,
        &["+200 to maximum Life"],
    );
    assert_eq!(lvl1_scapegoat.output().shade_life, None);
    assert_eq!(
        lvl1_scapegoat.output().physical_max_hit,
        lvl1_base.output().physical_max_hit + 25.0
    );
    let lvl80_scapegoat =
        run_with_sources(80, "SparkPlayer", 20, "1226", Some(50), "", "", dagger, &[]);
    assert_eq!(lvl80_scapegoat.output().shade_life, None);
    assert_eq!(lvl80_scapegoat.output().physical_max_hit, max_hit + 50.0);
    let lvl80_high_life_base = run_with_sources(
        80,
        "SparkPlayer",
        20,
        "",
        None,
        "",
        "",
        dagger,
        &["+10000 to maximum Life"],
    );
    let lvl80_overcap = run_with_sources(
        80,
        "SparkPlayer",
        20,
        "1226",
        Some(99_999),
        "",
        "",
        dagger,
        &["+10000 to maximum Life"],
    );
    // At char level 80, Scapegoat is gem level 18 (`skill_shade_base_maximum_life = 1433`).
    // With 10000+ Life, 20% of MaxHit exceeds 1433, so Scapegoat's 1433 cap binds.
    assert_eq!(
        lvl80_overcap.output().physical_max_hit,
        lvl80_high_life_base.output().physical_max_hit + 1433.0
    );

    // Item-granted Shade source (`Grants Skill: Level 1 Shroud` on a Dagger)
    // is synthesized in stage 0 and supplies the 25-Life cap without a gem group.
    let granting_dagger = r#"<Items activeItemSet="1"><Item id="1">Rarity: RARE
Shade Fang
Glass Shank
Implicits: 0
Grants Skill: Level 1 Shroud
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>"#;
    let perfect_crime_line =
        "20% of Damage from Hits is taken from your nearest Shade's Life before you";
    let item_granted = run_with_sources(
        80,
        "SparkPlayer",
        20,
        "",
        Some(999),
        "",
        "",
        granting_dagger,
        &[perfect_crime_line],
    );
    assert_eq!(item_granted.output().shade_life, None);
    assert_eq!(item_granted.output().physical_max_hit, max_hit + 25.0);

    // When no available Shade-creating skill exists (Scapegoat explicitly disabled,
    // no Shade gem/item/passive, or weapon restriction unmet), NearestShadeLife
    // must cap to 0 and record a diagnostic rather than inflating MaxHit unbounded.
    let disabled_source = run("SparkPlayer", 20, "1226", Some(50));
    assert_eq!(disabled_source.output().shade_life, None);
    assert_eq!(disabled_source.output().physical_max_hit, max_hit);
    assert!(
        disabled_source
            .unsupported_modifier_texts()
            .iter()
            .any(|msg| msg.contains("NearestShadeLife") && msg.contains("Shade-creating")),
        "missing Shade source must emit a diagnostic: {:?}",
        disabled_source.unsupported_modifier_texts()
    );

    let no_source_anywhere = run_with_sources(
        80,
        "SparkPlayer",
        20,
        "",
        Some(5000),
        "",
        "",
        dagger,
        &[perfect_crime_line],
    );
    assert_eq!(no_source_anywhere.output().physical_max_hit, max_hit);
    assert!(
        no_source_anywhere
            .unsupported_modifier_texts()
            .iter()
            .any(|msg| msg.contains("NearestShadeLife")),
        "{:?}",
        no_source_anywhere.unsupported_modifier_texts()
    );

    // Shroud requires a Dagger (`weapon_restrictions = ["Dagger"]`). Without one,
    // it cannot create a Shade and cannot supply a cap.
    let unarmed = r#"<Items activeItemSet="1"><ItemSet id="1"/></Items>"#;
    let unmet_weapon = run_with_sources(
        80,
        "ShroudPlayer",
        20,
        "",
        Some(500),
        "",
        "",
        unarmed,
        &[perfect_crime_line],
    );
    assert_eq!(unmet_weapon.output().physical_max_hit, max_hit);
    assert!(
        unmet_weapon
            .unsupported_modifier_texts()
            .iter()
            .any(|msg| msg.contains("NearestShadeLife")),
        "{:?}",
        unmet_weapon.unsupported_modifier_texts()
    );
}
