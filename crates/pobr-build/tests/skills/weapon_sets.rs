//! The weapon set in use. A build uses one of its two weapon sets, and
//! modifiers "while using Weapon Set 1" or "2" apply to that set only. An
//! imported build uses the set its active item set names
//! (`useSecondWeaponSet`), unless its main skill is used with the other set:
//! a skill a weapon of that set grants, or a group set to it.

use pobr_build::{
    Build, CharacterIdentity, DataOrchestratorOptions, SocketGroup, WeaponSet,
    calculate_with_data_session, import_build,
};
use pobr_data::item::{EquipmentSlot, Item, ItemBaseId, ItemRarity, RolledDefence};

use crate::test_data as data;

/// A Ranger shooting Ice Shot, supported by Rigwald's Ferocity, from a bow
/// in the weapon set `set`.
fn ice_shot(set: WeaponSet) -> Build {
    let mut build = Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Ranger".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(
            SocketGroup::new()
                .with_slot("weapon1")
                .with_gem_skill("IceShotPlayer", 20)
                .with_gem_skill("SupportRigwaldsFerocityPlayer", 1),
        )
        .set_item(
            EquipmentSlot::Weapon1,
            Item {
                base: ItemBaseId::from("Crude Bow"),
                rarity: ItemRarity::Normal,
                quality: 0,
                corrupted: false,
                implicit_texts: vec![],
                modifier_texts: vec![],
                enchant_texts: vec![],
                rolled_defence: RolledDefence::default(),
                socketed: Vec::new(),
                parsed_stats: vec![],
            },
        );
    build.weapon_set = set;
    build
}

/// Rigwald's Ferocity: 30% increased Attack Speed and 15% less Damage in
/// the first set, 10% reduced Attack Speed and 30% more Damage in the
/// second.
#[test]
fn supported_skills_are_faster_in_the_first_set_and_stronger_in_the_second() {
    let data = data();
    let options = DataOrchestratorOptions::default();
    let first = calculate_with_data_session(&ice_shot(WeaponSet::First), &data, &options)
        .expect("calculates");
    let second = calculate_with_data_session(&ice_shot(WeaponSet::Second), &data, &options)
        .expect("calculates");

    let speed = first.output().action_rate / second.output().action_rate;
    assert!((speed - 1.30 / 0.90).abs() < 1e-9, "{speed}");
    let damage = second.output().total_hit_avg / first.output().total_hit_avg;
    assert!((damage - 1.30 / 0.85).abs() < 1e-6, "{damage}");
}

/// An imported build uses the weapon set its active item set names.
#[test]
fn an_imported_build_uses_the_set_its_item_set_names() {
    let xml = |second: bool| {
        format!(
            r#"<PathOfBuilding2>
<Build level="90" className="Ranger" ascendClassName="None"/>
<Items activeItemSet="1"><ItemSet id="1" useSecondWeaponSet="{second}"/></Items>
</PathOfBuilding2>"#
        )
    };
    let first = import_build(&xml(false)).expect("imports").build;
    let second = import_build(&xml(true)).expect("imports").build;
    assert_eq!(first.weapon_set, WeaponSet::First);
    assert_eq!(second.weapon_set, WeaponSet::Second);
}

/// A build code holding a staff in each set: the first grants Sigil of Power,
/// the second (held, `useSecondWeaponSet`) raises spell levels. `main` is the
/// main group: 1 lists the granted Sigil of Power, 2 is Fireball.
fn two_staves(main: u32) -> String {
    format!(
        r#"<PathOfBuilding2>
<Build level="90" className="Witch" ascendClassName="None" mainSocketGroup="{main}"/>
<Items activeItemSet="1">
<Item id="1">
Rarity: RARE
Granting Staff
Chiming Staff
Grants Skill: Level 20 Sigil of Power
</Item>
<Item id="2">
Rarity: RARE
Held Staff
Chiming Staff
+5 to Level of all Spell Skills
</Item>
<ItemSet id="1" useSecondWeaponSet="true">
<Slot name="Weapon 1" itemId="1"/>
<Slot name="Weapon 1 Swap" itemId="2"/>
</ItemSet>
</Items>
<Skills activeSkillSet="1"><SkillSet id="1">
<Skill enabled="true" mainActiveSkill="1"><Gem enabled="true" level="20" nameSpec="Sigil of Power" quality="0" skillId="SigilOfPowerPlayer"/></Skill>
<Skill enabled="true" mainActiveSkill="1"><Gem enabled="true" level="20" nameSpec="Fireball" quality="0" skillId="FireballPlayer"/></Skill>
<Skill enabled="true" slot="Weapon 1" source="Item:1:Granting Staff, Chiming Staff"><Gem enabled="true" level="20" nameSpec="Sigil of Power" quality="0" skillId="SigilOfPowerPlayer"/></Skill>
</SkillSet></Skills>
</PathOfBuilding2>"#
    )
}

