use pobr_build::calc_orchestrator::full_dps;
use pobr_build::{
    Build, CharacterIdentity, DataOrchestratorOptions, SocketGroup, calculate_skill_metrics,
    calculate_with_data, parse_build,
};
use pobr_data::constants::{AilmentType, DOT_DPS_CAP};
use pobr_data::item::{EquipmentSlot, Item, ItemBaseId, ItemRarity, RolledDefence};

use crate::test_data as data;
fn group(skill: &str, count: u32) -> SocketGroup {
    let mut group = SocketGroup::new().with_gem_skill(skill, 20);
    group.include_in_full_dps = true;
    group.gem_skills[0].count = Some(f64::from(count));
    group
}
fn base_build() -> Build {
    Build::new().with_character(CharacterIdentity {
        level: 90,
        class_name: "Witch".into(),
        ascendancy_name: String::new(),
    })
}
fn close(a: f64, b: f64) {
    assert!(
        (a - b).abs() < 1e-7 * a.abs().max(b.abs()).max(1.0),
        "{a} != {b}"
    );
}

const UNLIMITED_POISON: &str =
    "Any number of Poisons from this Weapon can affect a target at the same time";

fn poison_weapon(base: &str, mods: &[&str]) -> Item {
    Item {
        base: ItemBaseId::from(base),
        rarity: ItemRarity::Normal,
        quality: 0,
        corrupted: false,
        implicit_texts: vec![],
        modifier_texts: mods.iter().map(|text| text.to_string()).collect(),
        enchant_texts: vec![],
        rolled_defence: RolledDefence::default(),
        socketed: vec![],
        parsed_stats: vec![],
        mod_line_meta: Vec::new(),
    }
}

fn poison_group(count: f64) -> SocketGroup {
    let mut group = SocketGroup::new().with_active_skill("AxeChopPlayer", 1);
    group.include_in_full_dps = true;
    group.group_count = Some(count);
    group
}

fn poison_options() -> DataOrchestratorOptions {
    DataOrchestratorOptions {
        inject_character_base: true,
        enemy_level: 0,
        enemy_tier: pobr_data::monster::EnemyTier::None,
        mode_effective: false,
        // Both hands can poison; only the hand owning UNLIMITED_POISON
        // bypasses the cap. The speed ensures the finite pool can fill.
        extra_modifier_texts: vec![
            "100% chance to Poison on Hit".into(),
            "200% increased Attack Speed".into(),
            // Axe Chop has native Bleed chance. Isolate the poison pool:
            // converted Chaos remains poison-eligible but cannot cause Bleed.
            "100% of Physical Damage Converted to Chaos Damage".into(),
        ],
        ..Default::default()
    }
}

#[test]
fn full_dps_keeps_two_unlimited_poison_sources_counts_and_summed_dot_cap() {
    let options = poison_options();
    let mut build = base_build()
        .set_item(
            EquipmentSlot::Weapon1,
            poison_weapon("Wooden Club", &[UNLIMITED_POISON]),
        )
        .add_socket_group(poison_group(0.5))
        .add_socket_group(poison_group(3.0));
    let single = calculate_with_data(&build, data(), &options).unwrap();
    assert_eq!(single.bleed_dps, 0.0);
    assert!(single.poison_stacked_dps > 0.0);
    assert_eq!(single.poison_max_stacks, 0.0);
    let full = full_dps::calculate(&build, data(), &options).unwrap();
    assert_eq!(full.skills.len(), 2);
    close(full.skills[0].dot_dps, single.poison_stacked_dps * 0.5);
    close(full.skills[1].dot_dps, single.poison_stacked_dps * 3.0);
    close(full.dot_dps, single.poison_stacked_dps * 3.5);
    close(full.dps, single.dps * 3.5 + full.dot_dps);

    build.socket_groups[0].group_count = Some(1e8);
    build.socket_groups[1].group_count = Some(2e8);
    let capped = full_dps::calculate(&build, data(), &options).unwrap();
    close(capped.dot_dps, DOT_DPS_CAP);
    close(capped.skills[0].dot_dps, DOT_DPS_CAP / 3.0);
    close(capped.skills[1].dot_dps, DOT_DPS_CAP * 2.0 / 3.0);
    assert!(capped.skills.iter().all(|row| row.dps.is_finite()));
}

