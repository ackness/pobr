use pobr_build::{DataOrchestratorOptions, calculate_with_data_session, parse_build};
use pobr_rules::session::CompletedCalculationSession;

fn run(
    level: u32,
    nodes: &str,
    skills: &[&str],
    items: &str,
    lines: &[&str],
) -> CompletedCalculationSession {
    let groups = skills
        .iter()
        .map(|id| {
            format!(
                r#"<Skill enabled="true"><Gem enabled="true" skillId="{id}" level="20"/></Skill>"#
            )
        })
        .collect::<String>();
    let xml = format!(
        r#"<PathOfBuilding2>
<Build level="{level}" className="Shadow" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec nodes="{nodes}" treeVersion="1_0"/></Tree>
<Skills activeSkillSet="1"><SkillSet id="1">{groups}</SkillSet></Skills>
{items}
</PathOfBuilding2>"#
    );
    calculate_with_data_session(
        &parse_build(&xml).unwrap(),
        crate::test_data(),
        &DataOrchestratorOptions {
            extra_modifier_texts: lines.iter().map(|line| line.to_string()).collect(),
            ..DataOrchestratorOptions::against_reference_enemy()
        },
    )
    .unwrap()
}

#[test]
fn deterioration_blocks_new_damaging_ailments_only_on_the_affected_player() {
    for (condition, expected) in [
        ("conditionBleeding", 100.0),
        ("conditionPoisoned", 100.0),
        ("conditionIgnited", 100.0),
        ("conditionChilled", 0.0),
        ("conditionEnemyPoisoned", 0.0),
    ] {
        let config = format!(r#"<Config><Input name="{condition}" boolean="true"/></Config>"#);
        let s = run(80, "14343", &["FireballPlayer"], &config, &[]);
        let o = s.output();
        assert_eq!(
            [o.avoid_ignite, o.avoid_bleeding, o.avoid_poison],
            [expected; 3],
            "{condition}"
        );
        assert_eq!(o.avoid_shock, 0.0);
    }
}

#[test]
fn on_block_recovery_and_upfront_mana_self_damage_are_single_event_amounts() {
    let armour = "+1000 to Armour";
    let s = run(
        80,
        "",
        &["FireballPlayer"],
        "",
        &[
            armour,
            "100% increased Armour",
            "Recover Energy Shield equal to 2% of Armour over 4 seconds when you Block",
            "Take 30% of Mana Costs you pay for Skills as Physical Damage",
        ],
    );
    let o = s.output();
    assert!(o.mana_cost > 0.0 && o.armour >= 2000.0);
    assert_eq!(o.base_es_recovery_per_block, Some(o.armour * 0.02));
    assert!((o.mana_cost_self_damage.unwrap() - o.mana_cost * 0.30).abs() < 1e-8);
    let plain = run(
        80,
        "",
        &["FireballPlayer"],
        "",
        &[armour, "100% increased Armour"],
    );
    assert_eq!(plain.output().base_es_recovery_per_block, None);
    assert_eq!(plain.output().mana_cost_self_damage, None);
    assert_eq!(o.mana_cost, plain.output().mana_cost);
    assert_eq!(o.energy_shield_regen, plain.output().energy_shield_regen);
}

#[test]
fn nightguard_capacity_scales_with_character_level_without_assuming_available_guard() {
    for level in [1, 80, 95] {
        let plain = run(level, "", &["FireballPlayer"], "", &[]);
        let active = run(level, "14793", &["FireballPlayer"], "", &[]);
        assert_eq!(plain.output().maximum_nightguard, None);
        assert_eq!(
            active.output().maximum_nightguard,
            Some(100.0 + f64::from(level) * 10.0)
        );
        assert_eq!(active.output().nightguard_reservation_duration, Some(5.0));
        assert_eq!(active.output().spirit, 0.0);
        assert_eq!(active.output().ward, plain.output().ward);
        assert_eq!(active.output().life, plain.output().life);
    }
}

#[test]
fn cadigan_uses_only_the_chests_local_defences_and_groups_armour_with_evasion() {
    let chest = r#"<Items activeItemSet="1">
<Item id="1">Rarity: RARE
Example
Unknown Chest
Armour: 103
Evasion: 102
Energy Shield: 24
Implicits: 0</Item>
<Item id="2">Rarity: RARE
Example
Unknown Boots
Armour: 600
Implicits: 0</Item>
<ItemSet id="1"><Slot name="Body Armour" itemId="1"/><Slot name="Boots" itemId="2"/></ItemSet>
</Items>"#;
    let lines = ["100% increased Armour", "100% increased maximum Runic Ward"];
    let granted = run(80, "15622", &["FireballPlayer"], chest, &lines);
    assert_eq!(granted.output().ward, 98.0);
    assert_eq!(
        run(80, "", &["FireballPlayer"], chest, &lines)
            .output()
            .ward,
        0.0
    );
    assert_eq!(
        run(80, "15622", &["FireballPlayer"], "", &lines)
            .output()
            .ward,
        0.0
    );
}

#[test]
fn cadigan_checks_each_effect_and_never_waives_the_ordinary_gem() {
    let ordinary = "MetaRemnantsOfKalguurPlayer";
    let stolen = "AscendancyMetaRemnantsOfKalguurPlayer";
    for (skills, reserved) in [
        (vec![ordinary], 30.0),
        (vec![stolen], 0.0),
        (vec![ordinary, stolen], 30.0),
        (vec![stolen, ordinary], 30.0),
    ] {
        let s = run(80, "15622", &skills, "", &[]);
        assert_eq!(s.output().spirit_reserved, reserved, "{skills:?}");
    }
    assert_eq!(
        run(80, "", &[stolen], "", &[]).output().spirit_reserved,
        30.0
    );
    for (skill, expected) in [
        ("ConductiveRunesPlayer", 81.0),
        ("AscendancyConductiveRunesPlayer", 40.5),
    ] {
        let s = run(80, "15622", &[skill], "", &[]);
        assert_eq!(s.output().ward_cost, expected, "{skill}");
    }
}

#[test]
fn despair_on_the_wearer_scales_once_after_curse_mitigation() {
    let item = r#"<Items activeItemSet="1"><Item id="1">Rarity: UNIQUE
Coward's Legacy
Mail Belt
Implicits: 0
You are Cursed with Despair</Item>
<ItemSet id="1"><Slot name="Belt" itemId="1"/></ItemSet></Items>"#;
    let normal = run(80, "", &["FireballPlayer"], "", &[]);
    let cursed = run(80, "", &["FireballPlayer"], item, &[]);
    let reduced = run(
        80,
        "",
        &["FireballPlayer"],
        item,
        &["75% reduced effect of Curses on you"],
    );
    assert_eq!(
        cursed.output().chaos_resistance,
        normal.output().chaos_resistance - 35.0
    );
    assert_eq!(
        reduced.output().chaos_resistance,
        normal.output().chaos_resistance - 9.0
    );
    assert!(reduced.config().condition("AffectedByDespair"));
    assert_eq!(reduced.config().multiplier("CurseOnSelf"), 1.0);
    assert!(!reduced.config().condition("EnemyCursed"));
    let fully_reduced = run(
        80,
        "",
        &["FireballPlayer"],
        item,
        &["100% reduced effect of Curses on you"],
    );
    assert_eq!(
        fully_reduced.output().chaos_resistance,
        normal.output().chaos_resistance
    );
    assert!(fully_reduced.config().condition("Cursed"));
}

#[test]
fn season_events_selection_headings_keep_their_own_ledger_rows_and_the_chosen_benefits() {
    use pobr_build::usage::{LineStatus, line_usage};
    let data = crate::test_data();
    let options = DataOrchestratorOptions::default();
    let evaluate = |nodes| {
        let b=parse_build(&format!(r#"<PathOfBuilding2>
<Build level="80" className="Duelist" ascendClassName="Master at Arms" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem enabled="true" skillId="FireballPlayer" level="20"/></Skill></Skills>
<Tree activeSpec="1"><Spec nodes="{nodes}" treeVersion="1_0"/></Tree></PathOfBuilding2>"#)).unwrap();
        let d = pobr_build::diagnose(&b, data, &options).unwrap();
        (d.session.output().life, line_usage(&d, &b, data))
    };
    let (base, _) = evaluate("");
    let (header, usage) = evaluate("34566,15622");
    assert_eq!(header, base);
    for text in [
        "Choose a culture from which to learn and unlock passive benefits",
        "You infiltrated the forges of Kalguur, and returned with the secrets of Runeforging:",
    ] {
        let line = usage
            .lines
            .iter()
            .find(|r| r.text.as_deref() == Some(text))
            .unwrap();
        assert_eq!(line.status, LineStatus::NoEffect);
    }
    let (selected, _) = evaluate("34566,49874");
    // Compare the granted flat Life after the same class-wide modifiers.
    assert!(selected > base);
    assert_eq!(selected, evaluate("49874").0);
}
