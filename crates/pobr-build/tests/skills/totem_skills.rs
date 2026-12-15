//! Skills a totem uses.
//!
//! A spell socketed in the Spell Totem gem is cast by the totem: the support
//! half of the gem adds the game's `UsedByTotem` type to it. What a line says
//! of totems is then said of that skill: "Spells Cast by Totems have 20%
//! increased Cast Speed", "25% increased Totem Damage". The same lines say
//! nothing of a spell the character casts.

use pobr_build::SessionDetailExt;
#[path = "dark_effigy.rs"]
mod dark_effigy;

use pobr_build::{
    Build, BuildData, DataOrchestratorOptions, calculate_with_data, diagnose, parse_build,
};

use crate::test_data as data;

const SPELL_TOTEM: &str = r#"<Gem gemId="Metadata/Items/Gems/SkillGemSpellTotem" skillId="SummonMetaTotemSpellTotemPlayer" nameSpec="Spell Totem" variantId="MetaSpellTotem" enabled="true" level="20" quality="0"/>"#;

/// "Spells Cast by Totems have 20% increased Cast Speed" and "Attacks used by
/// Totems have 20% increased Attack Speed", as stats of a support.
const URGENT_TOTEMS: &str = r#"<Gem gemId="Metadata/Items/Gem/SupportGemAncestralUrgencyThree" skillId="SupportUrgentTotemsPlayerThree" nameSpec="Urgent Totems III" variantId="UrgentTotemsSupportThree" enabled="true" level="1" quality="0"/>"#;

/// Grim Pillars with `supports` in its group: cast by a Spell Totem when
/// `in_totem`, otherwise by the character.
fn build(in_totem: bool, supports: &str) -> Build {
    build_with(in_totem, supports, "")
}

/// The same build with `config` as the content of its `<Config>`.
fn build_with(in_totem: bool, supports: &str, config: &str) -> Build {
    let (totem, main) = if in_totem { (SPELL_TOTEM, 2) } else { ("", 1) };
    let xml = format!(
        r#"<PathOfBuilding2>
<Build level="80" className="Sorceress" ascendClassName="None" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec nodes="" treeVersion="0_5"/></Tree>
<Skills defaultGemLevel="20" activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" mainActiveSkill="{main}">
    {totem}
    <Gem gemId="Metadata/Items/Gems/SkillGemGrimPillars" skillId="GrimPillarsPlayer" nameSpec="Grim Pillars" variantId="GrimPillars" enabled="true" level="20" quality="0"/>
    {supports}
  </Skill>
</SkillSet></Skills>
<Config>{config}</Config>
</PathOfBuilding2>"#
    );
    parse_build(&xml).expect("parse synthetic build")
}

/// `(uses per second, average hit)` of the build's Grim Pillars with `lines`
/// among the character's modifiers.
fn pillars(data: &BuildData, build: &Build, lines: &[&str]) -> (f64, f64) {
    let options = DataOrchestratorOptions {
        extra_modifier_texts: lines.iter().map(|line| line.to_string()).collect(),
        ..DataOrchestratorOptions::default()
    };
    let skill = diagnose(build, data, &options)
        .expect("diagnose")
        .main_skill
        .expect("a main skill");
    assert_eq!(skill.skill_id, "GrimPillarsPlayer");
    let output = calculate_with_data(build, data, &options).expect("calculate");
    assert!(output.action_rate > 0.0 && output.total_hit_avg > 0.0);
    (output.action_rate, output.total_hit_avg)
}

fn assert_ratio(value: f64, base: f64, expected: f64) {
    // Both reported rates are rounded to 9 decimals; dividing them can amplify
    // that quantization. Compare amounts within their combined rounding bound.
    assert!(
        (value - base * expected).abs() <= 0.5e-9 * (1.0 + expected.abs()) + 1e-12,
        "{value} / {base} = {}, expected {expected}",
        value / base
    );
}

#[test]
fn a_spell_totem_casts_its_spell_more_slowly_than_the_character() {
    let data = data();
    let (own_rate, own_hit) = pillars(&data, &build(false, ""), &[]);
    let (totem_rate, totem_hit) = pillars(&data, &build(true, ""), &[]);
    // `support_spell_totem_cast_speed_+%_final` of the gem's support half: -25.
    assert_ratio(totem_rate, own_rate, 0.75);
    assert_eq!(totem_hit, own_hit);
}

#[test]
fn cast_speed_of_spells_cast_by_totems_is_for_the_spell_a_totem_casts() {
    let data = data();
    let line = "Spells Cast by Totems have 20% increased Cast Speed";
    for in_totem in [true, false] {
        let build = build(in_totem, "");
        let (rate, hit) = pillars(&data, &build, &[]);
        let (with_line, hit_with_line) = pillars(&data, &build, &[line]);
        assert_ratio(with_line, rate, if in_totem { 1.2 } else { 1.0 });
        assert_eq!(hit_with_line, hit);
    }
}

#[test]
fn totem_damage_is_damage_of_the_skill_a_totem_uses() {
    let data = data();
    let line = "25% increased Totem Damage";
    for in_totem in [true, false] {
        let build = build(in_totem, "");
        let (rate, hit) = pillars(&data, &build, &[]);
        let (rate_with_line, with_line) = pillars(&data, &build, &[line]);
        assert_ratio(with_line, hit, if in_totem { 1.25 } else { 1.0 });
        assert_eq!(rate_with_line, rate);
    }
}