#[test]
fn full_dps_unlimited_poison_does_not_consume_or_expand_the_finite_pool() {
    let options = poison_options();
    let mut ordinary = poison_group(2.0);
    ordinary.weapon_set = Some(2);
    let mut build = base_build()
        .set_item(
            EquipmentSlot::Weapon1,
            poison_weapon("Wooden Club", &[UNLIMITED_POISON]),
        )
        .add_socket_group(poison_group(1.0))
        .add_socket_group(ordinary.clone())
        .add_socket_group(ordinary);
    build.set_inactive_weapon(
        pobr_build::WeaponSet::Second,
        EquipmentSlot::Weapon1,
        poison_weapon("Wooden Club", &[]),
    );
    let unlimited = calculate_with_data(&build, data(), &options).unwrap();
    // The panel evaluates the active set; Full DPS switches contexts itself.
    let limited_build = build
        .with_weapon_set(pobr_build::WeaponSet::Second)
        .with_main_socket_group(2);
    let limited = calculate_with_data(&limited_build, data(), &options).unwrap();
    assert_eq!(unlimited.poison_max_stacks, 0.0);
    assert_eq!(limited.poison_max_stacks, 1.0);
    assert!(limited.poison_active_stacks > 1.0);
    let full = full_dps::calculate(&build, data(), &options).unwrap();
    assert_eq!(full.skills.len(), 3);
    assert!(full.skills.iter().all(|row| row.error.is_none()));
    close(full.skills[0].dot_dps, unlimited.poison_stacked_dps);
    close(full.skills[1].dot_dps, limited.poison_stacked_dps);
    close(full.skills[2].dot_dps, 0.0);
    close(
        full.dot_dps,
        unlimited.poison_stacked_dps + limited.poison_stacked_dps,
    );
}

#[test]
fn full_dps_mixed_hand_skills_share_only_the_finite_hands_poison_cap() {
    let options = poison_options();
    for unlimited_slot in [EquipmentSlot::Weapon1, EquipmentSlot::Weapon2] {
        let mut build = base_build()
            .set_item(EquipmentSlot::Weapon1, poison_weapon("Wooden Club", &[]))
            .set_item(EquipmentSlot::Weapon2, poison_weapon("Shortsword", &[]))
            .add_socket_group(poison_group(1.0))
            .add_socket_group(poison_group(3.0));
        build
            .items
            .get_mut(&unlimited_slot)
            .unwrap()
            .modifier_texts
            .push(UNLIMITED_POISON.into());
        let single = calculate_with_data(&build, data(), &options).unwrap();
        assert_eq!(single.poison_max_stacks, 0.0);
        let stage = &single
            .ailment_terms
            .iter()
            .find(|(kind, _)| *kind == AilmentType::Poison)
            .unwrap()
            .1;
        assert_eq!(stage.passes.len(), 2);
        let unlimited = &stage
            .passes
            .iter()
            .find(|(_, terms)| terms.max_stacks == 0.0)
            .unwrap()
            .1;
        let limited = &stage
            .passes
            .iter()
            .find(|(_, terms)| terms.max_stacks > 0.0)
            .unwrap()
            .1;
        assert_eq!(limited.max_stacks, 1.0);
        assert!(limited.stacks > 1.0);
        close(single.poison_stacked_dps, unlimited.dps + limited.dps);
        let full = full_dps::calculate(&build, data(), &options).unwrap();
        assert_eq!(full.skills.len(), 2);
        // The first skill fills the shared ordinary poison slot. The
        // second retains all of its uncapped hand, but not three extra
        // ordinary slots just because its merged ceiling is zero.
        close(full.skills[0].dot_dps, unlimited.dps + limited.dps);
        close(full.skills[1].dot_dps, unlimited.dps * 3.0);
        close(full.dot_dps, unlimited.dps * 4.0 + limited.dps);
        close(full.dps, single.dps * 4.0 + full.dot_dps);
    }
}

