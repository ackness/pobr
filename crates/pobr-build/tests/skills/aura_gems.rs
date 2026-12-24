//! An aura gem is a skill gem like any other: it gains levels from "+N to
//! Level of all Skills" and its quality adds to the stat the gem grants.
//!
//! Purity of Ice (`PurityOfIcePlayer`) grants `base_skill_buff_cold_damage_
//! resistance_%_to_apply`: 40 at gem level 19, 42 at level 21, and 0.4 more
//! for each 1% of quality.

use pobr_build::{Build, BuildData, DataOrchestratorOptions, calculate_with_data, parse_build};
use pobr_data::item::{EquipmentSlot, Item, ItemBaseId, ItemRarity, RolledDefence};

/// A Fireball build, with a level 19 Purity of Ice of `quality` when given.
fn build(purity_quality: Option<u32>) -> Build {
    let purity = purity_quality.map_or_default(|quality| {
        format!(
            r#"<Skill enabled="true" mainActiveSkill="1"><Gem gemId="Metadata/Items/Gems/SkillGemPurityOfIce" skillId="PurityOfIcePlayer" nameSpec="Purity of Ice" level="19" quality="{quality}" enabled="true"/></Skill>"#
        )
    });
    let xml = format!(
        r#"<PathOfBuilding2>
<Build level="80" className="Sorceress" ascendClassName="None" mainSocketGroup="1"/>
<Skills defaultGemLevel="20" activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" mainActiveSkill="1">
    <Gem gemId="Metadata/Items/Gem/SkillGemFireball" skillId="FireballPlayer" nameSpec="Fireball" level="20" quality="0" enabled="true"/>
  </Skill>
  {purity}
</SkillSet></Skills>
</PathOfBuilding2>"#
    );
    parse_build(&xml).expect("parse synthetic build")
}

fn with_amulet(build: Build, line: &str) -> Build {
    build.set_item(
        EquipmentSlot::Amulet,
        Item {
            base: ItemBaseId::from("Jade Amulet"),
            rarity: ItemRarity::Rare,
            quality: 0,
            corrupted: false,
            implicit_texts: vec![],
            modifier_texts: vec![line.into()],
            enchant_texts: vec![],
            rolled_defence: RolledDefence::default(),
            socketed: Vec::new(),
            parsed_stats: vec![],
            mod_line_meta: Vec::new(),
        },
    )
}

fn cold_resistance(data: &BuildData, build: &Build) -> f64 {
    calculate_with_data(build, data, &DataOrchestratorOptions::default())
        .expect("calculate")
        .cold_resistance
}