#[test]
fn urgent_totems_speeds_up_the_spell_the_totem_casts() {
    let data = data();
    let (rate, hit) = pillars(&data, &build(true, ""), &[]);
    let (urgent_rate, urgent_hit) = pillars(&data, &build(true, URGENT_TOTEMS), &[]);
    // `totem_skill_cast_speed_+%` of Urgent Totems III: 20.
    assert_ratio(urgent_rate, rate, 1.2);
    assert_eq!(urgent_hit, hit);
    // Its other half is for attacks; a spell gains the cast speed only, and
    // the line of a passive adds to it as increases do.
    let (both, _) = pillars(
        &data,
        &build(true, URGENT_TOTEMS),
        &["Spells Cast by Totems have 10% increased Cast Speed"],
    );
    assert_ratio(both, rate, 1.3);

    // The support applies to a totem's skill or to the skill that places the
    // totem, so it does nothing for a spell the character casts.
    let (own_rate, _) = pillars(&data, &build(false, ""), &[]);
    let (own_urgent_rate, _) = pillars(&data, &build(false, URGENT_TOTEMS), &[]);
    assert_eq!(own_urgent_rate, own_rate);
}

#[test]
fn spell_totem_additional_quality_uses_the_host_gem_and_configured_totem_count() {
    use pobr_data::passive_tree::NodeId;
    let data = data();
    for quality in [0, 20, 26, 40] {
        for count in [1, 4] {
            let config = format!(r#"<Input name="TotemsSummoned" number="{count}"/>"#);
            let mut host = build_with(true, "", &config);
            host.socket_groups[0].gem_skills[0].quality = quality;
            let (base_rate, base_hit) = pillars(data, &host, &[]);
            host.tree.allocated_nodes.push(NodeId(14429));
            let (rate, hit) = pillars(data, &host, &[]);
            // GrantedEffectQualityStats: 0.4% cast speed per summoned totem
            // per quality (truncated per quality), on SupportMetaTotemSpellTotemPlayer.
            assert_ratio(
                rate,
                base_rate,
                1.0 + (0.4 * f64::from(quality)).floor() * f64::from(count) / 100.0,
            );
            assert_eq!(hit, base_hit);

            let session =
                pobr_build::calculate_with_data_session(&host, data, &Default::default()).unwrap();
            let quality_mods: Vec<_> = session
                .mods_named("CastSpeed")
                .into_iter()
                .filter(|modifier| {
                    modifier.origin.as_ref().is_some_and(|origin| {
                        origin
                            .source_id
                            .id
                            .ends_with("totems_spells_cast_speed_+%_per_active_totem")
                    })
                })
                .collect();
            assert_eq!(quality_mods.len(), usize::from(quality != 0));
            if let Some(modifier) = quality_mods.first() {
                let origin = modifier.origin.as_ref().unwrap();
                assert_eq!(
                    origin.source_id.kind,
                    pobr_data::source::SourceKind::GemQuality
                );
                assert_eq!(
                    origin.parent_source_id.as_ref().unwrap().kind,
                    pobr_data::source::SourceKind::SupportGem
                );
                assert!(
                    origin
                        .source_id
                        .id
                        .starts_with(&format!("gem.SupportMetaTotemSpellTotemPlayer.q{quality}."))
                );
            }
        }
    }
    // A host in another group, or disabled, cannot turn self-cast into a
    // totem skill or leak its quality onto the character's spell.
    let own = build(false, "");
    let (own_rate, own_hit) = pillars(data, &own, &[]);
    let mut elsewhere = own.clone();
    elsewhere.tree.allocated_nodes.push(NodeId(14429));
    elsewhere
        .socket_groups
        .push(pobr_build::SocketGroup::new().with_gem_skill_quality(
            "SummonMetaTotemSpellTotemPlayer",
            20,
            40,
        ));
    assert_eq!(pillars(data, &elsewhere, &[]), (own_rate, own_hit));
    let mut disabled = build(true, "");
    disabled.tree.allocated_nodes.push(NodeId(14429));
    disabled.socket_groups[0].gem_skills[0].quality = 40;
    disabled.socket_groups[0].gem_skills[0].enabled = false;
    disabled.socket_groups[0].main_active_skill = Some(1);
    assert_eq!(pillars(data, &disabled, &[]), (own_rate, own_hit));

    // The support half receives effective quality, including global bonuses.
    let mut boosted = build(true, "");
    boosted.socket_groups[0].gem_skills[0].quality = 20;
    boosted.tree.allocated_nodes.push(NodeId(14429));
    let (q20, _) = pillars(data, &boosted, &[]);
    let (q26, _) = pillars(data, &boosted, &["+6% to Quality of all Skills"]);
    assert_ratio(q26, q20, 1.10 / 1.08);
}

/// For a totem to be using a skill the character has summoned it.
#[test]
fn a_totem_in_use_has_been_summoned() {
    let data = data();
    let recently = "12% increased Cast Speed if you've summoned a Totem Recently";
    let per_totem = "Spells Cast by Totems have 3% increased Cast Speed per Summoned Totem";
    for in_totem in [true, false] {
        let build = build(in_totem, "");
        let (rate, _) = pillars(&data, &build, &[]);
        let (after_summoning, _) = pillars(&data, &build, &[recently]);
        assert_ratio(after_summoning, rate, if in_totem { 1.12 } else { 1.0 });
        // The totem casting the spell is one summoned totem.
        let (with_one, _) = pillars(&data, &build, &[per_totem]);
        assert_ratio(with_one, rate, if in_totem { 1.03 } else { 1.0 });
    }

    // How many more totems stand is the player's to say.
    let four = build_with(true, "", r#"<Input name="TotemsSummoned" number="4"/>"#);
    let (rate, _) = pillars(&data, &four, &[]);
    let (with_four, _) = pillars(&data, &four, &[per_totem]);
    assert_ratio(with_four, rate, 1.12);
}

/// A totem's cast is not the character's: "if you've Cast a Spell Recently"
/// says nothing while the totem does the casting.
#[test]
fn a_totems_cast_is_not_the_characters() {
    let data = data();
    let line = "20% increased Spell Damage if you've Cast a Spell Recently";
    for in_totem in [true, false] {
        let build = build(in_totem, "");
        let (_, hit) = pillars(&data, &build, &[]);
        let (_, with_line) = pillars(&data, &build, &[line]);
        assert_ratio(with_line, hit, if in_totem { 1.0 } else { 1.2 });
    }
}

#[test]
fn placement_reads_the_summoning_gems_cast_time() {
    let mut data = data().clone();
    std::sync::Arc::make_mut(&mut data.constants).poe_1_0_enemy_rules = false;
    assert_eq!(
        data.granted_effects["SummonMetaTotemSpellTotemPlayer"].cast_time,
        Some(500)
    );
    let options = DataOrchestratorOptions {
        extra_modifier_texts: vec![
            "100% increased Totem Placement speed".into(),
            "100% increased Cast Speed".into(),
        ],
        ..Default::default()
    };
    let output = calculate_with_data(&build(true, ""), &data, &options).unwrap();
    assert_eq!(output.total_totem_placement_time, 0.25);
    assert!(output.ward_cost > 0.0);
    assert_ratio(output.ward_per_second_cost, output.ward_cost, 4.0);
    let own = calculate_with_data(&build(false, ""), &data, &options).unwrap();
    assert_eq!(own.total_totem_placement_time, 0.0);
}

#[test]
fn the_player_pays_the_selected_totem_skill_at_its_own_use_rate_in_1_0() {
    let mut data = data().clone();
    std::sync::Arc::make_mut(&mut data.constants).poe_1_0_enemy_rules = true;
    let socketed = build(true, "");
    let mut placement = socketed.clone();
    placement.socket_groups[0].main_active_skill = Some(1);
    let calculate = |build, lines: &[&str]| {
        calculate_with_data(
            build,
            &data,
            &DataOrchestratorOptions {
                extra_modifier_texts: lines.iter().map(|line| line.to_string()).collect(),
                ..Default::default()
            },
        )
        .unwrap()
    };
    let placed = calculate(&placement, &[]);
    let used = calculate(&socketed, &[]);
    assert_eq!(placed.mana_cost, 0.0);
    assert!(used.ward_cost > 0.0);
    assert_eq!(placed.ward_cost, 0.0);
    assert_eq!(used.mana_cost, 0.0);
    assert_eq!(placed.mana_per_second_cost, 0.0);
    assert_ratio(used.ward_per_second_cost, used.ward_cost, used.action_rate);

    let speed = ["100% increased Totem Placement speed"];
    assert_eq!(calculate(&placement, &speed).mana_per_second_cost, 0.0);
    assert_eq!(
        calculate(&socketed, &speed).ward_per_second_cost,
        used.ward_per_second_cost
    );
    let cast_speed = ["100% increased Cast Speed"];
    let faster = calculate(&socketed, &cast_speed);
    assert!(faster.ward_per_second_cost > used.ward_per_second_cost);
    assert_ratio(
        faster.ward_per_second_cost,
        faster.ward_cost,
        faster.action_rate,
    );
}

#[test]
fn a_builtin_totem_skill_does_not_inherit_the_placement_cost_in_1_0() {
    let mut data = data().clone();
    std::sync::Arc::make_mut(&mut data.constants).poe_1_0_enemy_rules = true;
    if let Some(levels) = data.granted_effect_levels.get_mut("DarkEffigyPlayer") {
        for row in levels {
            row.cost_amounts = vec![99];
        }
    }
    let mut build = build(false, "");
    build.socket_groups[0] = pobr_build::SocketGroup::new().with_gem_skill("DarkEffigyPlayer", 20);
    let options = DataOrchestratorOptions::default();
    let placement = calculate_with_data(&build, &data, &options).unwrap();
    assert_eq!(placement.mana_cost, 99.0);
    build.socket_groups[0].main_active_skill = Some(2);
    let child = pobr_build::calculate_with_data_session(&build, &data, &options).unwrap();
    assert_eq!(child.output().mana_cost, 40.0);
    assert!(child.output().mana_cost != placement.mana_cost);
    assert!(!child.unsupported_modifier_texts().iter().any(|text| {
        text.starts_with("DarkEffigyProjectilePlayer: no separate resource cost data")
    }));
}

#[test]
fn totem_cost_efficiency_applies_to_used_by_totem_without_discounting_placement_or_self_cast() {
    let mut data = data().clone();
    std::sync::Arc::make_mut(&mut data.constants).poe_1_0_enemy_rules = true;

    let effigy_build = |active: usize| {
        let mut build = build(false, "");
        build.socket_groups[0] =
            pobr_build::SocketGroup::new().with_gem_skill("DarkEffigyPlayer", 20);
        build.socket_groups[0].main_active_skill = Some(active);
        build
    };
    let placement = effigy_build(1);
    let vile_effusion = effigy_build(2);
    let self_cast = {
        let mut build = build(false, "");
        build.socket_groups[0] =
            pobr_build::SocketGroup::new().with_gem_skill("FireballPlayer", 20);
        build
    };

    let run_cost = |b: &Build, lines: &[&str]| {
        let opts = DataOrchestratorOptions {
            extra_modifier_texts: lines.iter().map(|s| (*s).to_string()).collect(),
            ..Default::default()
        };
        let sess = pobr_build::calculate_with_data_session(b, &data, &opts).unwrap();
        assert!(sess.unsupported_modifier_texts().is_empty());
        sess.output().mana_cost
    };

    let place_base = run_cost(&placement, &[]);
    let child_base = run_cost(&vile_effusion, &[]);
    let fireball_base = run_cost(&self_cast, &[]);
    assert_eq!(place_base, 40.0);
    assert_eq!(child_base, 40.0);

    for (lines, expected_child) in [
        (
            vec!["30% increased Mana Cost Efficiency of Skills used by Totems"],
            40.0 / 1.3,
        ),
        (
            vec!["50% increased Cost Efficiency of Skills used by Totems"],
            40.0 / 1.5,
        ),
        (
            vec![
                "30% increased Mana Cost Efficiency of Skills used by Totems",
                "50% increased Cost Efficiency of Skills used by Totems",
            ],
            40.0 / 1.8,
        ),
    ] {
        assert_eq!(run_cost(&placement, &lines), place_base, "{lines:?}");
        let child_cost = run_cost(&vile_effusion, &lines);
        assert!(
            (child_cost - expected_child).abs() < 1e-6,
            "{lines:?}: got {child_cost}, expected {expected_child}"
        );
        assert_eq!(run_cost(&self_cast, &lines), fireball_base, "{lines:?}");
    }
}

/// The Spell Totem's defences: game `MinionGemLevelScaling` gives a level-20
/// gem a level-40 totem, `DefaultMonsterStats.AllyLife` at 40 is 2490, and
/// the `SpellTotem` monster's `MonsterVarieties.LifeMultiplier` is 100 (×1).
/// The gem's level-20 stats give `totem_elemental_resistance_%` 75 and
/// `totem_chaos_resistance_%` 35 on a 0% monster base, against the monster
/// maximum of 75.
#[test]
fn a_spell_totem_has_the_life_and_resistances_of_its_gem_level() {
    let data = data();
    let options = DataOrchestratorOptions {
        extra_modifier_texts: vec![
            "30% increased Totem Life".into(),
            "30% increased Totem Duration".into(),
        ],
        ..DataOrchestratorOptions::default()
    };
    let output = calculate_with_data(&build(true, ""), &data, &options).expect("calculate");
    assert_eq!(output.totem_life, (2490.0_f64 * 1.3).round());
    assert!((output.totem_duration_mod - 1.3).abs() < 1e-12);
    assert_eq!(output.totem_resist, [75.0, 75.0, 75.0, 35.0]);
    assert_eq!(output.totem_resist_total, [75.0, 75.0, 75.0, 35.0]);
    assert_eq!(output.missing_totem_resist, [0.0, 0.0, 0.0, 40.0]);

    let plain = calculate_with_data(&build(true, ""), &data, &DataOrchestratorOptions::default())
        .expect("calculate");
    assert_eq!(plain.totem_life, 2490.0);
    assert_eq!(plain.totem_duration_mod, 1.0);

    // The character's own Grim Pillars places no totem.
    let own = calculate_with_data(
        &build(false, ""),
        &data,
        &DataOrchestratorOptions::default(),
    )
    .expect("calculate");
    assert_eq!(own.totem_life, 0.0);
}

/// Each totem field's derived detail rebuilds the displayed value from its
/// inputs, and the totem's Life line reaches the totem's Life.
#[test]
fn totem_details_reconstruct_their_values() {
    let data = data();
    let options = DataOrchestratorOptions {
        extra_modifier_texts: vec![
            "30% increased Totem Life".into(),
            "10% reduced Totem Duration".into(),
        ],
        ..DataOrchestratorOptions::default()
    };
    let result = diagnose(&build(true, ""), &data, &options).expect("diagnose");
    let session = &result.session;
    let output = session.output();
    for (i, element) in ["Fire", "Cold", "Lightning", "Chaos"].iter().enumerate() {
        let total = session
            .derived_detail(&format!("Totem{element}ResistTotal"))
            .expect("total detail");
        let input = |detail: &pobr_build::display::detail::DerivedDetail, id: &str| {
            detail.inputs.iter().find(|(name, _)| name == id).unwrap().1
        };
        let rebuilt = (input(&total, "TotemResistanceFlat")
            * ((1.0 + input(&total, "TotemResistanceInc") / 100.0)
                * input(&total, "TotemResistanceMore"))
            .max(0.0))
        .floor();
        assert_eq!(rebuilt, output.totem_resist_total[i]);
        let missing = session
            .derived_detail(&format!("MissingTotem{element}Resist"))
            .expect("missing detail");
        let rebuilt = (input(&missing, "MaximumTotemResistance")
            - input(&missing, "TotemResistance"))
        .max(0.0);
        assert_eq!(rebuilt, output.missing_totem_resist[i]);
    }
    let life = session.derived_detail("TotemLife").expect("life detail");
    let input = |id: &str| life.inputs.iter().find(|(name, _)| name == id).unwrap().1;
    assert_eq!(input("TotemLifeBase"), 2490.0);
    assert_eq!(input("TotemLifeInc"), 30.0);
    assert_eq!(
        (input("TotemLifeBase") * (1.0 + input("TotemLifeInc") / 100.0) * input("TotemLifeMore"))
            .round(),
        output.totem_life
    );
    let duration = session
        .derived_detail("TotemDurationMod")
        .expect("duration detail");
    assert_eq!(duration.inputs[0], ("TotemDurationInc".to_string(), -10.0));
    assert!((output.totem_duration_mod - 0.9).abs() < 1e-12);
}

/// A Spell Totem build whose second group holds `aura` (a gem element).
fn build_with_aura(aura: &str) -> Build {
    let xml = format!(
        r#"<PathOfBuilding2>
<Build level="80" className="Sorceress" ascendClassName="None" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec nodes="" treeVersion="0_5"/></Tree>
<Skills defaultGemLevel="20" activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" mainActiveSkill="2">
    {SPELL_TOTEM}
    <Gem gemId="Metadata/Items/Gems/SkillGemGrimPillars" skillId="GrimPillarsPlayer" nameSpec="Grim Pillars" variantId="GrimPillars" enabled="true" level="20" quality="0"/>
  </Skill>
  <Skill enabled="true">{aura}</Skill>
</SkillSet></Skills>
<Config></Config>
</PathOfBuilding2>"#
    );
    parse_build(&xml).expect("parse synthetic build")
}

const PURITY_OF_FIRE: &str = r#"<Gem gemId="Metadata/Items/Gems/SkillGemPurityOfFire" skillId="PurityOfFirePlayer" nameSpec="Purity of Fire" variantId="PurityOfFire" enabled="true" level="20" quality="0"/>"#;

/// A totem is an Ally in the character's Presence, so the character's auras
/// reach it: level-20 Purity of Fire's game stat
/// `base_skill_buff_fire_damage_resistance_%_to_apply` = 41 adds to the Spell
/// Totem's own 75% Fire Resistance (116 uncapped, capped at the monster
/// maximum of 75). Cold, Lightning and Chaos keep the gem's values.
#[test]
fn the_characters_auras_reach_its_totem() {
    let data = data();
    let options = DataOrchestratorOptions::default();
    let with =
        calculate_with_data(&build_with_aura(PURITY_OF_FIRE), &data, &options).expect("calculate");
    let without = calculate_with_data(&build_with_aura(""), &data, &options).expect("calculate");
    assert_eq!(without.totem_resist_total, [75.0, 75.0, 75.0, 35.0]);
    assert_eq!(with.totem_resist_total, [116.0, 75.0, 75.0, 35.0]);
    assert_eq!(with.totem_resist, [75.0, 75.0, 75.0, 35.0]);

    let result = diagnose(&build_with_aura(PURITY_OF_FIRE), &data, &options).expect("diagnose");
    let detail = result
        .session
        .derived_detail("TotemFireResistTotal")
        .expect("detail");
    let flat = detail
        .inputs
        .iter()
        .find(|(name, _)| name == "TotemResistanceFlat")
        .unwrap()
        .1;
    assert_eq!(flat, 116.0);
}

/// The Spell Totem's defences from the game's monster tables: a level-40
/// totem has `DefaultMonsterStats.Armour` 418 (`base/monster_scaling.json`);
/// the `SpellTotem` monster type's `MonsterTypes.Armour` is 100% and its
/// `Evasion` and `EnergyShieldFromLife` are 0, so the totem has 418 Armour,
/// no Evasion and no Energy Shield. The character's own Grim Pillars places
/// no totem.
#[test]
fn a_spell_totem_has_the_armour_of_its_monster_type() {
    let data = data();
    let options = DataOrchestratorOptions::default();
    let output = calculate_with_data(&build(true, ""), &data, &options).expect("calculate");
    assert_eq!(output.totem_armour, 418.0);
    assert_eq!(output.totem_evasion, 0.0);
    assert_eq!(output.totem_energy_shield, 0.0);
    let own = calculate_with_data(&build(false, ""), &data, &options).expect("calculate");
    assert_eq!(own.totem_armour, 0.0);

    let result = diagnose(&build(true, ""), &data, &options).expect("diagnose");
    let detail = result
        .session
        .derived_detail("TotemArmour")
        .expect("detail");
    let input = |id: &str| detail.inputs.iter().find(|(n, _)| n == id).unwrap().1;
    assert_eq!(
        (input("TotemDefenceBase")
            * (1.0 + input("TotemDefenceInc") / 100.0)
            * input("TotemDefenceMore"))
        .round(),
        418.0
    );
}

/// The totem limit: the level-20 Spell Totem gem's `base_number_of_totems_allowed`
/// is 2, "+1 to maximum number of Summoned Totems"
/// (`number_of_additional_totems_allowed`) adds one, and Ancestral Bond's
/// "Your Totem Limit is doubled" (`keystone_ancestral_bond`) doubles the sum.
/// The damage still counts one totem.
#[test]
fn the_totem_limit_comes_from_the_totem_gem_and_its_modifiers() {
    let data = data();
    let limit = |lines: &[&str]| {
        let options = DataOrchestratorOptions {
            extra_modifier_texts: lines.iter().map(|line| line.to_string()).collect(),
            ..DataOrchestratorOptions::default()
        };
        calculate_with_data(&build(true, ""), &data, &options).expect("calculate")
    };
    let plain = limit(&[]);
    assert_eq!(plain.active_totem_limit, 2.0);
    let more = limit(&["+1 to maximum number of Summoned Totems"]);
    assert_eq!(more.active_totem_limit, 3.0);
    let doubled = limit(&[
        "+1 to maximum number of Summoned Totems",
        "Your Totem Limit is doubled",
    ]);
    assert_eq!(doubled.active_totem_limit, 6.0);
    assert_eq!(doubled.total_hit_avg, plain.total_hit_avg);
    assert_eq!(doubled.action_rate, plain.action_rate);

    let own = calculate_with_data(
        &build(false, ""),
        &data,
        &DataOrchestratorOptions::default(),
    )
    .expect("calculate");
    assert_eq!(own.active_totem_limit, 0.0);

    let options = DataOrchestratorOptions {
        extra_modifier_texts: vec!["Your Totem Limit is doubled".into()],
        ..DataOrchestratorOptions::default()
    };
    let result = diagnose(&build(true, ""), &data, &options).expect("diagnose");
    let detail = result
        .session
        .derived_detail("ActiveTotemLimit")
        .expect("detail");
    let input = |id: &str| detail.inputs.iter().find(|(n, _)| n == id).unwrap().1;
    assert_eq!(input("TotemLimitBase"), 2.0);
    assert_eq!(
        input("HasTotem")
            * ((input("TotemLimitBase") + input("AdditionalTotemLimit")) * input("TotemLimitMore"))
                .floor(),
        4.0
    );
}

fn mortar(in_totem: bool) -> Build {
    let (host, main) = if in_totem {
        (
            r#"<Gem skillId="MetaMortarCannonPlayer" enabled="true" level="20" quality="20"/>"#,
            2,
        )
    } else {
        ("", 1)
    };
    parse_build(&format!(
        r#"<PathOfBuilding2>
<Build level="80" className="Warrior" ascendClassName="None" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec nodes="" treeVersion="0_5"/></Tree>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Makeshift Crossbow
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true" mainActiveSkill="{main}">
{host}<Gem skillId="ClusterGrenadePlayer" enabled="true" level="20" quality="0"/>
</Skill></SkillSet></Skills></PathOfBuilding2>"#
    ))
    .expect("parse mortar build")
}

#[test]
fn mortar_placement_inherits_only_the_socketed_grenades_final_cooldown_in_1_0() {
    let mut data = data().clone();
    let mut build = mortar(true);
    for release in [false, true] {
        std::sync::Arc::make_mut(&mut data.constants).poe_1_0_enemy_rules = release;
        for (grenade, expected) in [
            ("ClusterGrenadePlayer", [3.366, 2.871]),
            ("ExplosiveGrenadePlayer", [1.666666667, 1.428571429]),
        ] {
            build.socket_groups[0].gem_skills[1].skill_id = grenade.into();
            for recovery in [false, true] {
                let options = DataOrchestratorOptions {
                    extra_modifier_texts: if recovery {
                        vec!["50% increased Cooldown Recovery Rate".into()]
                    } else {
                        vec![]
                    },
                    ..Default::default()
                };
                build.socket_groups[0].main_active_skill = Some(2);
                let fired = calculate_with_data(&build, &data, &options).unwrap();
                // The cannon's support half gives the grenade its own recovery bonus.
                assert_eq!(fired.cooldown, expected[usize::from(recovery)]);
                build.socket_groups[0].main_active_skill = Some(1);
                let placed = calculate_with_data(&build, &data, &options).unwrap();
                let own_cd = if recovery { 0.693 } else { 1.023 };
                assert_eq!(
                    placed.cooldown,
                    if release { fired.cooldown } else { own_cd }
                );
                if release {
                    assert_eq!(placed.cooldown_stored_uses, 1);
                    assert!(
                        placed.mana_cost > 0.0
                            && placed.total_totem_placement_time < placed.cooldown
                    );
                    assert!(
                        (placed.mana_per_second_cost - placed.mana_cost / placed.cooldown).abs()
                            < 1e-8
                    );
                }
            }
        }
    }
    let mut missing = data.clone();
    missing
        .granted_effect_levels
        .remove("ExplosiveGrenadePlayer");
    let without_data =
        pobr_build::calculate_with_data_session(&build, &missing, &Default::default()).unwrap();
    assert!(
        without_data
            .unsupported_modifier_texts()
            .iter()
            .any(|text| text.contains("missing level data for ExplosiveGrenadePlayer"))
    );
    // Disabled or ambiguous sockets must not supply a cooldown, nor may a different group.
    let second = build.socket_groups[0].gem_skills[1].clone();
    build
        .socket_groups
        .push(mortar(false).socket_groups.remove(0));
    build.socket_groups[0].gem_skills[1].enabled = false;
    for ambiguous in [false, true] {
        if ambiguous {
            build.socket_groups[0].gem_skills[1].enabled = true;
            build.socket_groups[0].gem_skills.push(second.clone());
        }
        let session =
            pobr_build::calculate_with_data_session(&build, &data, &Default::default()).unwrap();
        assert_eq!(session.output().cooldown, 1.023);
        assert!(
            session
                .unsupported_modifier_texts()
                .iter()
                .any(|text| text.contains("exactly one supported Grenade"))
        );
    }
}

#[test]
fn mortar_mana_costs_use_the_host_and_support_rows_once() {
    let mut data = data().clone();
    std::sync::Arc::make_mut(&mut data.constants).poe_1_0_enemy_rules = true;
    let mut linked = mortar(true);
    let own = mortar(false);
    // Model owner-data changes, not an extra hard-coded half-cost after calculation.
    let costs = |build: &Build, data: &BuildData| {
        calculate_with_data(build, data, &Default::default())
            .unwrap()
            .mana_cost
    };
    let unlinked = costs(&own, &data);
    assert!(unlinked > 0.0);
    assert_eq!(costs(&linked, &data), unlinked);
    for row in data
        .granted_effect_levels
        .get_mut("MetaMortarCannonPlayer")
        .unwrap()
    {
        row.cost_amounts = vec![60];
    }
    for row in data
        .granted_effect_levels
        .get_mut("SupportMortarCannonPlayer")
        .unwrap()
    {
        row.mana_multiplier = Some(-50.0);
    }
    assert_eq!(costs(&linked, &data), (unlinked / 2.0).floor());
    assert_eq!(costs(&own, &data), unlinked);
    linked.socket_groups[0].main_active_skill = Some(1);
    assert_eq!(costs(&linked, &data), 60.0);
}

#[test]
fn full_dps_counts_one_shared_cooldown_per_totem_skill_row_in_1_0() {
    use pobr_build::calc_orchestrator::full_dps;

    let mut data = data().clone();
    let options = DataOrchestratorOptions {
        extra_modifier_texts: vec!["100% chance to Poison on Hit".into()],
        ..DataOrchestratorOptions::default()
    };
    let mut build = mortar(true);
    build.socket_groups[0].include_in_full_dps = true;
    build.socket_groups[0].gem_skills[1].count = Some(2.0);
    std::sync::Arc::make_mut(&mut data.constants).poe_1_0_enemy_rules = false;
    let legacy_two = full_dps::calculate(&build, &data, &options).unwrap();
    let mut legacy_one = build.clone();
    legacy_one.socket_groups[0].gem_skills[1].count = Some(1.0);
    let legacy_one = full_dps::calculate(&legacy_one, &data, &options).unwrap();
    std::sync::Arc::make_mut(&mut data.constants).poe_1_0_enemy_rules = true;
    let selected = calculate_with_data(&build, &data, &options).unwrap();
    assert!(selected.cooldown > 0.0 && selected.mana_cost > 0.0);
    assert!(
        (selected.mana_per_second_cost / selected.mana_cost - 1.0 / selected.cooldown).abs() < 1e-8
    );
    let two = full_dps::calculate(&build, &data, &options).unwrap();
    build.socket_groups[0].gem_skills[1].count = Some(1.0);
    let one = full_dps::calculate(&build, &data, &options).unwrap();
    let grenade = |out: &pobr_calc::calc::output::FullDpsOutput| {
        let row = out
            .skills
            .iter()
            .find(|row| row.skill_id == "ClusterGrenadePlayer")
            .unwrap();
        (row.count, row.hit_dps * row.count, row.dot_dps)
    };
    let (one_count, one_hit, one_dot) = grenade(&one);
    let (two_count, two_hit, two_dot) = grenade(&two);
    assert_eq!((one_count, two_count), (1.0, 2.0));
    assert!(one_hit > 0.0 && one_dot > 0.0);
    assert!((two_hit - one_hit).abs() <= 1e-8 * one_hit);
    assert!((two_dot - one_dot).abs() <= 1e-8 * one_dot);
    assert_eq!(grenade(&legacy_one).1, one_hit);
    assert_eq!(grenade(&legacy_two).1, 2.0 * one_hit);

    let mut self_cast = mortar(false).socket_groups.remove(0);
    self_cast.include_in_full_dps = true;
    build.socket_groups.push(self_cast);
    let mixed = full_dps::calculate(&build, &data, &options).unwrap();
    let mut grenade_rows = mixed
        .skills
        .iter()
        .filter(|row| row.skill_id == "ClusterGrenadePlayer");
    assert_eq!(
        grenade_rows
            .by_ref()
            .filter(|row| row
                .unsupported_modifiers
                .iter()
                .any(|text| { text.contains("does not allocate shared totem cooldown") }))
            .count(),
        2
    );
}

#[test]
fn ballista_skills_apply_their_own_bonuses_and_limit() {
    let data = data();
    for (build, ballista) in [
        (mortar(true), true),
        (mortar(false), false),
        (build(true, ""), false),
    ] {
        let plain = diagnose(&build, &data, &DataOrchestratorOptions::default()).unwrap();
        let boosted = diagnose(
            &build,
            &data,
            &DataOrchestratorOptions {
                extra_modifier_texts: vec![
                    "50% increased Ballista damage".into(),
                    "Attacks used by Ballistas have 20% increased Attack Speed".into(),
                    "+2 to maximum number of Summoned Ballista Totems".into(),
                ],
                ..DataOrchestratorOptions::default()
            },
        )
        .unwrap();
        assert_eq!(
            boosted.session.config().condition("BallistaSkill"),
            ballista
        );
        let a = plain.session.output();
        let b = boosted.session.output();
        assert!(a.total_hit_avg > 0.0);
        assert_ratio(
            b.total_hit_avg,
            a.total_hit_avg,
            if ballista { 1.5 } else { 1.0 },
        );
        assert_eq!(
            b.active_totem_limit,
            a.active_totem_limit + if ballista { 2.0 } else { 0.0 },
            "limit terms {:?}; sources {:?}",
            boosted
                .session
                .derived_detail("ActiveTotemLimit")
                .map(|d| d.inputs),
            boosted.session.evaluated_stat_mods("ActiveTotemLimit")
        );
        if ballista {
            assert!(
                boosted
                    .session
                    .stat_mod_names("ActiveTotemLimit")
                    .iter()
                    .any(|n| n.as_str() == "ActiveBallistaLimit")
            );
            let detail = boosted.session.derived_detail("ActiveTotemLimit").unwrap();
            assert!(
                boosted
                    .session
                    .evaluated_stat_mods("ActiveTotemLimit")
                    .iter()
                    .any(|m| m.active
                        && m.modifier.name.as_str() == "ActiveBallistaLimit"
                        && m.modifier.value.as_number() == Some(2.0))
            );
            let input = |id: &str| detail.inputs.iter().find(|(name, _)| name == id).unwrap().1;
            assert_eq!(input("AdditionalTotemLimit"), 2.0);
            assert_eq!(
                (input("TotemLimitBase") + input("AdditionalTotemLimit")) * input("TotemLimitMore"),
                b.active_totem_limit
            );
            let attack_speed = boosted.session.evaluated_stat_mods("ActionRate");
            assert!(attack_speed.iter().any(|m| m.active
                && m.modifier.name.as_str() == "AttackSpeed"
                && m.modifier.value.as_number() == Some(20.0)));
        } else {
            assert_eq!(b.action_rate, a.action_rate);
        }
    }
    let combined = calculate_with_data(
        &mortar(true),
        &data,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "+2 to maximum number of Summoned Ballista Totems".into(),
                "+1 to maximum number of Summoned Totems".into(),
                "Your Totem Limit is doubled".into(),
            ],
            ..DataOrchestratorOptions::default()
        },
    )
    .unwrap();
    assert_eq!(combined.active_totem_limit, 8.0);
}