#[test]
fn full_dps_counts_each_effect_and_respects_inclusion_and_group_override() {
    let mut included = group("SparkPlayer", 2).with_gem_skill("FrostboltPlayer", 20);
    included.gem_skills[1].count = Some(3.0);
    let build = base_build()
        .add_socket_group(included)
        .add_socket_group(group("FireballPlayer", 100).with_enabled(false))
        .add_socket_group(SocketGroup::new().with_gem_skill("CometPlayer", 20));
    let options = DataOrchestratorOptions::default();
    assert!(
        calculate_with_data(&build, data(), &options)
            .unwrap()
            .full_dps
            .is_none()
    );
    let full = full_dps::calculate(&build, data(), &options).unwrap();
    assert_eq!(full.skills.len(), 2);
    assert_eq!(
        full.skills.iter().map(|row| row.count).collect::<Vec<_>>(),
        [2.0, 3.0]
    );
    close(full.dps, full.skills.iter().map(|row| row.dps).sum());
    for row in &full.skills {
        let mut scoped = build.clone().with_main_socket_group(1);
        scoped.socket_groups[0].main_active_skill = Some(row.active_skill_index);
        let expected = calculate_with_data(&scoped, data(), &options).unwrap();
        assert!(expected.dps > 0.0);
        close(row.hit_dps, expected.dps);
        close(row.dps, expected.dps * row.count);
    }
    let mut overridden = build;
    overridden.socket_groups[0].group_count = Some(4.0);
    let options = DataOrchestratorOptions {
        full_dps: true,
        ..options
    };
    let output = calculate_with_data(&overridden, data(), &options).unwrap();
    assert!(
        output
            .full_dps
            .unwrap()
            .skills
            .iter()
            .all(|row| row.count == 4.0)
    );
}

#[test]
fn full_dps_uses_each_weapon_set_and_its_passive_allocation() {
    let xml = r#"<PathOfBuilding2><Build level="90" className="Witch" mainSocketGroup="1"/>
      <Tree><Spec nodes="1,2,3"><WeaponSet1 nodes="2"/><WeaponSet2 nodes="3"/></Spec></Tree>
      <Skills><Skill includeInFullDPS="true" set1="true" set2="false"><Gem skillId="SparkPlayer" level="20"/></Skill>
      <Skill includeInFullDPS="true" set1="false" set2="true"><Gem skillId="SparkPlayer" level="20"/></Skill></Skills>
      <Items><Item id="1">Rarity: RARE
First
Attuned Wand
100% increased Spell Damage
</Item><Item id="2">Rarity: RARE
Second
Attuned Wand
200% increased Spell Damage
+2 to Level of all Spell Skills
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/><Slot name="Weapon 1 Swap" itemId="2"/></ItemSet></Items></PathOfBuilding2>"#;
    let first = parse_build(xml).unwrap();
    assert_eq!(
        first
            .tree
            .allocated_nodes
            .iter()
            .map(|node| node.0)
            .collect::<Vec<_>>(),
        [1, 2]
    );
    assert_eq!(
        first
            .inactive_weapon_set_nodes
            .get(&pobr_build::WeaponSet::Second)
            .unwrap()
            .iter()
            .map(|node| node.0)
            .collect::<Vec<_>>(),
        [1, 3]
    );
    let second =
        parse_build(&xml.replace("mainSocketGroup=\"1\"", "mainSocketGroup=\"2\"")).unwrap();
    let options = DataOrchestratorOptions::default();
    let full = full_dps::calculate(&first, data(), &options).unwrap();
    assert_eq!(full.skills.len(), 2);
    close(
        full.skills[0].hit_dps,
        calculate_with_data(&first, data(), &options).unwrap().dps,
    );
    close(
        full.skills[1].hit_dps,
        calculate_with_data(&second, data(), &options).unwrap().dps,
    );
    assert!(full.skills[1].hit_dps > full.skills[0].hit_dps);
}