#[test]
fn planted_war_banner_native_speed_reaches_attacks_once_with_its_source() {
    use pobr_build::calculate_with_data_session;

    const STAT: &str = "base_skill_buff_banner_attack_speed_+%_to_apply";
    let data = crate::test_data();
    // This is a native positive stat of the planted effect, also present at
    // the other ordinary gem levels, not a bonus to the reservation effect.
    for level in [1, 18, 20] {
        let stats = data.effect_stats("WarBannerPlayer", level, 0, None);
        assert_eq!(stats.all().find(|s| s.stat == STAT).unwrap().value, 25.0);
    }
    let make = |main: &str, enabled: bool, planted: bool| {
        parse_build(&format!(
            r#"<PathOfBuilding2>
<Build level="90" className="Mercenary" mainSocketGroup="1"/>
<Skills><Skill><Gem skillId="{main}" level="20"/></Skill>
<Skill><Gem skillId="WolfPackPlayer" level="19"/></Skill>
<Skill enabled="{enabled}"><Gem skillId="WarBannerReservationPlayer" level="18"/>
<Gem skillId="SupportMagnifiedAreaPlayerTwo" level="1"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Wooden Club
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Config><Input name="bannerPlanted" boolean="{planted}"/></Config>
</PathOfBuilding2>"#
        ))
        .unwrap()
    };
    let options = DataOrchestratorOptions {
        extra_modifier_texts: vec![
            "Banner Skills have 39% increased Aura Magnitudes".into(),
            "Aura Skills have 121% increased Magnitudes".into(),
        ],
        ..Default::default()
    };
    let calc = |build: &Build| {
        let session = calculate_with_data_session(build, data, &options).unwrap();
        assert!(session.unsupported_modifier_texts().is_empty());
        session
    };
    for main in ["Melee1HMacePlayer", "FireballPlayer"] {
        let build = make(main, true, true);
        let game = calc(&build);
        let unplanted = calc(&make(main, true, false));
        // 25 * 1.39 AuraEffect * 2.21 Magnitude = 76.7975 -> 76.
        assert_eq!(game.stat_totals("AttackSpeed").1, 76.0);
        assert_eq!(game.minion_stat_totals(0, "AttackSpeed").1, 76.0);
        assert_eq!(
            game.minion_stat_formula(0, "ActionRate").unwrap().value,
            2.2
        );
        assert_eq!(
            unplanted
                .minion_stat_formula(0, "ActionRate")
                .unwrap()
                .value,
            1.25
        );
        if main == "Melee1HMacePlayer" {
            assert!(
                (game.output().action_rate / unplanted.output().action_rate - 1.76).abs() < 1e-9
            );
        } else {
            assert_eq!(game.output().action_rate, unplanted.output().action_rate);
            assert_eq!(game.stat_totals("CastSpeed").1, 0.0);
        }
        let player = game.mods_named("AttackSpeed");
        assert_eq!(player.len(), 1);
        let origin = player[0].origin.as_ref().unwrap();
        assert_eq!(origin.source_id.id, format!("buff.WarBannerPlayer.{STAT}"));
        assert!(origin.raw_text.as_ref().unwrap().contains(STAT));
        let minion = game.minion_stat_mods(0, "AttackSpeed");
        assert_eq!(minion.len(), 1);
        assert!(minion[0].active);
        assert_eq!(minion[0].value, Some(76.0));
        assert_eq!(minion[0].modifier.origin.as_ref(), Some(origin));
        assert_eq!(game.minion_stat_totals(0, "Damage").2, 1.76);
        assert_eq!(game.minion_stat_totals(0, "Accuracy").1, 153.0);

        for inactive in [make(main, true, false), make(main, false, true)] {
            let session = calc(&inactive);
            assert_eq!(session.stat_totals("AttackSpeed").1, 0.0);
            assert_eq!(session.minion_stat_totals(0, "AttackSpeed").1, 0.0);
            assert_eq!(
                session.minion_stat_formula(0, "ActionRate").unwrap().value,
                1.25
            );
        }
        let mut unsupported = build.clone();
        // Blasphemy's aura penalties belong to supported curses; the same
        // group cannot make them scale a Banner's native speed grant.
        unsupported.socket_groups[2]
            .gem_skills
            .push(pobr_build::build::GemSkillRef {
                skill_id: "SupportBlasphemyPlayer".into(),
                gem_level: 20,
                ..Default::default()
            });
        assert_eq!(
            calc(&unsupported).minion_stat_totals(0, "AttackSpeed").1,
            76.0
        );
    }
}