fn has_line(item: Option<&Item>, line: &str) -> bool {
    item.is_some_and(|item| {
        item.implicit_texts
            .iter()
            .chain(&item.modifier_texts)
            .any(|text| text == line)
    })
}

/// A skill a weapon grants is used holding that weapon: when the main skill
/// is one, the calculation uses the weapon's set, and the skills usable in
/// either set are used in the set the character holds.
#[test]
fn a_main_skill_a_weapon_grants_is_used_in_that_weapons_set() {
    let granted = import_build(&two_staves(1)).expect("imports").build;
    assert_eq!(granted.weapon_set, WeaponSet::First);
    assert!(has_line(
        granted.items.get(&EquipmentSlot::Weapon1),
        "Grants Skill: Level 20 Sigil of Power"
    ));
    assert!(has_line(
        granted.other_weapons.get(&EquipmentSlot::Weapon1),
        "+5 to Level of all Spell Skills"
    ));
    let sets: Vec<_> = granted.socket_groups.iter().map(|g| g.weapon_set).collect();
    assert_eq!(sets, vec![Some(1), Some(2), Some(1)]);

    // Fireball is used in the held set.
    let held = import_build(&two_staves(2)).expect("imports").build;
    assert_eq!(held.weapon_set, WeaponSet::Second);
    assert!(has_line(
        held.items.get(&EquipmentSlot::Weapon1),
        "+5 to Level of all Spell Skills"
    ));
    let sets: Vec<_> = held.socket_groups.iter().map(|g| g.weapon_set).collect();
    assert_eq!(sets, vec![None, None, Some(1)]);
}

/// Discipline needs 88 Intelligence at level 15 and 80 at level 14. The
/// granting set has 84, after replacing two +5 Intelligence passives with
/// one, even though the selected set has 89. Its 185 total ES is added after
/// the character's 117 base ES and 53% increased ES.
#[test]
fn other_weapon_tree_controls_granted_skill_requirements() {
    let xml = r#"<PathOfBuilding2>
<Build level="100" className="Huntress" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec treeVersion="0_5" nodes="48198,49220,42658">
<WeaponSet1 nodes="48198,49220"/><WeaponSet2 nodes="42658"/>
<Overrides><AttributeOverride intNodes="42658"/></Overrides>
</Spec></Tree>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Granting Sceptre
Stoic Sceptre
Implicits: 1
Grants Skill: Level 19 Discipline
</Item><ItemSet id="1"><Slot name="Weapon 1 Swap" itemId="1"/></ItemSet></Items>
<Skills><Skill enabled="true"><Gem skillId="SparkPlayer" level="1" enabled="true"/></Skill>
<Skill enabled="true" slot="Weapon 1 Swap" source="Item:1:Granting Sceptre, Stoic Sceptre">
<Gem skillId="DisciplinePlayer" level="19" quality="0" enabled="true"/>
</Skill></Skills></PathOfBuilding2>"#;
    let build = import_build(xml).unwrap().build;
    let options = DataOrchestratorOptions {
        extra_modifier_texts: vec![
            "+72 to Intelligence".into(),
            "+100 to Strength".into(),
            "+117 to maximum Energy Shield".into(),
            "53% increased maximum Energy Shield".into(),
        ],
        ..Default::default()
    };
    let session = calculate_with_data_session(&build, data(), &options).unwrap();
    assert_eq!(session.output().intelligence, 89.0);
    assert_eq!(session.output().energy_shield, 364.0);
    let diagnosis = pobr_build::diagnose(&build, data(), &options).unwrap();
    let discipline = diagnosis
        .skills
        .iter()
        .find(|skill| skill.skill_id == "DisciplinePlayer")
        .unwrap();
    assert_eq!(discipline.gem_level, 14);
}