#[test]
fn ancestral_warrior_totem_enforces_non_modifiable_totem_limit_from_host() {
    let data = data();
    let build = parse_build(
        r#"<PathOfBuilding2>
<Build level="80" className="Warrior" ascendClassName="None" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec nodes="" treeVersion="0_5"/></Tree>
<Skills defaultGemLevel="20" activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" mainActiveSkill="2">
    <Gem skillId="AncestralWarriorTotemPlayer" enabled="true" level="20" quality="0"/>
    <Gem skillId="SunderPlayer" enabled="true" level="20" quality="0"/>
  </Skill>
</SkillSet></Skills>
</PathOfBuilding2>"#,
    )
    .expect("parse");
    let opts = DataOrchestratorOptions {
        extra_modifier_texts: vec!["+1 to maximum number of Summoned Totems".into()],
        ..DataOrchestratorOptions::default()
    };
    let output = calculate_with_data(&build, &data, &opts).expect("calculate");
    assert_eq!(output.active_totem_limit, 10.0);
}

#[test]
fn feedback_gear_local_armour_reaches_the_selected_totem_only() {
    use pobr_data::item::EquipmentSlot;
    use pobr_item::calculation::parse_pob_xml_item;

    let chest = "Rarity: RARE\nTest Chest\nUnknown Plate\nArmour: 913\nImplicits: 1\nGrants 14% of this item's Armour to Allies in your Presence";
    let with_chest = |summons_totem| {
        build(summons_totem, "").set_item(
            EquipmentSlot::BodyArmour,
            parse_pob_xml_item(chest).unwrap(),
        )
    };
    let options = DataOrchestratorOptions::default();
    let data = data();
    let output = calculate_with_data(&with_chest(true), data, &options).unwrap();
    assert_eq!(output.totem_armour, (418.0_f64 + 913.0 * 0.14).round());
    let own = calculate_with_data(&with_chest(false), data, &options).unwrap();
    assert_eq!(own.totem_armour, 0.0);
    assert_eq!(own.armour, output.armour);
}