#[test]
fn inspiring_leader_grants_resistances_through_the_planted_banner() {
    use pobr_build::calculate_with_data_session;

    let options = DataOrchestratorOptions {
        extra_modifier_texts: vec![
            "Banners also grant +25% to all Elemental Resistances for affected targets".into(),
            "Banners also grant 4% of Life Regenerated per second to affected targets".into(),
            "Banner Skills have 100% increased Aura Magnitudes".into(),
        ],
        ..Default::default()
    };
    for (enabled, planted, in_presence) in [
        (true, false, true),
        (false, true, true),
        (true, true, false),
        (true, true, true),
    ] {
        // Two copies of the Banner and an unrelated aura are enabled in the
        // active case. Neither a duplicate nor Purity gets a second grant.
        let mut build = parse_build(&format!(
            r#"<PathOfBuilding2><Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill><Gem skillId="Melee1HMacePlayer" level="20"/></Skill>
<Skill><Gem skillId="WolfPackPlayer" level="19"/></Skill>
<Skill><Gem skillId="PurityOfIcePlayer" level="19"/></Skill>
<Skill enabled="{enabled}"><Gem skillId="WarBannerReservationPlayer" level="20"/></Skill>
<Skill enabled="{enabled}"><Gem skillId="WarBannerReservationPlayer" level="20"/></Skill></Skills>
<Config><Input name="bannerPlanted" boolean="{planted}"/></Config></PathOfBuilding2>"#
        ))
        .unwrap();
        build.config.multipliers.insert(
            "MinionPresenceCount".into(),
            f64::from(u8::from(in_presence)),
        );
        let plain =
            calculate_with_data_session(&build, crate::test_data(), &Default::default()).unwrap();
        let session = calculate_with_data_session(&build, crate::test_data(), &options).unwrap();
        assert!(session.unsupported_modifier_texts().is_empty());
        let active = enabled && planted;
        for stat in ["FireResist", "ColdResist", "LightningResist"] {
            assert_eq!(
                session.stat_totals(stat).0 - plain.stat_totals(stat).0,
                if active { 50.0 } else { 0.0 },
            );
            assert_eq!(
                session.minion_stat_totals(0, stat).0 - plain.minion_stat_totals(0, stat).0,
                if active && in_presence { 50.0 } else { 0.0 },
            );
        }
        assert!(
            ((session.stat_totals("LifeRegenPercent").0 - plain.stat_totals("LifeRegenPercent").0)
                - if active { 8.0 } else { 0.0 })
            .abs()
                < 1e-6,
            "player LifeRegenPercent delta mismatch (enabled={enabled}, planted={planted})"
        );
        assert!(
            ((session.minion_stat_totals(0, "LifeRegenPercent").0
                - plain.minion_stat_totals(0, "LifeRegenPercent").0)
                - if active && in_presence { 8.0 } else { 0.0 })
            .abs()
                < 1e-6,
            "minion LifeRegenPercent delta mismatch (enabled={enabled}, planted={planted}, in_presence={in_presence})"
        );
        assert_eq!(
            session.output().chaos_resistance,
            plain.output().chaos_resistance
        );
    }
}