/// The off-set gem reads that set's Endless Blizzard and Paragon, while the
/// selected-set gem keeps its own two points of skill quality.
#[test]
fn other_weapon_tree_controls_skill_levels_and_quality() {
    use pobr_data::passive_tree::NodeId;
    let mut first = SocketGroup::new().with_gem_skill("IceShotPlayer", 20);
    first.weapon_set = Some(1);
    let mut second = first.clone();
    second.weapon_set = Some(2);
    let mut build = Build::new()
        .add_socket_group(first)
        .add_socket_group(second);
    build.tree.allocated_nodes = vec![NodeId(34882)];
    build.other_weapon_set_nodes = Some(vec![NodeId(19955), NodeId(20686)]);
    let diagnosis =
        pobr_build::diagnose(&build, data(), &DataOrchestratorOptions::default()).unwrap();
    let usage = pobr_build::usage::line_usage(&diagnosis, &build, data());
    assert_eq!(
        usage
            .skills
            .iter()
            .map(|skill| (skill.level, skill.quality))
            .collect::<Vec<_>>(),
        [(20, 2), (21, 5)]
    );
}

#[test]
fn other_weapon_tree_preserves_imported_jewels_until_their_socket_is_active() {
    for held_second in [false, true] {
        for (first_allocated, second_allocated) in
            [(true, true), (true, false), (false, true), (false, false)]
        {
            let first = if first_allocated { "2491" } else { "" };
            let second = if second_allocated { "7960" } else { "" };
            let nodes = [first, second]
                .into_iter()
                .filter(|n| !n.is_empty())
                .collect::<Vec<_>>()
                .join(",");
            let xml = format!(
                r#"<PathOfBuilding2><Build level="100" className="Ranger"/>
<Tree activeSpec="1"><Spec treeVersion="0_5" nodes="{nodes}">
<WeaponSet1 nodes="{first}"/><WeaponSet2 nodes="{second}"/>
<Sockets><Socket nodeId="2491" itemId="1"/><Socket nodeId="7960" itemId="2"/><Socket nodeId="21984" itemId="3"/></Sockets>
</Spec></Tree>
<Items activeItemSet="1">
<Item id="1">Rarity: UNIQUE
Prism of Belief
Diamond
+3 to Level of all Ice Shot Skills</Item>
<Item id="2">Rarity: UNIQUE
Prism of Belief
Diamond
+3 to Level of all Ice Shot Skills</Item>
<Item id="3">Rarity: UNIQUE
Prism of Belief
Diamond
+9 to Level of all Ice Shot Skills</Item>
<ItemSet id="1" useSecondWeaponSet="{held_second}"/></Items>
<Skills>
<Skill enabled="true" set1="true" set2="false"><Gem skillId="IceShotPlayer" level="20" enabled="true"/></Skill>
<Skill enabled="true" set1="false" set2="true"><Gem skillId="IceShotPlayer" level="20" enabled="true"/></Skill>
</Skills></PathOfBuilding2>"#
            );
            let mut build = import_build(&xml).unwrap().build;
            let levels = |build: &Build| {
                pobr_build::diagnose(build, data(), &DataOrchestratorOptions::default())
                    .unwrap()
                    .skills
                    .into_iter()
                    .filter(|skill| skill.skill_id == "IceShotPlayer")
                    .map(|skill| skill.gem_level + skill.bonus_levels)
                    .collect::<Vec<_>>()
            };
            let first_level = if first_allocated { 23 } else { 20 };
            let second_level = if second_allocated { 23 } else { 20 };
            assert_eq!(
                levels(&build),
                [first_level, second_level],
                "held second={held_second}, allocations={nodes}"
            );
            // Preparing a pending jewel cannot re-enable a disabled skill.
            build.socket_groups[1].enabled = false;
            assert_eq!(levels(&build), [first_level]);
        }
    }
}

