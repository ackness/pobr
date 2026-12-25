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
                mod_line_meta: Vec::new(),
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
        granted
            .inactive_weapons
            .get(&WeaponSet::Second)
            .and_then(|weapons| weapons.get(&EquipmentSlot::Weapon1)),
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
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes="48198,49220,42658">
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
    build
        .inactive_weapon_set_nodes
        .insert(WeaponSet::Second, vec![NodeId(19955), NodeId(20686)]);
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
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes="{nodes}">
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
            mod_line_meta: Vec::new(),
        };
        build.items.insert(
            EquipmentSlot::Weapon1,
            item("Striking Quarterstaff", "+4 to Level of all Attack Skills"),
        );
        build.set_inactive_weapon(
            WeaponSet::Second,
            EquipmentSlot::Weapon1,
            item(weapon, bonus),
        );
        build
            .inactive_weapon_set_nodes
            .insert(WeaponSet::Second, vec![NodeId(19955)]); // +1 Cold Skill level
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

    let two_valid_sets = import_build(
        r#"<PathOfBuilding2>
<Build level="80" className="Ranger" ascendClassName="None" mainSocketGroup="1"/>
<Items activeItemSet="1">
<Item id="1">Rarity: NORMAL
Basket Trap
</Item>
<Item id="2">Rarity: NORMAL
Lead Trap
</Item>
<ItemSet id="1" useSecondWeaponSet="false">
<Slot name="Weapon 1" itemId="1"/>
<Slot name="Weapon 1 Swap" itemId="2"/>
</ItemSet>
</Items>
<Skills activeSkillSet="1"><SkillSet id="1">
<Skill enabled="true"><Gem enabled="true" level="20" nameSpec="Fire Trap" quality="0" skillId="FireTrapPlayer"/></Skill>
</SkillSet></Skills>
</PathOfBuilding2>"#,
    )
    .expect("import two valid trap sets")
    .build;
    assert_eq!(
        pobr_build::resolve_main_skill_selection(&two_valid_sets, data),
        Some((0, 1, "FireTrapPlayer".into()))
    );
    assert!(
        calculate_with_data_session(&two_valid_sets, data, &base_options)
            .expect("calc two valid trap sets")
            .output()
            .dps
            > 0.0
    );

    let neither_trap_set = import_build(
        r#"<PathOfBuilding2>
<Build level="80" className="Ranger" ascendClassName="None" mainSocketGroup="1"/>
<Items activeItemSet="1">
<Item id="1">Rarity: NORMAL
Wooden Club
</Item>
<ItemSet id="1" useSecondWeaponSet="false">
<Slot name="Weapon 1" itemId="1"/>
</ItemSet>
</Items>
<Skills activeSkillSet="1"><SkillSet id="1">
<Skill enabled="true"><Gem enabled="true" level="20" nameSpec="Fire Trap" quality="0" skillId="FireTrapPlayer"/></Skill>
</SkillSet></Skills>
</PathOfBuilding2>"#,
    )
    .expect("import neither valid trap set")
    .build;
    assert_eq!(
        pobr_build::resolve_main_skill_selection(&neither_trap_set, data),
        None
    );
    let neither_diag =
        pobr_build::diagnose(&neither_trap_set, data, &base_options).expect("diagnose neither set");
    assert_eq!(neither_diag.session.output().total_hit_avg, 0.0);
    assert_eq!(neither_diag.session.output().dps, 0.0);
    assert!(
        neither_diag
            .session
            .unsupported_modifier_texts()
            .iter()
            .any(|line| line.contains("requires TrapTool")),
        "expected TrapTool incompatibility message in {:?}",
        neither_diag.session.unsupported_modifier_texts()
    );

    let mut incompatible_pinned = import_build(&trap_xml(false, ""))
        .expect("import pinned trap build")
        .build;
    incompatible_pinned.socket_groups[0].weapon_set = Some(1);
    assert_eq!(
        pobr_build::resolve_main_skill_selection(&incompatible_pinned, data),
        None
    );
    let pinned_diag = pobr_build::diagnose(&incompatible_pinned, data, &base_options)
        .expect("diagnose incompatible pinned");
    assert_eq!(pinned_diag.session.output().total_hit_avg, 0.0);
    assert_eq!(pinned_diag.session.output().dps, 0.0);
    assert!(
        pinned_diag
            .session
            .unsupported_modifier_texts()
            .iter()
            .any(|line| line.contains("requires TrapTool")),
        "expected TrapTool incompatibility message in {:?}",
        pinned_diag.session.unsupported_modifier_texts()
    );

    // FireTrapThrowPlayer also auto-binds (ThrowsTrap -> TrapTool), propagates Cluster Traps
    // damage penalty once to its own TriggeredByTrap effect (mainActiveSkill=1), and never leaks to
    // unrelated skills in the same socket group.
    let multi_trap_xml = |use_second: bool,
                          main_active_skill: usize,
                          extra_gems: &str,
                          supports: &str| {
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
<Skill enabled="true" mainActiveSkill="{main_active_skill}"><Gem enabled="true" level="20" nameSpec="Fire Trap" quality="0" skillId="FireTrapThrowPlayer"/>
{extra_gems}{supports}</Skill>
</SkillSet></Skills>
</PathOfBuilding2>"#
        )
    };
    let multi_trap_set1 = import_build(&multi_trap_xml(
        false,
        2,
        "",
        r#"<Gem enabled="true" level="1" nameSpec="Cluster Traps" quality="0" skillId="SupportMultiTrapPlayer"/>"#,
    ))
    .expect("import FireTrapThrow Set 1")
    .build;
    assert_eq!(
        pobr_build::resolve_main_skill_selection(&multi_trap_set1, data),
        None
    );
    let multi_trap_throw = import_build(&multi_trap_xml(
        true,
        2,
        "",
        r#"<Gem enabled="true" level="1" nameSpec="Cluster Traps" quality="0" skillId="SupportMultiTrapPlayer"/>"#,
    ))
    .expect("import FireTrapThrow Set 2")
    .build;
    assert_eq!(
        pobr_build::resolve_main_skill_selection(&multi_trap_throw, data),
        Some((0, 2, "FireTrapThrowPlayer".into()))
    );
    let multi_trap_more_pct = data
        .effect_stats("SupportMultiTrapPlayer", 1, 0, None)
        .all()
        .find(|s| {
            matches!(
                s.stat.as_str(),
                "support_clustertrap_damage_+%_final" | "support_multithrow_damage_+%_final"
            )
        })
        .map(|s| s.value)
        .expect("SupportMultiTrapPlayer damage more stat");
    let multi_trap_dmg_mult = 1.0 + multi_trap_more_pct / 100.0;
    let multi_trap_diag =
        pobr_build::diagnose(&multi_trap_throw, data, &base_options).expect("diagnose multi trap");
    let dmg_more = multi_trap_diag.session.mod_db().more(
        multi_trap_diag.session.config(),
        &[pobr_data::modifier::ModName::from("Damage")],
    );
    assert!(
        (dmg_more - multi_trap_dmg_mult).abs() < 1e-6,
        "SupportMultiTrapPlayer ({multi_trap_more_pct}% more Damage) should apply on throw stage, got {dmg_more}"
    );

    let fire_trap_dmg_plain = import_build(&multi_trap_xml(true, 1, "", ""))
        .expect("import plain Fire Trap damage effect")
        .build;
    assert_eq!(
        pobr_build::resolve_main_skill_selection(&fire_trap_dmg_plain, data),
        Some((0, 1, "FireTrapPlayer".into()))
    );
    let fire_trap_dmg_multi = import_build(&multi_trap_xml(
        true,
        1,
        "",
        r#"<Gem enabled="true" level="1" nameSpec="Cluster Traps" quality="0" skillId="SupportMultiTrapPlayer"/>"#,
    ))
    .expect("import Fire Trap damage effect with Cluster Traps")
    .build;
    let plain_hit = calculate_with_data_session(&fire_trap_dmg_plain, data, &base_options)
        .unwrap()
        .output()
        .total_hit_avg;
    let multi_trap_effect_diag = pobr_build::diagnose(&fire_trap_dmg_multi, data, &base_options)
        .expect("diagnose Fire Trap damage effect with Cluster Traps");
    assert!(plain_hit > 0.0);
    let cluster_ratio = multi_trap_effect_diag.session.output().total_hit_avg / plain_hit;
    assert!(
        (cluster_ratio - multi_trap_dmg_mult).abs() < 1e-6,
        "Cluster Traps should penalize FireTrapPlayer damaging effect once ({multi_trap_dmg_mult}), got {cluster_ratio}"
    );

    // The selected Fireball is a separate gem. Its unrestricted selection
    // must not fall back to the first identified gem's TrapTool requirement.
    let fireball_set1 = import_build(&multi_trap_xml(
        false,
        3,
        r#"<Gem enabled="true" level="20" skillId="FireballPlayer"/>"#,
        "",
    ))
    .unwrap()
    .build;
    assert_eq!(
        pobr_build::resolve_main_skill_selection(&fireball_set1, data),
        Some((0, 3, "FireballPlayer".into()))
    );
    let fireball_plain = import_build(&multi_trap_xml(
        true,
        3,
        r#"<Gem enabled="true" level="20" nameSpec="Fireball" quality="0" skillId="FireballPlayer"/>"#,
        "",
    ))
    .unwrap()
    .build;
    let fireball_with_cluster = import_build(&multi_trap_xml(
        true,
        3,
        r#"<Gem enabled="true" level="20" nameSpec="Fireball" quality="0" skillId="FireballPlayer"/>"#,
        r#"<Gem enabled="true" level="1" nameSpec="Cluster Traps" quality="0" skillId="SupportMultiTrapPlayer"/>"#,
    ))
    .unwrap()
    .build;
    let fireball_ratio = calculate_with_data_session(&fireball_with_cluster, data, &base_options)
        .unwrap()
        .output()
        .total_hit_avg
        / calculate_with_data_session(&fireball_plain, data, &base_options)
            .unwrap()
            .output()
            .total_hit_avg;
    assert!(
        (fireball_ratio - 1.0).abs() < 1e-6,
        "Cluster Traps must not leak to unrelated FireballPlayer in same group: {fireball_ratio}"
    );

    // Prolonged Electrocution on Electrocution Trap extends observable ElectrocuteDuration by 1.25x
    // without leaving active_skill_electrocute_duration_+%_final unread.
    let elec_trap_build = |with_support: bool| {
        let mut group = SocketGroup::new().with_gem_skill("ElectrocutionTrapPlayer", 20);
        if with_support {
            group = group.with_gem_skill("SupportProlongedElectrocutionPlayer", 1);
        }
        Build::new()
            .with_character(CharacterIdentity {
                level: 80,
                class_name: "Ranger".into(),
                ascendancy_name: String::new(),
            })
            .set_item(
                EquipmentSlot::Weapon1,
                Item {
                    base: ItemBaseId::from("Basket Trap"),
                    rarity: ItemRarity::Normal,
                    quality: 0,
                    corrupted: false,
                    implicit_texts: vec![],
                    modifier_texts: vec![],
                    enchant_texts: vec![],
                    rolled_defence: RolledDefence::default(),
                    socketed: Vec::new(),
                    parsed_stats: vec![],
                    mod_line_meta: Vec::new(),
                },
            )
            .add_socket_group(group)
    };
    let elec_plain =
        calculate_with_data_session(&elec_trap_build(false), data, &base_options).unwrap();
    let elec_diag = pobr_build::diagnose(&elec_trap_build(true), data, &base_options).unwrap();
    assert!(elec_plain.output().electrocute_buildup_pct > 0.0);
    assert!((elec_plain.output().electrocute_duration - 5.0).abs() < 1e-6);
    assert!(
        (elec_diag.session.output().electrocute_duration - 6.25).abs() < 1e-6,
        "Prolonged Electrocution should yield 6.25s, got {}",
        elec_diag.session.output().electrocute_duration
    );
    assert!(
        !elec_diag
            .session
            .unread_modifiers()
            .iter()
            .any(|m| m.name.as_str() == "ElectrocuteDuration"),
        "ElectrocuteDuration should be read"
    );

    // Verify Meginord's Pride (+20% more), Long Fuse (scoped to detonation sets only),
    // Planned Fuse (+40% more on grenades), Echoing Cry (-40% more dmg on Seismic Cry / -50% more AoE),
    // and Decay (25% less damage, 100% more infliction) without unknown_stats entries.
    let mk_item = |base_name: &str| Item {
        base: ItemBaseId::from(base_name),
        rarity: ItemRarity::Normal,
        quality: 0,
        corrupted: false,
        implicit_texts: vec![],
        modifier_texts: vec![],
        enchant_texts: vec![],
        rolled_defence: RolledDefence::default(),
        socketed: Vec::new(),
        parsed_stats: vec![],
        mod_line_meta: Vec::new(),
    };
    let build_skill_with_set =
        |weapon_name: &str, active_id: &str, stat_set: Option<u32>, support_id: Option<&str>| {
            let mut group = SocketGroup::new().with_gem_skill(active_id, 20);
            if let Some(idx) = stat_set {
                group.gem_skills[0].stat_set_index = Some(idx);
            }
            if let Some(sup) = support_id {
                group = group.with_gem_skill(sup, 1);
            }
            Build::new()
                .with_character(CharacterIdentity {
                    level: 80,
                    class_name: "Warrior".into(),
                    ascendancy_name: String::new(),
                })
                .set_item(EquipmentSlot::Weapon1, mk_item(weapon_name))
                .add_socket_group(group)
        };
    let build_skill = |active_id: &str, support_id: Option<&str>| {
        build_skill_with_set("Wooden Club", active_id, None, support_id)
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

    // Long Fuse I: Earthquake Impact (set 1) is unchanged (1.0x), Aftershock (set 2) is 1.3x.
    let eq_impact_base = calculate_with_data_session(
        &build_skill_with_set("Wooden Club", "EarthquakePlayer", Some(1), None),
        data,
        &base_options,
    )
    .unwrap();
    let eq_impact_fuse = pobr_build::diagnose(
        &build_skill_with_set(
            "Wooden Club",
            "EarthquakePlayer",
            Some(1),
            Some("SupportLongFusePlayer"),
        ),
        data,
        &base_options,
    )
    .unwrap();
    let eq_impact_ratio =
        eq_impact_fuse.session.output().total_hit_avg / eq_impact_base.output().total_hit_avg;
    assert!(
        (eq_impact_ratio - 1.0).abs() < 1e-6,
        "Long Fuse must not scale Earthquake Impact (set 1), got {eq_impact_ratio}"
    );

    let eq_aftershock_base = calculate_with_data_session(
        &build_skill_with_set("Wooden Club", "EarthquakePlayer", Some(2), None),
        data,
        &base_options,
    )
    .unwrap();
    let long_fuse_diag = pobr_build::diagnose(
        &build_skill_with_set(
            "Wooden Club",
            "EarthquakePlayer",
            Some(2),
            Some("SupportLongFusePlayer"),
        ),
        data,
        &base_options,
    )
    .unwrap();
    let eq_aftershock_ratio =
        long_fuse_diag.session.output().total_hit_avg / eq_aftershock_base.output().total_hit_avg;
    assert!(
        (eq_aftershock_ratio - 1.3).abs() < 1e-6,
        "Long Fuse ratio on Earthquake Aftershock (set 2): {eq_aftershock_ratio}"
    );

    // Explosive Spear: Spear projectile (set 1) is 1.0x; Explosion (set 2) is 1.3x.
    let spear_proj_base = calculate_with_data_session(
        &build_skill_with_set("Hardwood Spear", "ExplosiveSpearPlayer", Some(1), None),
        data,
        &base_options,
    )
    .unwrap();
    let spear_proj_fuse = calculate_with_data_session(
        &build_skill_with_set(
            "Hardwood Spear",
            "ExplosiveSpearPlayer",
            Some(1),
            Some("SupportLongFusePlayer"),
        ),
        data,
        &base_options,
    )
    .unwrap();
    let spear_proj_ratio =
        spear_proj_fuse.output().total_hit_avg / spear_proj_base.output().total_hit_avg;
    assert!(
        (spear_proj_ratio - 1.0).abs() < 1e-6,
        "Long Fuse must not scale Explosive Spear initial Spear set 1, got {spear_proj_ratio}"
    );
    let spear_boom_base = calculate_with_data_session(
        &build_skill_with_set("Hardwood Spear", "ExplosiveSpearPlayer", Some(2), None),
        data,
        &base_options,
    )
    .unwrap();
    let spear_boom_fuse = calculate_with_data_session(
        &build_skill_with_set(
            "Hardwood Spear",
            "ExplosiveSpearPlayer",
            Some(2),
            Some("SupportLongFusePlayer"),
        ),
        data,
        &base_options,
    )
    .unwrap();
    let spear_boom_ratio =
        spear_boom_fuse.output().total_hit_avg / spear_boom_base.output().total_hit_avg;
    assert!(
        (spear_boom_ratio - 1.3).abs() < 1e-6,
        "Long Fuse must scale Explosive Spear Explosion set 2, got {spear_boom_ratio}"
    );

    // Single-set grenade with Planned Fuse (+40% more detonation damage).
    let grenade_base = calculate_with_data_session(
        &build_skill_with_set("Makeshift Crossbow", "ExplosiveGrenadePlayer", None, None),
        data,
        &base_options,
    )
    .unwrap();
    let grenade_planned = pobr_build::diagnose(
        &build_skill_with_set(
            "Makeshift Crossbow",
            "ExplosiveGrenadePlayer",
            None,
            Some("SupportPlannedFusePlayer"),
        ),
        data,
        &base_options,
    )
    .unwrap();
    let planned_ratio =
        grenade_planned.session.output().total_hit_avg / grenade_base.output().total_hit_avg;
    assert!(
        (planned_ratio - 1.4).abs() < 1e-6,
        "Planned Fuse grenade ratio {planned_ratio}"
    );

    // Echoing Cry: Infernal Cry AoE check + Seismic Cry real damaging hit ratio.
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
    let seismic_base =
        calculate_with_data_session(&build_skill("SeismicCryPlayer", None), data, &base_options)
            .unwrap();
    let seismic_diag = pobr_build::diagnose(
        &build_skill("SeismicCryPlayer", Some("SupportEchoingCryPlayer")),
        data,
        &base_options,
    )
    .unwrap();
    assert!(seismic_base.output().total_hit_avg > 0.0);
    let seismic_hit_ratio =
        seismic_diag.session.output().total_hit_avg / seismic_base.output().total_hit_avg;
    assert!(
        (seismic_hit_ratio - 0.6).abs() < 1e-6,
        "Echoing Cry Seismic Cry hit ratio {seismic_hit_ratio}"
    );

    // Contagion has separate amounts for Chaos DoT and Decay infliction.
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
    assert!((decay_base.output().decay_inflicted_per_second - 2817.0 / 60.0).abs() < 1e-8);
    assert_eq!(
        decay_diag.session.output().decay_inflicted_per_second,
        decay_base.output().decay_inflicted_per_second * 2.0
    );

    let mapped_support_stats = [
        "support_echoing_cry_damage_+%_final",
        "support_echoing_cry_area_of_effect_+%_final",
        "support_stronger_ignites_hit_damage_+%_final",
        "support_stronger_ignites_ignite_effect_+%_final",
        "support_decay_damage_+%_final",
        "support_decay_decay_inflicted_+%_final",
        "support_meginord_damage_+%_final",
        "support_clustertrap_damage_+%_final",
        "support_multithrow_damage_+%_final",
        "support_long_fuse_detonation_damage_+%_final",
        "active_skill_electrocute_duration_+%_final",
    ];
    for diag in [
        &trap_supported_diag,
        &multi_trap_diag,
        &multi_trap_effect_diag,
        &elec_diag,
        &meginord_diag,
        &eq_impact_fuse,
        &long_fuse_diag,
        &grenade_planned,
        &cry_diag,
        &seismic_diag,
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

#[test]
fn season_1_0_supports_calculated_chain_hyrris_pinned_and_impending_doom() {
    let data = data();
    let base_options = DataOrchestratorOptions::default();

    let mk_item = |base_name: &str| Item {
        base: ItemBaseId::from(base_name),
        rarity: ItemRarity::Normal,
        quality: 0,
        corrupted: false,
        implicit_texts: vec![],
        modifier_texts: vec![],
        enchant_texts: vec![],
        rolled_defence: RolledDefence::default(),
        socketed: Vec::new(),
        parsed_stats: vec![],
        mod_line_meta: Vec::new(),
    };
    let build_skill = |weapon_name: &str, active_id: &str, support_id: Option<&str>| {
        let mut group = SocketGroup::new().with_gem_skill(active_id, 20);
        if let Some(sup) = support_id {
            group = group.with_gem_skill(sup, 1);
        }
        Build::new()
            .with_character(CharacterIdentity {
                level: 80,
                class_name: "Ranger".into(),
                ascendancy_name: String::new(),
            })
            .set_item(EquipmentSlot::Weapon1, mk_item(weapon_name))
            .add_socket_group(group)
    };
    let multi_trap_xml = |main_active_skill: usize, extra_gems: &str, supports: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Ranger" ascendClassName="None" mainSocketGroup="1"/>
<Items activeItemSet="1">
<Item id="1">Rarity: NORMAL
Basket Trap
</Item>
<ItemSet id="1">
<Slot name="Weapon 1" itemId="1"/>
</ItemSet>
</Items>
<Skills activeSkillSet="1"><SkillSet id="1">
<Skill enabled="true" mainActiveSkill="{main_active_skill}"><Gem enabled="true" level="20" nameSpec="Fire Trap" quality="0" skillId="FireTrapThrowPlayer"/>
{extra_gems}{supports}</Skill>
</SkillSet></Skills>
</PathOfBuilding2>"#
        )
    };
    let assert_no_unknowns = |unknown_stats: &[(String, String)]| {
        let mapped_support_stats = [
            "support_trap_damage_+%_final",
            "support_chain_reaction_damage_+%_final",
            "support_scattershot_skill_speed_+%_final",
            "support_multiple_arrows_projectile_speed_+%_final",
            "support_pinned_pin_duration_+%_final",
            "support_impending_doom_curse_duration_+%_final",
        ];
        for (_, stat) in unknown_stats {
            assert!(
                !mapped_support_stats.contains(&stat.as_str()),
                "mapped stat unexpectedly reported unknown: {stat} (all: {unknown_stats:?})"
            );
        }
    };

    // 1. Calculated Traps (+15% more Trap Damage) and Chain Reaction (-25% more Damage + stealth-sequence limit)
    // scale FireTrapPlayer via FireTrapThrowPlayer without affecting FireballPlayer.
    let trap_plain_dps = calculate_with_data_session(
        &import_build(&multi_trap_xml(1, "", "")).unwrap().build,
        data,
        &base_options,
    )
    .unwrap()
    .output()
    .dps;
    assert!(trap_plain_dps > 0.0);
    let fireball_plain_dps = calculate_with_data_session(
        &import_build(&multi_trap_xml(
            3,
            r#"<Gem enabled="true" level="20" nameSpec="Fireball" quality="0" skillId="FireballPlayer"/>"#,
            "",
        ))
        .unwrap()
        .build,
        data,
        &base_options,
    )
    .unwrap()
    .output()
    .dps;
    assert!(fireball_plain_dps > 0.0);

    {
        let calc_trap_diag = pobr_build::diagnose(
            &import_build(&multi_trap_xml(
                1,
                "",
                r#"<Gem enabled="true" level="1" nameSpec="Calculated Traps" quality="0" skillId="SupportCalculatedTrapsPlayer"/>"#,
            ))
            .unwrap()
            .build,
            data,
            &base_options,
        )
        .unwrap();
        assert_no_unknowns(&calc_trap_diag.unknown_stats);
        let calc_trap_ratio = calc_trap_diag.session.output().dps / trap_plain_dps;
        assert!(
            (calc_trap_ratio - 1.15).abs() < 1e-6,
            "Calculated Traps Fire Trap DPS ratio {calc_trap_ratio}"
        );
        let fireball_calc_ratio = calculate_with_data_session(
            &import_build(&multi_trap_xml(
                3,
                r#"<Gem enabled="true" level="20" nameSpec="Fireball" quality="0" skillId="FireballPlayer"/>"#,
                r#"<Gem enabled="true" level="1" nameSpec="Calculated Traps" quality="0" skillId="SupportCalculatedTrapsPlayer"/>"#,
            ))
            .unwrap()
            .build,
            data,
            &base_options,
        )
        .unwrap()
        .output()
        .dps
            / fireball_plain_dps;
        assert!(
            (fireball_calc_ratio - 1.0).abs() < 1e-6,
            "Calculated Traps must not scale FireballPlayer: {fireball_calc_ratio}"
        );
    }

    {
        let chain_reaction_diag = pobr_build::diagnose(
            &import_build(&multi_trap_xml(
                1,
                "",
                r#"<Gem enabled="true" level="1" nameSpec="Chain Reaction" quality="0" skillId="SupportChainReactionPlayer"/>"#,
            ))
            .unwrap()
            .build,
            data,
            &base_options,
        )
        .unwrap();
        assert_no_unknowns(&chain_reaction_diag.unknown_stats);
        let chain_reaction_ratio = chain_reaction_diag.session.output().dps / trap_plain_dps;
        assert!(
            (chain_reaction_ratio - 0.75).abs() < 1e-6,
            "Chain Reaction Fire Trap DPS ratio {chain_reaction_ratio}"
        );
        assert!(
            chain_reaction_diag
                .session
                .unsupported_modifier_texts()
                .iter()
                .any(|msg| msg.contains(
                    "support Chain Reaction stealth-sequence trap damage bonus not modeled"
                )),
            "expected Chain Reaction stealth-sequence limit message in {:?}",
            chain_reaction_diag.session.unsupported_modifier_texts()
        );
        let fireball_chain_ratio = calculate_with_data_session(
            &import_build(&multi_trap_xml(
                3,
                r#"<Gem enabled="true" level="20" nameSpec="Fireball" quality="0" skillId="FireballPlayer"/>"#,
                r#"<Gem enabled="true" level="1" nameSpec="Chain Reaction" quality="0" skillId="SupportChainReactionPlayer"/>"#,
            ))
            .unwrap()
            .build,
            data,
            &base_options,
        )
        .unwrap()
        .output()
        .dps
            / fireball_plain_dps;
        assert!(
            (fireball_chain_ratio - 1.0).abs() < 1e-6,
            "Chain Reaction must not scale FireballPlayer: {fireball_chain_ratio}"
        );
    }

    // 2. SupportHyrrisDrawPlayer on IceShotPlayer with Crude Bow: +2 projectiles, 0.8x action rate & proj speed.
    {
        let hyrris_base = calculate_with_data_session(
            &build_skill("Crude Bow", "IceShotPlayer", None),
            data,
            &base_options,
        )
        .unwrap();
        let hyrris_diag = pobr_build::diagnose(
            &build_skill(
                "Crude Bow",
                "IceShotPlayer",
                Some("SupportHyrrisDrawPlayer"),
            ),
            data,
            &base_options,
        )
        .unwrap();
        assert_no_unknowns(&hyrris_diag.unknown_stats);
        assert_eq!(
            hyrris_diag.session.output().projectile_count - hyrris_base.output().projectile_count,
            2.0,
            "Hyrris Draw should add 2 projectiles"
        );
        let hyrris_rate_ratio =
            hyrris_diag.session.output().action_rate / hyrris_base.output().action_rate;
        assert!(
            (hyrris_rate_ratio - 0.8).abs() < 1e-6,
            "Hyrris Draw action rate ratio {hyrris_rate_ratio}"
        );
        let hyrris_proj_speed_ratio = hyrris_diag.session.output().projectile_speed_mod
            / hyrris_base.output().projectile_speed_mod;
        assert!(
            (hyrris_proj_speed_ratio - 0.8).abs() < 1e-6,
            "Hyrris Draw projectile speed ratio {hyrris_proj_speed_ratio}"
        );

        // Non-bow Attack+Projectile skill (Lightning Spear) must reject Bow-only SupportHyrrisDrawPlayer.
        let spear_base_build = build_skill("Hardwood Spear", "LightningSpearPlayer", None);
        let spear_hyrris_build = build_skill(
            "Hardwood Spear",
            "LightningSpearPlayer",
            Some("SupportHyrrisDrawPlayer"),
        );
        assert!(
            !pobr_build::support::support_group_compatible(
                &spear_hyrris_build.socket_groups[0],
                data,
            ),
            "SupportHyrrisDrawPlayer must be rejected for Bow-incompatible LightningSpearPlayer"
        );
        let spear_base =
            calculate_with_data_session(&spear_base_build, data, &base_options).unwrap();
        let spear_hyrris =
            calculate_with_data_session(&spear_hyrris_build, data, &base_options).unwrap();
        assert_eq!(
            spear_hyrris.output().projectile_count,
            spear_base.output().projectile_count
        );
        assert_eq!(
            spear_hyrris.output().action_rate,
            spear_base.output().action_rate
        );
        assert_eq!(
            spear_hyrris.output().projectile_speed_mod,
            spear_base.output().projectile_speed_mod
        );
        assert!(
            spear_hyrris
                .unsupported_modifier_texts()
                .iter()
                .any(|line| {
                    line.contains("SupportHyrrisDrawPlayer")
                        && line.contains("LightningSpearPlayer")
                        && line.contains("incompatible weapon class")
                        && line.contains("Bow")
                        && line.contains("Spear")
                }),
            "expected incompatible weapon diagnostic for LightningSpearPlayer: {:?}",
            spear_hyrris.unsupported_modifier_texts()
        );

        // Broad-class active skill (`FragmentsOfThePastPlayer` accepts Bow, Spear, etc.):
        // candidate compatibility is true, while runtime calculation checks the equipped weapon.
        let frag_bow_build = build_skill(
            "Crude Bow",
            "FragmentsOfThePastPlayer",
            Some("SupportHyrrisDrawPlayer"),
        );
        let frag_spear_build = build_skill(
            "Hardwood Spear",
            "FragmentsOfThePastPlayer",
            Some("SupportHyrrisDrawPlayer"),
        );
        assert!(
            pobr_build::support::support_group_compatible(&frag_spear_build.socket_groups[0], data),
            "FragmentsOfThePastPlayer is structurally eligible for SupportHyrrisDrawPlayer"
        );
        let frag_bow_base = calculate_with_data_session(
            &build_skill("Crude Bow", "FragmentsOfThePastPlayer", None),
            data,
            &base_options,
        )
        .unwrap();
        let frag_bow_hyrris =
            calculate_with_data_session(&frag_bow_build, data, &base_options).unwrap();
        assert_eq!(
            frag_bow_hyrris.output().projectile_count - frag_bow_base.output().projectile_count,
            2.0
        );
        assert!(
            (frag_bow_hyrris.output().action_rate / frag_bow_base.output().action_rate - 0.8).abs()
                < 1e-6
        );
        assert!(
            (frag_bow_base.output().projectile_speed_mod - 0.0).abs() < 1e-6
                && (frag_bow_hyrris.output().projectile_speed_mod - 0.8).abs() < 1e-6,
            "Hyrris Draw enables 0.8x projectile speed when adding projectiles to FragmentsOfThePastPlayer: {} -> {}",
            frag_bow_base.output().projectile_speed_mod,
            frag_bow_hyrris.output().projectile_speed_mod
        );
        // Same check on its child fragment effect (`mainActiveSkill = 2`, `FragmentsOfThePastFragmentPlayer`)
        // which has `base_is_projectile` + baseline projectiles and inherits the host's weapon list.
        let frag_child = |weapon: &str, sup: Option<&str>| {
            let mut b = build_skill(weapon, "FragmentsOfThePastPlayer", sup);
            b.socket_groups[0].main_active_skill = Some(2);
            b
        };
        let frag_child_bow_base =
            calculate_with_data_session(&frag_child("Crude Bow", None), data, &base_options)
                .unwrap();
        let frag_child_bow_hyrris = calculate_with_data_session(
            &frag_child("Crude Bow", Some("SupportHyrrisDrawPlayer")),
            data,
            &base_options,
        )
        .unwrap();
        assert_eq!(
            frag_child_bow_hyrris.output().projectile_count
                - frag_child_bow_base.output().projectile_count,
            2.0
        );
        assert!(
            (frag_child_bow_hyrris.output().projectile_speed_mod
                / frag_child_bow_base.output().projectile_speed_mod
                - 0.8)
                .abs()
                < 1e-6
        );
        let frag_child_spear_base =
            calculate_with_data_session(&frag_child("Hardwood Spear", None), data, &base_options)
                .unwrap();
        let frag_child_spear_hyrris = calculate_with_data_session(
            &frag_child("Hardwood Spear", Some("SupportHyrrisDrawPlayer")),
            data,
            &base_options,
        )
        .unwrap();
        assert_eq!(
            frag_child_spear_hyrris.output().projectile_count,
            frag_child_spear_base.output().projectile_count
        );
        assert_eq!(
            frag_child_spear_hyrris.output().projectile_speed_mod,
            frag_child_spear_base.output().projectile_speed_mod
        );
        assert!(
            frag_child_spear_hyrris
                .unsupported_modifier_texts()
                .iter()
                .any(|line| {
                    line.contains("SupportHyrrisDrawPlayer")
                        && line.contains("FragmentsOfThePastFragmentPlayer")
                        && line.contains("incompatible weapon class")
                        && line.contains("Bow")
                        && line.contains("Spear")
                })
        );
        assert!(
            !frag_bow_hyrris
                .unsupported_modifier_texts()
                .iter()
                .any(|line| line.contains("SupportHyrrisDrawPlayer")
                    && line.contains("incompatible weapon class")),
            "Crude Bow should not emit incompatible-weapon diagnostic: {:?}",
            frag_bow_hyrris.unsupported_modifier_texts()
        );
        let frag_spear_base = calculate_with_data_session(
            &build_skill("Hardwood Spear", "FragmentsOfThePastPlayer", None),
            data,
            &base_options,
        )
        .unwrap();
        let frag_spear_hyrris =
            calculate_with_data_session(&frag_spear_build, data, &base_options).unwrap();
        assert_eq!(
            frag_spear_hyrris.output().projectile_count,
            frag_spear_base.output().projectile_count
        );
        assert_eq!(
            frag_spear_hyrris.output().action_rate,
            frag_spear_base.output().action_rate
        );
        assert_eq!(
            frag_spear_hyrris.output().projectile_speed_mod,
            frag_spear_base.output().projectile_speed_mod
        );
        assert!(
            frag_spear_hyrris
                .unsupported_modifier_texts()
                .iter()
                .any(|line| {
                    line.contains("SupportHyrrisDrawPlayer")
                        && line.contains("FragmentsOfThePastPlayer")
                        && line.contains("incompatible weapon class")
                        && line.contains("Bow")
                        && line.contains("Spear")
                }),
            "Hardwood Spear must emit incompatible weapon diagnostic for FragmentsOfThePastPlayer: {:?}",
            frag_spear_hyrris.unsupported_modifier_texts()
        );

        // Multi-effect trap (`FreezingTrapThrowPlayer` ordinal 2 = `IceFragmentsFreezingTrapPlayer`):
        // child effect inherits the TrapTool restriction from its host gem, so Bow-only Hyrris's
        // Draw is rejected by both group compatibility and runtime calculation.
        let make_trap_frag = |with_hyrris: bool| {
            let mut b = build_skill("Basket Trap", "FreezingTrapThrowPlayer", None);
            b.socket_groups[0].main_active_skill = Some(2);
            if with_hyrris {
                b.socket_groups[0] = b.socket_groups[0]
                    .clone()
                    .with_gem_skill("SupportHyrrisDrawPlayer", 1);
            }
            b
        };
        let trap_frag_hyrris_build = make_trap_frag(true);
        assert!(
            !pobr_build::support::support_group_compatible(
                &trap_frag_hyrris_build.socket_groups[0],
                data,
            ),
            "SupportHyrrisDrawPlayer must fail group compatibility for FreezingTrapThrowPlayer"
        );
        let trap_frag_base =
            calculate_with_data_session(&make_trap_frag(false), data, &base_options).unwrap();
        let trap_frag_hyrris =
            calculate_with_data_session(&trap_frag_hyrris_build, data, &base_options).unwrap();
        assert_eq!(
            trap_frag_hyrris.output().projectile_count,
            trap_frag_base.output().projectile_count
        );
        assert_eq!(
            trap_frag_hyrris.output().action_rate,
            trap_frag_base.output().action_rate
        );
        assert_eq!(
            trap_frag_hyrris.output().projectile_speed_mod,
            trap_frag_base.output().projectile_speed_mod
        );
        assert!(
            trap_frag_hyrris
                .unsupported_modifier_texts()
                .iter()
                .any(|line| {
                    line.contains("SupportHyrrisDrawPlayer")
                        && line.contains("IceFragmentsFreezingTrapPlayer")
                        && line.contains("incompatible weapon class")
                        && line.contains("Bow")
                        && line.contains("TrapTool")
                }),
            "expected incompatible weapon diagnostic for IceFragmentsFreezingTrapPlayer: {:?}",
            trap_frag_hyrris.unsupported_modifier_texts()
        );

        // Multi-active-skill group (`IceShotPlayer` + `LightningSpearPlayer` + `SupportHyrrisDrawPlayer`,
        // selecting `LightningSpearPlayer`): no warning when Crude Bow is equipped (valid for Ice Shot),
        // warning emitted when Hardwood Spear is equipped (valid for neither active skill).
        let multi_active = |weapon: &str| {
            let mut group = SocketGroup::new()
                .with_slot("weapon1")
                .with_gem_skill("IceShotPlayer", 20)
                .with_gem_skill("LightningSpearPlayer", 20)
                .with_gem_skill("SupportHyrrisDrawPlayer", 1);
            group.main_active_skill = Some(2);
            Build::new()
                .with_character(CharacterIdentity {
                    level: 90,
                    class_name: "Ranger".into(),
                    ascendancy_name: String::new(),
                })
                .set_item(EquipmentSlot::Weapon1, mk_item(weapon))
                .add_socket_group(group)
        };
        let multi_bow =
            calculate_with_data_session(&multi_active("Crude Bow"), data, &base_options).unwrap();
        assert!(
            !multi_bow
                .unsupported_modifier_texts()
                .iter()
                .any(|line| line.contains("SupportHyrrisDrawPlayer")
                    && line.contains("incompatible weapon class")),
            "SupportHyrrisDrawPlayer targeting sibling IceShotPlayer on Bow must not warn: {:?}",
            multi_bow.unsupported_modifier_texts()
        );
        let multi_spear =
            calculate_with_data_session(&multi_active("Hardwood Spear"), data, &base_options)
                .unwrap();
        assert!(
            multi_spear
                .unsupported_modifier_texts()
                .iter()
                .any(|line| line.contains("SupportHyrrisDrawPlayer")
                    && line.contains("incompatible weapon class")),
            "SupportHyrrisDrawPlayer unusable on any active skill with Spear must warn: {:?}",
            multi_spear.unsupported_modifier_texts()
        );

        // Control: Multishot I shares support_scattershot_skill_speed_+%_final and still supports spells.
        let fireball_base_build = build_skill("Wooden Club", "FireballPlayer", None);
        let fireball_multi_build = build_skill(
            "Wooden Club",
            "FireballPlayer",
            Some("SupportMultishotPlayer"),
        );
        assert!(
            pobr_build::support::support_group_compatible(
                &fireball_multi_build.socket_groups[0],
                data,
            ),
            "SupportMultishotPlayer must remain compatible with FireballPlayer"
        );
        let fireball_base =
            calculate_with_data_session(&fireball_base_build, data, &base_options).unwrap();
        let fireball_multi =
            calculate_with_data_session(&fireball_multi_build, data, &base_options).unwrap();
        assert!(fireball_multi.output().projectile_count > fireball_base.output().projectile_count);
        assert!(fireball_multi.output().action_rate < fireball_base.output().action_rate);
    }

    // 3. SupportPinnedPlayer on BoneshatterPlayer (with Pinning enabled): PinDuration scales 1.5x.
    {
        let pin_options = DataOrchestratorOptions {
            extra_modifier_texts: vec!["Physical Damage is Pinning".into()],
            ..Default::default()
        };
        let pin_base = calculate_with_data_session(
            &build_skill("Wooden Club", "BoneshatterPlayer", None),
            data,
            &pin_options,
        )
        .unwrap();
        let pin_diag = pobr_build::diagnose(
            &build_skill(
                "Wooden Club",
                "BoneshatterPlayer",
                Some("SupportPinnedPlayer"),
            ),
            data,
            &pin_options,
        )
        .unwrap();
        assert_no_unknowns(&pin_diag.unknown_stats);
        assert!(pin_base.output().effect_terms.pin.enabled);
        let pin_dur_ratio = pin_diag.session.output().effect_terms.pin.duration()
            / pin_base.output().effect_terms.pin.duration();
        assert!(
            (pin_dur_ratio - 1.5).abs() < 1e-6,
            "SupportPinnedPlayer PinDuration ratio {pin_dur_ratio}"
        );
    }

    // 4. SupportImpendingDoomTwoPlayer on VulnerabilityPlayer: Curse duration scales 0.4x (-60% MORE).
    {
        let doom_base = calculate_with_data_session(
            &build_skill("Wooden Club", "VulnerabilityPlayer", None),
            data,
            &base_options,
        )
        .unwrap();
        let doom_diag = pobr_build::diagnose(
            &build_skill(
                "Wooden Club",
                "VulnerabilityPlayer",
                Some("SupportImpendingDoomTwoPlayer"),
            ),
            data,
            &base_options,
        )
        .unwrap();
        assert_no_unknowns(&doom_diag.unknown_stats);
        assert!(doom_base.output().duration > 0.0);
        let curse_mod_ratio = doom_diag.session.output().limit_views.duration_mod
            / doom_base.output().limit_views.duration_mod;
        assert!(
            (curse_mod_ratio - 0.4).abs() < 1e-6,
            "SupportImpendingDoomTwoPlayer DurationMod ratio {curse_mod_ratio}"
        );
        // DurationTerms::value() rounds up to 0.033s server ticks (9.009s -> ceil(3.60/0.033)*0.033 = 3.63s).
        assert!(
            (doom_base.output().duration - 9.009).abs() < 1e-6,
            "unexpected VulnerabilityPlayer base duration {}",
            doom_base.output().duration
        );
        assert!(
            (doom_diag.session.output().duration - 3.63).abs() < 1e-6,
            "SupportImpendingDoomTwoPlayer tick-rounded curse duration {}",
            doom_diag.session.output().duration
        );
    }
}