#[test]
fn two_planted_banner_types_coexist_without_stacking_a_duplicate() {
    use pobr_build::calculate_with_data_session;
    let mut data = crate::test_data().clone();
    std::sync::Arc::make_mut(&mut data.constants).poe_1_0_enemy_rules = true;
    let mut build = parse_build(r#"<PathOfBuilding2><Build className="Warrior" level="80" mainSocketGroup="1"/><Skills><Skill><Gem skillId="Melee1HMacePlayer" level="20"/></Skill><Skill><Gem skillId="WarBannerReservationPlayer" level="20"/></Skill><Skill><Gem skillId="DefianceBannerReservationPlayer" level="20"/></Skill></Skills><Config><Input name="bannerPlanted" boolean="true"/></Config></PathOfBuilding2>"#).unwrap();
    let bonuses = |b: &Build| {
        let session = calculate_with_data_session(b, &data, &Default::default()).unwrap();
        (
            session.stat_totals("AttackSpeed").1,
            session.output().effective_movement_speed_mod,
        )
    };
    let both = bonuses(&build);
    assert!(both.0 > 0.0 && both.1 > 1.0);
    build.socket_groups.push(build.socket_groups[1].clone());
    assert_eq!(bonuses(&build), both);
    build.socket_groups[2].enabled = false;
    assert_eq!(bonuses(&build), (both.0, 1.0));
    build.socket_groups[2].enabled = true;
    build.config.raw_inputs.values.insert(
        "bannerPlanted".into(),
        pobr_rules::rules::config_interpreter::ConfigInputValue::Bool(false),
    );
    assert_eq!(bonuses(&build), (0.0, 1.0));
}

#[test]
fn planted_banner_uses_its_level_radius_duration_and_glory_requirement() {
    use pobr_build::{SessionDetailExt, calculate_with_data_session};
    use pobr_data::catalog::SkillDamageStat;
    const RADIUS: &str = "active_skill_base_area_of_effect_radius";
    const GLORY: &str = "active_skill_requires_X_glory";
    for (release, updated_rows) in [(false, false), (true, false), (true, true)] {
        let mut data = crate::test_data().clone();
        std::sync::Arc::make_mut(&mut data.constants).poe_1_0_enemy_rules = release;
        if !updated_rows {
            let set = &mut data
                .skill_stat_sets
                .get_mut("WarBannerPlayer")
                .unwrap()
                .sets[0];
            set.constant_stats.push(SkillDamageStat {
                stat: RADIUS.into(),
                value: 60.0,
            });
            set.constant_stats
                .iter_mut()
                .find(|s| s.stat == GLORY)
                .unwrap()
                .value = 200.0;
            for (level, old_duration) in [(4, 6_600.0), (20, 9_800.0)] {
                let row = set
                    .levels
                    .iter_mut()
                    .find(|r| r.gem_level == level)
                    .unwrap();
                row.stats.retain(|s| s.stat != RADIUS);
                row.stats
                    .iter_mut()
                    .find(|s| s.stat == "base_skill_effect_duration")
                    .unwrap()
                    .value = old_duration;
            }
        }
        for (level, new_radius, old_duration) in [(4, 45.0, 6.6), (20, 61.0, 9.8)] {
            let xml = format!(
                r#"<PathOfBuilding2><Build className="Mercenary" level="90" mainSocketGroup="1"/><Skills><Skill mainActiveSkill="1"><Gem skillId="WarBannerReservationPlayer" level="{level}"/></Skill></Skills></PathOfBuilding2>"#
            );
            let mut build = parse_build(&xml).unwrap();
            let selected = calculate_with_data_session(&build, &data, &Default::default()).unwrap();
            let duration = selected.derived_detail("Duration").unwrap();
            assert_eq!(
                duration
                    .inputs
                    .iter()
                    .find(|(k, _)| k == "BaseDuration")
                    .unwrap()
                    .1,
                if updated_rows { 10.0 } else { old_duration }
            );
            assert_eq!(
                selected.output().aoe_radius,
                if updated_rows { new_radius } else { 60.0 }
            );
            let glory = |detail: &pobr_calc::calc::DerivedDetail| {
                detail
                    .context
                    .iter()
                    .find(|(k, _)| k == "BannerGloryRequired")
                    .map(|(_, v)| *v)
            };
            assert_eq!(
                glory(&duration),
                release.then_some(if updated_rows { 100.0 } else { 200.0 })
            );
            build.socket_groups[0]
                .gem_skills
                .push(pobr_build::build::GemSkillRef {
                    skill_id: "SupportDaressosPassionPlayer".into(),
                    gem_level: 1,
                    enabled: true,
                    ..Default::default()
                });
            let linked = calculate_with_data_session(&build, &data, &Default::default()).unwrap();
            assert_eq!(
                glory(&linked.derived_detail("Duration").unwrap()),
                glory(&duration).map(|base| base * 0.5)
            );
            assert_eq!(linked.output().duration, selected.output().duration);
            build.socket_groups[0].main_active_skill = Some(2);
            let reserve = calculate_with_data_session(&build, &data, &Default::default()).unwrap();
            assert_eq!(glory(&reserve.derived_detail("Duration").unwrap()), None);
        }
    }
}

#[test]
fn an_aura_gem_keeps_its_quality_and_gains_levels() {
    let data = crate::test_data();
    let without = cold_resistance(&data, &build(None));
    let granted = |build: &Build| cold_resistance(&data, build) - without;

    assert_eq!(granted(&build(Some(0))), 40.0);
    // 20% quality: 0.4 x 20 more of the same stat.
    assert_eq!(granted(&build(Some(20))), 48.0);
    // Two levels: 42 at level 21.
    let two_levels = "+2 to Level of all Skills";
    assert_eq!(
        cold_resistance(&data, &with_amulet(build(Some(0)), two_levels))
            - cold_resistance(&data, &with_amulet(build(None), two_levels)),
        42.0
    );
}

#[test]
fn item_grant_uses_the_listed_groups_supports_and_enabled_state() {
    let data = crate::test_data();
    let build = parse_build(
        r#"<PathOfBuilding2><Build level="100" className="Witch" mainSocketGroup="1"/>
<Items><Item id="1">Rarity: RARE
Test Sceptre
Stoic Sceptre
Implicits: 1
Grants Skill: Level 20 Discipline
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Skills>
<Skill enabled="true" slot="Weapon 1" source="Item:1:Test Sceptre, Stoic Sceptre"><Gem skillId="DisciplinePlayer" level="20" enabled="true"/></Skill>
<Skill enabled="true"><Gem skillId="DisciplinePlayer" level="20" enabled="true"/><Gem skillId="SupportUhtredExodusPlayer" level="1" enabled="true"/></Skill>
</Skills></PathOfBuilding2>"#,
    )
    .unwrap();
    let options = DataOrchestratorOptions {
        extra_modifier_texts: vec!["+200 to Intelligence".into(), "+100 to Strength".into()],
        ..Default::default()
    };
    let output = calculate_with_data(&build, data, &options).unwrap();
    // The supported Discipline runs at 23 and grants 439 total ES. The
    // earlier item-source copy must not hide it with its unsupported level 20.
    assert_eq!(output.energy_shield, 439.0);
    let selection = pobr_build::resolve_main_skill_selection(&build, data).unwrap();
    assert_eq!(selection, (1, 1, "DisciplinePlayer".into()));

    let mut disabled = build;
    disabled.socket_groups[1].enabled = false;
    let output = calculate_with_data(&disabled, data, &options).unwrap();
    assert_eq!(output.energy_shield, 0.0);
}

#[test]
fn item_grant_matches_the_listed_weapon_set_before_redirecting_the_main_group() {
    let data = crate::test_data();
    let build = parse_build(
        r#"<PathOfBuilding2><Build level="100" className="Witch" mainSocketGroup="3"/>
<Items><Item id="1">Rarity: RARE
First Staff
Ashen Staff
Implicits: 1
Grants Skill: Level 20 Firebolt
</Item><Item id="2">Rarity: RARE
Second Staff
Ashen Staff
Implicits: 1
Grants Skill: Level 20 Firebolt
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/><Slot name="Weapon 1 Swap" itemId="2"/></ItemSet></Items>
<Skills>
<Skill enabled="true" set1="false" set2="true"><Gem skillId="FireboltPlayer" level="20" enabled="true"/></Skill>
<Skill enabled="true" set1="true" set2="false"><Gem skillId="FireboltPlayer" level="20" enabled="true"/></Skill>
<Skill enabled="true" slot="Weapon 1" source="Item:1:First Staff, Ashen Staff"><Gem skillId="FireboltPlayer" level="20" enabled="true"/></Skill>
<Skill enabled="true" slot="Weapon 1 Swap" source="Item:2:Second Staff, Ashen Staff"><Gem skillId="FireboltPlayer" level="20" enabled="true"/></Skill>
</Skills></PathOfBuilding2>"#,
    )
    .unwrap();
    assert_eq!(build.weapon_set, pobr_build::WeaponSet::First);
    assert_eq!(
        pobr_build::resolve_main_skill_selection(&build, data),
        Some((1, 1, "FireboltPlayer".into())),
    );
    let second = build
        .with_weapon_set(pobr_build::WeaponSet::Second)
        .with_main_socket_group(4);
    assert_eq!(
        pobr_build::resolve_main_skill_selection(&second, data),
        Some((0, 1, "FireboltPlayer".into())),
    );
}

#[test]
fn item_grant_keeps_an_api_created_manual_gem_independent() {
    let data = crate::test_data();
    let build = Build::new()
        .add_socket_group(pobr_build::SocketGroup::new().with_gem_skill("CometPlayer", 20))
        .set_item(
            EquipmentSlot::Ring1,
            Item {
                base: "Sapphire Ring".into(),
                rarity: ItemRarity::Unique,
                quality: 0,
                corrupted: false,
                implicit_texts: vec![],
                modifier_texts: vec!["Grants Skill: Level 20 Comet".into()],
                enchant_texts: vec![],
                rolled_defence: RolledDefence::default(),
                socketed: vec![],
                parsed_stats: vec![],
                mod_line_meta: Vec::new(),
            },
        );
    let rows =
        pobr_build::calculate_skill_metrics(&build, data, &DataOrchestratorOptions::default())
            .unwrap();
    assert_eq!(
        rows.skills
            .iter()
            .filter(|s| s.skill_id == "CometPlayer")
            .count(),
        2
    );
    let diagnosis =
        pobr_build::diagnose(&build, data, &DataOrchestratorOptions::default()).unwrap();
    assert_eq!(
        diagnosis.skills[0].gem_level, 20,
        "manual gem is not downgraded as a grant"
    );
}

/// A buff has the name the game shows for its skill (`Sniper's Mark`, which
/// the curse priority table knows; `Arctic Armour`, whose skill is
/// `new_new_arctic_armour`). A name with a placeholder, a Companion's
/// "Companion: {0}", falls back to the skill's own name.
#[test]
fn a_buff_has_the_name_the_game_shows() {
    let data = crate::test_data();
    let name = |skill| pobr_rules::skill_env::buff_skill_name(data, skill);
    assert_eq!(name("SnipersMarkPlayer"), "Sniper's Mark");
    assert_eq!(name("ArcticArmourPlayer"), "Arctic Armour");
    assert_eq!(name("SummonBeastPlayer"), "Summon Beast");
}

#[test]
fn alchemists_boon_quality_speed_requires_the_corresponding_active_flask() {
    use pobr_build::calculate_with_data_session;
    use pobr_data::passive_tree::NodeId;
    use pobr_data::prelude::{ModName, ModType};

    let data = crate::test_data();
    for (life_active, mana_active) in [(false, false), (true, false), (false, true)] {
        let xml = format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Mercenary" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill>
<Skill enabled="true"><Gem skillId="AlchemistsBoonPlayer" level="20" quality="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1">
<Item id="1">Rarity: NORMAL
Gargantuan Life Flask
Implicits: 0</Item>
<Item id="2">Rarity: NORMAL
Gargantuan Mana Flask
Implicits: 0</Item>
<ItemSet id="1"><Slot name="Flask 1" itemId="1" active="{life_active}"/>
<Slot name="Flask 2" itemId="2" active="{mana_active}"/></ItemSet></Items>
</PathOfBuilding2>"#
        );
        let mut build = parse_build(&xml).unwrap();
        // The speed is the additional quality effect, not ordinary quality.
        for additional_quality in [false, true] {
            build.tree.allocated_nodes = if additional_quality {
                vec![NodeId(14429)]
            } else {
                Vec::new()
            };
            let session = calculate_with_data_session(
                &build,
                data,
                &DataOrchestratorOptions::against_reference_enemy(),
            )
            .unwrap();
            assert_eq!(session.config().condition("UsingLifeFlask"), life_active);
            assert_eq!(session.config().condition("UsingManaFlask"), mana_active);
            for (name, active) in [("AttackSpeed", life_active), ("CastSpeed", mana_active)] {
                let value =
                    session
                        .mod_db()
                        .sum(ModType::Inc, session.config(), &[ModName::from(name)]);
                assert_eq!(
                    value,
                    if active && additional_quality {
                        12.0
                    } else {
                        0.0
                    }
                );
            }
        }
    }
}