#[test]
fn full_dps_and_skill_metrics_isolate_back_to_back_builds() {
    let mut spark = group("SparkPlayer", 1).with_gem_skill("FrostboltPlayer", 20);
    spark.weapon_set = Some(1);
    let mut fireball = group("FireballPlayer", 1).with_gem_skill("CometPlayer", 20);
    fireball.weapon_set = Some(2);
    let mut build = base_build()
        .add_socket_group(spark)
        .add_socket_group(fireball);
    let wand = |level: u32| {
        let mut wand = poison_weapon("Attuned Wand", &[]);
        wand.modifier_texts = vec![format!("+{level} to Level of all Spell Skills")];
        wand
    };
    build.items.insert(EquipmentSlot::Weapon1, wand(1));
    build.set_inactive_weapon(
        pobr_build::WeaponSet::Second,
        EquipmentSlot::Weapon1,
        wand(4),
    );
    let mut changed = build.clone();
    changed.items.insert(EquipmentSlot::Weapon1, wand(4));
    changed.set_inactive_weapon(
        pobr_build::WeaponSet::Second,
        EquipmentSlot::Weapon1,
        wand(1),
    );
    let options = DataOrchestratorOptions::default();

    let measure = |build: &Build| {
        let metrics = calculate_skill_metrics(build, data(), &options).unwrap();
        let full = full_dps::calculate(build, data(), &options).unwrap();
        assert_eq!(metrics.skills.len(), 2);
        assert_eq!(full.skills.len(), 4);
        let hits: Vec<_> = full.skills.iter().map(|row| row.hit_dps).collect();
        for (metric, row) in metrics.skills.iter().zip(&full.skills) {
            assert_eq!(metric.skill_id, row.skill_id);
            let mut selected = build.clone().with_main_socket_group(1);
            selected.socket_groups[0].main_active_skill = Some(row.active_skill_index);
            let expected = calculate_with_data(&selected, data(), &options).unwrap();
            assert_eq!(metric.output.as_ref(), Some(&expected));
            close(row.hit_dps, expected.dps);
        }
        assert!(hits.iter().all(|hit| *hit > 0.0));
        hits
    };
    let before = measure(&build);
    let after = measure(&changed);
    assert!(after[..2].iter().zip(&before).all(|(a, b)| a > b));
    assert!(after[2..].iter().zip(&before[2..]).all(|(a, b)| a < b));
    assert_eq!(measure(&build), before);
}

#[test]
fn full_dps_minion_count_uses_the_summoned_minion_output() {
    let build = base_build().add_socket_group(group("RaiseZombiePlayer", 4));
    let options = DataOrchestratorOptions::default();
    let single = calculate_with_data(&build, data(), &options).unwrap();
    let expected: f64 = single
        .minions
        .iter()
        .filter(|m| m.summoned_by == "RaiseZombiePlayer")
        .map(|m| m.dps)
        .sum();
    assert!(expected > 0.0);
    let full = full_dps::calculate(&build, data(), &options).unwrap();
    close(full.dps, expected * 4.0);
    close(full.skills[0].hit_dps, expected);
}

#[test]
fn full_dps_does_not_duplicate_ignite_or_a_reapplied_skill_dot() {
    let build = base_build()
        .add_socket_group(group("FireballPlayer", 1))
        .add_socket_group(group("FireballPlayer", 3));
    let options = DataOrchestratorOptions {
        extra_modifier_texts: vec!["100% chance to Ignite".into()],
        ..Default::default()
    };
    let single = calculate_with_data(&build, data(), &options).unwrap();
    let full = full_dps::calculate(&build, data(), &options).unwrap();
    assert!(single.ignite_stacked_dps > 0.0);
    close(full.dot_dps, single.ignite_stacked_dps);
    close(full.dps, single.dps * 4.0 + full.dot_dps);
    let mut dot = group("EssenceDrainPlayer", 1);
    dot.gem_skills[0].stat_set_index = Some(2);
    let mut repeated = dot.clone();
    repeated.gem_skills[0].count = Some(3.0);
    let build = base_build()
        .add_socket_group(dot)
        .add_socket_group(repeated);
    let single = calculate_with_data(&build, data(), &options).unwrap();
    assert!(single.skill_total_dot > 0.0);
    let full = full_dps::calculate(&build, data(), &options).unwrap();
    close(full.dot_dps, single.skill_total_dot);
}

#[test]
fn full_dps_retains_unresolvable_included_effects_as_errors() {
    let full = full_dps::calculate(
        &base_build().add_socket_group(group("UnknownPlayer", 1)),
        data(),
        &DataOrchestratorOptions::default(),
    )
    .unwrap();
    assert_eq!(full.skills.len(), 1);
    assert!(
        full.skills[0]
            .error
            .as_ref()
            .unwrap()
            .contains("UnknownPlayer")
    );
    assert_eq!(full.dps, 0.0);
}