#[test]
fn electrocute_duration_gates_on_permission_and_scales_with_temporal_chains() {
    let data = data();
    let base_options = DataOrchestratorOptions::default();

    let trap_build = |with_prolonged: bool, with_temp_chains: bool| {
        let mut group = SocketGroup::new().with_gem_skill("ElectrocutionTrapPlayer", 20);
        if with_prolonged {
            group = group.with_gem_skill("SupportProlongedElectrocutionPlayer", 1);
        }
        let mut b = Build::new()
            .with_character(CharacterIdentity {
                level: 80,
                class_name: "Ranger".into(),
                ascendancy_name: String::new(),
            })
            .set_item(
                EquipmentSlot::Weapon1,
                Item {
                    base: ItemBaseId::from("Basket Trap"),
                    rarity: ItemRarity::Normal,
                    quality: 0,
                    corrupted: false,
                    implicit_texts: vec![],
                    modifier_texts: vec![],
                    enchant_texts: vec![],
                    rolled_defence: RolledDefence::default(),
                    socketed: Vec::new(),
                    parsed_stats: vec![],
                    mod_line_meta: Vec::new(),
                },
            )
            .add_socket_group(group);
        if with_temp_chains {
            b = b.add_socket_group(SocketGroup::new().with_gem_skill("TemporalChainsPlayer", 20));
        }
        b
    };

    // 1. Ineligible lightning hit (Spark without SupportElectrocutePlayer): buildup coef > 0, duration = 0.
    let spark = Build::new()
        .with_character(CharacterIdentity {
            level: 80,
            class_name: "Sorceress".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(SocketGroup::new().with_gem_skill("SparkPlayer", 20));
    let spark_plain = calculate_with_data_session(&spark, data, &base_options).unwrap();
    assert!(spark_plain.output().electrocute_buildup_pct > 0.0);
    assert_eq!(spark_plain.output().electrocute_duration, 0.0);

    // Adding SupportElectrocutePlayer supplies base_lightning_damage_can_electrocute -> 5.0s duration.
    let mut spark_electrocute = spark.clone();
    spark_electrocute.socket_groups[0] = spark_electrocute.socket_groups[0]
        .clone()
        .with_gem_skill("SupportElectrocutePlayer", 1);
    let spark_supported =
        calculate_with_data_session(&spark_electrocute, data, &base_options).unwrap();
    assert!((spark_supported.output().electrocute_duration - 5.0).abs() < 1e-6);

    let eff_options = DataOrchestratorOptions::against_reference_enemy();
    let trap_plain_eff =
        calculate_with_data_session(&trap_build(false, false), data, &eff_options).unwrap();
    let trap_chains_eff =
        calculate_with_data_session(&trap_build(false, true), data, &eff_options).unwrap();
    let trap_prolonged_chains_eff =
        calculate_with_data_session(&trap_build(true, true), data, &eff_options).unwrap();
    let panel_options = DataOrchestratorOptions::default();
    let trap_chains_panel =
        calculate_with_data_session(&trap_build(false, true), data, &panel_options).unwrap();

    assert!((trap_plain_eff.output().electrocute_duration - 5.0).abs() < 1e-6);
    assert!((trap_chains_panel.output().electrocute_duration - 5.0).abs() < 1e-6);
    assert!(
        trap_chains_eff.output().electrocute_duration > 5.0,
        "Temporal Chains should extend effective ElectrocuteDuration beyond 5.0s, got {}",
        trap_chains_eff.output().electrocute_duration
    );
    assert!(
        (trap_prolonged_chains_eff.output().electrocute_duration
            / trap_chains_eff.output().electrocute_duration
            - 1.25)
            .abs()
            < 1e-6
    );
    assert_eq!(
        pobr_build::display_value(trap_chains_eff.output(), "ElectrocuteDuration"),
        trap_chains_eff.output().electrocute_duration
    );
}

#[test]
fn swap_only_trap_gem_and_name_only_groups_bind_for_full_dps() {
    use pobr_build::build::GemSkillRef;
    use pobr_build::calc_orchestrator::full_dps;

    let data = data();
    let base_options = DataOrchestratorOptions::default();
    let mk_item = |base_name: &str| Item {
        base: ItemBaseId::from(base_name),
        rarity: ItemRarity::Normal,
        quality: 0,
        corrupted: false,
        implicit_texts: vec![],
        modifier_texts: vec![],
        enchant_texts: vec![],
        rolled_defence: RolledDefence::default(),
        socketed: Vec::new(),
        parsed_stats: vec![],
        mod_line_meta: Vec::new(),
    };

    // 1. Public gem builder (`active_skill_id = None`) included in Full DPS on swap set.
    let mut gem_group = SocketGroup::new()
        .with_gem_skill("FireTrapThrowPlayer", 20)
        .with_main_active_skill(2);
    gem_group.include_in_full_dps = true;
    let mut builder_swap = Build::new()
        .with_character(CharacterIdentity {
            level: 80,
            class_name: "Ranger".into(),
            ascendancy_name: String::new(),
        })
        .set_item(EquipmentSlot::Weapon1, mk_item("Wooden Club"))
        .add_socket_group(gem_group);
    builder_swap.set_inactive_weapon(
        WeaponSet::Second,
        EquipmentSlot::Weapon1,
        mk_item("Basket Trap"),
    );

    // Unbound swap-only group binds away from Set 1 (Wooden Club) to Set 2 (Basket Trap).
    assert_eq!(
        pobr_build::resolve_main_skill_selection(&builder_swap, data),
        None
    );
    let on_second = builder_swap.with_weapon_set(WeaponSet::Second);
    assert_eq!(
        pobr_build::resolve_main_skill_selection(&on_second, data),
        Some((0, 2, "FireTrapThrowPlayer".into()))
    );
    let full = full_dps::calculate(&builder_swap, data, &base_options).unwrap();
    assert!(
        full.dps > 0.0,
        "expected swap Full DPS > 0, got {}",
        full.dps
    );
    assert!(
        full.skills.iter().all(|s| s.error.is_none()),
        "{:?}",
        full.skills
    );
    assert!(
        full.skills
            .iter()
            .any(|s| s.skill_id == "FireTrapPlayer" && s.dps > 0.0),
        "{:?}",
        full.skills
    );

    // 2. Name-only import (`skill_id = ""`, `name_spec = Some("Fire Trap")`) resolves before binding.
    let mut name_group = SocketGroup::new();
    name_group.include_in_full_dps = true;
    name_group.gem_skills.push(GemSkillRef {
        skill_id: String::new(),
        gem_level: 20,
        name_spec: Some("Fire Trap".into()),
        ..Default::default()
    });
    let mut name_swap = Build::new()
        .with_character(CharacterIdentity {
            level: 80,
            class_name: "Ranger".into(),
            ascendancy_name: String::new(),
        })
        .set_item(EquipmentSlot::Weapon1, mk_item("Wooden Club"))
        .add_socket_group(name_group);
    name_swap.set_inactive_weapon(
        WeaponSet::Second,
        EquipmentSlot::Weapon1,
        mk_item("Basket Trap"),
    );
    let name_full = full_dps::calculate(&name_swap, data, &base_options).unwrap();
    assert!(name_full.dps > 0.0);
    assert!(
        name_full.skills.iter().all(|s| s.error.is_none()),
        "{:?}",
        name_full.skills
    );
    assert!(
        name_full
            .skills
            .iter()
            .any(|s| s.skill_id == "FireTrapPlayer" && s.dps > 0.0),
        "{:?}",
        name_full.skills
    );

    // 2b. Parsed XML with name-only trap BEFORE an identified support (`SupportChainReactionPlayer`)
    // also resolves and binds to swap set, while explicit `set1="true" set2="false"` keeps pin.
    let trap_xml = |pin: &str, extra_gems: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Ranger" ascendClassName="None"/>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" includeInFullDPS="true"{pin}>
    <Gem nameSpec="Fire Trap" level="20" quality="0" enabled="true"/>
    {extra_gems}
  </Skill>
</SkillSet></Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: NORMAL
Wooden Club
</Item>
  <Item id="2">Rarity: NORMAL
Basket Trap
</Item>
  <ItemSet id="1" useSecondWeaponSet="false">
    <Slot name="Weapon 1" itemId="1"/>
    <Slot name="Weapon 1 Swap" itemId="2"/>
  </ItemSet>
</Items>
</PathOfBuilding2>"#
        )
    };
    let chain_support =
        r#"<Gem skillId="SupportChainReactionPlayer" level="1" quality="0" enabled="true"/>"#;
    let xml_bare = pobr_build::parse_build(&trap_xml("", "")).unwrap();
    let xml_supported = pobr_build::parse_build(&trap_xml("", chain_support)).unwrap();
    let full_bare = full_dps::calculate(&xml_bare, data, &base_options).unwrap();
    let full_supported = full_dps::calculate(&xml_supported, data, &base_options).unwrap();
    assert!(full_bare.dps > 0.0);
    assert!(full_supported.dps > 0.0);
    assert!(
        full_supported.skills.iter().all(|s| s.error.is_none()),
        "{:?}",
        full_supported.skills
    );
    let bare_det = full_bare
        .skills
        .iter()
        .find(|s| s.skill_id == "FireTrapPlayer")
        .unwrap();
    let sup_det = full_supported
        .skills
        .iter()
        .find(|s| s.skill_id == "FireTrapPlayer")
        .unwrap();
    assert!(
        (sup_det.hit_dps / bare_det.hit_dps - 0.75).abs() < 1e-6,
        "expected Chain Reaction 0.75x hit DPS scaling on FireTrapPlayer: {} -> {}",
        bare_det.hit_dps,
        sup_det.hit_dps
    );
    assert!(
        (sup_det.dps / bare_det.dps - 0.75).abs() < 1e-3,
        "expected Chain Reaction ~0.75x total DPS scaling on FireTrapPlayer: {} -> {}",
        bare_det.dps,
        sup_det.dps
    );
    let xml_pinned =
        pobr_build::parse_build(&trap_xml(r#" set1="true" set2="false""#, chain_support)).unwrap();
    assert_eq!(
        pobr_build::resolve_main_skill_selection(&xml_pinned, data),
        None
    );

    // 3. Explicit pin to incompatible weapon set 1 must still be respected and rejected.
    let mut pinned = builder_swap.clone();
    pinned.socket_groups[0].weapon_set = Some(1);
    assert_eq!(
        pobr_build::resolve_main_skill_selection(&pinned, data),
        None
    );
    let pinned_diag = pobr_build::diagnose(&pinned, data, &base_options).unwrap();
    assert!(
        pinned_diag
            .session
            .unsupported_modifier_texts()
            .iter()
            .any(|line| line.contains("requires TrapTool")),
        "expected TrapTool incompatibility message in {:?}",
        pinned_diag.session.unsupported_modifier_texts()
    );

    // 4. Every Freezing Trap effect binds to Basket Trap on set 2, matching explicit set-2 control
    // across all Full DPS rows. An explicit set-1 pin keeps set 1 and rejects the ice fragments
    // (ordinal 2).
    for ordinal in [1usize, 2, 3] {
        let build_freeze_xml = |pin: &str| {
            format!(
                r#"<PathOfBuilding2>
<Build level="80" className="Ranger" ascendClassName="None" mainSocketGroup="1"/>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" includeInFullDPS="true" mainActiveSkill="{ordinal}"{pin}>
    <Gem skillId="FreezingTrapThrowPlayer" level="20" quality="0" enabled="true"/>
  </Skill>
</SkillSet></Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: NORMAL
Wooden Club
</Item>
  <Item id="2">Rarity: NORMAL
Basket Trap
</Item>
  <ItemSet id="1" useSecondWeaponSet="false">
    <Slot name="Weapon 1" itemId="1"/>
    <Slot name="Weapon 1 Swap" itemId="2"/>
  </ItemSet>
</Items>
</PathOfBuilding2>"#
            )
        };
        let unbound = pobr_build::parse_build(&build_freeze_xml("")).unwrap();
        let control =
            pobr_build::parse_build(&build_freeze_xml(r#" set1="false" set2="true""#)).unwrap();
        let unbound_full = full_dps::calculate(&unbound, data, &base_options).unwrap();
        let control_full = full_dps::calculate(&control, data, &base_options).unwrap();
        assert_eq!(unbound_full.skills.len(), 3, "ordinal={ordinal}");
        assert!(
            unbound_full.skills.iter().all(|s| s.error.is_none()),
            "ordinal={ordinal}: {:?}",
            unbound_full.skills
        );
        let summary = |f: &pobr_calc::calc::output::FullDpsOutput| {
            f.skills
                .iter()
                .map(|s| {
                    (
                        s.skill_id.clone(),
                        s.active_skill_index,
                        s.hit_dps,
                        s.dot_dps,
                        s.dps,
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            summary(&unbound_full),
            summary(&control_full),
            "ordinal={ordinal}"
        );
        assert_eq!(unbound_full.dps, control_full.dps, "ordinal={ordinal}");
    }
    let freeze_set1_pin = pobr_build::parse_build(
        r#"<PathOfBuilding2>
<Build level="80" className="Ranger" ascendClassName="None" mainSocketGroup="1"/>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" includeInFullDPS="true" mainActiveSkill="2" set1="true" set2="false">
    <Gem skillId="FreezingTrapThrowPlayer" level="20" quality="0" enabled="true"/>
  </Skill>
</SkillSet></Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: NORMAL
Wooden Club
</Item>
  <Item id="2">Rarity: NORMAL
Basket Trap
</Item>
  <ItemSet id="1" useSecondWeaponSet="false">
    <Slot name="Weapon 1" itemId="1"/>
    <Slot name="Weapon 1 Swap" itemId="2"/>
  </ItemSet>
</Items>
</PathOfBuilding2>"#,
    )
    .unwrap();
    assert_eq!(
        pobr_build::resolve_main_skill_selection(&freeze_set1_pin, data),
        None
    );
    let freeze_pin_diag = pobr_build::diagnose(&freeze_set1_pin, data, &base_options).unwrap();
    assert!(
        freeze_pin_diag
            .session
            .unsupported_modifier_texts()
            .iter()
            .any(|line| line.contains("requires TrapTool")),
        "expected TrapTool incompatibility message in {:?}",
        freeze_pin_diag.session.unsupported_modifier_texts()
    );

    // 5. Data-driven TrapTool check covers DetonatePlayer and ContingencyPlanPlayer too.
    for skill_id in ["DetonatePlayer", "ContingencyPlanPlayer"] {
        let mut group = SocketGroup::new().with_gem_skill(skill_id, 20);
        group.enabled = true;
        let mut b = Build::new()
            .with_character(CharacterIdentity {
                level: 80,
                class_name: "Ranger".into(),
                ascendancy_name: String::new(),
            })
            .set_item(EquipmentSlot::Weapon1, mk_item("Wooden Club"))
            .add_socket_group(group);
        b.set_inactive_weapon(
            WeaponSet::Second,
            EquipmentSlot::Weapon1,
            mk_item("Basket Trap"),
        );
        assert_eq!(
            pobr_build::resolve_main_skill_selection(&b, data),
            None,
            "{skill_id} should bind away from Wooden Club on set 1"
        );
        let set2_view = b.with_weapon_set(WeaponSet::Second);
        assert_eq!(
            pobr_build::resolve_main_skill_selection(&set2_view, data),
            Some((0, 1, skill_id.into())),
            "{skill_id} should resolve cleanly on set 2 Basket Trap"
        );
        let mut pinned = b;
        pinned.socket_groups[0].weapon_set = Some(1);
        let diag = pobr_build::diagnose(&pinned, data, &base_options).unwrap();
        assert!(
            diag.session
                .unsupported_modifier_texts()
                .iter()
                .any(|line| line.contains("requires TrapTool")),
            "{skill_id} diagnostic: {:?}",
            diag.session.unsupported_modifier_texts()
        );
    }

    // 6. Name-only "Fire Trap" + Cluster Traps matches identified FireTrapThrowPlayer across
    // effect list, Full DPS rows, and 0.70 Cluster Traps multiplier on mainActiveSkill="1",
    // while explicit skillId="FireTrapPlayer" remains authoritative.
    let cluster_support =
        r#"<Gem skillId="SupportMultiTrapPlayer" level="1" quality="0" enabled="true"/>"#;
    let trap_compare_xml = |active_gem: &str, extra_gems: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Ranger" ascendClassName="None" mainSocketGroup="1"/>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" includeInFullDPS="true" mainActiveSkill="1">
    {active_gem}
    {extra_gems}
  </Skill>
</SkillSet></Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: NORMAL
Wooden Club
</Item>
  <Item id="2">Rarity: NORMAL
Basket Trap
</Item>
  <ItemSet id="1" useSecondWeaponSet="false">
    <Slot name="Weapon 1" itemId="1"/>
    <Slot name="Weapon 1 Swap" itemId="2"/>
  </ItemSet>
</Items>
</PathOfBuilding2>"#
        )
    };
    let named_plain = pobr_build::parse_build(&trap_compare_xml(
        r#"<Gem nameSpec="Fire Trap" level="20" quality="0" enabled="true"/>"#,
        "",
    ))
    .unwrap();
    let named_cluster = pobr_build::parse_build(&trap_compare_xml(
        r#"<Gem nameSpec="Fire Trap" level="20" quality="0" enabled="true"/>"#,
        cluster_support,
    ))
    .unwrap();
    let catalog_cluster = pobr_build::parse_build(&trap_compare_xml(
        r#"<Gem gemId="Metadata/Items/Gems/SkillGemFireTrap" skillId="FireTrapThrowPlayer" nameSpec="Fire Trap" level="20" quality="0" enabled="true"/>"#,
        cluster_support,
    ))
    .unwrap();
    let named_plain_full = full_dps::calculate(&named_plain, data, &base_options).unwrap();
    let named_cluster_full = full_dps::calculate(&named_cluster, data, &base_options).unwrap();
    let catalog_cluster_full = full_dps::calculate(&catalog_cluster, data, &base_options).unwrap();
    let full_summary = |f: &pobr_calc::calc::output::FullDpsOutput| {
        f.skills
            .iter()
            .map(|s| {
                (
                    s.skill_id.clone(),
                    s.active_skill_index,
                    s.hit_dps,
                    s.dot_dps,
                    s.dps,
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        named_cluster_full
            .skills
            .iter()
            .map(|s| s.skill_id.as_str())
            .collect::<Vec<_>>(),
        vec!["FireTrapPlayer", "FireTrapThrowPlayer"]
    );
    assert_eq!(
        full_summary(&named_cluster_full),
        full_summary(&catalog_cluster_full)
    );
    assert_eq!(named_cluster_full.dps, catalog_cluster_full.dps);
    let multi_trap_dmg_mult = 1.0
        + data
            .effect_stats("SupportMultiTrapPlayer", 1, 0, None)
            .all()
            .find(|s| {
                matches!(
                    s.stat.as_str(),
                    "support_clustertrap_damage_+%_final" | "support_multithrow_damage_+%_final"
                )
            })
            .map(|s| s.value)
            .expect("SupportMultiTrapPlayer damage more stat")
            / 100.0;
    let plain_det_hit = named_plain_full.skills[0].hit_dps;
    let cluster_det_hit = named_cluster_full.skills[0].hit_dps;
    assert!(plain_det_hit > 0.0);
    assert!(
        (cluster_det_hit / plain_det_hit - multi_trap_dmg_mult).abs() < 1e-6,
        "name-only Fire Trap + Cluster Traps ratio: {} / {} = {} (expected {})",
        cluster_det_hit,
        plain_det_hit,
        cluster_det_hit / plain_det_hit,
        multi_trap_dmg_mult
    );
    let explicit_det = pobr_build::parse_build(
        r#"<PathOfBuilding2>
<Build level="80" className="Ranger" ascendClassName="None" mainSocketGroup="1"/>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" includeInFullDPS="true" set1="false" set2="true">
    <Gem skillId="FireTrapPlayer" nameSpec="Fire Trap" level="20" quality="0" enabled="true"/>
  </Skill>
</SkillSet></Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: NORMAL
Wooden Club
</Item>
  <Item id="2">Rarity: NORMAL
Basket Trap
</Item>
  <ItemSet id="1" useSecondWeaponSet="false">
    <Slot name="Weapon 1" itemId="1"/>
    <Slot name="Weapon 1 Swap" itemId="2"/>
  </ItemSet>
</Items>
</PathOfBuilding2>"#,
    )
    .unwrap();
    assert_eq!(
        full_dps::calculate(&explicit_det, data, &base_options)
            .unwrap()
            .skills
            .iter()
            .map(|s| s.skill_id.as_str())
            .collect::<Vec<_>>(),
        vec!["FireTrapPlayer"]
    );
}

/// Game data: `enable_third_weapon_set` on passive node 50042 (`Manifold Master`,
/// `AscendancyDuelist1ThreeWeaponSetsNode_`: `"Gain an additional Weapon Set"`).
/// When allocated, all three weapon sets coexist with independent weapons, exclusive
/// passives, and skill bindings (including 2-of-3 masks), and Full DPS evaluates all
/// three contexts. Without node 50042, Set 3 falls back to Set 1 and is left out.
#[test]
fn manifold_master_unlocks_and_gates_third_weapon_set() {
    let data = data();
    let options = DataOrchestratorOptions::default();
    let build_xml = |nodes: &str, active_set: u8, main_group: usize| {
        format!(
            r#"<PathOfBuilding2>
<Build level="90" className="Duelist" ascendClassName="Master at Arms" mainSocketGroup="{main_group}"/>
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes="{nodes}">
  <WeaponSet1 nodes="34882"/><WeaponSet2 nodes="20686"/><WeaponSet3 nodes="19955"/>
</Spec></Tree>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" includeInFullDPS="true" set1="true" set2="false" set3="false">
    <Gem skillId="SparkPlayer" level="20" quality="0" enabled="true"/>
  </Skill>
  <Skill enabled="true" includeInFullDPS="true" set1="false" set2="true" set3="false">
    <Gem skillId="SparkPlayer" level="20" quality="0" enabled="true"/>
  </Skill>
  <Skill enabled="true" includeInFullDPS="true" set1="false" set2="false" set3="true">
    <Gem skillId="SparkPlayer" level="20" quality="0" enabled="true"/>
  </Skill>
  <Skill enabled="true" includeInFullDPS="false" set1="true" set2="false" set3="true">
    <Gem skillId="HeraldOfIcePlayer" level="20" quality="0" enabled="true"/>
  </Skill>
</SkillSet></Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: RARE
Wand One
Attuned Wand
+1 to Level of all Spell Skills
</Item>
  <Item id="2">Rarity: RARE
Wand Two
Attuned Wand
+2 to Level of all Spell Skills
</Item>
  <Item id="3">Rarity: RARE
Wand Three
Attuned Wand
+4 to Level of all Spell Skills
</Item>
  <ItemSet id="1" weaponSet="{active_set}">
    <Slot name="Weapon 1" itemId="1"/>
    <Slot name="Weapon 1 Swap" itemId="2"/>
    <Slot name="Weapon 1 Set 3" itemId="3"/>
  </ItemSet>
</Items>
</PathOfBuilding2>"#
        )
    };

    // With Manifold Master (50042) allocated, Set 3 is active and uses Wand Three (+4 Spell)
    // and Set 3's exclusive passive 19955 (+1 Cold).
    let unlocked = import_build(&build_xml("50042,34882,20686,19955", 3, 3))
        .unwrap()
        .build;
    assert_eq!(unlocked.weapon_set, WeaponSet::Third);
    assert_eq!(unlocked.socket_groups[3].weapon_set, None);
    assert_eq!(
        unlocked.socket_groups[3].weapon_set_mask,
        Some([true, false, true])
    );
    assert!(unlocked.socket_groups[3].active_in_weapon_set(WeaponSet::First));
    assert!(!unlocked.socket_groups[3].active_in_weapon_set(WeaponSet::Second));
    assert!(unlocked.socket_groups[3].active_in_weapon_set(WeaponSet::Third));

    let full =
        pobr_build::calc_orchestrator::full_dps::calculate(&unlocked, data, &options).unwrap();
    assert_eq!(full.skills.len(), 3);
    assert!(
        full.skills[0].hit_dps < full.skills[1].hit_dps
            && full.skills[1].hit_dps < full.skills[2].hit_dps,
        "Full DPS across 3 sets should increase with +1/+2/+4 Spell wands: {:?}",
        full.skills.iter().map(|s| s.hit_dps).collect::<Vec<_>>()
    );
    let set1_dps = calculate_with_data_session(
        &unlocked
            .with_weapon_set(WeaponSet::First)
            .with_main_socket_group(1),
        data,
        &options,
    )
    .unwrap()
    .output()
    .dps;
    let set2_dps = calculate_with_data_session(
        &unlocked
            .with_weapon_set(WeaponSet::Second)
            .with_main_socket_group(2),
        data,
        &options,
    )
    .unwrap()
    .output()
    .dps;
    let set3_dps =
        calculate_with_data_session(&unlocked.clone().with_main_socket_group(3), data, &options)
            .unwrap()
            .output()
            .dps;
    assert!((full.skills[0].hit_dps - set1_dps).abs() < 1e-3);
    assert!((full.skills[1].hit_dps - set2_dps).abs() < 1e-3);
    assert!((full.skills[2].hit_dps - set3_dps).abs() < 1e-3);

    // Manifold Master line is consumed as a structural build feature, not unsupported or unread.
    let diag = pobr_build::diagnose(&unlocked, data, &options).unwrap();
    assert!(
        !diag
            .session
            .unsupported_modifier_texts()
            .iter()
            .any(|line| line.to_lowercase().contains("additional weapon set")),
        "unexpected unsupported line: {:?}",
        diag.session.unsupported_modifier_texts()
    );
    let usage = pobr_build::usage::line_usage(&diag, &unlocked, data);
    let manifold = usage
        .lines
        .iter()
        .find(|line| {
            line.text
                .as_deref()
                .is_some_and(|text| text.contains("additional") && text.contains("Weapon Set"))
        })
        .expect("Manifold Master line in line_usage");
    assert_eq!(
        manifold.status,
        pobr_build::usage::LineStatus::Applied,
        "expected Applied for Manifold Master: {manifold:?}"
    );

    // Without Manifold Master, Set 3 falls back to Set 1 and its Wand Three is gated out.
    let locked = import_build(&build_xml("34882,20686,19955", 3, 3))
        .unwrap()
        .build;
    let locked_session =
        calculate_with_data_session(&locked.clone().with_main_socket_group(1), data, &options)
            .unwrap();
    assert!(
        locked_session
            .config()
            .conditions
            .get("WeaponSet1")
            .copied()
            .unwrap_or(false)
    );
    assert!(
        !locked_session
            .config()
            .conditions
            .get("WeaponSet3")
            .copied()
            .unwrap_or(false)
    );
    assert!((locked_session.output().dps - set1_dps).abs() < 1e-3);
}

#[test]
fn inactive_multi_set_mask_uses_enabled_weapon_set_gem_bonuses() {
    let data = data();
    let options = DataOrchestratorOptions::default();
    let make_xml = |sigil_attrs: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="90" className="Duelist" ascendClassName="Master at Arms" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes="50042"/></Tree>
<Config activeConfigSet="1"><ConfigSet id="1">
  <Input name="buffSigilOfPower" boolean="true"/>
  <Input name="sigilOfPowerStages" number="4"/>
</ConfigSet></Config>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" set1="true" set2="false" set3="false">
    <Gem skillId="SparkPlayer" level="20" quality="0" enabled="true"/>
  </Skill>
  <Skill enabled="true" {sigil_attrs}>
    <Gem skillId="SigilOfPowerPlayer" level="10" quality="0" enabled="true"/>
  </Skill>
</SkillSet></Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: RARE
Wand One
Attuned Wand
+1 to Level of all Spell Skills
</Item>
  <Item id="2">Rarity: RARE
Wand Two
Attuned Wand
+6 to Level of all Spell Skills
</Item>
  <Item id="3">Rarity: RARE
Wand Three
Attuned Wand
+6 to Level of all Spell Skills
</Item>
  <ItemSet id="1" weaponSet="1">
    <Slot name="Weapon 1" itemId="1"/>
    <Slot name="Weapon 1 Swap" itemId="2"/>
    <Slot name="Weapon 1 Set 3" itemId="3"/>
  </ItemSet>
</Items>
</PathOfBuilding2>"#
        )
    };

    let active_set_sigil = import_build(&make_xml(r#"set1="true" set2="false" set3="false""#))
        .unwrap()
        .build;
    let single_inactive = import_build(&make_xml(r#"set1="false" set2="true" set3="false""#))
        .unwrap()
        .build;
    let multi_inactive = import_build(&make_xml(r#"set1="false" set2="true" set3="true""#))
        .unwrap()
        .build;
    assert_eq!(multi_inactive.socket_groups[1].weapon_set, None);
    assert_eq!(
        multi_inactive.socket_groups[1].weapon_set_mask,
        Some([false, true, true])
    );

    let dps_active_sigil = calculate_with_data_session(&active_set_sigil, data, &options)
        .unwrap()
        .output()
        .dps;
    let dps_single_inactive = calculate_with_data_session(&single_inactive, data, &options)
        .unwrap()
        .output()
        .dps;
    let dps_multi_inactive = calculate_with_data_session(&multi_inactive, data, &options)
        .unwrap()
        .output()
        .dps;

    // Set 2's +6 Spell wand boosts Sigil of Power's level above Set 1's +1 Spell wand;
    // a 2-of-3 mask ([false, true, true]) inactive in Set 1 must receive the same
    // Set 2 gem bonus as single-set [false, true, false].
    assert!(
        dps_single_inactive > dps_active_sigil,
        "expected Set 2 +6 wand to strengthen Sigil of Power: single={dps_single_inactive} active={dps_active_sigil}"
    );
    assert!(
        (dps_multi_inactive - dps_single_inactive).abs() < 1e-6,
        "multi-set mask should match single-set inactive bonus: multi={dps_multi_inactive} single={dps_single_inactive}"
    );
}

#[test]
fn locked_set3_and_all_disabled_groups_do_not_inject_buffs_or_break_skill_metrics() {
    let data = data();
    let options = DataOrchestratorOptions::default();
    let make_xml = |sigil_group: &str, active_set: u8| {
        format!(
            r#"<PathOfBuilding2>
<Build level="90" className="Duelist" ascendClassName="Master at Arms" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes=""/></Tree>
<Config activeConfigSet="1"><ConfigSet id="1">
  <Input name="buffSigilOfPower" boolean="true"/>
  <Input name="sigilOfPowerStages" number="4"/>
</ConfigSet></Config>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" set1="true" set2="false" set3="false">
    <Gem skillId="SparkPlayer" level="20" quality="0" enabled="true"/>
  </Skill>
  {sigil_group}
</SkillSet></Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: RARE
Wand One
Attuned Wand
+6 to Level of all Spell Skills
</Item>
  <ItemSet id="1" weaponSet="{active_set}">
    <Slot name="Weapon 1" itemId="1"/>
  </ItemSet>
</Items>
</PathOfBuilding2>"#
        )
    };

    let no_sigil = import_build(&make_xml("", 1)).unwrap().build;
    let locked_set3_sigil = import_build(&make_xml(
        r#"<Skill enabled="true" set1="false" set2="false" set3="true">
             <Gem skillId="SigilOfPowerPlayer" level="20" quality="0" enabled="true"/>
           </Skill>"#,
        1,
    ))
    .unwrap()
    .build;
    let mut all_disabled_sigil = locked_set3_sigil.clone();
    all_disabled_sigil.socket_groups[1].weapon_set = None;
    all_disabled_sigil.socket_groups[1].weapon_set_mask = Some([false, false, false]);

    let base_dps = calculate_with_data_session(&no_sigil, data, &options)
        .unwrap()
        .output()
        .dps;
    let locked_dps = calculate_with_data_session(&locked_set3_sigil, data, &options)
        .unwrap()
        .output()
        .dps;
    let disabled_mask_dps = calculate_with_data_session(&all_disabled_sigil, data, &options)
        .unwrap()
        .output()
        .dps;
    assert!(
        (locked_dps - base_dps).abs() < 1e-6,
        "locked Set 3 Sigil of Power must not buff Set 1: locked={locked_dps} base={base_dps}"
    );
    assert!(
        (disabled_mask_dps - base_dps).abs() < 1e-6,
        "all-disabled weapon_set_mask must not buff Set 1: disabled={disabled_mask_dps} base={base_dps}"
    );

    // When active weapon set is 3 without Manifold Master, calculate_skill_metrics must use
    // the clamped Set 1 view so Set 1 Spark is still reported cleanly.
    let locked_active3 = import_build(&make_xml("", 3)).unwrap().build;
    let metrics =
        pobr_build::calc_orchestrator::calculate_skill_metrics(&locked_active3, data, &options)
            .unwrap()
            .skills;
    assert_eq!(metrics.len(), 1);
    assert_eq!(metrics[0].skill_id, "SparkPlayer");
    assert!(metrics[0].output.as_ref().is_some_and(|o| o.dps > 0.0));

    // Out-of-range weapon_set must not fall through to [true, true, true].
    let mut bad_group = no_sigil.socket_groups[0].clone();
    bad_group.weapon_set = Some(4);
    bad_group.weapon_set_mask = None;
    assert_eq!(bad_group.weapon_set_availability(), [false, false, false]);
}

#[test]
fn multi_set_mask_autobinds_weapon_restricted_skill_to_compatible_set() {
    let data = data();
    let options = DataOrchestratorOptions::default();
    let xml = r#"<PathOfBuilding2>
<Build level="90" className="Duelist" ascendClassName="Master at Arms" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes="50042"/></Tree>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" includeInFullDPS="true" set1="true" set2="false" set3="false">
    <Gem skillId="SparkPlayer" level="20" quality="0" enabled="true"/>
  </Skill>
  <Skill enabled="true" includeInFullDPS="true" set1="false" set2="true" set3="true">
    <Gem skillId="LightningArrowPlayer" level="20" quality="0" enabled="true"/>
  </Skill>
</SkillSet></Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: RARE
Wand One
Attuned Wand
</Item>
  <Item id="2">Rarity: RARE
Sword Two
Shortsword
</Item>
  <Item id="3">Rarity: RARE
Bow Three
Shortbow
</Item>
  <ItemSet id="1" weaponSet="1">
    <Slot name="Weapon 1" itemId="1"/>
    <Slot name="Weapon 1 Swap" itemId="2"/>
    <Slot name="Weapon 1 Set 3" itemId="3"/>
  </ItemSet>
</Items>
</PathOfBuilding2>"#;

    let build = import_build(xml).unwrap().build;
    assert_eq!(build.socket_groups[1].weapon_set, None);
    assert_eq!(
        build.socket_groups[1].weapon_set_mask,
        Some([false, true, true])
    );

    // Set 2 holds a Shortsword (incompatible with Lightning Arrow) while Set 3 holds a Shortbow.
    // Full DPS must auto-bind the [false, true, true] bow skill to Set 3 and produce non-zero DPS.
    let full = pobr_build::calc_orchestrator::full_dps::calculate(&build, data, &options).unwrap();
    let la = full
        .skills
        .iter()
        .find(|s| s.skill_id == "LightningArrowPlayer")
        .expect("LightningArrowPlayer in full DPS");
    assert!(
        la.hit_dps > 0.0,
        "expected Lightning Arrow on [false, true, true] mask to bind to Set 3 bow, got hit_dps={}",
        la.hit_dps
    );
}
