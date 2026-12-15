//! PassiveSkills 1.0.0.2.5. PoB records a choice separately from the allocated parent.
use pobr_build::{Build, DataOrchestratorOptions, SocketGroup, calculate_with_data, parse_build};
use pobr_calc::calc::OutputTable;

fn build(class: &str, ascendancy: &str, parent: u32, choice: u32, inputs: &str) -> Build {
    parse_build(&format!(
        r#"<PathOfBuilding2>
    <Build level="95" className="{class}" ascendClassName="{ascendancy}" mainSocketGroup="1"/>
    <Tree activeSpec="1"><Spec treeVersion="1_0" nodes="{parent}"><Overrides>
        <VariantOverride nodeId="{parent}" effectId="{choice}"/>
    </Overrides></Spec></Tree>
    <Skills><Skill enabled="true"><Gem level="20" skillId="FireballPlayer"/></Skill></Skills>
    <Config>{inputs}</Config>
    </PathOfBuilding2>"#
    ))
    .unwrap()
}

fn calc(build: &Build) -> OutputTable {
    calculate_with_data(
        build,
        crate::test_data(),
        &DataOrchestratorOptions::against_reference_enemy(),
    )
    .unwrap()
}

#[test]
fn implanted_gems_only_increases_skills_requiring_the_selected_attribute() {
    let make = |choice| build("Mercenary", "Gemling Legionnaire", 60287, choice, "");
    let mut baseline = make(37397);
    baseline.tree.variant_overrides.clear();
    let original = calc(&baseline).dps;
    assert!(original > 0.0);
    let mut raised = baseline.clone();
    raised.socket_groups[0].gem_skills[0].gem_level = 22;
    raised.socket_groups[0].active_gem_level = Some(22);
    let expected = calc(&raised).dps;
    assert!(expected > original);
    assert_eq!(calc(&make(37397)).dps, expected);
    for choice in [32952, 63259, 48839] {
        assert_eq!(calc(&make(choice)).dps, original);
    }
    let mut unallocated = make(37397);
    unallocated.tree.allocated_nodes.clear();
    assert_eq!(calc(&unallocated).dps, original);
    let mut other = make(37397);
    other.character.ascendancy_name = "Witchhunter".into();
    assert_eq!(calc(&other).dps, original);
}

#[test]
fn dual_attribute_gems_receive_one_matching_bonus() {
    let run = |effect, level| {
        let mut b = build("Mercenary", "Gemling Legionnaire", 60287, effect, "");
        b.socket_groups[0] = SocketGroup::new().with_active_skill("ExplosiveGrenadePlayer", level);
        b.tree.allocated_nodes.push(b.tree.allocated_nodes[0]);
        calc(&b)
    };
    let base = run(0, 20);
    let raised = run(0, 22);
    assert!(raised.mana_cost > base.mana_cost);
    assert_eq!(run(63259, 20).mana_cost, raised.mana_cost);
    assert_eq!(run(32952, 20).mana_cost, raised.mana_cost);
    assert_eq!(run(37397, 20).mana_cost, base.mana_cost);
}

#[test]
fn crusade_variants_respect_exact_presence_counts_and_surrounded_state() {
    let run = |choice, count, surrounded| {
        calc(&build(
            "Duelist",
            "Knight",
            52121,
            choice,
            &format!(
                r#"<Input name="multiplierNearbyRareOrUniqueEnemies" number="{count}"/>
           <Input name="conditionSurrounded" boolean="{surrounded}"/>"#
            ),
        ))
    };
    let baseline = run(0, 1, false);
    let justice = run(48839, 1, false);
    assert!(justice.dps > baseline.dps * 1.14);
    for count in [0, 2] {
        assert_eq!(run(48839, count, false).dps, baseline.dps);
    }
    assert_eq!(run(996, 1, false).dps, baseline.dps);
    assert_eq!(run(996, 2, true).dps, justice.dps);
    assert!(run(48839, 2, true).total_ehp > baseline.total_ehp);
    assert!(run(996, 1, false).total_ehp > baseline.total_ehp);
}

#[test]
fn projectile_specialisation_applies_to_hits_at_opposite_ends_of_the_ramp() {
    let run = |choice, distance| {
        calc(&build(
            "Ranger",
            "Deadeye",
            42416,
            choice,
            &format!(r#"<Input name="enemyDistance" number="{distance}"/>"#),
        ))
    };
    let base = run(0, 35);
    assert_eq!(run(59542, 35).dps, base.dps);
    assert_eq!(run(41875, 70).dps, base.dps);
    let near = run(41875, 35);
    assert!(near.dps > base.dps * 1.19);
    assert_eq!(near.dps, run(59542, 70).dps);
    assert!(run(59542, 50).dps > base.dps && run(59542, 50).dps < near.dps);
    // At low coverage the larger pre-mitigation hit increases both
    // application chance and magnitude once. No separate DoT multiplier.
    assert!(base.ignite_active_stacks > 0.0 && near.ignite_active_stacks < 1.0);
    assert!((near.ignite_active_stacks / base.ignite_active_stacks - 1.2).abs() < 1e-5);
    assert!((near.ignite_dps / base.ignite_dps - 1.2 * 1.2).abs() < 1e-5);
}

#[test]
fn elusive_shade_guarantees_deflection_only_during_stealth() {
    let run = |choice, stealth| {
        calc(&build(
            "Shadow",
            "Assassin",
            11312,
            choice,
            &format!(r#"<Input name="conditionInStealth" boolean="{stealth}"/>"#),
        ))
    };
    let base = run(176, true);
    let active = run(7897, true);
    assert!(base.deflect_chance < 100.0);
    assert_eq!(run(7897, false).deflect_chance, base.deflect_chance);
    assert_eq!(active.deflect_chance, 100.0);
    assert!(active.total_ehp > base.total_ehp);
}

#[test]
fn restraint_scales_rage_effect_and_abundance_limits_only_full_life_leech() {
    let run = |effect, rage, full| {
        let mut b = build(
            "Duelist",
            "Master at Arms",
            57008,
            effect,
            &format!(
                r#"<Input name="multiplierRage" number="{rage}"/><Input name="conditionFullLife" boolean="{full}"/>"#
            ),
        );
        b.socket_groups[0] = SocketGroup::new().with_active_skill("Melee1HMacePlayer", 20);
        b.config.conditions.insert("CanGainRage".into(), true);
        let weapon = parse_build(
            r#"<PathOfBuilding2><Items activeItemSet="1"><Item id="1">Rarity: RARE
Test Mace
Wooden Club
Implicits: 0
Adds 100 to 200 Physical Damage
Leeches 5.9% of Physical Damage as Life
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items></PathOfBuilding2>"#,
        )
        .unwrap();
        b.items = weapon.items;
        calc(&b)
    };
    let base = run(0, 30, true);
    let reduced = run(60964, 30, true);
    assert_eq!(reduced.rage, 30.0);
    assert!(base.dps > reduced.dps);
    assert_eq!(reduced.dps, run(0, 21, true).dps);
    assert!(base.life_leech_gain_rate > 0.0);
    let ratio = run(14514, 30, true).life_leech_gain_rate / base.life_leech_gain_rate;
    assert!((ratio - 0.2).abs() < 0.0001, "{ratio}");
    assert_eq!(
        run(14514, 30, false).life_leech_gain_rate,
        run(0, 30, false).life_leech_gain_rate
    );
}