#[test]
fn weapon_restricted_attacks_take_levels_from_the_usable_set() {
    use pobr_data::passive_tree::NodeId;
    for (skill, level, weapon, bonus, expected) in [
        (
            "OilGrenadePlayer",
            21,
            "Siege Crossbow",
            "+5 to Level of all Projectile Skills",
            26,
        ),
        ("EscapeShotPlayer", 1, "Crude Bow", "", 2),
        ("Melee1HMacePlayer", 20, "Flanged Mace", "", 24),
        ("BoneshatterPlayer", 1, "Oak Greathammer", "", 5),
        (
            "FireTrapPlayer",
            20,
            "Basket Trap",
            "+2 to Level of all Fire Skills",
            22,
        ),
        (
            "FireTrapThrowPlayer",
            20,
            "Basket Trap",
            "+2 to Level of all Fire Skills",
            22,
        ),
    ] {
        let mut build = Build::new()
            .add_socket_group(SocketGroup::new().with_gem_skill("FireballPlayer", 1))
            .add_socket_group(
                SocketGroup::new()
                    .with_active_skill(skill, level)
                    .with_gem_skill(skill, level),
            );
        let item = |base: &str, bonus: &str| Item {
            base: base.into(),
            rarity: ItemRarity::Rare,
            quality: 0,
            corrupted: false,
            implicit_texts: vec![],
            modifier_texts: (!bonus.is_empty())
                .then(|| bonus.into())
                .into_iter()
                .collect(),
            enchant_texts: vec![],
            rolled_defence: RolledDefence::default(),
            socketed: vec![],
            parsed_stats: vec![],
        };
        build.items.insert(
            EquipmentSlot::Weapon1,
            item("Striking Quarterstaff", "+4 to Level of all Attack Skills"),
        );
        build
            .other_weapons
            .insert(EquipmentSlot::Weapon1, item(weapon, bonus));
        build.other_weapon_set_nodes = Some(vec![NodeId(19955)]); // +1 Cold Skill level
        build
            .config
            .global_modifier_texts
            .push("+4 to Level of all Melee Skills".into());
        let diagnosis =
            pobr_build::diagnose(&build, data(), &DataOrchestratorOptions::default()).unwrap();
        let usage = pobr_build::usage::line_usage(&diagnosis, &build, data());
        let resolved = usage
            .skills
            .iter()
            .find(|entry| entry.skill_id == skill)
            .unwrap();
        assert_eq!(resolved.level, expected, "{skill}");
    }
}

/// Enablement is a player choice; the active weapon context gates inspected
/// attacks and overview rows while all-set reservation still reads Blink.
#[test]
fn inactive_groups_keep_reservation_without_becoming_main_or_overview_attacks() {
    use pobr_build::{calculate_skill_metrics, resolve_main_skill_selection};
    let data = data();
    let mut other = SocketGroup::new().with_gem_skill("FireballPlayer", 20);
    other.weapon_set = Some(2);
    let mut blink = SocketGroup::new().with_gem_skill("BlinkReservationPlayer", 20);
    blink.weapon_set = Some(2);
    let mut build = Build::new()
        .add_socket_group(other)
        .add_socket_group(
            SocketGroup::new()
                .with_gem_skill("CometPlayer", 20)
                .with_enabled(false),
        )
        .add_socket_group(SocketGroup::new().with_gem_skill("SparkPlayer", 20))
        .add_socket_group(blink);
    let options = DataOrchestratorOptions::default();
    assert_eq!(
        resolve_main_skill_selection(&build, data),
        Some((2, 1, "SparkPlayer".into()))
    );
    let panel = calculate_with_data_session(&build, data, &options).unwrap();
    assert_eq!(panel.output().spirit_reserved, 60.0);
    let rows = calculate_skill_metrics(&build, data, &options).unwrap();
    assert_eq!(
        rows.skills
            .iter()
            .map(|row| row.group_index)
            .collect::<Vec<_>>(),
        [2]
    );
    assert_eq!(
        rows.skills[0].output.as_ref().unwrap().dps,
        panel.output().dps
    );

    // A stale explicit index cannot silently substitute another skill or use
    // the wrong weapons; it is valid again when that context is selected.
    build.main_socket_group = Some(1);
    assert!(resolve_main_skill_selection(&build, data).is_none());
    build.weapon_set = WeaponSet::Second;
    assert_eq!(
        resolve_main_skill_selection(&build, data),
        Some((0, 1, "FireballPlayer".into()))
    );
    let rows = calculate_skill_metrics(&build, data, &options).unwrap();
    assert_eq!(
        rows.skills
            .iter()
            .map(|row| row.group_index)
            .collect::<Vec<_>>(),
        [0, 2, 3, 3]
    );
    build.socket_groups[3].enabled = false;
    assert_eq!(
        calculate_with_data_session(&build, data, &options)
            .unwrap()
            .output()
            .spirit_reserved,
        0.0
    );
}