#[test]
fn full_dps_duplicate_summoners_keep_their_own_levels_and_counts() {
    let mut weak = group("RaiseZombiePlayer", 2);
    weak.gem_skills[0].gem_level = 5;
    weak.active_gem_level = Some(5);
    let build = base_build()
        .add_socket_group(weak)
        .add_socket_group(group("RaiseZombiePlayer", 3));
    let options = DataOrchestratorOptions::default();
    let out = calculate_with_data(&build, data(), &options).unwrap();
    assert_eq!(out.minions.len(), 2);
    let full = full_dps::calculate(&build, data(), &options).unwrap();
    assert_eq!(full.skills.len(), 2);
    close(full.skills[0].hit_dps, out.minions[0].dps);
    close(full.skills[1].hit_dps, out.minions[1].dps);
    assert!(full.skills[1].hit_dps > full.skills[0].hit_dps);
    close(
        full.dps,
        out.minions[0].dps * 2.0 + out.minions[1].dps * 3.0,
    );
}

#[test]
fn full_dps_uses_the_triggered_spell_rate_and_counted_totems() {
    let mut meta = group("MetaCastOnCritPlayer", 1).with_gem_skill("CometPlayer", 20);
    meta.main_active_skill = Some(2);
    let build = base_build()
        .add_socket_group(meta)
        .add_socket_group(group("SparkPlayer", 1))
        .add_socket_group(group("ShockwaveTotemPlayer", 3))
        .with_main_socket_group(1);
    let options = DataOrchestratorOptions {
        extra_modifier_texts: vec!["10000% increased Spell Damage".into()],
        base_input: pobr_calc::calc::MinimalInput {
            base_hit_min: 100.0,
            base_hit_max: 100.0,
            ..Default::default()
        },
        mode_effective: true,
        ..Default::default()
    };
    let comet = calculate_with_data(&build, data(), &options).unwrap();
    assert!(comet.energy_trigger_source.is_some());
    let full = full_dps::calculate(&build, data(), &options).unwrap();
    let row = full
        .skills
        .iter()
        .find(|row| row.skill_id == "CometPlayer")
        .unwrap();
    close(row.hit_dps, comet.dps);
    let totem = full
        .skills
        .iter()
        .find(|row| row.skill_id == "ShockwaveTotemPlayer")
        .unwrap();
    assert!(totem.hit_dps > 0.0, "{totem:?}");
    assert_eq!(totem.count, 3.0);
    close(
        totem.hit_dps,
        calculate_with_data(&build.clone().with_main_socket_group(3), data(), &options)
            .unwrap()
            .dps,
    );
}

