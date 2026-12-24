//! End-to-end integration tests for the minion pipeline (/B/C).
//!
//! Coverage: the BuildData minion query API (A5); the orchestrator recognizing
//! a summon gem -> `OutputTable.minions` non-empty (B2); createMinionSkills +
//! feeding the main skill into offence (C1/C2); modDB assembly completeness
//! (C3). Golden values come from PoB2's panel with matching parameters (oracle
//! intermediate values noted where relevant).

use pobr_build::{
    Build, BuildData, CharacterIdentity, DataOrchestratorOptions, SocketGroup, calculate_with_data,
};
use pobr_calc::calc::build_minion_context_from_def;
use pobr_calc::calc::minion::{
    AttributeInfusion, minion_level_from_gem_level, resolve_minion_level,
};

use crate::test_data as load_data;

fn default_opts() -> DataOrchestratorOptions {
    DataOrchestratorOptions {
        inject_character_base: true,
        ..Default::default()
    }
}

#[test]
fn presence_life_regeneration_uses_the_casters_pool_and_base_regeneration() {
    use pobr_build::{calculate_with_data_session, parse_build};
    use pobr_calc::calc::MinimalInput;

    let mut options = DataOrchestratorOptions {
        inject_character_base: false,
        base_input: MinimalInput {
            base_life: 1000.0,
            ..Default::default()
        },
        extra_modifier_texts: [
            "+200 to maximum Life",
            "25% increased maximum Life",
            "Regenerate 40 Life per second",
            "Regenerate 2% of Life per second",
            "100% increased Life Regeneration Rate",
        ]
        .map(str::to_string)
        .into(),
        ..Default::default()
    };
    let baseline = options.clone();
    let flat =
        "Allies in your Presence Regenerate Life equal to 3% of your maximum Life per second";
    let shared = "50% of your Base Life Regeneration is granted to Allies in your Presence";
    options
        .extra_modifier_texts
        .extend([flat.into(), shared.into()]);
    for in_presence in [false, true] {
        let mut build = parse_build(
            r#"<PathOfBuilding2><Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill><Gem skillId="FireballPlayer" level="20"/></Skill>
<Skill><Gem skillId="WolfPackPlayer" level="19"/></Skill></Skills>
</PathOfBuilding2>"#,
        )
        .unwrap();
        build.config.multipliers.insert(
            "MinionPresenceCount".into(),
            f64::from(u8::from(in_presence)),
        );
        let data = load_data();
        let plain = calculate_with_data_session(&build, data, &baseline).unwrap();
        let session = calculate_with_data_session(&build, data, &options).unwrap();
        assert!(
            session.unsupported_modifier_texts().is_empty(),
            "{:?}",
            session.unsupported_modifier_texts()
        );
        let life = plain.output().life;
        let base_regen = 40.0 + life * 0.02;
        assert!((session.output().life_regen - 2.0 * base_regen).abs() < 1e-8);
        assert_eq!(session.output().life_regen, plain.output().life_regen);
        let delta = session.output().minions[0].stats["LifeRegen"]
            - plain.output().minions[0].stats["LifeRegen"];
        let expected = if in_presence {
            life * 0.03 + base_regen * 0.5
        } else {
            0.0
        };
        assert!((delta - expected).abs() < 1e-8, "{delta} != {expected}");
        if in_presence {
            let mods = session.minion_stat_mods(0, "LifeRegen");
            for (line, amount) in [(flat, life * 0.03), (shared, base_regen * 0.5)] {
                assert!(
                    mods.iter().any(|entry| {
                        entry.active
                            && entry
                                .value
                                .is_some_and(|value| (value - amount).abs() < 1e-8)
                            && entry
                                .modifier
                                .origin
                                .as_ref()
                                .and_then(|origin| origin.raw_text.as_deref())
                                .or(entry.modifier.source.as_deref())
                                == Some(line)
                    }),
                    "{mods:?}"
                );
            }
        }
    }
}

/// A Witch build with only a Raise Zombie (summon gem level N) active skill.
fn zombie_build(gem_level: u32) -> Build {
    Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Witch".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(
            SocketGroup::new()
                .with_slot("weapon1")
                .with_gem("Metadata/Items/Gems/SkillGemRaiseZombie")
                .with_gem_skill("RaiseZombiePlayer", gem_level),
        )
}

// A5: BuildData minion query API

#[test]
fn build_data_minion_def_zombie() {
    let data = load_data();
    let zombie = data
        .minion_def("RaisedZombie")
        .expect("RaisedZombie is in the data pack");
    assert!(zombie.life.is_finite() && zombie.life > 0.0);
    assert!(zombie.damage.is_finite() && zombie.damage > 0.0);
    assert!(zombie.base_damage_ignores_attack_speed);
}

#[test]
fn build_data_minion_def_spectre_falls_back() {
    let data = load_data();
    // spectre key = full metadata path (minions.json miss -> falls through to spectres.json)
    let spectre = data
        .minion_def("Metadata/Monsters/LeagueAbyss/Lightless/Cocoon3Spectre")
        .expect("Lightless Abomination is in the data pack (falls into spectres)");
    assert!(spectre.life.is_finite() && spectre.life > 0.0);
    assert!(spectre.armour.is_finite() && spectre.armour >= 0.0);
}

#[test]
fn build_data_effect_minion_list() {
    let data = load_data();
    assert_eq!(
        data.effect_minion_list("RaiseZombiePlayer"),
        ["RaisedZombie"]
    );
    assert_eq!(
        data.effect_minion_list("RagingSpiritsPlayer"),
        ["SummonedRagingSpirit"]
    );
    // Non-summon skill -> empty slice
    assert!(data.effect_minion_list("FireballPlayer").is_empty());
    assert!(data.effect_minion_list("NonexistentSkill").is_empty());
}

// B2: orchestrator recognizes a summon gem -> OutputTable.minions non-empty

#[test]
fn summon_build_populates_output_minions() {
    let data = load_data();
    let out = calculate_with_data(&zombie_build(20), &data, &default_opts()).expect("calculate");
    // A summon gem is recognized -> OutputTable.minions non-empty (one of the G4 closure criteria).
    assert!(
        !out.minions.is_empty(),
        "a Raise Zombie build should produce a minion snapshot"
    );
    let zombie = &out.minions[0];
    // Minion level = minionLevelTable[gem_level=20] = 40 (CalcActiveSkill.lua:896 default rule).
    assert_eq!(zombie.level, minion_level_from_gem_level(20));
    assert_eq!(zombie.level, 40);
    // Life > 0 (derived from the monster-level base table × the 0.7 normalization multiplier).
    assert!(
        zombie.life > 0.0,
        "minion life should be > 0, measured {}",
        zombie.life
    );
}

#[test]
fn non_summon_build_has_empty_minions() {
    let data = load_data();
    // Non-summon main skill (Fireball) -> minions must be empty (gate correctness: zero behavioural leakage).
    let build = Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Witch".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(
            SocketGroup::new()
                .with_slot("weapon1")
                .with_gem("Metadata/Items/Gems/SkillGemFireball")
                .with_gem_skill("FireballPlayer", 20),
        );
    let out = calculate_with_data(&build, &data, &default_opts()).expect("calculate");
    assert!(
        out.minions.is_empty(),
        "a non-summon build's minions should be empty"
    );
}

/// Pounce's third effect summons one wolf plus the rarity bonus from its
/// game stat set: Rare +0, Unique +1. Its level-20 limit of six wolves is
/// not the number created by one activation.
#[test]
fn pounce_wolves_exist_only_for_the_selected_summon_effect() {
    let data = load_data();
    let make_build = |main_group, effect, enemy: &str| {
        pobr_build::parse_build(&format!(
            r#"<PathOfBuilding2><Build level="90" className="Witch" mainSocketGroup="{main_group}"/>
<Skills>
<Skill enabled="false"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill>
<Skill enabled="true" mainActiveSkill="{effect}"><Gem skillId="WolfPouncePlayer" level="20" enabled="true" skillMinion="WolfMinion"/></Skill>
<Skill enabled="true" mainActiveSkill="3"><Gem skillId="WolfPouncePlayer" level="20" enabled="true" skillMinion="WolfMinion"/></Skill>
<Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill>
</Skills><Config>{enemy}</Config></PathOfBuilding2>"#
        ))
        .unwrap()
    };
    let options = DataOrchestratorOptions::against_reference_enemy();
    for (enemy, count) in [
        (r#"<Input name="enemyIsBoss" string="None"/>"#, 1.0),
        (
            r#"<Input name="enemyIsBoss" string="None"/><Input name="conditionEnemyRareOrUnique" boolean="true"/>"#,
            1.0,
        ),
        (r#"<Input name="enemyIsBoss" string="Pinnacle"/>"#, 2.0),
    ] {
        let build = make_build(2, 3, enemy);
        let session = pobr_build::calculate_with_data_session(&build, &data, &options).unwrap();
        let output = session.output();
        assert_eq!(output.minions.len(), 1, "only the selected group summons");
        let wolf = pobr_build::main_skill_minion(&build, &data, output)
            .expect("the additional summon effect has a main minion");
        assert_eq!(wolf.minion_id, "WolfMinion");
        assert_eq!(wolf.summoned_by, "WolfPounceSummonWolfPlayer");
        assert_eq!(wolf.skill_id, "MeleeAtAnimationSpeedWolfCompanion");
        assert_eq!(wolf.summoner, Some((0, 0)));
        assert_eq!(wolf.level, 40);
        assert!(wolf.dps > 0.0);
        assert_eq!(output.dps, 0.0);
        assert_eq!(session.config().multiplier("SummonedMinion"), count);
        assert_eq!(session.config().multiplier("MinionPresenceCount"), count);
        assert_eq!(output.active_minion_limit, count);
    }
    for (main_group, effect) in [(2, 1), (2, 2), (4, 3)] {
        let build = make_build(main_group, effect, "");
        let session = pobr_build::calculate_with_data_session(&build, &data, &options).unwrap();
        assert!(session.output().minions.is_empty());
        assert_eq!(session.config().multiplier("SummonedMinion"), 0.0);
        assert_eq!(session.config().multiplier("MinionPresenceCount"), 0.0);
    }
    let build = make_build(2, 3, "");
    let boosted = calculate_with_data(
        &build,
        &data,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec!["+2 to Level of all Minion Skills".into()],
            ..options
        },
    )
    .unwrap();
    assert_eq!(boosted.minions[0].level, 44, "the parent gem gains levels");

    // Selecting the child effect must preserve the prepared alternate-set
    // bonus, replacing the current context's +5. Gem 20 + 2 gives monster 44.
    let mut other_set = build;
    other_set.socket_groups[1].gem_skills[0].global_level_bonus = Some(2);
    other_set.config.global_modifier_texts = vec!["+5 to Level of all Minion Skills".into()];
    let output = calculate_with_data(
        &other_set,
        &data,
        &DataOrchestratorOptions::against_reference_enemy(),
    )
    .unwrap();
    assert_eq!(
        output.minions[0].level, 44,
        "use the parent's prepared bonus"
    );
}

/// Game MonsterResistances: Skeletal Arsonist has 50 Fire, 0 Cold,
/// Lightning and Chaos. The player's campaign penalty never transfers.
#[test]
fn minion_resistances_use_monster_base_modifiers_and_caps() {
    let data = load_data();
    // MonsterTypes can link several resistance records. The official
    // table preserves a vulnerability which the old overlay dropped.
    let golem = data
        .minion_def("Metadata/Monsters/MudGolem/MudGolem")
        .unwrap();
    assert_eq!(
        (golem.fire_resist, golem.cold_resist, golem.lightning_resist),
        (30.0, 30.0, -30.0)
    );
    assert_eq!(
        data.minion_def("RaisedSkeletonArsonist")
            .unwrap()
            .fire_resist,
        50.0
    );
    let build = Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Witch".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(
            SocketGroup::new().with_active_skill("SummonSkeletalArsonistsPlayer", 20),
        );
    let mut options = default_opts();
    options.extra_modifier_texts = vec![
        "Minions have +40% to all Elemental Resistances".into(),
        "Minions have +18% to Chaos Resistance".into(),
    ];
    let session = pobr_build::calculate_with_data_session(&build, &data, &options).unwrap();
    let minion = &session.output().minions[0];
    // 50 + 40 = 90, capped at 75, with 15 over-cap; other elements get 40.
    for (id, expected) in [
        ("FireResist", 75.0),
        ("FireResistMax", 75.0),
        ("FireResistOverCap", 15.0),
        ("ColdResist", 40.0),
        ("LightningResist", 40.0),
        ("ChaosResist", 18.0),
        ("ChaosResistMax", 75.0),
    ] {
        assert_eq!(minion.stats[id], expected, "{id}");
    }
    let detail = pobr_build::breakdown::minion_stat_breakdown(&session, 0, "FireResist").unwrap();
    assert_eq!(detail.formula.unwrap().value, 75.0);
    options
        .extra_modifier_texts
        .push("Minions have +5% to all maximum Elemental Resistances".into());
    let raised = calculate_with_data(&build, &data, &options).unwrap();
    assert_eq!(raised.minions[0].stats["FireResist"], 80.0);
    assert_eq!(raised.minions[0].stats["FireResistMax"], 80.0);
    assert_eq!(raised.minions[0].stats["FireResistOverCap"], 10.0);

    // Elemental Army's game stat grants the supported minion +30% to
    // elemental resistances; an ally aura adds another 12%.
    let supported = Build::new().add_socket_group(
        SocketGroup::new()
            .with_gem_skill("SummonSkeletalArsonistsPlayer", 20)
            .with_gem_skill("SupportElementalArmyPlayer", 1),
    );
    let mut aura = default_opts();
    aura.extra_modifier_texts
        .push("Allies in your Presence have +12% to all Elemental Resistances".into());
    let output = calculate_with_data(&supported, &data, &aura).unwrap();
    assert_eq!(output.minions[0].stats["ColdResist"], 42.0);
    assert_eq!(output.minions[0].stats["FireResist"], 75.0);
    assert_eq!(output.minions[0].stats["FireResistOverCap"], 17.0);
}