#[test]
fn enduring_legacy_applies_socketed_banners_dread_max_res_inspiring_leader_and_uhtred() {
    use pobr_build::calculate_with_data_session;
    let data = crate::test_data();
    let make_xml = |extra_group: &str, planted: bool| {
        let cfg = if planted {
            r#"<Config><Input name="bannerPlanted" boolean="true"/></Config>"#
        } else {
            ""
        };
        format!(
            r#"<PathOfBuilding2>
<Build level="96" className="Duelist" ascendClassName="Knight" mainSocketGroup="1"/>
<Items activeItemSet="1">
  <Item id="1">Rarity: NORMAL
Imperial Sword
Implicits: 0</Item>
  <ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet>
</Items>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true"><Gem skillId="EarthrendPlayer" level="18" enabled="true"/></Skill>
  <Skill enabled="true">
    <Gem skillId="EnduringLegacyReservationPlayer" level="18" enabled="true"/>
    <Gem skillId="DreadBannerReservationPlayer" level="19" enabled="true"/>
    <Gem skillId="DefianceBannerReservationPlayer" level="19" enabled="true"/>
    <Gem skillId="WarBannerReservationPlayer" level="19" enabled="true"/>
    <Gem skillId="SupportExpansePlayer" level="1" enabled="true"/>
    <Gem skillId="SupportUhtredOmenPlayer" level="1" enabled="true"/>
  </Skill>
  {extra_group}
</SkillSet></Skills>
{cfg}
</PathOfBuilding2>"#
        )
    };
    let opts = DataOrchestratorOptions {
        extra_modifier_texts: vec![
            "Banners also grant +25% to all Elemental Resistances for affected targets".into(),
            "Banner Skills have 15% increased Aura Magnitudes".into(),
        ],
        ..Default::default()
    };

    // Baseline without Enduring Legacy to measure exact deltas.
    let baseline = calculate_with_data_session(
        &parse_build(
            r#"<PathOfBuilding2>
<Build level="96" className="Duelist" ascendClassName="Knight" mainSocketGroup="1"/>
<Items activeItemSet="1">
  <Item id="1">Rarity: NORMAL
Imperial Sword
Implicits: 0</Item>
  <ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet>
</Items>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true"><Gem skillId="EarthrendPlayer" level="18" enabled="true"/></Skill>
</SkillSet></Skills>
</PathOfBuilding2>"#,
        )
        .unwrap(),
        data,
        &opts,
    )
    .unwrap();

    // Enduring Legacy lv 18 + Uhtred's Omen (+2 with 1 other support Expanse) = lv 20
    // (-50% final aura effect = 0.50); combined with +15% Banner Aura Magnitude = 0.575.
    // All three socketed banners apply continuously without `bannerPlanted` and reserve
    // 60 Spirit each (180 total, replacing their standalone 30 Spirit reservations).
    let legacy =
        calculate_with_data_session(&parse_build(&make_xml("", false)).unwrap(), data, &opts)
            .unwrap();
    assert_eq!(legacy.output().spirit_reserved, 180.0);
    // Dread Banner (+4% max all ele res) -> trunc(4 * 0.575) = +2%
    assert_eq!(
        legacy.output().max_fire_resistance - baseline.output().max_fire_resistance,
        2.0
    );
    assert_eq!(
        legacy.output().max_cold_resistance - baseline.output().max_cold_resistance,
        2.0
    );
    assert_eq!(
        legacy.output().max_lightning_resistance - baseline.output().max_lightning_resistance,
        2.0
    );
    // Inspiring Leader (+25% all ele res per banner) -> trunc(25 * 0.575) = 14 x 3 = +42%
    let fire_total =
        |s: &pobr_rules::session::CompletedCalculationSession| s.output().fire_resistance_total;
    assert_eq!(fire_total(&legacy) - fire_total(&baseline), 42.0);
    // Defiance Banner (30% inc movement speed) -> trunc(30 * 0.575) = +17%
    assert!(
        (legacy.output().effective_movement_speed_mod
            - baseline.output().effective_movement_speed_mod
            - 0.17)
            .abs()
            < 1e-6
    );
    // War Banner (25% inc attack speed) -> trunc(25 * 0.575) = +14%
    assert_eq!(legacy.stat_totals("AttackSpeed").1, 14.0);

    // Adding a standalone War Banner reserves +30 Spirit (210 total), stays inactive
    // while unplanted, and merges strongest-wins (28% = trunc(25 * 1.15), not 28+14)
    // when planted.
    let standalone_war = r#"<Skill enabled="true"><Gem skillId="WarBannerReservationPlayer" level="19" enabled="true"/></Skill>"#;
    let with_unplanted = calculate_with_data_session(
        &parse_build(&make_xml(standalone_war, false)).unwrap(),
        data,
        &opts,
    )
    .unwrap();
    assert_eq!(with_unplanted.output().spirit_reserved, 210.0);
    assert_eq!(with_unplanted.stat_totals("AttackSpeed").1, 14.0);
    assert_eq!(fire_total(&with_unplanted) - fire_total(&baseline), 42.0);

    let with_planted = calculate_with_data_session(
        &parse_build(&make_xml(standalone_war, true)).unwrap(),
        data,
        &opts,
    )
    .unwrap();
    assert_eq!(with_planted.stat_totals("AttackSpeed").1, 28.0);
    // Inspiring Leader strongest-wins per banner: War(28) + Dread(14) + Defiance(14) = 56.
    assert_eq!(fire_total(&with_planted) - fire_total(&baseline), 56.0);

    // Binding Enduring Legacy to weapon set 1 and switching to weapon set 2
    // must drop both Spirit reservation and all Enduring Legacy banner buffs.
    let bound_xml = make_xml("", false).replace(
        "<Skill enabled=\"true\">\n    <Gem skillId=\"EnduringLegacyReservationPlayer\"",
        "<Skill enabled=\"true\" set1=\"true\" set2=\"false\">\n    <Gem skillId=\"EnduringLegacyReservationPlayer\"",
    );
    let swapped = parse_build(&bound_xml)
        .unwrap()
        .with_weapon_set(pobr_build::WeaponSet::Second);
    let inactive = calculate_with_data_session(&swapped, data, &opts).unwrap();
    assert_eq!(inactive.output().spirit_reserved, 0.0);
    assert_eq!(
        inactive.output().max_fire_resistance,
        baseline.output().max_fire_resistance
    );
    assert_eq!(fire_total(&inactive), fire_total(&baseline));
    assert_eq!(inactive.stat_totals("AttackSpeed").1, 0.0);
}