#[test]
fn full_dps_does_not_count_the_generated_copy_of_an_editable_item_skill_twice() {
    let build = parse_build(r#"<PathOfBuilding2>
<Build level="90" className="Witch" mainSocketGroup="1"/>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Test Staff
Ashen Staff
Implicits: 1
Grants Skill: Level 20 Firebolt
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Skills><Skill enabled="true"><Gem skillId="SparkPlayer" level="20"/></Skill>
<Skill enabled="true" includeInFullDPS="true" slot="Weapon 1" source="Item:1:Test Staff, Ashen Staff">
<Gem skillId="FireboltPlayer" level="20" enabled="true"/>
</Skill></Skills></PathOfBuilding2>"#).unwrap();
    let full = full_dps::calculate(&build, data(), &DataOrchestratorOptions::default()).unwrap();
    let bolts: Vec<_> = full
        .skills
        .iter()
        .filter(|row| row.skill_id == "FireboltPlayer")
        .collect();
    assert_eq!(bolts.len(), 1);
    assert_eq!(bolts[0].group_index, 1);
    assert!(bolts[0].hit_dps > 0.0);
}

#[test]
fn full_dps_preserves_fractional_instance_counts_and_omits_zero_counts() {
    let mut included = group("SparkPlayer", 1);
    included.gem_skills[0].count = Some(0.5);
    let mut build = base_build().add_socket_group(included);
    let options = DataOrchestratorOptions::default();
    let full = full_dps::calculate(&build, data(), &options).unwrap();
    close(full.dps, full.skills[0].hit_dps * 0.5);
    assert_eq!(full.skills[0].count, 0.5);
    build.socket_groups[0].group_count = Some(0.0);
    let full = full_dps::calculate(&build, data(), &options).unwrap();
    assert!(full.skills.is_empty());
    assert_eq!(full.dps, 0.0);
}

#[test]
fn disabled_gems_neither_support_nor_grant_full_dps_effects() {
    let plain = base_build().add_socket_group(group("SparkPlayer", 1));
    let options = DataOrchestratorOptions::default();
    let original = calculate_with_data(&plain, data(), &options).unwrap();
    let mut supported = plain.clone();
    supported.socket_groups[0] = supported.socket_groups[0]
        .clone()
        .with_gem_skill("SupportControlledDestructionPlayer", 1);
    let stronger = calculate_with_data(&supported, data(), &options).unwrap();
    assert!(stronger.dps > original.dps);
    supported.socket_groups[0].gem_skills[1].enabled = false;
    close(
        calculate_with_data(&supported, data(), &options)
            .unwrap()
            .dps,
        original.dps,
    );
    supported.socket_groups[0] = supported.socket_groups[0]
        .clone()
        .with_gem_skill("FrostboltPlayer", 20);
    supported.socket_groups[0].gem_skills[0].enabled = false;
    supported.socket_groups[0].gem_skills[2].count = Some(2.5);
    let full = full_dps::calculate(&supported, data(), &options).unwrap();
    assert_eq!(full.skills.len(), 1);
    assert_eq!(full.skills[0].skill_id, "FrostboltPlayer");
    assert_eq!(full.skills[0].count, 2.5);
    supported.socket_groups[0].gem_skills[2].enabled = false;
    let output = calculate_with_data(&supported, data(), &options).unwrap();
    assert_eq!(output.dps, 0.0);
    assert!(
        full_dps::calculate(&supported, data(), &options)
            .unwrap()
            .skills
            .is_empty()
    );
}

/// A supported hit is not necessarily an Armour Break, a kill of an Ignited
/// enemy, or another qualifying event. A cooldown only bounds the rate.
#[test]
fn support_granted_hits_keep_the_hit_without_borrowing_a_rate() {
    let options = DataOrchestratorOptions::default();
    for (host, support, effect, cooldown) in [
        (
            "SummonSkeletalSnipersPlayer",
            "SupportArmourExplosionPlayer",
            "TriggeredArmourExplosionPlayer",
            0.0,
        ),
        (
            "AxeChopPlayer",
            "SupportArmourExplosionPlayer",
            "TriggeredArmourExplosionPlayer",
            0.0,
        ),
        (
            "FireballPlayer",
            "SupportFieryDeathPlayer",
            "TriggeredFieryDeathPlayer",
            0.0,
        ),
        (
            "FireballPlayer",
            "SupportDeadlyCurrentPlayer",
            "TriggeredDeadlyCurrentPlayer",
            0.2,
        ),
        // skill_triggered_by_support_which_grants_it, without the Triggered type.
        (
            "EntanglePlayer",
            "SupportPoisonSporesPlayer",
            "TriggeredPoisonSporesPustulePlayer",
            1.0,
        ),
    ] {
        let mut build = base_build()
            .add_socket_group(group(host, 1).with_gem_skill(support, 1))
            .with_main_socket_group(1);
        let full = full_dps::calculate(&build, data(), &options).unwrap();
        assert!(full.skills[0].dps > 0.0, "{host}");
        close(full.dps, full.skills[0].dps);
        let row = full
            .skills
            .iter()
            .find(|row| row.skill_id == effect)
            .unwrap();
        assert!(row.error.is_none(), "{row:?}");
        assert_eq!(row.dps, 0.0, "{effect}");

        let metrics = calculate_skill_metrics(&build, data(), &options).unwrap();
        let metric = metrics
            .skills
            .iter()
            .find(|m| m.skill_id == effect)
            .unwrap();
        build.socket_groups[0].main_active_skill = Some(row.active_skill_index);
        let selected = calculate_with_data(&build, data(), &options).unwrap();
        for out in [&selected, metric.output.as_ref().unwrap()] {
            assert!(out.average_damage > 0.0, "{effect}");
            assert!(
                out.damage_components.iter().any(|part| part.avg() > 0.0),
                "{effect}"
            );
            assert_eq!(out.action_rate, 0.0, "{effect}");
            assert_eq!(out.effective_action_rate, 0.0, "{effect}");
            assert_eq!(out.skill_trigger_rate, 0.0, "{effect}");
            assert_eq!(out.dps, 0.0, "{effect}");
            assert_eq!(out.combined_dps, 0.0, "{effect}");
            if cooldown > 0.0 {
                assert!(
                    out.trigger_rate_cap > 0.0 && out.trigger_rate_cap <= 1.0 / cooldown + 1e-8,
                    "{effect}"
                );
            } else {
                assert_eq!(out.trigger_rate_cap, 0.0, "{effect}");
            }
        }
    }
}

#[test]
fn support_granted_hit_in_a_meta_group_needs_its_own_event() {
    let options = DataOrchestratorOptions::default();
    for meta in [
        "MetaCastOnCritPlayer",
        "MetaCastOnMeleeKillPlayer",
        "MetaCastWhenDamageTakenPlayer",
        "MetaCastWhenStunnedPlayer",
        "MetaCastWhileChannellingPlayer",
    ] {
        // Spark can supply Energy for Fireball, but cannot supply Fiery Death's kills.
        let build = base_build()
            .add_socket_group(
                group(meta, 1)
                    .with_gem_skill("FireballPlayer", 20)
                    .with_gem_skill("SupportFieryDeathPlayer", 1)
                    .with_main_active_skill(3),
            )
            .add_socket_group(SocketGroup::new().with_gem_skill("SparkPlayer", 20))
            .with_main_socket_group(1);
        let out = calculate_with_data(&build, data(), &options).unwrap();
        assert!(out.average_damage > 0.0, "{meta}");
        assert_eq!(out.action_rate, 0.0, "{meta}");
        assert_eq!(out.skill_trigger_rate, 0.0, "{meta}");
        assert_eq!(out.dps, 0.0, "{meta}");
        assert_eq!(out.combined_dps, 0.0, "{meta}");

        let full = full_dps::calculate(&build, data(), &options).unwrap();
        let row = |id| full.skills.iter().find(|row| row.skill_id == id).unwrap();
        let hit = row("TriggeredFieryDeathPlayer");
        assert!(hit.error.is_none(), "{hit:?}");
        assert_eq!(hit.dps, 0.0, "{meta}");
        let host = row("FireballPlayer");
        if meta == "MetaCastOnCritPlayer" {
            assert!(host.dps > 0.0, "{host:?}");
        }
        close(full.dps, host.dps);
    }
}

#[test]
fn support_granted_proxies_and_minions_keep_their_own_damage() {
    for (host, support, effect) in [
        (
            "FireballPlayer",
            "SupportLivingLightningPlayer",
            "LivingLightningZapSpell",
        ),
        (
            "ShieldWallPlayer",
            "SupportSkitteringStonePlayerTwo",
            "TriggeredSkitteringStonePlayerTwo",
        ),
    ] {
        let options = DataOrchestratorOptions {
            extra_modifier_texts: vec!["Triggered Spells deal 100% increased Damage".into()],
            ..Default::default()
        };
        let build = base_build()
            .add_socket_group(group(host, 1).with_gem_skill(support, 1))
            .with_main_socket_group(1);
        let full = full_dps::calculate(&build, data(), &options).unwrap();
        let row = full
            .skills
            .iter()
            .find(|row| row.skill_id == effect)
            .unwrap();
        assert!(row.hit_dps > 0.0, "{row:?}");
        let mut selected = build;
        selected.socket_groups[0].main_active_skill = Some(row.active_skill_index);
        let plain = calculate_with_data(&selected, data(), &options).unwrap();
        for meta in [
            "MetaCastOnCritPlayer",
            "MetaCastWhenDamageTakenPlayer",
            "MetaCastWhileChannellingPlayer",
        ] {
            selected.socket_groups[0] = group(meta, 1)
                .with_gem_skill(host, 20)
                .with_gem_skill(support, 1)
                .with_main_active_skill(row.active_skill_index + 1);
            let out = calculate_with_data(&selected, data(), &options).unwrap();
            assert_eq!(out.average_damage, plain.average_damage, "{meta} {effect}");
            assert_eq!(out.action_rate, plain.action_rate, "{meta} {effect}");
            assert_eq!(out.skill_trigger_rate, 0.0, "{meta} {effect}");
            assert_eq!(out.dps, plain.dps, "{meta} {effect}");
            let linked = full_dps::calculate(&selected, data(), &options).unwrap();
            let linked_row = linked
                .skills
                .iter()
                .find(|row| row.skill_id == effect)
                .unwrap();
            close(linked_row.hit_dps, row.hit_dps);
        }
    }
}

#[test]
fn blood_ground_without_hits_does_not_cull_for_other_skills() {
    // Count only Blood Ground in this group, excluding the host's own hits.
    let mut blood = group("AxeChopPlayer", 0)
        .with_gem_skill("SupportBloodNovaPlayer", 1)
        .with_gem_skill("SupportCullingStrikePlayerTwo", 1)
        .with_main_active_skill(2);
    blood.gem_skills[1]
        .stat_set_indexes
        .insert("TriggeredBloodNovaPlayer".into(), 2);
    let spark = group("SparkPlayer", 1);
    let options = DataOrchestratorOptions::against_reference_enemy();
    let plain = full_dps::calculate(
        &base_build().add_socket_group(spark.clone()),
        data(),
        &options,
    )
    .unwrap();
    let build = base_build()
        .add_socket_group(blood)
        .add_socket_group(spark)
        .with_main_socket_group(1);
    use pobr_build::SessionDetailExt;
    let session = pobr_build::calculate_with_data_session(&build, data(), &options).unwrap();
    let out = session.output();
    assert!(out.skill_total_dot > 0.0);
    assert_eq!(out.action_rate, 0.0);
    assert_eq!(out.cull_multiplier, 1.0);
    assert_eq!(out.culling_dps, 0.0);
    let cull_detail = session.derived_detail("CullMultiplier").unwrap();
    assert_eq!(cull_detail.formula, "1 + 0 * CullThreshold");
    assert_eq!(cull_detail.inputs, vec![("CullThreshold".into(), 0.0)]);
    close(out.combined_dps, out.skill_total_dot);
    let full = full_dps::calculate(&build, data(), &options).unwrap();
    close(
        full.skills
            .iter()
            .find(|row| row.skill_id == "SparkPlayer")
            .unwrap()
            .dps,
        plain.dps,
    );
    close(full.dps, plain.dps + out.skill_total_dot);
    let reserved = calculate_with_data(
        &build,
        data(),
        &DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "Enemies in your Presence have at least 10% of Life Reserved".into(),
            ],
            ..options
        },
    )
    .unwrap();
    close(reserved.combined_dps, out.skill_total_dot / 0.9);
}