/// Minion life = monster-ally life table(level) × the life normalization
/// multiplier (0.7) — matches core's `build_minion_context_from_def`
/// derivation (the B2 wiring introduces no extra scaling).
#[test]
fn summon_zombie_life_matches_core_derivation() {
    let data = load_data();
    let out = calculate_with_data(&zombie_build(20), &data, &default_opts()).expect("calculate");
    let zombie_out = &out.minions[0];

    // Derives the same minion directly via core's pure function and compares against the life it produces after the defence pipeline.
    let def = data
        .minion_def("RaisedZombie")
        .expect("RaisedZombie is in the data pack");
    let ctx = build_minion_context_from_def(
        def,
        20,
        vec![],
        vec![],
        AttributeInfusion::default(),
        &data.constants.monster_scaling,
    );
    let core_life = ctx.base.life;
    assert_eq!(zombie_out.level, resolve_minion_level(20));
    // OutputTable.minions' life is emitted by the defence pipeline (life pool) and shares the same order as base.life;
    // B2 doesn't add any minion mod, so they should match.
    assert!(
        (zombie_out.life - core_life).abs() < 1.0,
        "orchestrator minion life {} should ≈ core-derived {}",
        zombie_out.life,
        core_life
    );
}

/// Storm Mage quality grants a percentage of its own maximum Life as extra
/// ES. The retained handler uses PercentStat (ceil the flat contribution),
/// then the ordinary ES factors, without deducting any Life.
#[test]
fn storm_mage_quality_gains_es_from_its_own_life() {
    let data = load_data();
    const SUMMON: &str = "SummonSkeletalStormMagesPlayer";
    const STAT: &str = "minion_maximum_life_%_to_gain_as_maximum_energy_shield";
    let quality_stat = data.gem_quality_stats[SUMMON]
        .iter()
        .find(|stat| stat.stat == STAT)
        .unwrap();
    assert_eq!(quality_stat.per_quality_rate, 1.0);

    for (life_inc, gigantic, es_inc) in [(0, false, 0), (213, false, 0), (213, true, 50)] {
        let mut options = default_opts();
        options.extra_modifier_texts = vec![
            "+12345 to maximum Life".into(),
            "+987 to maximum Energy Shield".into(),
            format!("Minions have {life_inc}% increased maximum Life"),
            format!("Minions have {es_inc}% increased maximum Energy Shield"),
        ];
        if gigantic {
            options
                .extra_modifier_texts
                .push("Your Minions are Gigantic".into());
        }
        let calculate = |quality| {
            let build = Build::new()
                .with_character(CharacterIdentity {
                    level: 90,
                    class_name: "Witch".into(),
                    ascendancy_name: String::new(),
                })
                .add_socket_group(SocketGroup::new().with_gem_skill_quality(SUMMON, 38, quality))
                .add_socket_group(SocketGroup::new().with_gem_skill("RaiseZombiePlayer", 20));
            pobr_build::calculate_with_data_session(&build, &data, &options).unwrap()
        };
        let baseline = calculate(0);
        let expected_life =
            4729.0 * (1.0 + f64::from(life_inc) / 100.0) * if gigantic { 1.2 } else { 1.0 };
        for quality in [35, 0, 1, 100] {
            let session = calculate(quality);
            let output = session.output();
            let (index, mage) = output
                .minions
                .iter()
                .enumerate()
                .find(|(_, minion)| minion.summoned_by == SUMMON)
                .unwrap();
            assert_eq!(mage.level, 76);
            assert!((mage.life - expected_life).abs() < 1e-6);
            let gained = (mage.life * f64::from(quality) / 100.0).ceil();
            // Level 76: floor(8924 × 0.53) = 4729 Life; the existing
            // intrinsic ES is 4729 × 0.15 = 709.35, rounded after ES scaling.
            let expected_es = ((709.35 + gained) * (1.0 + f64::from(es_inc) / 100.0)).round();
            assert_eq!(mage.energy_shield, expected_es, "quality {quality}");
            assert_eq!(output.life, baseline.output().life);
            assert_eq!(output.energy_shield, baseline.output().energy_shield);
            let zombie = output
                .minions
                .iter()
                .find(|minion| minion.summoned_by == "RaiseZombiePlayer")
                .unwrap();
            let baseline_zombie = baseline
                .output()
                .minions
                .iter()
                .find(|minion| minion.summoned_by == "RaiseZombiePlayer")
                .unwrap();
            assert_eq!(zombie.life, baseline_zombie.life);
            assert_eq!(zombie.energy_shield, baseline_zombie.energy_shield);
            assert_eq!(zombie.dps, baseline_zombie.dps);

            let life_detail =
                pobr_build::breakdown::minion_stat_breakdown(&session, index, "Life").unwrap();
            assert_eq!(life_detail.formula.unwrap().value, mage.life);
            let detail =
                pobr_build::breakdown::minion_stat_breakdown(&session, index, "EnergyShield")
                    .unwrap();
            assert_eq!(detail.formula.unwrap().value, mage.energy_shield);
            assert_eq!(detail.base_total, 709.35 + gained);
            assert_eq!(detail.inc_total, f64::from(es_inc));
            // A merged base+quality stat attributes the whole contribution to
            // the gem's quality source; the minion source stays its parent.
            let origin = format!("gem.{SUMMON}.q{quality}.{STAT}");
            let contribution = detail
                .mods
                .iter()
                .find(|row| row.origin_id.as_deref() == Some(&origin));
            if quality == 0 {
                assert!(contribution.is_none());
            } else {
                let contribution =
                    contribution.expect("quality is attributed in the selected minion's ES");
                assert_eq!(contribution.value, Some(gained));
                assert!(contribution.active);
                assert_eq!(contribution.origin_kind.as_deref(), Some("GemQuality"));
            }
        }
    }
}

/// The Life snapshot used by ES and details is also the one offence sees.
/// A synthetic Life-scaled damage line detects an inherited player snapshot.
#[test]
fn storm_mage_quality_life_snapshot_matches_offence_details() {
    use pobr_calc::calc::{MinimalInput, MinionModifierEntry, MinionOrigin};
    use pobr_calc::{ModTag, Modifier};
    use pobr_data::modifier::ModType;
    use pobr_rules::session::CalculationSession;

    let data = load_data();
    let calculate = |with_life_damage| {
        let mut session = CalculationSession::new(MinimalInput {
            base_life: 1000.0,
            ..Default::default()
        });
        session.set_constants(data.constants.clone());
        session.set_stat("Life", 1000.0);
        let mut modifiers = vec![Modifier::number("MaximumLife", ModType::Inc, 213.0)];
        if with_life_damage {
            modifiers.push(Modifier::number("Damage", ModType::More, 1.0).with_tag(
                ModTag::PercentStat {
                    stat: "Life".into(),
                    percent: Some(1.0),
                },
            ));
        }
        session.add_minion_from_def(
            data.minion_def("RaisedSkeletonStormMage").unwrap(),
            38,
            1,
            modifiers
                .into_iter()
                .map(|inner| MinionModifierEntry {
                    inner,
                    minion_type: None,
                })
                .collect(),
            vec![],
            AttributeInfusion::default(),
            MinionOrigin::default(),
        );
        session.finish().unwrap()
    };
    let baseline = calculate(false);
    let scaled = calculate(true);
    let minion = &scaled.output().minions[0];
    assert_eq!(minion.life, 14801.77);
    assert!(baseline.output().minions[0].dps > 0.0);
    let ratio = minion.dps / baseline.output().minions[0].dps;
    assert!(
        (ratio - 2.49).abs() < 1e-6,
        "ceil(1% of 14801.77) = 149% more: {ratio}"
    );
    let detail = pobr_build::breakdown::minion_stat_breakdown(&scaled, 0, "TotalDPS").unwrap();
    assert_eq!(detail.formula.unwrap().value, minion.dps);
}

// B3: MinionModifier channel -- `Minions deal X% increased Damage` reaches the minion ModDb

/// Player gear with `Minions deal 50% increased Damage` (attributed to the
/// item) -> minion DPS increases; the player itself is unaffected (a minion
/// mod is Unsupported in the player's main pipeline, but reaches the minion
/// ModDb).
#[test]
fn minion_increased_damage_raises_minion_dps() {
    use pobr_data::item::{EquipmentSlot, Item, ItemBaseId, ItemRarity, RolledDefence};

    let data = load_data();

    let base = calculate_with_data(&zombie_build(20), &data, &default_opts()).expect("base calc");
    let base_dps = base.minions[0].dps;
    assert!(base_dps > 0.0, "baseline minion DPS should be > 0");

    // Ring carries a minion mod (attributed via collect_item_texts -> parse_minion_modifier).
    let ring = Item {
        base: ItemBaseId::from("Ring"),
        rarity: ItemRarity::Rare,
        quality: 0,
        corrupted: false,
        implicit_texts: vec![],
        modifier_texts: vec!["Minions deal 50% increased Damage".into()],
        enchant_texts: vec![],
        rolled_defence: RolledDefence::default(),
        socketed: Vec::new(),
        parsed_stats: vec![],
        mod_line_meta: Vec::new(),
    };
    let buffed_build = zombie_build(20).set_item(EquipmentSlot::Ring1, ring);
    let buffed = calculate_with_data(&buffed_build, &data, &default_opts()).expect("buffed calc");
    let buffed_dps = buffed.minions[0].dps;

    // Minion DPS should increase with +50% increased Damage (the exact multiplier depends on other stacked inc mods).
    assert!(
        buffed_dps > base_dps,
        "minion DPS should grow with Minions deal 50% increased Damage: base {base_dps} → buffed {buffed_dps}"
    );
    // Player's own DPS isn't affected by the minion mod (a minion mod doesn't feed the player's aggregation).
    assert_eq!(
        buffed.dps, base.dps,
        "the player's own DPS should not be changed by a minion mod"
    );
}

#[test]
fn minion_limit_reads_completed_player_sources() {
    let data = load_data();
    let mut options = default_opts();
    for (line, named_bonus, expected) in [
        (None, 0.0, 10.0),
        (Some("+3 to maximum number of Raised Zombies"), 3.0, 13.0),
        (
            Some("Temporary Minion Skills have +5 to Limit of Minions summoned"),
            3.0,
            18.0,
        ),
    ] {
        options.extra_modifier_texts.extend(line.map(str::to_owned));
        let session =
            pobr_build::calculate_with_data_session(&zombie_build(20), &data, &options).unwrap();
        // The native cap is read from the originating skill; the player's
        // named stat supplies only the additional limit, not a replacement.
        assert_eq!(session.base_sum("ActiveZombieLimit"), named_bonus);
        assert_eq!(session.output().active_minion_limit, expected);
        assert_eq!(session.base_sum("Multiplier:SummonedMinion"), expected);
        assert_eq!(session.base_sum("Multiplier:MinionPresenceCount"), expected);
    }

    // These zombie/temporary bonuses do not change a persistent wolf pack.
    let wolves =
        Build::new().add_socket_group(SocketGroup::new().with_gem_skill("WolfPackPlayer", 20));
    let session = pobr_build::calculate_with_data_session(&wolves, &data, &options).unwrap();
    assert_eq!(session.output().active_minion_limit, 6.0);
    assert_eq!(session.base_sum("Multiplier:SummonedMinion"), 6.0);
}

/// Cackling Companions: "Summons {0} Hyenas", seven at gem level 7. The
/// character has that many minions, though nothing raises the Hyenas' own
/// limit.
#[test]
fn cackling_companions_creates_as_many_hyenas_as_it_says() {
    let data = load_data();
    let build = Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Witch".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(
            SocketGroup::new()
                .with_slot("weapon1")
                .with_gem_skill("FireballPlayer", 20),
        )
        .add_socket_group(SocketGroup::new().with_gem_skill("HyenaCacklePlayer", 7));
    let options = default_opts();
    let session = pobr_build::calculate_with_data_session(&build, &data, &options).unwrap();
    assert_eq!(session.base_sum("Multiplier:SummonedMinion"), 7.0);
    assert_eq!(session.base_sum("Multiplier:MinionPresenceCount"), 7.0);
}

#[test]
fn packleader_scales_only_pack_companions_without_changing_their_count() {
    use pobr_build::calculate_with_data_session;
    use pobr_rules::rules::config_interpreter::ConfigInputValue;

    let data = load_data();
    let build = Build::new()
        .add_socket_group(SocketGroup::new().with_gem_skill("FireballPlayer", 20))
        .add_socket_group(SocketGroup::new().with_gem_skill("WolfPackPlayer", 20))
        .add_socket_group(SocketGroup::new().with_gem_skill("HyenaCacklePlayer", 7))
        .add_socket_group(SocketGroup::new().with_gem_skill("SummonAzmerianWolfPlayer", 20));
    let options = default_opts();
    let plain = calculate_with_data_session(&build, data, &options).unwrap();
    let mut packleader = options;
    packleader.extra_modifier_texts.push("Packleader".into());
    for (count, factor) in [
        (None, 1.0),
        (Some(-1.0), 1.0),
        (Some(0.0), 1.0),
        (Some(1.5), 1.0),
        (Some(2.0), 1.12),
        (Some(8.0), 1.30),
    ] {
        let mut build = build.clone();
        if let Some(count) = count {
            build.config.raw_inputs.values.insert(
                "multiplierPackleaderMeleeAttacks".into(),
                ConfigInputValue::Number(count),
            );
        }
        let buffed = calculate_with_data_session(&build, data, &packleader).unwrap();
        let (before, after) = (plain.output(), buffed.output());
        assert_eq!(before.dps, after.dps);
        assert_eq!(before.active_minion_limit, after.active_minion_limit);
        assert_eq!(before.minions.len(), 3);
        assert_eq!(after.minions.len(), 3);
        for (minion, scale) in [
            ("WolfMinion", factor),
            ("HyenaMinion", factor),
            ("AzmerianWolf", 1.0),
        ] {
            let dps = |output: &pobr_calc::calc::OutputTable| {
                output
                    .minions
                    .iter()
                    .find(|row| row.minion_id == minion)
                    .unwrap()
                    .dps
            };
            let base = dps(before);
            assert!(base > 0.0, "{minion}");
            assert!(
                (dps(after) / base - scale).abs() < 1e-8,
                "{minion}, count={count:?}"
            );
        }
    }
}