#[test]
fn dread_banner_requires_companion_presence_for_planted_and_enduring_legacy() {
    use pobr_build::calculate_with_data_session;
    let data = crate::test_data();
    for (legacy, planted) in [(false, true), (true, false)] {
        let banner_group = if legacy {
            r#"<Skill enabled="true">
    <Gem skillId="EnduringLegacyReservationPlayer" level="20" enabled="true"/>
    <Gem skillId="DreadBannerReservationPlayer" level="20" enabled="true"/>
  </Skill>"#
        } else {
            r#"<Skill enabled="true">
    <Gem skillId="DreadBannerReservationPlayer" level="20" enabled="true"/>
  </Skill>"#
        };
        let make = |in_presence: bool| {
            let xml = format!(
                r#"<PathOfBuilding2>
<Build level="90" className="Duelist" ascendClassName="Knight" mainSocketGroup="1"/>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true"><Gem skillId="SquireCompanionPlayer" level="20" enabled="true"/></Skill>
  {banner_group}
</SkillSet></Skills>
<Config>
  <Input name="bannerPlanted" boolean="{planted}"/>
  <Input name="companionInPresence" boolean="{in_presence}"/>
</Config>
</PathOfBuilding2>"#
            );
            let build = parse_build(&xml).expect("parse companion Dread Banner build");
            let session =
                calculate_with_data_session(&build, data, &DataOrchestratorOptions::default())
                    .expect("calculate companion Dread Banner");
            session.output().minions[0]
                .stats
                .get("FireResistMax")
                .copied()
                .unwrap_or(0.0)
        };
        let present_max = make(true);
        let absent_max = make(false);
        assert!(
            present_max > 75.0,
            "in-Presence Squire must receive Dread Banner max res (legacy={legacy}, got {present_max})"
        );
        assert_eq!(
            absent_max, 75.0,
            "out-of-Presence Squire must not receive Dread Banner max res (legacy={legacy})"
        );
    }
}