#[test]
fn energy_sources_are_evaluated_only_in_their_weapon_context() {
    let data = data();
    let mut meta = SocketGroup::new()
        .with_gem_skill("MetaCastOnCritPlayer", 20)
        .with_gem_skill("CometPlayer", 20);
    meta.main_active_skill = Some(2);
    let mut source = SocketGroup::new().with_gem_skill("SparkPlayer", 20);
    source.weapon_set = Some(2);
    let mut build = Build::new()
        .add_socket_group(meta)
        .add_socket_group(source)
        .with_main_socket_group(1);
    let options = DataOrchestratorOptions {
        extra_modifier_texts: vec!["10000% increased Spell Damage".into()],
        mode_effective: true,
        ..Default::default()
    };
    let first = calculate_with_data_session(&build, data, &options).unwrap();
    assert!(first.output().energy_trigger_source.is_none());
    build.weapon_set = WeaponSet::Second;
    let second = calculate_with_data_session(&build, data, &options).unwrap();
    assert_eq!(
        second.output().energy_trigger_source.as_deref(),
        Some("SparkPlayer")
    );

    // Inactive sources cannot occupy the bounded candidate list and hide a
    // slower source that can actually be used with the current weapons.
    build.weapon_set = WeaponSet::First;
    for _ in 0..5 {
        build.socket_groups.push(build.socket_groups[1].clone());
    }
    build
        .socket_groups
        .push(SocketGroup::new().with_gem_skill("FireballPlayer", 20));
    let crowded = calculate_with_data_session(&build, data, &options).unwrap();
    assert_eq!(
        crowded.output().energy_trigger_source.as_deref(),
        Some("FireballPlayer")
    );
}

#[test]
fn trap_skills_autobind_to_trap_tool_set_and_1_0_supports_scale_without_unknowns() {
    let data = data();
    let base_options = DataOrchestratorOptions::default();

    // Weapon Set 1 has a Wooden Club; Weapon Set 2 has Basket Trap (TrapTool).
    // An unbound Fire Trap group must auto-bind away from Set 1 to Set 2 (unresolved when
    // Set 1 is active, resolved with non-zero DPS when Set 2 is active).
    let trap_xml = |use_second: bool, supports: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Ranger" ascendClassName="None" mainSocketGroup="1"/>
<Items activeItemSet="1">
<Item id="1">Rarity: NORMAL
Wooden Club
</Item>
<Item id="2">Rarity: NORMAL
Basket Trap
</Item>
<ItemSet id="1" useSecondWeaponSet="{use_second}">
<Slot name="Weapon 1" itemId="1"/>
<Slot name="Weapon 1 Swap" itemId="2"/>
</ItemSet>
</Items>
<Skills activeSkillSet="1"><SkillSet id="1">
<Skill enabled="true"><Gem enabled="true" level="20" nameSpec="Fire Trap" quality="0" skillId="FireTrapPlayer"/>{supports}</Skill>
</SkillSet></Skills>
</PathOfBuilding2>"#
        )
    };

    let trap_set1 = import_build(&trap_xml(false, ""))
        .expect("import Fire Trap Set 1")
        .build;
    assert_eq!(
        pobr_build::resolve_main_skill_selection(&trap_set1, data),
        None,
        "unbound FireTrapPlayer should auto-bind away from Set 1 (Wooden Club) to Set 2 (TrapTool)"
    );

    let trap_plain_import = import_build(&trap_xml(true, "")).expect("import Fire Trap Set 2");
    assert_eq!(
        trap_plain_import.build.socket_groups[0].weapon_set, None,
        "XML does not pin weapon set explicitly"
    );
    assert_eq!(
        pobr_build::resolve_main_skill_selection(&trap_plain_import.build, data),
        Some((0, 1, "FireTrapPlayer".into()))
    );
    let trap_plain_diag = pobr_build::diagnose(&trap_plain_import.build, data, &base_options)
        .expect("diagnose Fire Trap");
    assert!(
        trap_plain_diag.session.output().dps > 0.0,
        "FireTrapPlayer on active Set 2 TrapTool should deal non-zero DPS, got {}",
        trap_plain_diag.session.output().dps
    );
    assert!(trap_plain_diag.session.output().total_hit_avg > 0.0);

    let ignite_options = DataOrchestratorOptions {
        extra_modifier_texts: vec!["100% chance to Ignite".into()],
        ..Default::default()
    };
    let trap_ignite_plain =
        calculate_with_data_session(&trap_plain_import.build, data, &ignite_options)
            .expect("calc Fire Trap with ignite");
    let trap_supported_import = import_build(&trap_xml(
        true,
        r#"<Gem enabled="true" level="1" nameSpec="Deadly Ignites III" quality="0" skillId="SupportDeadlyIgnitesPlayerThree"/>
<Gem enabled="true" level="1" nameSpec="Prolonged Electrocution" quality="0" skillId="SupportProlongedElectrocutionPlayer"/>"#,
    ))
    .expect("import supported Fire Trap");
    let trap_supported_diag =
        pobr_build::diagnose(&trap_supported_import.build, data, &ignite_options)
            .expect("diagnose supported Fire Trap");
    let hit_ratio = trap_supported_diag.session.output().total_hit_avg
        / trap_ignite_plain.output().total_hit_avg;
    assert!((hit_ratio - 0.6).abs() < 1e-6, "hit ratio {hit_ratio}");
    assert!(
        trap_supported_diag.session.output().ignite_dps > trap_ignite_plain.output().ignite_dps,
        "Deadly Ignites III should increase ignite DPS: {} -> {}",
        trap_ignite_plain.output().ignite_dps,
        trap_supported_diag.session.output().ignite_dps
    );

    // FireTrapThrowPlayer also auto-binds (ThrowsTrap -> TrapTool) and maps SupportMultiTrapPlayer.
    let multi_trap_xml = |use_second: bool| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Ranger" ascendClassName="None" mainSocketGroup="1"/>