#[test]
fn packleader_scales_werewolf_pack_combat_actor() {
    use pobr_rules::rules::config_interpreter::ConfigInputValue;

    let data = load_data();
    let mut build = pobr_build::parse_build(
        r#"<PathOfBuilding2><Build level="90" className="Druid" mainSocketGroup="1"/>
<Skills><Skill><Gem skillId="FireballPlayer" level="20"/></Skill>
<Skill><Gem skillId="WerewolfPackPlayer" level="20" skillMinion="Metadata/Monsters/Werewolves/WerewolfPack1"/></Skill></Skills>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let size = data.effect_stats("WerewolfPackPlayer", 20, 0, None);
    assert!(
        size.all()
            .any(|stat| stat.stat == "skill_werewolf_pack_size" && stat.value == 4.0)
    );
    build.config.raw_inputs.values.insert(
        "multiplierPackleaderMeleeAttacks".into(),
        ConfigInputValue::Number(2.0),
    );
    let bare = calculate_with_data(&build, data, &default_opts()).unwrap();
    let mut options = default_opts();
    options.extra_modifier_texts.push("Packleader".into());
    let result = pobr_build::diagnose(&build, data, &options).unwrap();
    assert_eq!(result.session.output().minions.len(), 1);
    let wolf = &result.session.output().minions[0];
    assert_eq!(wolf.minion_id, "WerewolfMinion");
    assert_eq!(wolf.summoned_by, "WerewolfPackPlayer");
    assert!(wolf.life > 0.0, "WerewolfMinion life should be positive");
    assert!(wolf.dps > 0.0, "WerewolfMinion DPS should be positive");
    assert!(
        (wolf.dps / bare.minions[0].dps - 1.12).abs() < 1e-6,
        "Packleader with 2 melee attacks should scale WerewolfMinion by 12%: {} vs {}",
        wolf.dps,
        bare.minions[0].dps
    );
    assert_eq!(result.session.base_sum("Multiplier:SummonedMinion"), 4.0);
    assert_eq!(
        result.session.base_sum("Multiplier:MinionPresenceCount"),
        4.0
    );
    assert_eq!(result.session.base_sum("DifferentCompanions"), 1.0);
    assert!(result.unmapped_stats.iter().any(|stat| {
        stat.stat == "can_have_unlimited_pack_companions" && stat.owner == "Packleader"
    }));
    assert_eq!(result.session.output().active_minion_limit, 0.0);
    assert!(!result.unmapped_stats.iter().any(|stat| {
        stat.owner == "skill.WerewolfPackPlayer" && stat.stat == "skill_werewolf_pack_size"
    }));
}

#[test]
fn werewolf_grant_spawns_combat_actor_and_deduplicates_duplicate_packs() {
    // Alpha's Howl grants Werewolf Pack. GrantedEffectStatSets gives
    // skill_werewolf_pack_size = 3 at level 14 and 4 at 15 and 18.
    let data = load_data();
    for (level, size) in [(14, 3.0), (15, 4.0), (18, 4.0)] {
        let line = format!("Grants Skill: Level {level} Werewolf Pack");
        let build = pobr_build::parse_build(&format!(
            r#"<PathOfBuilding2>
<Build level="95" className="Druid" mainSocketGroup="1"/>
<Items><Item id="1">Rarity: UNIQUE
Alpha's Howl
Plumed Cap
Implicits: 1
{line}
Packleader
</Item><ItemSet id="1"><Slot name="Helmet" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#
        ))
        .unwrap();
        let d = pobr_build::diagnose(&build, data, &default_opts()).unwrap();
        assert_eq!(
            d.main_skill.as_ref().unwrap().skill_id,
            "WerewolfPackPlayer"
        );
        assert_eq!(d.session.output().active_minion_limit, size);
        assert_eq!(d.session.base_sum("Multiplier:SummonedMinion"), size);
        assert_eq!(d.session.output().minions.len(), 1);
        let wolf = &d.session.output().minions[0];
        assert_eq!(wolf.minion_id, "WerewolfMinion");
        assert!(wolf.life > 0.0 && wolf.dps > 0.0);
        let usage = pobr_build::usage::line_usage(&d, &build, data);
        assert!(
            usage
                .lines
                .iter()
                .any(|row| row.text.as_deref() == Some(&line)
                    && row.status == pobr_build::usage::LineStatus::Outside)
        );
    }

    // Packleader allows different packs, not extra copies of the same pack.
    let build = Build::new()
        .add_socket_group(SocketGroup::new().with_gem_skill_quality("WerewolfPackPlayer", 20, 20))
        .add_socket_group(SocketGroup::new().with_gem_skill("WerewolfPackPlayer", 20))
        .add_socket_group(SocketGroup::new().with_gem_skill("WolfPackPlayer", 20));
    let mut options = default_opts();
    options.extra_modifier_texts.push("Packleader".into());
    let s = pobr_build::calculate_with_data_session(&build, data, &options).unwrap();
    assert_eq!(s.output().active_minion_limit, 5.0);
    assert_eq!(s.base_sum("Multiplier:SummonedMinion"), 5.0 + 6.0);
    assert_eq!(s.base_sum("DifferentCompanions"), 2.0);
    assert!(
        s.output()
            .minions
            .iter()
            .any(|m| m.minion_id == "WerewolfMinion" && m.dps > 0.0)
    );
    assert!(
        s.output()
            .minions
            .iter()
            .any(|m| m.minion_id == "WolfMinion" && m.dps > 0.0)
    );
}

#[test]
fn poe2_1_0_new_minions_spawn_with_facts_stats_and_limits() {
    let data = load_data();

    // Skittering Stone II spawns from Shield Wall with limit 12 and scales with Strength,
    // and does NOT spawn when linked to an incompatible skill.
    let skitter_host = Build::new().add_socket_group(
        SocketGroup::new()
            .with_gem_skill("ShieldWallPlayer", 19)
            .with_gem_skill("SupportSkitteringStonePlayerTwo", 1),
    );
    let base_stone =
        pobr_build::calculate_with_data_session(&skitter_host, data, &default_opts()).unwrap();
    assert_eq!(base_stone.output().minions.len(), 1);
    assert_eq!(base_stone.output().minions[0].minion_id, "SkitteringStone");
    assert_eq!(
        base_stone.output().minions[0].summoned_by,
        "TriggeredSkitteringStonePlayerTwo"
    );
    assert_eq!(base_stone.base_sum("Multiplier:SummonedMinion"), 12.0);
    assert!(base_stone.output().minions[0].life > 0.0);
    assert!(base_stone.output().minions[0].dps > 0.0);

    let mut strong_opts = default_opts();
    strong_opts
        .extra_modifier_texts
        .push("+100 to Strength".into());
    let strong_stone =
        pobr_build::calculate_with_data_session(&skitter_host, data, &strong_opts).unwrap();
    assert!(
        strong_stone.output().minions[0].dps > base_stone.output().minions[0].dps,
        "Skittering Stone should scale with player Strength"
    );

    let incompatible = Build::new().add_socket_group(
        SocketGroup::new()
            .with_gem_skill("FireballPlayer", 19)
            .with_gem_skill("SupportSkitteringStonePlayerTwo", 1),
    );
    let no_stone = calculate_with_data(&incompatible, data, &default_opts()).unwrap();
    assert!(no_stone.minions.is_empty());

    // Mist Raven is an undamageable Companion (counts as DifferentCompanions, life > 0, dps > 0).
    let mist = Build::new()
        .add_socket_group(SocketGroup::new().with_gem_skill("SummonMistRavenPlayer", 20));
    let mist_session =
        pobr_build::calculate_with_data_session(&mist, data, &default_opts()).unwrap();
    assert_eq!(mist_session.output().minions.len(), 1);
    assert_eq!(
        mist_session.output().minions[0].minion_id,
        "MistRavenCompanion"
    );
    assert_eq!(mist_session.base_sum("DifferentCompanions"), 1.0);
    assert!(mist_session.output().minions[0].dps > 0.0);

    // Beetle Swarm uses maximum_beetle_swarm_beetles_allowed (6 at lv1, 10 at lv20).
    for (lv, expected) in [(1, 6.0), (20, 10.0)] {
        let b = Build::new()
            .add_socket_group(SocketGroup::new().with_gem_skill("BeetleSwarmPlayer", lv));
        let s = pobr_build::calculate_with_data_session(&b, data, &default_opts()).unwrap();
        assert_eq!(s.output().minions[0].minion_id, "BeetleSwarmMinion");
        assert_eq!(s.output().active_minion_limit, expected);
        assert!(s.output().minions[0].dps > 0.0);
    }

    // Lightless Stalker spawns LightlessStalker; selecting its secondary Foul Eye previews FoulEye (limit 12).
    let stalker = Build::new()
        .add_socket_group(SocketGroup::new().with_gem_skill("LightlessStalkerPlayer", 20));
    let s1 = pobr_build::calculate_with_data_session(&stalker, data, &default_opts()).unwrap();
    assert_eq!(s1.output().minions[0].minion_id, "LightlessStalker");
    assert!(s1.output().minions[0].dps > 0.0);

    let foul_eye = pobr_build::parse_build(
        r#"<PathOfBuilding2><Build level="90" className="Witch" mainSocketGroup="1"/>
<Skills><Skill mainActiveSkill="2"><Gem skillId="LightlessStalkerPlayer" level="20"/></Skill></Skills>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let s2 = pobr_build::calculate_with_data_session(&foul_eye, data, &default_opts()).unwrap();
    let eye = pobr_build::main_skill_minion(&foul_eye, data, s2.output()).expect("FoulEye minion");
    assert_eq!(eye.minion_id, "FoulEye");
    assert_eq!(s2.output().active_minion_limit, 12.0);
    assert!(eye.dps > 0.0);

    // Verisium Manifestation selecting Manifest Rune previews VerisiumManifestation (limit 10).
    let verisium = pobr_build::parse_build(
        r#"<PathOfBuilding2><Build level="90" className="Witch" mainSocketGroup="1"/>
<Skills><Skill mainActiveSkill="2"><Gem skillId="VerisiumManifestationPlayer" level="20"/></Skill></Skills>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let sv = pobr_build::calculate_with_data_session(&verisium, data, &default_opts()).unwrap();
    let vm = pobr_build::main_skill_minion(&verisium, data, sv.output())
        .expect("VerisiumManifestation minion");
    assert_eq!(vm.minion_id, "VerisiumManifestation");
    assert_eq!(sv.output().active_minion_limit, 10.0);
    assert!(vm.dps > 0.0);

    // Skyfall spawns VerisiumCometSpawn (limit 12) and Covenant of Ghorr spawns BloatflyMinion.
    let skyfall =
        Build::new().add_socket_group(SocketGroup::new().with_gem_skill("SkyfallPlayer", 20));
    let ss = pobr_build::calculate_with_data_session(&skyfall, data, &default_opts()).unwrap();
    assert_eq!(ss.output().minions[0].minion_id, "VerisiumCometSpawn");
    assert_eq!(ss.output().active_minion_limit, 12.0);
    assert!(ss.output().minions[0].dps > 0.0);

    let ghorr = Build::new()
        .add_socket_group(SocketGroup::new().with_gem_skill("CovenantOfGhorrPlayer", 20));
    let sg = pobr_build::calculate_with_data_session(&ghorr, data, &default_opts()).unwrap();
    assert_eq!(sg.output().minions[0].minion_id, "BloatflyMinion");
    assert!(sg.output().minions[0].dps > 0.0);
}

/// Predator's Mark has Duration, Mark and `triggerable_in_any_set`, separate
/// from Pounce's attack requirements. Preserve the selected mark snapshot in
/// another weapon context without inferring a recasting rate or uptime.
#[test]
fn pounce_mark_snapshot_reaches_other_weapon_contexts() {
    let data = load_data();
    let options = DataOrchestratorOptions::against_reference_enemy();
    let mut build = Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Witch".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(SocketGroup::new().with_gem_skill("FireballPlayer", 20))
        .add_socket_group(SocketGroup::new().with_gem_skill("HyenaCacklePlayer", 7));
    let base = calculate_with_data(&build, &data, &options).unwrap();
    build
        .socket_groups
        .push(SocketGroup::new().with_gem_skill("WolfPouncePlayer", 20));
    let selected = calculate_with_data(&build, &data, &options).unwrap();
    // The mark uses the seven existing hyenas; Pounce's own wolves do not
    // increase its damage-taken effect (`skill_wolf_mark_damage_taken_+%_per_nearby_enemy`
    // is 3% before quality; the 45% cap does not bind here).
    assert!(
        (selected.dps / base.dps - 1.21).abs() < 1e-6,
        "{} -> {}",
        base.dps,
        selected.dps
    );
    build.socket_groups[2].weapon_set = Some(2);
    let other_weapon = calculate_with_data(&build, &data, &options).unwrap();
    assert_eq!(other_weapon.dps, selected.dps);
    build.socket_groups[2].enabled = false;
    assert_eq!(
        calculate_with_data(&build, &data, &options).unwrap().dps,
        base.dps
    );
}

/// The zombie's Life with `lines` among the character's modifiers.
fn zombie_life_with(data: &BuildData, lines: &[&str]) -> f64 {
    let mut options = default_opts();
    options
        .extra_modifier_texts
        .extend(lines.iter().map(|line| line.to_string()));
    let out = calculate_with_data(&zombie_build(20), data, &options).expect("calculate");
    out.minions[0].life
}

/// What the character grants minions reaches them from any source, not only
/// from item text, and a line for Companions only reaches Companions.
#[test]
fn the_characters_minion_modifiers_reach_its_minions() {
    let data = load_data();
    let base = zombie_life_with(&data, &[]);
    let more = zombie_life_with(&data, &["Minions have 50% increased maximum Life"]);
    assert!((more / base - 1.5).abs() < 1e-3, "{base} -> {more}");
    let companions = zombie_life_with(&data, &["Companions have 50% increased maximum Life"]);
    assert_eq!(companions, base, "a zombie is no Companion");
    // "Your Minions are Gigantic": 20% more Life.
    let gigantic = zombie_life_with(&data, &["Your Minions are Gigantic"]);
    assert!((gigantic / base - 1.2).abs() < 1e-3, "{base} -> {gigantic}");
}

/// A jewel socket's effect scales the jewel's minion payload, including
/// damage, speed and critical bonuses, just as it scales player modifiers.
#[test]
fn adorned_scales_nested_companion_modifiers() {
    use pobr_build::build::JewelSocket;
    use pobr_data::item::ItemRarity;

    let data = load_data();
    let mut group = SocketGroup::new().with_gem_skill("SummonBeastPlayer", 20);
    group.gem_skills[0].minion = Some("Metadata/Monsters/Quadrilla/QuadrillaBossMinion2".into());
    let base = Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Huntress".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(group);
    let jewel = pobr_rules::parse_pob_xml_item(
        "Rarity: RARE\nFixture\nSapphire\nImplicits: 0\nMinions deal 13% increased Damage\nMinions have 6% increased Attack and Cast Speed\nMinions have 33% increased Critical Hit Chance\nMinions have 23% increased Critical Damage Bonus\n+100 to maximum Life\nCorrupted",
    ).unwrap();
    let run = |named: &str, effect: u32, rarity, corrupted, socket| {
        let adorned = pobr_rules::parse_pob_xml_item(&format!(
            "Rarity: UNIQUE\nThe Adorned\nDiamond\nImplicits: 0\n{effect}% increased Effect of Jewel Socket Passive Skills\ncontaining Corrupted {named} Jewels"
        )).unwrap();
        let mut jewel = jewel.clone();
        jewel.rarity = rarity;
        jewel.corrupted = corrupted;
        let mut build = base.clone().with_jewels(vec![adorned]);
        build.jewels.push((socket, jewel));
        pobr_build::calculate_with_data_session(&build, &data, &default_opts()).unwrap()
    };
    let plain = run("Rare", 0, ItemRarity::Rare, true, JewelSocket::Tree);
    for (named, effect, rarity, corrupted, socket, expected) in [
        (
            "Rare",
            69,
            ItemRarity::Rare,
            true,
            JewelSocket::Tree,
            [21.0, 10.0, 55.0, 38.0],
        ),
        (
            "Rare",
            50,
            ItemRarity::Rare,
            true,
            JewelSocket::Tree,
            [19.0, 9.0, 49.0, 34.0],
        ),
        (
            "Magic",
            147,
            ItemRarity::Magic,
            true,
            JewelSocket::Tree,
            [32.0, 14.0, 81.0, 56.0],
        ),
        (
            "Rare",
            69,
            ItemRarity::Rare,
            false,
            JewelSocket::Tree,
            [13.0, 6.0, 33.0, 23.0],
        ),
        (
            "Rare",
            69,
            ItemRarity::Magic,
            true,
            JewelSocket::Tree,
            [13.0, 6.0, 33.0, 23.0],
        ),
        (
            "Rare",
            69,
            ItemRarity::Rare,
            true,
            JewelSocket::Granted,
            [13.0, 6.0, 33.0, 23.0],
        ),
        (
            "Rare",
            69,
            ItemRarity::Rare,
            true,
            JewelSocket::Equipment,
            [13.0, 6.0, 33.0, 23.0],
        ),
    ] {
        let session = run(named, effect, rarity, corrupted, socket);
        let boosted = expected[0] > 13.0;
        for (stat, expected) in ["Damage", "ActionRate", "CritChance", "CritMultiplier"]
            .into_iter()
            .zip(expected)
        {
            let rows = session.minion_stat_mods(0, stat);
            let row = rows
                .iter()
                .find(|row| {
                    row.modifier
                        .origin
                        .as_ref()
                        .is_some_and(|origin| origin.source_id.id == "jewel.2")
                })
                .unwrap();
            assert_eq!(row.value, Some(expected), "{named} {effect}% {stat}");
            assert!(row.active);
        }
        let minion = &session.output().minions[0];
        let detail = pobr_build::breakdown::minion_stat_breakdown(&session, 0, "TotalDPS").unwrap();
        assert_eq!(detail.formula.unwrap().value, minion.dps);
        assert_eq!(minion.life, plain.output().minions[0].life);
        if boosted {
            assert!(minion.dps > plain.output().minions[0].dps);
        } else {
            assert_eq!(minion.dps, plain.output().minions[0].dps);
        }
        // The pre-existing top-level numeric scaling still applies once.
        let life = session.evaluated_stat_mods("Life");
        let life = life
            .iter()
            .find(|row| {
                row.modifier
                    .origin
                    .as_ref()
                    .is_some_and(|origin| origin.source_id.id == "jewel.2")
            })
            .unwrap();
        assert_eq!(
            life.value,
            Some(if boosted {
                100.0 + f64::from(effect)
            } else {
                100.0
            })
        );
        assert_eq!(session.output().dps, plain.output().dps);
    }
}

const QUADRILLA: &str = "Metadata/Monsters/Quadrilla/Quadrilla";

/// The minions of a Huntress with one tamed beast's gem, `lines` on her
/// amulet.
fn tamed_beast_minions(data: &BuildData, lines: &[&str]) -> Vec<pobr_calc::calc::MinionOutput> {
    let xml = format!(
        r#"<PathOfBuilding2>
<Build level="90" className="Huntress" ascendClassName="None"/>
<Skills defaultGemLevel="20" activeSkillSet="1"><SkillSet id="1"><Skill enabled="true"><Gem skillId="SummonBeastPlayer" level="20" quality="0" enabled="true" skillMinion="{QUADRILLA}"/></Skill></SkillSet></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Test Beads
Gold Amulet
Implicits: 0
{}
</Item><ItemSet id="1"><Slot name="Amulet" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#,
        lines.join("\n")
    );
    let build = pobr_build::parse_build(&xml).expect("parse synthetic build");
    calculate_with_data(&build, data, &default_opts())
        .expect("calculate")
        .minions
}

/// A tamed beast's gem summons the monster the player chose for it, and
/// "+# to Level of all Tamed Companion Skills" (Prism of Belief) raises that
/// gem: two levels are four monster levels.
#[test]
fn a_tamed_beasts_gem_summons_the_beast_it_chose() {
    let data = load_data();
    let minions = tamed_beast_minions(&data, &[]);
    let beast = minions
        .iter()
        .find(|minion| minion.minion_id == QUADRILLA)
        .expect("the chosen beast");
    assert_eq!(beast.summoned_by, "SummonBeastPlayer");

    let raised = tamed_beast_minions(&data, &["+2 to Level of all Tamed Companion Skills"]);
    let raised = raised
        .iter()
        .find(|minion| minion.minion_id == QUADRILLA)
        .expect("the chosen beast");
    assert_eq!(raised.level, beast.level + 4);
}

/// The Quadrilla a Huntress's tamed beast's gem summons: `skill` is the
/// gem's `skillMinionSkill` (none: the default), `amulet` the lines of her
/// amulet, and with `spear` she holds a Hardwood Spear in her main hand.
fn quadrilla(
    data: &BuildData,
    skill: Option<u32>,
    amulet: &[&str],
    spear: bool,
) -> pobr_calc::calc::MinionOutput {
    let skill = skill
        .map(|index| format!(r#" skillMinionSkill="{index}""#))
        .unwrap_or_default();
    let (weapon, weapon_slot) = if spear {
        (
            "<Item id=\"2\">Rarity: NORMAL\nHardwood Spear\n</Item>",
            "<Slot name=\"Weapon 1\" itemId=\"2\"/>",
        )
    } else {
        ("", "")
    };
    let xml = format!(
        r#"<PathOfBuilding2>
<Build level="90" className="Huntress" ascendClassName="None"/>
<Skills defaultGemLevel="20" activeSkillSet="1"><SkillSet id="1"><Skill enabled="true"><Gem skillId="SummonBeastPlayer" level="20" quality="0" enabled="true" skillMinion="{QUADRILLA}"{skill}/></Skill></SkillSet></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Test Beads
Gold Amulet
Implicits: 0
{}
</Item>{weapon}<ItemSet id="1"><Slot name="Amulet" itemId="1"/>{weapon_slot}</ItemSet></Items>
</PathOfBuilding2>"#,
        amulet.join("\n")
    );
    let build = pobr_build::parse_build(&xml).expect("parse synthetic build");
    calculate_with_data(&build, data, &default_opts())
        .expect("calculate")
        .minions
        .into_iter()
        .find(|minion| minion.minion_id == QUADRILLA)
        .expect("the chosen beast")
}

/// A minion attacks with one of its monster's skills: the first by default,
/// or the one the gem's `skillMinionSkill` picks (1-based, among the
/// monster's skills the data has).
#[test]
fn a_minion_attacks_with_the_skill_its_gem_picks() {
    let data = load_data();
    let first = quadrilla(&data, None, &[], false);
    assert_eq!(first.skill_id, "GAQuadrillaSunder");
    assert!(first.dps > 0.0, "{first:?}");
    assert_eq!(
        quadrilla(&data, Some(1), &[], false).skill_id,
        first.skill_id
    );
    let other = quadrilla(&data, Some(3), &[], false);
    assert_ne!(other.skill_id, first.skill_id);
}

/// The Water Djinn Navira, the Last Mirage summons, using `skill` (the
/// gem's `skillMinionSkill`), with Bidding II in the group or not.
fn water_djinn(data: &BuildData, skill: u32, bidding: bool) -> pobr_calc::calc::MinionOutput {
    let support = if bidding {
        r#"<Gem skillId="SupportBiddingPlayerTwo" level="1" quality="0" enabled="true"/>"#
    } else {
        ""
    };
    let xml = format!(
        r#"<PathOfBuilding2>
<Build level="90" className="Sorceress" ascendClassName="Disciple of Varashta"/>
<Skills defaultGemLevel="20" activeSkillSet="1"><SkillSet id="1"><Skill enabled="true"><Gem skillId="SummonWaterDjinnPlayer" level="20" quality="0" enabled="true" skillMinion="WaterDjinn" skillMinionSkill="{skill}"/>{support}</Skill></SkillSet></Skills>
</PathOfBuilding2>"#
    );
    let build = pobr_build::parse_build(&xml).expect("parse synthetic build");
    calculate_with_data(&build, data, &default_opts())
        .expect("calculate")
        .minions
        .into_iter()
        .find(|minion| minion.minion_id == "WaterDjinn")
        .expect("the Water Djinn")
}

/// A minion casting a spell deals the spell's own damage, at the minion's
/// level, once per cast time and no more often than its cooldown allows.
/// Navira's Fracturing is a Command skill: Bidding II's "Supported Minions
/// deal 30% more Damage with Command Skills" and 30% increased Cooldown
/// Recovery Rate for them apply to it.
#[test]
fn a_minion_casts_its_spell_at_its_level() {
    let data = load_data();
    let spell = water_djinn(&data, 2, false);
    assert_eq!(spell.skill_id, "ChilledGroundBurstWaterDjinn");
    assert!(spell.dps > 0.0, "{spell:?}");

    let bidding = water_djinn(&data, 2, true).dps / spell.dps;
    // 1.3 times the damage, about 1.3 times as often (the cooldown is
    // rounded to the server tick).
    assert!((1.6..1.75).contains(&bidding), "{bidding}");
}

fn djinn_with_hit_supports(
    data: &BuildData,
    minion: &str,
    skill: u32,
    supports: &[&str],
) -> pobr_rules::session::CompletedCalculationSession {
    let supports: String = supports
        .iter()
        .map(|id| format!(r#"<Gem skillId="{id}" level="1" quality="0" enabled="true"/>"#))
        .collect();
    let xml = format!(
        r#"<PathOfBuilding2>
<Build level="90" className="Sorceress" ascendClassName="Disciple of Varashta"/>
<Skills defaultGemLevel="20" activeSkillSet="1"><SkillSet id="1"><Skill enabled="true"><Gem skillId="Summon{minion}Player" level="20" quality="0" enabled="true" skillMinion="{minion}" skillMinionSkill="{skill}"/>{supports}</Skill></SkillSet></Skills>
</PathOfBuilding2>"#
    );
    let build = pobr_build::parse_build(&xml).expect("parse synthetic build");
    pobr_build::calculate_with_data_session(
        &build,
        data,
        &DataOrchestratorOptions::against_reference_enemy(),
    )
    .expect("calculate")
}

#[test]
fn minion_hit_supports_use_selected_damage() {
    use pobr_rules::skill_env::EffectLookup;

    let mut data = load_data().clone();
    data.skill_stat_sets
        .get_mut("SupportRakiatasFlowPlayer")
        .unwrap()
        .sets[0]
        .constant_stats
        .push(pobr_data::catalog::SkillDamageStat {
            stat: "treat_enemy_resistances_as_negated_on_elemental_damage_hit_%_chance".into(),
            value: 100.0,
        });
    let raw_types = &data.effect("LivingBombFireDjinn").unwrap().skill_types;
    assert!(raw_types.iter().any(|kind| kind == "Spell"));
    assert!(
        !raw_types
            .iter()
            .any(|kind| kind == "Damage" || kind == "Attack")
    );

    let baseline = djinn_with_hit_supports(&data, "FireDjinn", 1, &[]);
    let brand = &baseline.output().minions[0];
    assert_eq!(brand.skill_id, "LivingBombFireDjinn");
    assert!(brand.dps > 0.0);
    for (supports, ratio, invert, gain) in [
        (vec!["SupportFirePenetrationPlayerTwo"], 2.0, 0.0, 0.0),
        (vec!["SupportRakiatasFlowPlayer"], 3.0, 1.0, 0.0),
        (vec!["SupportXophsPyrePlayer"], 1.8, 0.0, 40.0),
        (
            vec!["SupportRakiatasFlowPlayer", "SupportXophsPyrePlayer"],
            3.8,
            1.0,
            40.0,
        ),
        // Hit eligibility does not grant Attack: Rapid Attacks stays rejected.
        (vec!["SupportRapidAttacksPlayer"], 1.0, 0.0, 0.0),
    ] {
        let supported = djinn_with_hit_supports(&data, "FireDjinn", 1, &supports);
        let actual = &supported.output().minions[0];
        assert_eq!(actual.skill_id, brand.skill_id);
        assert_eq!(actual.level, brand.level);
        // The reference enemy has 50% fire resistance and no chaos resistance.
        // Inversion changes fire's multiplier from 0.5 to 1.5; Xoph adds 0.4
        // times the original fire damage as chaos. Neither changes the rate.
        assert!(
            (actual.dps / brand.dps - ratio).abs() < 1e-8,
            "{supports:?}: {actual:?}"
        );
        assert_eq!(
            supported.minion_stat_totals(0, "HitsInvertEleResChance").0,
            invert
        );
        assert_eq!(
            supported.minion_stat_totals(0, "FireDamageGainAsChaos").0,
            gain
        );
        assert_eq!(
            supported.minion_stat_totals(0, "AttackSpeed"),
            baseline.minion_stat_totals(0, "AttackSpeed"),
        );
    }
}

#[test]
fn minion_hit_supports_reject_non_damaging_spell() {
    let data = load_data();
    // Navira's Well is a non-damaging Spell. Other skills on this same minion
    // hit, so neither Spell nor the sibling skills may supply hit eligibility.
    for supports in [
        vec![],
        vec!["SupportRakiatasFlowPlayer", "SupportXophsPyrePlayer"],
    ] {
        let session = djinn_with_hit_supports(&data, "WaterDjinn", 3, &supports);
        let well = &session.output().minions[0];
        assert_eq!(well.skill_id, "ESRechargeForceRestartWaterDjinn");
        assert_eq!(well.dps, 0.0);
        assert_eq!(
            session.minion_stat_totals(0, "HitsInvertEleResChance").0,
            0.0
        );
        assert_eq!(
            session.minion_stat_totals(0, "FireDamageGainAsChaos").0,
            0.0
        );
    }
}

#[test]
fn minion_hit_supports_respect_summoner_exclusions() {
    let data = load_data();
    // Extraction excludes CreatesMinion on the summoner, even though the
    // selected damaging spell is not itself a summoning skill. This applies
    // to both inferred Damage (Brand) and a raw Damage type (Fracturing).
    for (minion, skill) in [("FireDjinn", 1), ("WaterDjinn", 2)] {
        let baseline = djinn_with_hit_supports(&data, minion, skill, &[]);
        let extraction =
            djinn_with_hit_supports(&data, minion, skill, &["SupportExtractionPlayer"]);
        let ratio = extraction.output().minions[0].dps / baseline.output().minions[0].dps;
        assert!(
            (ratio - 1.0).abs() < 1e-9,
            "{minion} Extraction DPS ratio: {ratio}"
        );
        assert_eq!(extraction.minion_stat_totals(0, "DamageGainAsChaos").0, 0.0);
    }

    // A directly compatible player spell still receives Extraction's damage.
    let direct = Build::new().add_socket_group(
        SocketGroup::new()
            .with_gem_skill("FrostBombPlayer", 20)
            .with_gem_skill("SupportExtractionPlayer", 1),
    );
    let session = pobr_build::calculate_with_data_session(&direct, data, &default_opts()).unwrap();
    assert_eq!(session.stat_totals("DamageGainAsChaos").0, 35.0);
}

/// The sweep's level-20 summons, with no equipment or supports, against
/// the reference enemy. These exercise the minion's own attack multiplier,
/// attack speed, the summoning gem's conversions and the player's attributes.
#[test]
fn summoned_attacks_use_their_skill_and_summoning_stats() {
    let data = load_data();
    let opts = DataOrchestratorOptions::against_reference_enemy();
    for (summon, attack, expected) in [
        (
            "SupportingFirePlayer",
            "DeathFromAboveDaemonMinion",
            416.3720964,
        ),
        (
            "SummonAzmerianWolfPlayer",
            "MeleeAtAnimationSpeedWolfPackleader",
            805.1703503,
        ),
        ("RagingSpiritsPlayer", "MinionMeleeStep", 89.11875),
        ("AzmerianSwarmPlayer", "AzmerianSwarmAttack", 67.2091875),
        ("WildProtectorPlayer", "CompanionBearMaul", 791.501979),
        (
            "AncestralSpiritsPlayer",
            "MeleeAtAnimationSpeed",
            73.84260429,
        ),
    ] {
        let build = Build::new()
            .with_character(CharacterIdentity {
                level: 90,
                class_name: "Witch".into(),
                ascendancy_name: String::new(),
            })
            .add_socket_group(SocketGroup::new().with_gem_skill(summon, 20));
        let out = calculate_with_data(&build, &data, &opts).expect("calculate summon");
        let minion = out
            .minions
            .iter()
            .find(|minion| minion.skill_id == attack)
            .expect(attack);
        assert_eq!(minion.level, 40);
        assert!(
            (minion.dps / expected - 1.0).abs() < 0.05,
            "{summon}: {} vs {expected}",
            minion.dps
        );
    }
}

fn manifested_weapon(
    data: &BuildData,
    weapon: &str,
    level: u32,
) -> Vec<pobr_calc::calc::MinionOutput> {
    let xml = format!(
        r#"<PathOfBuilding2>
<Build level="90" className="Witch"/>
<Skills><Skill enabled="true"><Gem skillId="ManifestWeaponPlayer" level="{level}" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
{weapon}
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#
    );
    let build = pobr_build::parse_build(&xml).expect("manifest build");
    calculate_with_data(&build, data, &default_opts())
        .expect("calculate manifest")
        .minions
}

/// Manifest Weapon copies a main-hand melee weapon, never an unarmed or
/// monster-level fallback. Local added elemental damage is copied too.
#[test]
fn manifest_weapon_requires_and_copies_the_main_hand_weapon() {
    let data = load_data();
    assert!(manifested_weapon(&data, "", 20).is_empty());
    assert!(manifested_weapon(&data, "Crude Bow", 20).is_empty());
    let low = manifested_weapon(&data, "Hardwood Spear", 1);
    let high = manifested_weapon(&data, "Hardwood Spear", 20);
    assert_eq!(low.len(), 1);
    assert!(low[0].dps > 0.0);
    assert_eq!(
        low[0].dps, high[0].dps,
        "weapon damage is independent of monster level"
    );
    let fire = manifested_weapon(&data, "Hardwood Spear\nAdds 100 to 100 Fire Damage", 20);
    assert!(fire[0].dps > high[0].dps * 2.0);
}

/// What reaches a companion's attack besides the lines for minions: the
/// character's auras that affect only allies, a share of the character's
/// main hand weapon, and physical damage gained as chaos damage.
#[test]
fn a_companion_attacks_with_what_the_character_gives_it() {
    let data = load_data();
    let base = quadrilla(&data, None, &[], false).dps;

    // "Allies in your Presence have …" is an aura for the allies alone.
    let aura = quadrilla(
        &data,
        None,
        &["Allies in your Presence have 20% increased Attack Speed"],
        false,
    )
    .dps;
    assert!((aura / base - 1.2).abs() < 1e-6, "{base} -> {aura}");

    // "Gain #% of Physical Damage as Chaos Damage" adds damage, as "as
    // extra Chaos Damage" does.
    let chaos = quadrilla(
        &data,
        None,
        &["Minions gain 20% of Physical Damage as Chaos Damage"],
        false,
    )
    .dps;
    assert!(chaos > base * 1.1, "{base} -> {chaos}");

    // "Companions gain added Attack damage equal to #% of your main hand
    // Weapon's damage" needs a weapon in the main hand.
    let line =
        ["Companions gain added Attack damage equal to 30% of your main hand Weapon's damage"];
    let without_spear = quadrilla(&data, None, &line, false).dps;
    assert_eq!(without_spear, base);
    let spear = quadrilla(&data, None, &[], true).dps;
    let shared = quadrilla(&data, None, &line, true).dps;
    assert!(shared > spear * 1.01, "{spear} -> {shared}");
}

/// A Huntress whose tamed beast's gems, one group each, summon `beasts`,
/// every group with Loyalty.
fn loyal_companions(
    data: &BuildData,
    beasts: &[&str],
) -> pobr_rules::session::CompletedCalculationSession {
    let groups: String = beasts
        .iter()
        .map(|beast| {
            format!(
                r#"<Skill enabled="true"><Gem skillId="SummonBeastPlayer" level="20" quality="0" enabled="true" skillMinion="{beast}"/><Gem skillId="SupportLoyaltyPlayer" level="1" quality="0" enabled="true"/></Skill>"#
            )
        })
        .collect();
    let xml = format!(
        r#"<PathOfBuilding2>
<Build level="90" className="Huntress" ascendClassName="None"/>
<Skills defaultGemLevel="20" activeSkillSet="1"><SkillSet id="1">{groups}</SkillSet></Skills>
</PathOfBuilding2>"#
    );
    let build = pobr_build::parse_build(&xml).expect("parse synthetic build");
    pobr_build::calculate_with_data_session(&build, data, &default_opts()).expect("calculate")
}

/// Every Companion counts, with its own supports: Loyalty is a buff of the
/// Companion it supports, so on two different beasts it is two buffs, and
/// on the same beast twice one. Each group's beast has its Life taken
/// before the character's, though a second group of a beast does not add
/// to how many minions the character has.
#[test]
fn every_companion_counts_with_its_own_supports() {
    const WEREWOLF: &str = "Metadata/Monsters/Werewolves/WerewolfPack1";
    let data = load_data();
    let one = loyal_companions(&data, &[QUADRILLA]);
    let share = one.base_sum("TakenFromCompanionBeforeYou");
    assert!(share > 0.0);
    let life = one.base_sum("TotalCompanionLife");
    assert!(life > 0.0);

    let two = loyal_companions(&data, &[QUADRILLA, WEREWOLF]);
    assert_eq!(two.base_sum("TakenFromCompanionBeforeYou"), 2.0 * share);

    let twice = loyal_companions(&data, &[QUADRILLA, QUADRILLA]);
    assert_eq!(twice.base_sum("TakenFromCompanionBeforeYou"), share);
    assert!((twice.base_sum("TotalCompanionLife") - 2.0 * life).abs() < 1e-6);
    assert_eq!(
        twice.base_sum("Multiplier:SummonedMinion"),
        one.base_sum("Multiplier:SummonedMinion")
    );
}

/// The Catha's Balance shares every damage type on the weapon. The
/// monster's damage multiplier and its attack's multiplier both scale the
/// added damage; weapon damage without that sharing modifier stays local.
#[test]
fn companions_scale_shared_weapon_damage_of_every_type() {
    let data = load_data();
    for (summon, monster, attack_multiplier) in [
        ("SummonAzmerianWolfPlayer", "AzmerianWolf", 2.5),
        ("WildProtectorPlayer", "BearCompanion", 1.0),
    ] {
        let hit = |added: &str, share: bool| {
            let xml = format!(
                r#"<PathOfBuilding2><Build level="90" className="Witch"/>
<Skills><Skill><Gem skillId="{summon}" level="20"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Wooden Club
{added}
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#
            );
            let build = pobr_build::parse_build(&xml).unwrap();
            let options = DataOrchestratorOptions {
                extra_modifier_texts: if share {
                    vec!["Companions gain added Attack damage equal to 60% of your main hand Weapon's damage".into()]
                } else {
                    vec![]
                },
                ..default_opts()
            };
            let session = pobr_build::calculate_with_data_session(&build, &data, &options).unwrap();
            session.minion_stat_formula(0, "TotalHitAvg").unwrap().value
        };
        let base = hit("", true);
        for kind in ["Physical", "Fire", "Cold", "Lightning", "Chaos"] {
            let added = format!("Adds 100 to 100 {kind} Damage");
            let delta = hit(&added, true) - base;
            // The AddedDamage MORE product uses the engine's two-decimal
            // aggregation precision (2.43 × 2.5 becomes 6.08).
            let effectiveness =
                (data.minions[monster].damage * attack_multiplier * 100.0).round() / 100.0;
            let expected = 100.0 * 0.6 * effectiveness * 1.05;
            assert!(
                (delta - expected).abs() < 1e-6,
                "{summon} {kind}: {delta} vs {expected}"
            );
            assert_eq!(hit(&added, false), hit("", false));
        }
    }
}

#[test]
fn manifest_companion_membership_is_independent_of_damageability() {
    use pobr_build::calculate_with_data_session;
    use pobr_data::passive_tree::NodeId;

    let data = load_data();
    let build = pobr_build::parse_build(
        r#"<PathOfBuilding2>
<Build level="90" className="Witch" mainSocketGroup="1"/>
<Skills><Skill><Gem skillId="FireballPlayer" level="20"/></Skill>
<Skill><Gem skillId="ManifestWeaponPlayer" level="20"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Hardwood Spear
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let calc = |build: &Build| calculate_with_data_session(build, data, &default_opts()).unwrap();
    let plain = calc(&build);
    assert_eq!(plain.output().minions.len(), 1);
    let mut shared = build.clone();
    shared.tree.allocated_nodes.push(NodeId(16249));
    let present = calc(&shared);
    assert!(present.output().minions[0].dps > plain.output().minions[0].dps);
    shared
        .config
        .conditions
        .insert("CompanionInPresence".into(), false);
    let absent = calc(&shared);

    let loyal_wolf = SocketGroup::new()
        .with_gem_skill("WolfPackPlayer", 20)
        .with_gem_skill("SupportLoyaltyPlayer", 1);
    let mixed = calc(&build.clone().add_socket_group(loyal_wolf));
    let wolf_life = mixed
        .output()
        .minions
        .iter()
        .find(|m| m.minion_id == "WolfMinion")
        .unwrap()
        .life;
    assert!(mixed.base_sum("TakenFromCompanionBeforeYou") > 0.0);
    assert_eq!(mixed.base_sum("TotalCompanionLife"), wolf_life);
    assert_eq!(
        (
            plain.config().multiplier("DifferentCompanionsInPresence"),
            absent.output().minions[0].dps
        ),
        (1.0, plain.output().minions[0].dps),
        "Manifest Weapon is a Companion for presence/counts but cannot donate life"
    );
    assert_eq!(
        mixed.config().multiplier("DifferentCompanionsInPresence"),
        2.0
    );
    assert_eq!(
        absent.config().multiplier("DifferentCompanionsInPresence"),
        0.0
    );
}

#[test]
fn main_hand_shares_retain_each_game_source_in_minion_details() {
    use pobr_build::calculate_with_data_session;
    use pobr_data::{item::EquipmentSlot, passive_tree::NodeId, prelude::*};

    let data = load_data();
    for summon in ["RaiseZombiePlayer", "SummonAzmerianWolfPlayer"] {
        let mut build = pobr_build::parse_build(&format!(r#"<PathOfBuilding2>
<Build level="90" className="Mercenary" mainSocketGroup="1"/>
<Skills><Skill><Gem skillId="FireballPlayer" level="20"/></Skill>
<Skill><Gem skillId="{summon}" level="20"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Wooden Club
Adds 100 to 100 Physical Damage
</Item><Item id="2">Rarity: NORMAL
Gold Ring
Companions gain added Attack Damage equal to 60% of your main hand Weapon's Damage
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/><Slot name="Ring 1" itemId="2"/></ItemSet></Items>
</PathOfBuilding2>"#)).unwrap();
        build.tree.allocated_nodes.push(NodeId(16249));
        let weapon = pobr_rules::skill_env::weapon_item_contribution(
            &build.items[&EquipmentSlot::Weapon1],
            data,
        )
        .unwrap();
        let session = calculate_with_data_session(&build, data, &default_opts()).unwrap();
        let aura = session
            .mods_named("ExtraAura")
            .into_iter()
            .find(|m| {
                m.origin
                    .as_ref()
                    .is_some_and(|o| o.source_id.id == "node.16249")
            })
            .expect("Watch How I Do It aura source");
        let legacy = session.mods_named("Multiplier:MainHandDamageToAllies");
        assert_eq!(legacy.len(), 1);
        let pobr_calc::ModValue::NestedMods(payload) = &aura.value else {
            panic!("Watch How I Do It must carry an ally payload");
        };
        let aura_text = payload
            .iter()
            .find(|m| m.name.as_str() == "MainHandDamageToAllies")
            .unwrap()
            .source
            .as_ref()
            .or(aura.source.as_ref());
        assert_ne!(
            aura.origin.as_ref().unwrap().source_id,
            legacy[0].origin.as_ref().unwrap().source_id
        );
        for (stat, weapon_damage) in [
            ("PhysicalDamageMin", weapon.phys_min),
            ("PhysicalDamageMax", weapon.phys_max),
        ] {
            let rows = session.minion_stat_mods(0, stat);
            for (source, percent, source_text) in [
                (aura, 25.0, aura_text),
                (legacy[0], 60.0, legacy[0].source.as_ref()),
            ] {
                let expected = source
                    .origin
                    .clone()
                    .unwrap()
                    .with_stat(stat)
                    .with_mod_type(ModType::Base);
                let actual: Vec<_> = rows
                    .iter()
                    .filter(|r| {
                        r.modifier
                            .origin
                            .as_ref()
                            .is_some_and(|o| o.source_id == expected.source_id)
                    })
                    .collect();
                if percent == 60.0 && summon == "RaiseZombiePlayer" {
                    assert!(
                        actual.is_empty(),
                        "Catha's companion grant cannot reach a zombie"
                    );
                    continue;
                }
                assert_eq!(
                    actual.len(),
                    1,
                    "shared damage retains each granting source once"
                );
                let actual = actual[0];
                assert!(actual.active);
                assert_eq!(actual.value, Some(weapon_damage * percent / 100.0));
                assert_eq!(actual.modifier.origin.as_ref(), Some(&expected));
                assert_eq!(actual.modifier.source.as_ref(), source_text);
                // Also require the source text itself, not merely a matching id.
                assert!(
                    expected
                        .raw_text
                        .as_ref()
                        .is_some_and(|text| text.to_lowercase().contains("main hand"))
                );
            }
            assert!(rows.iter().all(|r| {
                r.modifier
                    .origin
                    .as_ref()
                    .is_none_or(|o| o.source_id.id != "minion.main_hand_share")
            }));
        }
    }
}

#[test]
fn main_hand_shares_evaluate_sources_once_in_their_own_actor_scope() {
    use pobr_calc::calc::{MinimalInput, MinionOrigin, MinionSkill};
    use pobr_calc::{CalcConfig, ModTag, ModValue, Modifier};
    use pobr_data::{minion::minion_def_zombie, prelude::*};
    use pobr_rules::session::CalculationSession;

    for inactive in [false, true] {
        let source = |id: &str| {
            ModifierSource::new(SourceId::new(SourceKind::ItemAffix, id))
                .with_parent(SourceId::new(SourceKind::Item, "item.test"))
                .with_slot("weapon1")
                .with_raw_text(format!("{id}: original shared weapon damage text"))
        };
        let legacy = Modifier::number("Multiplier:MainHandDamageToAllies", ModType::Base, 15.0)
            .with_flags(ModFlags::SPELL)
            .with_tag(ModTag::multiplier("ShareUnits", 1.0, None))
            .with_tag(ModTag::condition("ShareEnabled", false))
            .with_source("legacy original source")
            .with_origin(source("legacy"));
        let aura = Modifier::new(
            "ExtraAura",
            ModType::List,
            ModValue::NestedMods(vec![
                Modifier::number("MainHandDamageToAllies", ModType::Base, 10.0)
                    .with_flags(ModFlags::ATTACK)
                    .with_tag(ModTag::multiplier("ShareUnits", 1.0, None))
                    .with_tag(ModTag::condition("ShareEnabled", false)),
            ]),
        )
        .with_source("aura original source")
        .with_origin(source("aura"));
        let mut session = CalculationSession::new(MinimalInput {
            base_life: 1000.0,
            base_hit_min: 100.0,
            base_hit_max: 100.0,
            base_action_rate: 1.0,
            ..Default::default()
        })
        .with_config(
            CalcConfig::spell()
                .with_multiplier("ShareUnits", 2.0)
                .with_condition("ShareEnabled", !inactive),
        );
        session.set_main_hand_weapon_damage_components(vec![
            (DamageType::Physical, 100.0, 200.0),
            (DamageType::Cold, 40.0, 80.0),
        ]);
        session.add_modifiers([
            legacy.clone(),
            aura.clone(),
            Modifier::number("BuffEffectOnSelf", ModType::Inc, 300.0),
        ]);
        session.add_minion_from_def(
            &minion_def_zombie(),
            20,
            1,
            Vec::new(),
            vec![
                Modifier::flag("GainMainHandDmgFromParent"),
                Modifier::number("BuffEffectOnSelf", ModType::Inc, 100.0),
            ],
            AttributeInfusion::default(),
            MinionOrigin {
                skill: MinionSkill {
                    id: "MinionMeleeStep".into(),
                    types: vec!["Attack".into(), "Melee".into()],
                    skill_types: pobr_data::skill::SkillTypes::ATTACK
                        | pobr_data::skill::SkillTypes::MELEE,
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        session.perform_minimal().unwrap();
        for (stat, weapon_damage) in [
            ("PhysicalDamageMin", 100.0),
            ("PhysicalDamageMax", 200.0),
            ("ColdDamageMin", 40.0),
            ("ColdDamageMax", 80.0),
        ] {
            let rows = session.minion_stat_mods(0, stat);
            for (source, percent) in [(&legacy, 30.0), (&aura, 40.0)] {
                let origin = source
                    .origin
                    .clone()
                    .unwrap()
                    .with_stat(stat)
                    .with_mod_type(ModType::Base);
                let actual = rows.iter().find(|r| {
                    r.modifier
                        .origin
                        .as_ref()
                        .is_some_and(|o| o.source_id == origin.source_id)
                });
                if inactive {
                    assert!(actual.is_none(), "inactive source must not emit damage");
                    continue;
                }
                let actual = actual.expect("each source contributes independently");
                assert!(actual.active);
                assert_eq!(actual.value, Some(weapon_damage * percent / 100.0));
                assert_eq!(actual.modifier.origin, Some(origin));
                assert_eq!(actual.modifier.source, source.source);
                assert!(
                    actual.modifier.tags.is_empty(),
                    "scaling is already evaluated"
                );
                assert!(
                    actual.modifier.flags.is_empty(),
                    "player spell scope must not reach the minion attack"
                );
            }
        }
        assert_eq!(
            session.minion_stat_totals(0, "ColdDamageMin").0,
            if inactive { 0.0 } else { 28.0 }
        );
    }
}

#[test]
fn watch_how_i_do_it_shares_only_the_main_hand_weapon_with_present_attack_allies() {
    use pobr_build::calculate_with_data_session;
    use pobr_data::{item::EquipmentSlot, passive_tree::NodeId};

    let data = load_data();
    let make = |summon: &str, weapon: &str, ring: &str| {
        pobr_build::parse_build(&format!(r#"<PathOfBuilding2>
<Build level="90" className="Mercenary" ascendClassName="Tactician" mainSocketGroup="1"/>
<Skills><Skill><Gem skillId="FireballPlayer" level="20"/></Skill>
<Skill><Gem skillId="{summon}" level="20"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Wooden Club
{weapon}
</Item><Item id="2">Rarity: NORMAL
Gold Ring
{ring}
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/><Slot name="Ring 1" itemId="2"/></ItemSet></Items>
</PathOfBuilding2>"#)).unwrap()
    };
    let calc = |data: &BuildData, build: &Build, share: bool, lines: &[&str]| {
        let mut build = build.clone();
        if share {
            build.tree.allocated_nodes.push(NodeId(16249));
        }
        let mut opts = default_opts();
        opts.extra_modifier_texts = lines.iter().map(|line| (*line).to_owned()).collect();
        let result = calculate_with_data_session(&build, data, &opts).unwrap();
        assert!(
            result.unsupported_modifier_texts().is_empty(),
            "{:?}",
            result.unsupported_modifier_texts()
        );
        result
    };
    let hit = |session: &pobr_rules::session::CompletedCalculationSession| {
        session.minion_stat_formula(0, "TotalHitAvg").unwrap().value
    };
    for (summon, monster, attack_multiplier) in [
        ("RaiseZombiePlayer", "RaisedZombie", 1.0),
        ("SummonAzmerianWolfPlayer", "AzmerianWolf", 2.5),
    ] {
        let bare = make(summon, "", "");
        let plain = calc(data, &bare, false, &[]);
        let shared = calc(data, &bare, true, &[]);
        assert!(hit(&shared) > hit(&plain));
        assert_eq!(shared.output().dps, plain.output().dps);
        for kind in ["Physical", "Fire", "Cold", "Lightning", "Chaos"] {
            let line = format!("Adds 100 to 100 {kind} Damage");
            let weapon = make(summon, &line, "");
            let enhanced = calc(data, &weapon, true, &[]);
            let effectiveness =
                (data.minions[monster].damage * attack_multiplier * 100.0).round() / 100.0;
            assert!(
                (hit(&enhanced) - hit(&shared) - 25.0 * effectiveness * 1.05).abs() < 1e-6,
                "{summon}: {kind}"
            );
            assert_eq!(hit(&calc(data, &weapon, false, &[])), hit(&plain));
            assert_eq!(
                hit(&calc(data, &make(summon, "", &line), true, &[])),
                hit(&shared)
            );
        }
        assert_eq!(
            hit(&calc(
                data,
                &bare,
                true,
                &["Your Aura Buffs do not affect allies"]
            )),
            hit(&plain)
        );
        let mut absent = bare.clone();
        absent
            .config
            .multipliers
            .insert("MinionPresenceCount".into(), 0.0);
        assert_eq!(hit(&calc(data, &absent, true, &[])), hit(&plain));
        absent = bare.clone();
        absent
            .config
            .conditions
            .insert("CompanionInPresence".into(), false);
        assert_eq!(
            hit(&calc(data, &absent, true, &[])),
            if summon == "RaiseZombiePlayer" {
                hit(&shared)
            } else {
                hit(&plain)
            }
        );
        let mut unarmed = bare;
        unarmed.items.remove(&EquipmentSlot::Weapon1);
        assert_eq!(
            hit(&calc(data, &unarmed, true, &[])),
            hit(&calc(data, &unarmed, false, &[]))
        );
    }
    let mut caster = make("SummonWaterDjinnPlayer", "Adds 100 to 100 Cold Damage", "");
    caster.socket_groups[1].gem_skills[0].minion_skill = Some(1);
    assert_eq!(
        hit(&calc(data, &caster, true, &[])),
        hit(&calc(data, &caster, false, &[]))
    );

    // HiddenMonster is an actor flag, not a supported monster-table modifier.
    // Exercise that recipient gate on prepared actors directly.
    use pobr_calc::calc::{Actor, ActorBaseStats, Env, perform};
    use pobr_calc::{CalcConfig, ModValue, Modifier};
    use pobr_data::prelude::{DamageType, ModType};
    let actor = Actor::new(
        90,
        ActorBaseStats {
            life: 1000.0,
            hit_min: 100.0,
            hit_max: 100.0,
            action_rate: 1.0,
            ..Default::default()
        },
    );
    let mut env = Env::new(actor.clone()).with_config(CalcConfig::attack());
    env.main_hand_weapon_damage = vec![(DamageType::Physical, 100.0, 100.0)];
    env.player.mod_db.add_mod(Modifier::new(
        "ExtraAura",
        ModType::List,
        ModValue::NestedMods(vec![Modifier::number(
            "MainHandDamageToAllies",
            ModType::Base,
            25.0,
        )]),
    ));
    env.minions = vec![actor.clone(), actor];
    env.minions[1]
        .mod_db
        .add_mod(Modifier::flag("HiddenMonster"));
    perform(&mut env).unwrap();
    assert!(env.minions[0].output.dps > env.minions[1].output.dps);
    assert_eq!(env.minions[1].output.dps, env.player.output.dps);
}

#[test]
fn minion_static_support_cost_follows_the_minions_skills() {
    let data = load_data();
    let opts = default_opts();
    let bare = zombie_build(20);
    let base = calculate_with_data(&bare, data, &opts).unwrap();
    let mut supported = bare.clone();
    supported.socket_groups[0]
        .gem_skills
        .push(pobr_build::build::GemSkillRef {
            skill_id: "SupportMinionMeleeSplashPlayerTwo".into(),
            gem_level: 1,
            ..Default::default()
        });
    let boosted = calculate_with_data(&supported, data, &opts).unwrap();
    // Minion Splash II requires CreatesMinion AND MeleeSingleTarget. The
    // zombie's melee strike qualifies and the summon pays its 110% cost.
    assert_eq!(base.mana_cost, 102.0);
    assert_eq!(boosted.mana_cost, 112.0);
    assert_eq!(boosted.action_rate, base.action_rate);
    assert_eq!(boosted.minions[0].dps, base.minions[0].dps);

    // Clash excludes minions by type; Bursting Plague's game description
    // prohibits minion skills via IgnoreMinionTypes. Neither may borrow the
    // zombie's attack types and charge its 120% multiplier to Raise Zombie.
    for support in ["SupportClashPlayer", "SupportBurstingPlaguePlayer"] {
        let mut excluded = bare.clone();
        excluded.socket_groups[0]
            .gem_skills
            .push(pobr_build::build::GemSkillRef {
                skill_id: support.into(),
                gem_level: 1,
                ..Default::default()
            });
        assert_eq!(
            calculate_with_data(&excluded, data, &opts)
                .unwrap()
                .mana_cost,
            base.mana_cost,
            "{support}"
        );
    }

    // Unearth's own damaging spell directly qualifies for Bursting Plague,
    // even though its summoned minion's skills cannot grant compatibility.
    let unearth =
        Build::new().add_socket_group(SocketGroup::new().with_gem_skill("UnearthPlayer", 20));
    let plain = calculate_with_data(&unearth, data, &opts).unwrap();
    let mut direct = unearth;
    direct.socket_groups[0]
        .gem_skills
        .push(pobr_build::build::GemSkillRef {
            skill_id: "SupportBurstingPlaguePlayer".into(),
            gem_level: 1,
            ..Default::default()
        });
    assert!(plain.mana_cost > 0.0);
    assert_eq!(
        calculate_with_data(&direct, data, &opts).unwrap().mana_cost,
        (plain.mana_cost * 1.2).floor()
    );

    // Raise Zombie's unrelated selected monster does not replace its zombie.
    supported.socket_groups[0].gem_skills[0].minion = Some("RaisedSkeletonCleric".into());
    assert_eq!(
        calculate_with_data(&supported, data, &opts)
            .unwrap()
            .mana_cost,
        112.0
    );

    // A player attack/spell is not a minion's strike, and another group's
    // support never changes this summoning skill's cost.
    for skill in ["FireballPlayer", "SummonSkeletalArsonistsPlayer"] {
        let build = Build::new().add_socket_group(SocketGroup::new().with_gem_skill(skill, 20));
        let plain = calculate_with_data(&build, data, &opts).unwrap();
        let mut with_support = build;
        with_support.socket_groups[0]
            .gem_skills
            .push(pobr_build::build::GemSkillRef {
                skill_id: "SupportMinionMeleeSplashPlayerTwo".into(),
                gem_level: 1,
                ..Default::default()
            });
        assert_eq!(
            calculate_with_data(&with_support, data, &opts)
                .unwrap()
                .mana_cost,
            plain.mana_cost
        );
    }
    let other_group = bare.add_socket_group(
        SocketGroup::new()
            .with_gem_skill("FireballPlayer", 20)
            .with_gem_skill("SupportMinionMeleeSplashPlayerTwo", 1),
    );
    assert_eq!(
        calculate_with_data(&other_group, data, &opts)
            .unwrap()
            .mana_cost,
        102.0
    );
}

#[test]
fn minion_static_presence_auras_reach_allies_once_and_stay_off_the_weapon() {
    use pobr_build::calculate_with_data_session;
    use pobr_data::modifier::{ModFlags, ModName, ModType};

    let data = load_data();
    let build = |line: &str, slot: &str, base: &str| {
        pobr_build::parse_build(&format!(r#"<PathOfBuilding2>
<Build level="90" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="RaiseZombiePlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Aura Test
{base}
{line}
</Item><ItemSet id="1"><Slot name="{slot}" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#)).unwrap()
    };
    let calc = |line, slot, base| {
        calculate_with_data_session(&build(line, slot, base), data, &default_opts()).unwrap()
    };
    for (slot, item) in [("Ring 1", "Gold Ring"), ("Weapon 1", "Rattling Sceptre")] {
        let bare = calc("", slot, item);
        for (line, player_bonus) in [
            (
                "You and Allies in your Presence have 8% increased Attack Speed",
                8.0,
            ),
            (
                "Allies in your Presence have 8% increased Attack Speed",
                0.0,
            ),
        ] {
            let aura = calc(line, slot, item);
            assert!(
                (aura.output().minions[0].dps / bare.output().minions[0].dps - 1.08).abs() < 1e-8,
                "{slot}: {line}"
            );
            let cfg = aura.config().clone().with_flags(ModFlags::ATTACK);
            assert_eq!(
                aura.mod_db()
                    .sum(ModType::Inc, &cfg, &[ModName::from("AttackSpeed")]),
                player_bonus
            );
        }
        let resist = calc(
            "You and Allies in your Presence have +19% to Chaos Resistance",
            slot,
            item,
        );
        assert_eq!(
            resist.output().chaos_resistance - bare.output().chaos_resistance,
            19.0
        );
        assert_eq!(
            resist.output().minions[0].stats["ChaosResist"]
                - bare.output().minions[0].stats["ChaosResist"],
            19.0
        );
    }
}

#[test]
fn minion_static_offering_effect_uses_the_offerings_types() {
    use pobr_build::calculate_with_data_session;

    let data = load_data();
    let mut build = zombie_build(20)
        .add_socket_group(SocketGroup::new().with_gem_skill("PainOfferingPlayer", 20));
    let baseline = calculate_with_data_session(&build, data, &default_opts()).unwrap();
    let boosted = calculate_with_data_session(
        &build,
        data,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec!["Offering Skills have 30% increased Buff effect".into()],
            ..default_opts()
        },
    )
    .unwrap();
    // Game level-20 Pain Offering: 58% damage, 29% speed. Existing buff
    // precision truncates these to 75 and 37 after 30% increased effect.
    assert_eq!(baseline.minion_stat_totals(0, "Damage").1, 58.0);
    assert_eq!(boosted.minion_stat_totals(0, "Damage").1, 75.0);
    assert_eq!(baseline.minion_stat_totals(0, "AttackSpeed").1, 29.0);
    assert_eq!(boosted.minion_stat_totals(0, "AttackSpeed").1, 37.0);

    // Changing the selected player skill must not change the Offering buff.
    build.main_socket_group = Some(2);
    let selected = calculate_with_data_session(
        &build,
        data,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec!["Offering Skills have 30% increased Buff effect".into()],
            ..default_opts()
        },
    )
    .unwrap();
    assert_eq!(
        selected.output().minions[0].dps,
        boosted.output().minions[0].dps
    );
}

#[test]
fn ordinary_buff_copies_keep_strongest_pain_offering() {
    use pobr_build::{diagnose, usage::line_usage};
    use pobr_data::source::SourceKind;

    let offering = |level| SocketGroup::new().with_gem_skill("PainOfferingPlayer", level);
    let mut disabled_group = offering(20);
    disabled_group.enabled = false;
    let mut disabled_gem = offering(20);
    disabled_gem.gem_skills[0].enabled = false;
    for (copies, damage, speed) in [
        (vec![offering(20)], 58.0, 29.0),
        (vec![offering(20), offering(20)], 58.0, 29.0),
        (vec![offering(18), offering(20)], 58.0, 29.0),
        (vec![offering(20), offering(18)], 58.0, 29.0),
        (vec![disabled_group, offering(18)], 54.0, 28.0),
        (vec![offering(18), disabled_gem], 54.0, 28.0),
    ] {
        let mut build = zombie_build(20);
        build.socket_groups.extend(copies);
        for effect in [false, true] {
            let diagnosis = diagnose(
                &build,
                load_data(),
                &DataOrchestratorOptions {
                    extra_modifier_texts: if effect {
                        vec!["Offering Skills have 30% increased Buff effect".into()]
                    } else {
                        vec![]
                    },
                    ..default_opts()
                },
            )
            .unwrap();
            let result = &diagnosis.session;
            let usage = line_usage(&diagnosis, &build, load_data());
            for (stat, raw, source) in [
                ("Damage", damage, "pain_offering_damage_+%"),
                (
                    "AttackSpeed",
                    speed,
                    "pain_offering_attack_and_cast_speed_+%",
                ),
            ] {
                let expected = if effect { (raw * 1.3_f64).trunc() } else { raw };
                assert_eq!(result.minion_stat_totals(0, stat).1, expected);
                let rows = result.minion_stat_mods(0, stat);
                let applied: Vec<_> = rows
                    .iter()
                    .filter(|row| {
                        row.active
                            && row.modifier.origin.as_ref().is_some_and(|origin| {
                                origin.source_id.id == format!("buff.PainOfferingPlayer.{source}")
                            })
                    })
                    .collect();
                assert_eq!(applied.len(), 1, "one strongest {stat} leaf");
                assert_eq!(applied[0].value, Some(expected));
                let origin = applied[0].modifier.origin.as_ref().unwrap();
                assert_eq!(origin.source_id.kind, SourceKind::SkillGem);
                let note = if effect {
                    " (buff effect ×1.3000)"
                } else {
                    ""
                };
                assert_eq!(
                    origin.raw_text.as_deref(),
                    Some(format!("buff PainOfferingPlayer {source} ({raw}){note}").as_str())
                );
                let lines: Vec<_> = usage
                    .lines
                    .iter()
                    .filter(|line| {
                        line.source_id.as_deref()
                            == Some(format!("buff.PainOfferingPlayer.{source}").as_str())
                    })
                    .collect();
                assert_eq!(lines.len(), 1, "one winning {source} ledger line");
                assert_eq!(lines[0].source_kind.as_deref(), Some("SkillGem"));
                assert_eq!(lines[0].text, origin.raw_text);
                assert_eq!(lines[0].modifiers.len(), 1);
                assert_eq!(lines[0].modifiers[0].name, "ExtraAura");
                assert_eq!(
                    lines[0].modifiers[0].value,
                    pobr_build::usage::UsageValue::Text(format!(
                        "[nested {}]",
                        if stat == "Damage" { 1 } else { 2 }
                    ))
                );
            }
        }
    }
}

#[test]
fn tamed_beasts_and_spectres_apply_the_inherent_damage_bonus_once() {
    const BONUS: &str = "active_skill_hidden_minion_damage_+%_final";
    const FALLBACK: &str = "spectre_tamed_beast_inherent_damage_+%_final";
    use pobr_data::modifier::ModType;
    use pobr_rules::session::CompletedCalculationSession;

    let modifiers_from = |session: &CompletedCalculationSession, id: &str| {
        session
            .minion_stat_mods(0, "Damage")
            .into_iter()
            .filter(|row| {
                row.modifier
                    .origin
                    .as_ref()
                    .is_some_and(|origin| origin.source_id.id == id)
            })
            .map(|row| (row.active, row.modifier.mod_type, row.value))
            .collect::<Vec<_>>()
    };
    let data = load_data();
    for (effect, monster) in [
        ("SummonBeastPlayer", "Metadata/Monsters/Quadrilla/Quadrilla"),
        (
            "SummonSpectrePlayer",
            "Metadata/Monsters/QuillCrab/QuillCrab",
        ),
    ] {
        let build = pobr_build::parse_build(&format!(
            r#"<PathOfBuilding2><Build level="80" className="Witch"/>
<Skills><Skill><Gem skillId="{effect}" level="20" skillMinion="{monster}"/></Skill></Skills>
</PathOfBuilding2>"#
        ))
        .unwrap();
        let calculate = |data: &BuildData| {
            pobr_build::calculate_with_data_session(&build, data, &default_opts()).unwrap()
        };
        let native = calculate(data);
        let mut modified = data.clone();
        let mut stats = modified.skill_stat_sets[effect].clone();
        let constants = &mut stats.sets[0].constant_stats;
        let bonus = constants
            .iter_mut()
            .find(|stat| stat.stat == BONUS)
            .unwrap();
        bonus.value = 0.0;
        modified
            .skill_stat_sets
            .insert(effect.into(), stats.clone());
        let explicit_zero = calculate(&modified);
        stats.sets[0]
            .constant_stats
            .retain(|stat| stat.stat != BONUS);
        modified.skill_stat_sets.insert(effect.into(), stats);
        let legacy = calculate(&modified);

        let source_id = format!("minion.{effect}.{BONUS}");
        let expected = vec![(true, ModType::More, Some(25.0))];
        assert_eq!(modifiers_from(&native, &source_id), expected);
        assert!(modifiers_from(&native, FALLBACK).is_empty());
        assert_eq!(modifiers_from(&legacy, FALLBACK), expected);
        assert!(modifiers_from(&legacy, &source_id).is_empty());
        assert!(modifiers_from(&explicit_zero, FALLBACK).is_empty());
        let scaling = modifiers_from(&native, "minion.level_scaling");
        assert_eq!(scaling, modifiers_from(&legacy, "minion.level_scaling"),);
        assert_eq!(scaling.len(), 1);
        let dps = native.output().minions[0].dps;
        assert_eq!(dps, legacy.output().minions[0].dps, "{effect}");
        assert!(dps > explicit_zero.output().minions[0].dps, "{effect}");
    }
}

#[test]
fn meat_shield_two_scales_minion_damage_dealt_and_taken_by_sixty_percent() {
    let data = load_data();
    let make = |with_support: bool| {
        let mut group = SocketGroup::new()
            .with_slot("weapon1")
            .with_gem_skill("SummonInfernalHoundPlayer", 20);
        if with_support {
            group = group.with_gem_skill("SupportMeatShieldPlayerTwo", 1);
        }
        let build = Build::new()
            .with_character(CharacterIdentity {
                level: 90,
                class_name: "Witch".into(),
                ascendancy_name: "Infernalist".into(),
            })
            .add_socket_group(group);
        pobr_build::calculate_with_data_session(&build, data, &default_opts()).expect("calculate")
    };

    let base = make(false);
    let shielded = make(true);
    let base_dps = base.output().minions[0].dps;
    let shielded_dps = shielded.output().minions[0].dps;
    assert!(base_dps > 0.0);
    assert!(
        (shielded_dps / base_dps - 0.6).abs() < 1e-8,
        "expected 40% less minion damage (ratio 0.6), got {shielded_dps} / {base_dps}"
    );
    assert!(
        (shielded.minion_stat_totals(0, "DamageTaken").2 - 0.6).abs() < 1e-8,
        "expected 40% less minion damage taken (MORE 0.6), got {:?}",
        shielded.minion_stat_totals(0, "DamageTaken")
    );
}

#[test]
fn danse_macabre_increases_soul_offering_buff_effect() {
    let data = load_data();
    let run = |with_danse: bool| {
        let mut offering = SocketGroup::new().with_gem_skill("SoulOfferingPlayer", 19);
        if with_danse {
            offering = offering.with_gem_skill("SupportDanseMacabrePlayer", 1);
        }
        let build = Build::new()
            .with_character(CharacterIdentity {
                level: 90,
                class_name: "Witch".into(),
                ascendancy_name: String::new(),
            })
            .add_socket_group(SocketGroup::new().with_gem_skill("FireballPlayer", 20))
            .add_socket_group(offering);
        pobr_build::calculate_with_data_session(&build, data, &default_opts()).expect("calculate")
    };

    // Level 19 Soul Offering grants 74% increased Spell Damage; Danse Macabre adds
    // +30% increased Buff Effect -> trunc(74 * 1.3) = 96%.
    assert_eq!(run(false).stat_totals("Damage").1, 74.0);
    assert_eq!(run(true).stat_totals("Damage").1, 96.0);
}

#[test]
fn wild_protector_quality_scales_minion_life_final() {
    let data = load_data();
    let run = |quality: u32| {
        let build = Build::new()
            .with_character(CharacterIdentity {
                level: 90,
                class_name: "Huntress".into(),
                ascendancy_name: String::new(),
            })
            .add_socket_group(SocketGroup::new().with_gem_skill_quality(
                "WildProtectorPlayer",
                20,
                quality,
            ));
        pobr_build::calculate_with_data_session(&build, data, &default_opts()).expect("calculate")
    };

    let q0 = run(0);
    let q20 = run(20);
    assert_eq!(q0.minion_stat_totals(0, "Life").2, 1.0);
    assert!((q20.minion_stat_totals(0, "Life").2 - 1.2).abs() < 1e-8);
    assert!((q20.output().minions[0].life / q0.output().minions[0].life - 1.2).abs() < 1e-3);
}

#[test]
fn summon_squire_uses_own_gear_sunder_toughness_rage_and_holyflame_link() {
    let data = load_data();
    let make_xml = |squire_slots: &str, extra_supports: &str, with_holyflame: bool| {
        let link_group = if with_holyflame {
            r#"<Skill enabled="true"><Gem skillId="HolyflameLinkPlayer" level="20" enabled="true"/></Skill>"#
        } else {
            ""
        };
        format!(
            r#"<PathOfBuilding2>
<Build level="93" className="Duelist" ascendClassName="Knight" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes="52006"/></Tree>
<Items activeItemSet="1">
  <Item id="1">Rarity: RARE
Squire Crusher
Spiked Club
Implicits: 0
+40 to Strength
Adds 20 to 40 Physical Damage
</Item>
  <Item id="2">Rarity: UNIQUE
Brutus' Lead Sprinkler
Spiked Club
Implicits: 0
Adds 4 to 7 Fire Damage to Attacks with this Weapon per 10 Strength
+30 to Strength
</Item>
  <Item id="3">Rarity: RARE
Squire Plate
Full Plate
Implicits: 0
+100 to maximum Life
+30% to Fire Resistance
</Item>
  <Item id="4">Rarity: RARE
Squire Tower Shield
Splintered Tower Shield
Implicits: 0
+50 to Armour
</Item>
  <ItemSet id="1">{squire_slots}</ItemSet>
</Items>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true">
    <Gem skillId="SquireCompanionPlayer" level="20" enabled="true"/>
    <Gem skillId="SunderPlayer" level="20" enabled="true"/>
    {extra_supports}
  </Skill>
  {link_group}
</SkillSet></Skills>
</PathOfBuilding2>"#
        )
    };

    let calc = |xml: &str| {
        pobr_build::calculate_with_data_session(
            &pobr_build::parse_build(xml).unwrap(),
            data,
            &DataOrchestratorOptions::against_reference_enemy(),
        )
        .unwrap()
    };

    // 1. Unarmed Squire using weapon-restricted Sunder reports incompatible_weapon.
    let unarmed = calc(&make_xml("", "", false));
    assert_eq!(unarmed.output().minions.len(), 1);
    assert!(
        unarmed
            .unsupported_modifier_texts()
            .iter()
            .any(|s| s.contains("Squire")),
        "unarmed Squire should emit weapon-restriction warning: {:?}",
        unarmed.unsupported_modifier_texts()
    );
    assert_eq!(unarmed.output().minions[0].dps, 0.0);

    // 2. Armed Squire with Mace + Armour + Shield resolves own Strength, Life, Armour,
    //    BlockChance, Sunder DPS, and minion breakdown formulas.
    let armed_xml = make_xml(
        r#"<Slot name="Squire Weapon 1" itemId="1"/><Slot name="Squire Body Armour" itemId="3"/><Slot name="Squire Weapon 2" itemId="4"/>"#,
        "",
        false,
    );
    let armed = calc(&armed_xml);
    let m = &armed.output().minions[0];
    assert_eq!(m.minion_id, "Squire");
    assert_eq!(m.skill_id, "SunderPlayer");
    assert!(
        !armed
            .unsupported_modifier_texts()
            .iter()
            .any(|s| s.contains("Squire")),
        "armed Squire must not warn about incompatible weapon: {:?}",
        armed.unsupported_modifier_texts()
    );
    assert!(m.dps > 0.0, "armed Squire Sunder must deal positive DPS");
    assert!(m.stats.get("Strength").copied().unwrap_or(0.0) >= 40.0);
    assert!(m.stats.get("BlockChance").copied().unwrap_or(0.0) > 0.0);
    let str_detail = pobr_build::breakdown::minion_stat_breakdown(&armed, 0, "Strength").unwrap();
    assert!(str_detail.base_total >= 40.0);
    let dps_detail = pobr_build::breakdown::minion_stat_breakdown(&armed, 0, "TotalDPS").unwrap();
    assert!(dps_detail.formula.unwrap().value > 0.0);

    // 3. Brutus' Lead Sprinkler scales Fire damage from Squire's own Strength (PerStat).
    let brutus_low = calc(&make_xml(
        r#"<Slot name="Squire Weapon 1" itemId="2"/>"#,
        "",
        false,
    ));
    let brutus_high = calc(
        &make_xml(
            r#"<Slot name="Squire Weapon 1" itemId="2"/><Slot name="Squire Body Armour" itemId="3"/>"#,
            "",
            false,
        )
        .replace("+100 to maximum Life", "+100 to Strength"),
    );
    assert!(
        brutus_high.output().minions[0].dps > brutus_low.output().minions[0].dps,
        "Brutus' Lead Sprinkler must scale DPS from Squire's own Strength ({} > {})",
        brutus_high.output().minions[0].dps,
        brutus_low.output().minions[0].dps
    );

    // 4. Dual-wielding two maces works and produces distinct DPS from single mace.
    let dw = calc(&make_xml(
        r#"<Slot name="Squire Weapon 1" itemId="1"/><Slot name="Squire Weapon 2" itemId="2"/>"#,
        "",
        false,
    ));
    assert!(dw.output().minions[0].dps > 0.0);
    assert!(
        (dw.output().minions[0].dps - armed.output().minions[0].dps).abs() > 1.0,
        "dual-wielding Squire should produce distinct DPS from mace+shield"
    );

    // 5. Rage III supported on Squire applies Rage bonus to Squire without leaking to player.
    let rage = calc(&make_xml(
        r#"<Slot name="Squire Weapon 1" itemId="1"/>"#,
        r#"<Gem skillId="SupportRagePlayerThree" level="1" enabled="true"/>"#,
        false,
    ));
    assert!(
        rage.output().minions[0].dps > armed.output().minions[0].dps,
        "Rage III should increase Squire DPS"
    );
    assert_eq!(
        rage.stat_totals("Rage").0,
        0.0,
        "Squire Rage III must not leak to player"
    );

    // 6. Holyflame Link reduces Squire DamageTakenMultiplier and links properly.
    let linked = calc(&make_xml(
        r#"<Slot name="Squire Weapon 1" itemId="1"/><Slot name="Squire Body Armour" itemId="3"/>"#,
        "",
        true,
    ));
    let unlinked_dt = armed.output().minions[0]
        .stats
        .get("DamageTakenMultiplier")
        .copied()
        .unwrap_or(1.0);
    let linked_dt = linked.output().minions[0]
        .stats
        .get("DamageTakenMultiplier")
        .copied()
        .unwrap_or(1.0);
    assert!(
        linked_dt < unlinked_dt,
        "Holyflame Link must reduce Squire DamageTakenMultiplier ({linked_dt} < {unlinked_dt})"
    );

    // 7. Squire Toughness: % increased maximum Life on Squire gear lowers
    //    DamageTakenMultiplier without scaling Squire's Life pool.
    let tough = calc(&armed_xml.replace("+30% to Fire Resistance", "20% increased maximum Life"));
    let tough_dt = tough.output().minions[0]
        .stats
        .get("DamageTakenMultiplier")
        .copied()
        .unwrap_or(1.0);
    assert!(
        tough_dt < unlinked_dt,
        "Squire % increased maximum Life must apply to Toughness ({tough_dt} < {unlinked_dt})"
    );
    assert!(
        (tough.output().minions[0].life - armed.output().minions[0].life).abs() < 1e-6,
        "Squire % increased maximum Life must not scale Life ({} vs {})",
        tough.output().minions[0].life,
        armed.output().minions[0].life
    );

    // 8. Invalid off-hand combination (2H weapon MH + 1H Mace OH) must warn and yield 0 DPS.
    let invalid_oh = calc(
        &make_xml(
            r#"<Slot name="Squire Weapon 1" itemId="5"/><Slot name="Squire Weapon 2" itemId="1"/>"#,
            "",
            false,
        )
        .replace(
            r#"<Item id="4">"#,
            "<Item id=\"5\">Rarity: NORMAL\nBroad Greatsword\nImplicits: 0\n</Item>\n  <Item id=\"4\">",
        ),
    );
    assert!(
        invalid_oh
            .unsupported_modifier_texts()
            .iter()
            .any(|s| s.contains("Squire:SunderPlayer")),
        "2H Sword MH + rejected 1H Mace OH must emit incompatibility warning: {:?}",
        invalid_oh.unsupported_modifier_texts()
    );
    assert_eq!(invalid_oh.output().minions[0].dps, 0.0);
}

#[test]
fn squire_delegates_additional_effects_and_inherits_weapon_restrictions() {
    use pobr_build::{calculate_with_data_session, parse_build};
    let data = crate::test_data();
    let make_xml = |squire_slots: &str, active_part: u32| {
        format!(
            r#"<PathOfBuilding2>
<Build level="90" className="Duelist" ascendClassName="Knight" mainSocketGroup="1"/>
<Items activeItemSet="1">
  <Item id="1">Rarity: RARE
Squire Staff
Gothic Quarterstaff
Quality: 20
Physical Damage: 120-200
Critical Hit Chance: 10.00%
Attacks per Second: 1.40
Implicits: 0
100% increased Physical Damage</Item>
  <ItemSet id="1">{squire_slots}</ItemSet>
</Items>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true" mainActiveSkill="{active_part}">
    <Gem skillId="SquireCompanionPlayer" level="20" enabled="true"/>
    <Gem skillId="ShatteringPalmPlayer" level="20" enabled="true"/>
  </Skill>
</SkillSet></Skills>
</PathOfBuilding2>"#
        )
    };
    let calc = |xml: &str| {
        let build = parse_build(xml).expect("parse Squire Shattering Palm build");
        calculate_with_data_session(&build, data, &DataOrchestratorOptions::default())
            .expect("calculate Squire Shattering Palm")
    };

    // Part 3 (`ShatteringPalmExplosionPlayer`) is an additional effect of
    // `ShatteringPalmPlayer` without its own Melee tag or direct weapon
    // restrictions; inside a Squire group it must still delegate to Squire and
    // inherit the host gem's Warstaff restriction.
    let unarmed_explosion = calc(&make_xml("", 3));
    assert_eq!(
        unarmed_explosion.output().combined_dps,
        0.0,
        "Shattering Palm's explosion must not compute player DPS when delegated to Squire"
    );
    assert_eq!(unarmed_explosion.output().minions.len(), 1);
    assert_eq!(
        unarmed_explosion.output().minions[0].skill_id,
        "ShatteringPalmExplosionPlayer"
    );
    assert_eq!(unarmed_explosion.output().minions[0].dps, 0.0);
    assert!(
        unarmed_explosion
            .unsupported_modifier_texts()
            .iter()
            .any(|s| s.contains("Squire:ShatteringPalmExplosionPlayer") && s.contains("Warstaff")),
        "unarmed Squire explosion must inherit host Warstaff restriction warning: {:?}",
        unarmed_explosion.unsupported_modifier_texts()
    );

    let armed_explosion = calc(&make_xml(r#"<Slot name="Squire Weapon 1" itemId="1"/>"#, 3));
    assert_eq!(armed_explosion.output().combined_dps, 0.0);
    assert_eq!(
        armed_explosion.output().minions[0].skill_id,
        "ShatteringPalmExplosionPlayer"
    );
    assert!(
        armed_explosion.output().minions[0].dps > 0.0,
        "armed Squire explosion must compute positive minion DPS"
    );
    assert!(
        !armed_explosion
            .unsupported_modifier_texts()
            .iter()
            .any(|s| s.contains("Squire:")),
        "armed Squire explosion must not emit weapon warning: {:?}",
        armed_explosion.unsupported_modifier_texts()
    );
}

#[test]
fn squire_presence_bridges_nearby_ally_unless_overridden() {
    use pobr_build::{calculate_with_data_session, parse_build};
    let data = crate::test_data();
    let xml = |extra_skills: &str, extra_config: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="90" className="Duelist" ascendClassName="Knight" mainSocketGroup="1"/>
<Items activeItemSet="1">
  <Item id="1">Rarity: NORMAL
Imperial Sword
Implicits: 0</Item>
  <ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet>
</Items>
<Skills activeSkillSet="1"><SkillSet id="1">
  <Skill enabled="true"><Gem skillId="EarthrendPlayer" level="20" enabled="true"/></Skill>
  <Skill enabled="true"><Gem skillId="SquireCompanionPlayer" level="20" enabled="true"/></Skill>
  {extra_skills}
</SkillSet></Skills>
<Config>{extra_config}</Config>
</PathOfBuilding2>"#
        )
    };
    let opts = DataOrchestratorOptions {
        extra_modifier_texts: vec![
            "20% increased Attack Damage while you have an Ally in your Presence".into(),
        ],
        ..Default::default()
    };

    let auto_bridged =
        calculate_with_data_session(&parse_build(&xml("", "")).unwrap(), data, &opts)
            .expect("calc with Squire");
    let explicit_zero = calculate_with_data_session(
        &parse_build(&xml(
            "",
            r#"<Input name="multiplierNearbyAlly" number="0"/>"#,
        ))
        .unwrap(),
        data,
        &opts,
    )
    .expect("calc with explicit multiplierNearbyAlly=0");
    assert!(
        auto_bridged.output().average_damage > explicit_zero.output().average_damage,
        "Squire in Presence should bridge NearbyAlly automatically ({} > {})",
        auto_bridged.output().average_damage,
        explicit_zero.output().average_damage
    );

    // Turning off Companion in Presence excludes the Squire from NearbyAlly
    // when no other present minions exist.
    let companion_absent = calculate_with_data_session(
        &parse_build(&xml(
            "",
            r#"<Input name="companionInPresence" boolean="false"/>"#,
        ))
        .unwrap(),
        data,
        &opts,
    )
    .expect("calc with CompanionInPresence=false");
    assert_eq!(
        companion_absent.output().average_damage,
        explicit_zero.output().average_damage,
        "out-of-Presence Squire must not bridge NearbyAlly"
    );

    // Another present non-companion minion still satisfies NearbyAlly even
    // when Companion in Presence is unchecked.
    let zombie_present = calculate_with_data_session(
        &parse_build(&xml(
            r#"<Skill enabled="true"><Gem skillId="RaiseZombiePlayer" level="20" enabled="true"/></Skill>"#,
            r#"<Input name="companionInPresence" boolean="false"/>"#,
        ))
        .unwrap(),
        data,
        &opts,
    )
    .expect("calc with CompanionInPresence=false + Zombie");
    assert_eq!(
        zombie_present.output().average_damage,
        auto_bridged.output().average_damage,
        "present non-companion minion must still bridge NearbyAlly when CompanionInPresence=false"
    );

    // An explicit Minions-in-Presence count (e.g. 1 nearby Zombie while the
    // Squire is unchecked from Presence) must be used as entered without
    // subtracting the absent Squire's summon limit again.
    let explicit_one_zombie = calculate_with_data_session(
        &parse_build(&xml(
            r#"<Skill enabled="true"><Gem skillId="RaiseZombiePlayer" level="20" enabled="true"/></Skill>"#,
            r#"<Input name="companionInPresence" boolean="false"/>
<Input name="multiplierMinionsInPresence" number="1"/>"#,
        ))
        .unwrap(),
        data,
        &opts,
    )
    .expect("calc with CompanionInPresence=false + explicit multiplierMinionsInPresence=1");
    assert_eq!(
        explicit_one_zombie.output().average_damage,
        auto_bridged.output().average_damage,
        "explicit Minions-in-Presence count must not double-subtract an absent companion"
    );
}