#[test]
fn duplicate_granting_supports_count_the_same_witchtoads_once() {
    let support = "SupportDoedresUndoingPlayer";
    let curse = group("ElementalWeaknessPlayer", 1)
        .with_gem_skill(support, 1)
        .with_main_active_skill(2);
    let mut build = base_build()
        .add_socket_group(curse.clone())
        .with_main_socket_group(1);
    let options = DataOrchestratorOptions::default();
    let single = full_dps::calculate(&build, data(), &options).unwrap();
    assert!(single.dps > 0.0);
    build.socket_groups[0] = curse.with_gem_skill(support, 1);
    let out = calculate_with_data(&build, data(), &options).unwrap();
    let full = full_dps::calculate(&build, data(), &options).unwrap();
    assert_eq!(out.action_rate, 8.0, "{full:?}");
    close(full.dps, single.dps);
}

#[test]
fn support_granted_damage_requires_an_enabled_host_in_full_dps() {
    for support in ["SupportWastingHexPlayer", "SupportDoedresUndoingPlayer"] {
        let mut curse = group("ElementalWeaknessPlayer", 1).with_gem_skill(support, 1);
        curse.gem_skills[0].enabled = false;
        for group in [curse, group(support, 1)] {
            let build = base_build()
                .add_socket_group(group)
                .with_main_socket_group(1);
            let preview = calculate_with_data(&build, data(), &Default::default()).unwrap();
            assert!(preview.combined_dps > 0.0, "{support}");
            let full = full_dps::calculate(&build, data(), &Default::default()).unwrap();
            assert_eq!(full.dps, 0.0, "{full:?}");
            assert_eq!(full.skills.len(), 1);
            assert!(
                full.skills[0]
                    .unsupported_modifiers
                    .iter()
                    .any(|reason| reason.contains("no compatible host"))
            );
        }
    }
}