<Items activeItemSet="1">
<Item id="1">Rarity: NORMAL
Wooden Club
</Item>
<Item id="2">Rarity: NORMAL
Basket Trap
</Item>
<ItemSet id="1" useSecondWeaponSet="{use_second}">
<Slot name="Weapon 1" itemId="1"/>
<Slot name="Weapon 1 Swap" itemId="2"/>
</ItemSet>
</Items>
<Skills activeSkillSet="1"><SkillSet id="1">
<Skill enabled="true"><Gem enabled="true" level="20" nameSpec="Fire Trap" quality="0" skillId="FireTrapThrowPlayer"/>
<Gem enabled="true" level="1" nameSpec="Cluster Traps" quality="0" skillId="SupportMultiTrapPlayer"/></Skill>
</SkillSet></Skills>
</PathOfBuilding2>"#
        )
    };
    let multi_trap_set1 = import_build(&multi_trap_xml(false))
        .expect("import FireTrapThrow Set 1")
        .build;
    assert_eq!(
        pobr_build::resolve_main_skill_selection(&multi_trap_set1, data),
        None
    );
    let multi_trap_build = import_build(&multi_trap_xml(true))
        .expect("import FireTrapThrow Set 2")
        .build;
    assert_eq!(
        pobr_build::resolve_main_skill_selection(&multi_trap_build, data),
        Some((0, 1, "FireTrapThrowPlayer".into()))
    );
    let multi_trap_diag =
        pobr_build::diagnose(&multi_trap_build, data, &base_options).expect("diagnose multi trap");
    assert_eq!(
        multi_trap_diag
            .main_skill
            .as_ref()
            .map(|m| m.skill_id.as_str()),
        Some("FireTrapThrowPlayer")
    );
    let dmg_more = multi_trap_diag.session.mod_db().more(
        multi_trap_diag.session.config(),
        &[pobr_data::modifier::ModName::from("Damage")],
    );
    assert!(
        (dmg_more - 0.7).abs() < 1e-6,
        "SupportMultiTrapPlayer (-30% more Damage) should apply via Set 2 auto-binding, got {dmg_more}"
    );

    // Verify Meginord's Pride (+20% more), Long Fuse (+30% more), Echoing Cry (-40% more dmg / -50% more AoE),
    // and Decay (-25% more) on valid target active skills without unknown_stats entries for the mapped stats.
    let club = Item {
        base: ItemBaseId::from("Wooden Club"),
        rarity: ItemRarity::Normal,
        quality: 0,
        corrupted: false,
        implicit_texts: vec![],
        modifier_texts: vec![],
        enchant_texts: vec![],
        rolled_defence: RolledDefence::default(),
        socketed: Vec::new(),
        parsed_stats: vec![],
    };
    let build_skill = |active_id: &str, support_id: Option<&str>| {
        let mut group = SocketGroup::new().with_gem_skill(active_id, 20);
        if let Some(sup) = support_id {
            group = group.with_gem_skill(sup, 1);
        }
        Build::new()
            .with_character(CharacterIdentity {
                level: 80,
                class_name: "Warrior".into(),
                ascendancy_name: String::new(),
            })
            .set_item(EquipmentSlot::Weapon1, club.clone())
            .add_socket_group(group)
    };

    let meginord_base =
        calculate_with_data_session(&build_skill("BoneshatterPlayer", None), data, &base_options)
            .unwrap();
    let meginord_diag = pobr_build::diagnose(
        &build_skill("BoneshatterPlayer", Some("SupportMeginordsPridePlayer")),
        data,
        &base_options,
    )
    .unwrap();
    let meginord_ratio =
        meginord_diag.session.output().total_hit_avg / meginord_base.output().total_hit_avg;
    assert!(
        (meginord_ratio - 1.2).abs() < 1e-6,
        "Meginord ratio {meginord_ratio}"
    );

    let long_fuse_base =
        calculate_with_data_session(&build_skill("EarthquakePlayer", None), data, &base_options)
            .unwrap();
    let long_fuse_diag = pobr_build::diagnose(
        &build_skill("EarthquakePlayer", Some("SupportLongFusePlayer")),
        data,
        &base_options,
    )
    .unwrap();
    let long_fuse_ratio =
        long_fuse_diag.session.output().total_hit_avg / long_fuse_base.output().total_hit_avg;
    assert!(
        (long_fuse_ratio - 1.3).abs() < 1e-6,
        "Long Fuse ratio {long_fuse_ratio}"
    );

    let cry_base =
        calculate_with_data_session(&build_skill("InfernalCryPlayer", None), data, &base_options)
            .unwrap();
    let cry_diag = pobr_build::diagnose(
        &build_skill("InfernalCryPlayer", Some("SupportEchoingCryPlayer")),
        data,
        &base_options,
    )
    .unwrap();
    let cry_aoe_ratio = cry_diag.session.output().aoe_area_mod / cry_base.output().aoe_area_mod;
    assert!(
        (cry_aoe_ratio - 0.5).abs() < 1e-6,
        "Echoing Cry AoE ratio {cry_aoe_ratio}"
    );
    let cry_dmg_more = cry_diag.session.mod_db().more(
        cry_diag.session.config(),
        &[pobr_data::modifier::ModName::from("Damage")],
    );
    assert!(
        (cry_dmg_more - 0.6).abs() < 1e-6,
        "Echoing Cry Damage more {cry_dmg_more}"
    );

    let decay_base =
        calculate_with_data_session(&build_skill("ContagionPlayer", None), data, &base_options)
            .unwrap();
    let decay_diag = pobr_build::diagnose(
        &build_skill("ContagionPlayer", Some("SupportDecayPlayer")),
        data,
        &base_options,
    )
    .unwrap();
    assert!(decay_base.output().total_dot_dps > 0.0);
    let decay_ratio = decay_diag.session.output().total_dot_dps / decay_base.output().total_dot_dps;
    assert!(
        (decay_ratio - 0.75).abs() < 1e-6,
        "Decay DoT ratio {decay_ratio}"
    );

    let mapped_support_stats = [
        "support_echoing_cry_damage_+%_final",
        "support_echoing_cry_area_of_effect_+%_final",
        "support_stronger_ignites_hit_damage_+%_final",
        "support_stronger_ignites_ignite_effect_+%_final",
        "support_decay_damage_+%_final",
        "support_meginord_damage_+%_final",
        "support_clustertrap_damage_+%_final",
        "support_long_fuse_detonation_damage_+%_final",
        "active_skill_electrocute_duration_+%_final",
    ];
    for diag in [
        &trap_supported_diag,
        &multi_trap_diag,
        &meginord_diag,
        &long_fuse_diag,
        &cry_diag,
        &decay_diag,
    ] {
        for (_, stat) in &diag.unknown_stats {
            assert!(
                !mapped_support_stats.contains(&stat.as_str()),
                "mapped stat unexpectedly reported unknown: {stat} (all: {:?})",
                diag.unknown_stats
            );
        }
    }
}
