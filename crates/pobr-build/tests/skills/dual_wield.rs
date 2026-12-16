//! End-to-end test for dual wield (both Weapon1 and Weapon2 are weapon bases).
//!
//! Covers the full orchestration chain: assembly
//! (`dual_wield_off_hand_contribution` -> a second off-hand `HandSource`) ->
//! hand pass -> combineStat:
//! - Dual wield produces two sub-tables (MH/OH); the combined value follows
//!   vendor's mode (DPS = average, Speed = harmonic mean, `CalcOffence.lua:2451-2545`);
//! - Weapon2's local mods fold into the OH weapon source (no longer leak into
//!   the global additive bucket);
//! - the `with maces` mod routes to the MH leg only, per-hand weapon slot
//!   (vendor behaviour; this is the sole behaviour since the switch commit —
//!   the legacy `UsingMace` global-condition approximation, which applied to
//!   both legs, has been retired along with that feature).
//!
//! Base values (`data/<version>/base/base_items.json`):
//! Wooden Club (One Hand Mace): physical 6-10, 690ms, 5% crit;
//! Shortsword (One Hand Sword): physical 6-9, 645ms, 5% crit.

use pobr_build::SessionDetailExt;
use pobr_build::{
    Build, CharacterIdentity, DataOrchestratorOptions, SocketGroup, calculate_with_data,
};
use pobr_calc::calc::MinimalInput;
use pobr_data::item::{EquipmentSlot, Item, ItemBaseId, ItemRarity, RolledDefence};
use pobr_data::monster::EnemyTier;

use crate::test_data as load_build_data;

fn weapon(base_name: &str, mods: &[&str]) -> Item {
    Item {
        base: ItemBaseId::from(base_name),
        rarity: ItemRarity::Normal,
        quality: 0,
        corrupted: false,
        implicit_texts: vec![],
        modifier_texts: mods.iter().map(|s| s.to_string()).collect(),
        enchant_texts: vec![],
        rolled_defence: RolledDefence::default(),
        socketed: Vec::new(),
        parsed_stats: vec![],
    }
}

/// A basic attack build with an MH mace plus an optional OH weapon
/// (AxeChopPlayer models no weapon restriction; same harness as
/// skill_damage_dps.rs).
fn dual_build(off_hand: Option<Item>) -> Build {
    let mut b = Build::new()
        .with_character(CharacterIdentity {
            level: 50,
            class_name: "Warrior".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(
            SocketGroup::new()
                .with_slot("weapon1")
                .with_active_skill("AxeChopPlayer", 1),
        )
        .set_item(EquipmentSlot::Weapon1, weapon("Wooden Club", &[]));
    if let Some(oh) = off_hand {
        b = b.set_item(EquipmentSlot::Weapon2, oh);
    }
    b
}

fn opts(extra: &[&str]) -> DataOrchestratorOptions {
    DataOrchestratorOptions {
        base_input: MinimalInput::default(),
        inject_character_base: true,
        enemy_level: 0,
        enemy_tier: EnemyTier::None,
        mode_effective: false,
        extra_modifier_texts: extra.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    }
}

const SPLINTER_POISON: [&str; 2] = [
    "Always Poison on Hit with this weapon",
    "Any number of Poisons from this Weapon can affect a target at the same time",
];

#[test]
fn weapon_hand_ambushing_implicits_affect_only_the_weapon_that_hits() {
    use pobr_build::calculate_with_data_session;
    use pobr_calc::HandTag;
    use pobr_rules::rules::config_interpreter::ConfigInputValue;

    let data = load_build_data();
    let run = |build: &Build| calculate_with_data_session(build, data, &opts(&[])).unwrap();
    let dagger = "Simple Dagger";
    let mut plain = dual_build(Some(weapon(dagger, &[])))
        .set_item(EquipmentSlot::Weapon1, weapon(dagger, &[]))
        .with_main_socket_group(1);
    plain.socket_groups[0] = SocketGroup::new().with_active_skill("MeleeDaggerDaggerPlayer", 1);
    let set_ambushing = |build: &mut Build, value| {
        build.config.raw_inputs.values.insert(
            "conditionAmbushingSkill".into(),
            ConfigInputValue::Bool(value),
        );
    };
    set_ambushing(&mut plain, true);
    let baseline = run(&plain);
    assert!(baseline.config().condition("AmbushingSkill"));
    let base = baseline.output();

    for (slot, hand) in [
        (EquipmentSlot::Weapon1, HandTag::MainHand),
        (EquipmentSlot::Weapon2, HandTag::OffHand),
    ] {
        let mut local = weapon(dagger, &[]);
        local.implicit_texts = [
            "Ambushing Hits with this weapon inflict Bleeding",
            "Damage of Ambushing Hits with this weapon is Lucky",
            "Ambushing Hits with this weapon Break 1728 Armour",
        ]
        .map(str::to_owned)
        .into();
        let mut build = plain.clone().set_item(slot, local);
        let result = run(&build);
        assert!(result.unsupported_modifier_texts().is_empty());
        let out = result.output();
        let hands = |output: &pobr_calc::calc::OutputTable| {
            let main = output.main_hand.as_ref().unwrap();
            let off = output.off_hand.as_ref().unwrap();
            match hand {
                HandTag::MainHand => (main.average_hit, off.average_hit),
                _ => (off.average_hit, main.average_hit),
            }
        };
        assert!(hands(out).0 > hands(base).0);
        assert_eq!(hands(out).1, hands(base).1);
        let bleed = result.ailment_stage_terms("BleedDPS").unwrap();
        assert_eq!(bleed.passes.len(), 1);
        assert_eq!(bleed.passes[0].0, hand);
        assert_eq!(bleed.passes[0].1.apply_chance, 1.0);
        assert!(out.bleed_dps > 0.0);
        assert_eq!(out.effect_terms.armour_break.flat, 864.0);

        // The explicit disabled input overrides a previously imported condition.
        build
            .config
            .conditions
            .insert("AmbushingSkill".into(), true);
        set_ambushing(&mut build, false);
        let ordinary = run(&build);
        assert!(!ordinary.config().condition("AmbushingSkill"));
        assert_eq!(hands(ordinary.output()), hands(base));
        assert_eq!(ordinary.output().bleed_dps, 0.0);
        assert_eq!(ordinary.output().effect_terms.armour_break.flat, 0.0);

        // A spell may be Ambushing without attacking with either weapon.
        let spell = SocketGroup::new().with_active_skill("FireballPlayer", 1);
        build.socket_groups[0] = spell.clone();
        set_ambushing(&mut build, true);
        let result = run(&build);
        assert!(result.config().condition("AmbushingSkill"));
        let mut plain_spell = plain.clone();
        plain_spell.socket_groups[0] = spell;
        assert_eq!(
            result.output().total_hit_avg,
            run(&plain_spell).output().total_hit_avg
        );
        assert_eq!(result.output().bleed_dps, 0.0);
        assert_eq!(result.output().effect_terms.armour_break.flat, 0.0);
    }
}

#[test]
fn weapon_hand_flat_armour_break_uses_only_landed_hits_with_that_weapon() {
    let data = load_build_data();
    let options = DataOrchestratorOptions {
        mode_effective: true,
        enemy_level: 80,
        ..opts(&["Hits Break 50 Armour"])
    };
    let run = |build: &Build| calculate_with_data(build, data, &options).unwrap();
    let line = "Breaks 224 Armour on Hit";

    let main = weapon("Wooden Club", &["+3000 to Accuracy Rating"]);
    let off = weapon("Shortsword", &[]);
    let dual = dual_build(Some(off.clone())).set_item(EquipmentSlot::Weapon1, main.clone());
    for (slot, mut item) in [
        (EquipmentSlot::Weapon1, main),
        (EquipmentSlot::Weapon2, off),
    ] {
        item.implicit_texts.push(line.into());
        let build = dual.clone().set_item(slot, item);
        let output = run(&build);
        let main = output.main_hand.as_ref().unwrap().hit_chance;
        let off = output.off_hand.as_ref().unwrap().hit_chance;
        assert!(main > off && off > 0.0);
        let own = if slot == EquipmentSlot::Weapon1 {
            main
        } else {
            off
        };
        let expected = 50.0 + 224.0 * own / (main + off);
        assert!((output.effect_terms.armour_break.flat - expected).abs() < 1e-9);
    }

    let local = weapon("Wooden Club", &[line]);
    let mut build = dual_build(None)
        .set_item(EquipmentSlot::Weapon1, local)
        .with_main_socket_group(1);
    let output = run(&build);
    assert_eq!(output.effect_terms.armour_break.flat, 274.0);
    assert_eq!(output.effect_terms.armour_break.per_hit(), 274.0 * 3.0);
    assert_eq!(output.total_hit_avg, run(&dual_build(None)).total_hit_avg);

    build.socket_groups[0].weapon_set = Some(2);
    assert_eq!(run(&build).effect_terms.armour_break.flat, 50.0);
    build.socket_groups[0] = SocketGroup::new().with_active_skill("FireballPlayer", 1);
    assert_eq!(run(&build).effect_terms.armour_break.flat, 50.0);
}

#[test]
fn sunder_armour_requires_a_full_break_and_uses_the_landed_hands_roll() {
    use pobr_rules::rules::config_interpreter::ConfigInputValue;

    // Brutus' Lead Sprinkler: local_chance_%_to_inflict_sundered_armour_on_hit.
    let mut dual = dual_build(Some(weapon(
        "Morning Star",
        &["20% chance to Sunder Fully Broken Armour on hit"],
    )))
    .set_item(
        EquipmentSlot::Weapon1,
        weapon(
            "Morning Star",
            &[
                "+3000 to Accuracy Rating",
                "15% chance to Sunder Fully Broken Armour on hit",
            ],
        ),
    );
    let run = |b: &Build| {
        pobr_build::calculate_with_data_session(
            b,
            load_build_data(),
            &DataOrchestratorOptions::against_reference_enemy(),
        )
        .unwrap()
    };
    let chance = |b: &Build| pobr_build::display_value(run(b).output(), "SunderArmourChance");
    assert_eq!(chance(&dual), 0.0);
    dual.config.raw_inputs.values.insert(
        "conditionEnemyArmourBroken".into(),
        ConfigInputValue::Bool(true),
    );
    dual.config.raw_inputs.values.insert(
        "multiplierArmourBreak".into(),
        ConfigInputValue::Number(1.0),
    );
    assert_eq!(chance(&dual), 0.0);
    dual.config
        .raw_inputs
        .values
        .remove("multiplierArmourBreak");
    let result = run(&dual);
    let out = result.output();
    let main = out.main_hand.as_ref().unwrap().hit_chance;
    let off = out.off_hand.as_ref().unwrap().hit_chance;
    assert!(main > off && off > 0.0);
    let expected = (main * 15.0 + off * 20.0) / (main + off);
    assert!((chance(&dual) - expected).abs() < 1e-9);
    dual.items
        .get_mut(&EquipmentSlot::Weapon1)
        .unwrap()
        .modifier_texts
        .pop();
    assert!((chance(&dual) - off * 20.0 / (main + off)).abs() < 1e-9);
    assert_eq!(run(&dual).output().average_damage, out.average_damage);
    dual.socket_groups[0] = SocketGroup::new().with_active_skill("FireballPlayer", 1);
    assert_eq!(chance(&dual), 0.0);
}

#[test]
fn opening_blow_freeze_uses_only_landed_hits_with_the_affixed_weapon() {
    use pobr_build::calculate_with_data_session;
    use pobr_rules::rules::config_interpreter::ConfigInputValue;

    let data = load_build_data();
    let run = |build: &Build, extra| {
        calculate_with_data_session(
            build,
            data,
            &DataOrchestratorOptions {
                mode_effective: true,
                enemy_level: 80,
                ..opts(extra)
            },
        )
        .unwrap()
    };
    let set_full_life = |build: &mut Build, full| {
        build.config.raw_inputs.values.insert(
            "conditionEnemyFullLife".into(),
            ConfigInputValue::Bool(full),
        );
    };
    let line = "Freezes targets with Opening Blows";
    let mut dual = dual_build(Some(weapon("Shortsword", &[]))).set_item(
        EquipmentSlot::Weapon1,
        weapon("Wooden Club", &["+3000 to Accuracy Rating"]),
    );
    set_full_life(&mut dual, true);
    for slot in [EquipmentSlot::Weapon1, EquipmentSlot::Weapon2] {
        let mut build = dual.clone();
        build
            .items
            .get_mut(&slot)
            .unwrap()
            .modifier_texts
            .push(line.into());
        let session = run(&build, &[]);
        assert!(session.unsupported_modifier_texts().is_empty());
        let out = session.output();
        let main = out.main_hand.as_ref().unwrap().hit_chance;
        let off = out.off_hand.as_ref().unwrap().hit_chance;
        assert!(main > off && off > 0.0);
        let own = if slot == EquipmentSlot::Weapon1 {
            main
        } else {
            off
        };
        assert!(
            (out.effect_terms.opening_blow_freeze_chance - 100.0 * own / (main + off)).abs() < 1e-9
        );
        assert_eq!(out.freeze_buildup_avg, 0.0);
        // GameConstants.FreezeDuration: 4000 ms on a non-player target.
        assert_eq!(out.freeze_duration, 4.0);
        assert!(!session.config().condition("EnemyFrozen"));
    }

    let mut single =
        dual_build(None).set_item(EquipmentSlot::Weapon1, weapon("Wooden Club", &[line]));
    set_full_life(&mut single, true);
    let duration = ["25% increased Duration of Ailments you inflict"];
    let session = run(&single, &duration);
    assert_eq!(
        session.output().effect_terms.opening_blow_freeze_chance,
        100.0
    );
    assert_eq!(session.output().freeze_duration, 5.0);
    let blocked = run(&single, &["Cannot inflict Elemental Ailments"]);
    assert_eq!(
        blocked.output().effect_terms.opening_blow_freeze_chance,
        0.0
    );
    assert_eq!(blocked.output().freeze_duration, 0.0);

    let cold = ["Adds 12 to 12 Cold Damage"];
    let mut plain = single
        .clone()
        .set_item(EquipmentSlot::Weapon1, weapon("Wooden Club", &cold));
    let baseline = run(&plain, &[]);
    let buildup = baseline.output().freeze_buildup_avg;
    assert!(buildup > 0.0);
    plain
        .items
        .get_mut(&EquipmentSlot::Weapon1)
        .unwrap()
        .modifier_texts
        .push(line.into());
    assert_eq!(run(&plain, &[]).output().freeze_buildup_avg, buildup);
    set_full_life(&mut plain, false);
    let ordinary = run(&plain, &[]);
    assert_eq!(
        ordinary.output().effect_terms.opening_blow_freeze_chance,
        0.0
    );
    assert_eq!(ordinary.output().freeze_buildup_avg, buildup);
    assert_eq!(ordinary.output().freeze_duration, 4.0);

    single.socket_groups[0] = SocketGroup::new().with_active_skill("FireballPlayer", 1);
    let spell = run(&single, &[]);
    assert_eq!(spell.output().effect_terms.opening_blow_freeze_chance, 0.0);
    assert_eq!(spell.output().freeze_duration, 0.0);
}

#[test]
fn splinter_poison_follows_the_inflicting_hand_and_keeps_finite_calcs() {
    use pobr_build::calculate_with_data_session;
    use pobr_build::display::catalog::display_value;
    use pobr_calc::HandTag;

    let data = load_build_data();
    for (slot, base, hand) in [
        (EquipmentSlot::Weapon1, "Wooden Club", HandTag::MainHand),
        (EquipmentSlot::Weapon2, "Shortsword", HandTag::OffHand),
    ] {
        let build = dual_build(Some(weapon("Shortsword", &[])))
            .set_item(slot, weapon(base, &SPLINTER_POISON));
        let session = calculate_with_data_session(&build, data, &opts(&[])).unwrap();
        assert!(session.unsupported_modifier_texts().is_empty());
        let output = session.output();
        let stage = session.ailment_stage_terms("PoisonDPS").unwrap();
        assert_eq!(stage.pass_count, 2);
        assert_eq!(
            stage.passes.len(),
            1,
            "only the weapon granting chance can poison"
        );
        assert_eq!(stage.passes[0].0, hand);
        assert_eq!(stage.passes[0].1.max_stacks, 0.0);
        assert_eq!(stage.passes[0].1.damage_roll, 50.0);
        assert_eq!(display_value(output, "PoisonChance"), 50.0);
        assert!(output.poison_dps > 0.0);
        assert_eq!(
            session.stat_formula("PoisonDPS").unwrap().value,
            output.poison_dps
        );
        for stat in [
            "PoisonChance",
            "PoisonStacksMax",
            "PoisonStackPotentialPercent",
            "PoisonDPS",
            "PoisonStackedDPS",
            "PoisonActiveStacks",
            "PoisonRollAverage",
        ] {
            let value = display_value(output, stat);
            assert!(value.is_finite(), "{stat}={value}");
            let json = serde_json::to_value(value).unwrap();
            assert!(json.is_number(), "{stat} must not become JSON null");
            if let Some(detail) = session.derived_detail(stat) {
                for (name, input) in detail.inputs.iter().chain(&detail.context) {
                    assert!(input.is_finite(), "{stat}.{name}={input}");
                }
            }
        }
        let prohibited = calculate_with_data(&build, data, &opts(&["Cannot Poison"])).unwrap();
        assert_eq!(prohibited.poison_dps, 0.0);
        assert_eq!(prohibited.poison_active_stacks, 0.0);
    }

    // The affected production skill is a weapon attack despite its lightning
    // theme: remaining Physical and Chaos hits can supply poison.
    let spear = Build::new()
        .add_socket_group(SocketGroup::new().with_gem_skill("StormLancePlayer", 20))
        .set_item(
            EquipmentSlot::Weapon1,
            weapon("Hardwood Spear", &SPLINTER_POISON),
        );
    let output = calculate_with_data(&spear, data, &opts(&[])).unwrap();
    assert_eq!(display_value(&output, "PoisonChance"), 100.0);
    assert!(output.poison_dps > 0.0);
    assert_eq!(output.poison_max_stacks, 0.0);
}

#[test]
fn splinter_mixed_hand_cap_display_uses_the_merged_ceiling() {
    use pobr_build::calculate_with_data_session;
    use pobr_build::display::catalog::display_value;

    let data = load_build_data();
    for (slot, base) in [
        (EquipmentSlot::Weapon1, "Wooden Club"),
        (EquipmentSlot::Weapon2, "Shortsword"),
    ] {
        let build = dual_build(Some(weapon("Shortsword", &[])))
            .set_item(slot, weapon(base, &SPLINTER_POISON));
        let session =
            calculate_with_data_session(&build, data, &opts(&["100% chance to Poison on Hit"]))
                .unwrap();
        let stage = session.ailment_stage_terms("PoisonDPS").unwrap();
        assert_eq!(stage.passes.len(), 2);
        if slot == EquipmentSlot::Weapon1 {
            assert_eq!(stage.passes.last().unwrap().1.max_stacks, 1.0);
        }
        assert_eq!(session.output().poison_max_stacks, 0.0);
        assert_eq!(display_value(session.output(), "PoisonStacksMax"), 0.0);
        let detail = session.derived_detail("PoisonStacksMax").unwrap();
        assert_eq!(detail.formula, "MaximumAilmentStacks");
        assert_eq!(
            detail.inputs,
            vec![("MaximumAilmentStacks".to_owned(), 0.0)]
        );
    }

    let finite = calculate_with_data_session(
        &dual_build(Some(weapon("Shortsword", &[]))),
        data,
        &opts(&["100% chance to Poison on Hit"]),
    )
    .unwrap();
    assert_eq!(finite.output().poison_max_stacks, 1.0);
    assert_eq!(display_value(finite.output(), "PoisonStacksMax"), 1.0);
    assert_eq!(
        finite.derived_detail("PoisonStacksMax").unwrap().inputs,
        vec![("MaximumAilmentStacks".to_owned(), 1.0)],
    );
}

#[test]
fn guaranteed_attack_poison_respects_damage_eligibility_and_prohibitions() {
    let data = load_build_data();
    let line = "Always Poison on Hit with Attacks";
    let attack = dual_build(None);
    let poison = |b: &Build, lines: &[&str]| {
        calculate_with_data(b, data, &opts(lines))
            .unwrap()
            .poison_dps
    };
    assert_eq!(poison(&attack, &[]), 0.0);
    assert!(poison(&attack, &[line]) > 0.0);
    assert_eq!(poison(&attack, &[line, "Cannot Poison"]), 0.0);
    let spell =
        Build::new().add_socket_group(SocketGroup::new().with_gem_skill("FireballPlayer", 20));
    let physical = "Adds 100 to 100 Physical Damage";
    assert_eq!(poison(&spell, &[physical, line]), 0.0);
    assert!(poison(&spell, &[physical, "100% chance to Poison on Hit"]) > 0.0);
}

#[test]
fn splinter_poison_does_not_follow_spells_shields_minions_or_inactive_weapons() {
    use pobr_build::calculate_with_data_session;
    use pobr_data::skill::SkillTypes;

    let data = load_build_data();
    let local_weapon = weapon("Wooden Club", &SPLINTER_POISON);
    let spell = Build::new()
        .add_socket_group(SocketGroup::new().with_gem_skill("FireballPlayer", 20))
        .set_item(EquipmentSlot::Weapon1, local_weapon.clone());
    let shield = Build::new()
        .add_socket_group(SocketGroup::new().with_gem_skill("ShieldWallPlayer", 20))
        .set_item(EquipmentSlot::Weapon1, local_weapon.clone())
        .set_item(EquipmentSlot::Weapon2, weapon("Crucible Tower Shield", &[]));
    for build in [spell, shield] {
        let options = opts(&["Adds 100 to 100 Physical Damage"]);
        let out = calculate_with_data(&build, data, &options).unwrap();
        assert_eq!(out.poison_dps, 0.0);
        let global = calculate_with_data(
            &build,
            data,
            &opts(&[
                "Adds 100 to 100 Physical Damage",
                "100% chance to Poison on Hit",
            ]),
        )
        .unwrap();
        assert!(
            global.poison_dps > 0.0,
            "control: this skill has an eligible source"
        );
        assert_eq!(
            global.poison_max_stacks, 1.0,
            "weapon's unlimited flag must not leak"
        );
    }

    let mut swapped = dual_build(None).set_item(EquipmentSlot::Weapon1, local_weapon.clone());
    swapped
        .other_weapons
        .insert(EquipmentSlot::Weapon1, weapon("Wooden Club", &[]));
    let first = calculate_with_data(&swapped, data, &opts(&[])).unwrap();
    assert!(first.poison_dps > 0.0);
    swapped.socket_groups[0].weapon_set = Some(2);
    let second = calculate_with_data(&swapped, data, &opts(&[])).unwrap();
    assert_eq!(
        second.poison_dps, 0.0,
        "a skill bound to the inactive set does not use Splinter"
    );
    swapped.weapon_set = pobr_build::WeaponSet::Second;
    std::mem::swap(
        swapped.items.get_mut(&EquipmentSlot::Weapon1).unwrap(),
        swapped
            .other_weapons
            .get_mut(&EquipmentSlot::Weapon1)
            .unwrap(),
    );
    assert_eq!(
        calculate_with_data(&swapped, data, &opts(&[]))
            .unwrap()
            .poison_dps,
        0.0,
        "the active plain weapon does not inherit the other set's Splinter"
    );
    swapped
        .items
        .insert(EquipmentSlot::Weapon1, local_weapon.clone());
    let other = calculate_with_data(&swapped, data, &opts(&[])).unwrap();
    assert!(
        other.poison_dps > 0.0,
        "Splinter applies when equipped in the selected active set"
    );

    let zombie = Build::new()
        .add_socket_group(SocketGroup::new().with_gem_skill("RaiseZombiePlayer", 20))
        .set_item(EquipmentSlot::Weapon1, local_weapon);
    let session = calculate_with_data_session(&zombie, data, &opts(&[])).unwrap();
    assert!(session.minion_count() > 0);
    // Minion poison DPS is not modelled by its hit-only pass. Check the
    // actual source boundary instead of asserting a vacuous zero DPS.
    for name in ["PoisonChance", "PoisonStacksUnlimited"] {
        assert!(!session.mods_named(name).is_empty(), "player owns {name}");
        assert!(
            session.minion_stat_mods(0, name).is_empty(),
            "minion must not inherit {name}"
        );
        assert!(
            session
                .minion_modifiers_for(SkillTypes::ATTACK)
                .iter()
                .all(|entry| entry.inner.name.as_str() != name)
        );
    }
}

#[test]
fn mana_added_cold_and_mace_conversion_keep_their_weapon_scope() {
    use pobr_data::constants::DamageType;

    let data = load_build_data();
    let added =
        "Attacks with this Weapon have Added Cold Damage equal to 7% to 10% of maximum Mana";
    let conversion = "Convert 102% of Fire Damage with Mace Skills to Cold Damage";
    let base = dual_build(Some(weapon("Shortsword", &[])));
    let run =
        |build: &Build, extra: &[&str]| calculate_with_data(build, &data, &opts(extra)).unwrap();
    let cold = |hand: &pobr_calc::calc::HandOutput| {
        hand.damage_components
            .iter()
            .filter(|c| c.damage_type == DamageType::Cold)
            .fold((0.0, 0.0), |(min, max), c| (min + c.min, max + c.max))
    };
    let plain = run(&base, &[]);
    let mh = base
        .clone()
        .set_item(EquipmentSlot::Weapon1, weapon("Wooden Club", &[added]));
    let mh_out = run(&mh, &[]);
    assert!(cold(mh_out.main_hand.as_ref().unwrap()).0 > 0.0);
    assert_eq!(cold(mh_out.off_hand.as_ref().unwrap()), (0.0, 0.0));
    let larger_pool = run(&mh, &["100% increased maximum Mana"]);
    let ordinary = cold(mh_out.main_hand.as_ref().unwrap());
    let larger = cold(larger_pool.main_hand.as_ref().unwrap());
    assert!(larger.0 > ordinary.0 && larger.1 > ordinary.1);
    for actual in [&mh_out, &larger_pool] {
        // PercentStat settles each range endpoint before skill effectiveness.
        let flat = format!(
            "Adds {} to {} Cold Damage to Attacks",
            (actual.mana * 0.07).ceil(),
            (actual.mana * 0.10).ceil()
        );
        let expected = run(&base, &[&flat]);
        assert_eq!(
            cold(actual.main_hand.as_ref().unwrap()),
            cold(expected.main_hand.as_ref().unwrap())
        );
    }

    let oh = base
        .clone()
        .set_item(EquipmentSlot::Weapon2, weapon("Shortsword", &[added]));
    let oh_out = run(&oh, &[]);
    assert_eq!(cold(oh_out.main_hand.as_ref().unwrap()), (0.0, 0.0));
    assert!(cold(oh_out.off_hand.as_ref().unwrap()).0 > 0.0);
    assert_eq!(
        plain.off_hand.as_ref().unwrap().average_hit,
        mh_out.off_hand.as_ref().unwrap().average_hit
    );

    let fire = "Adds 100 to 100 Fire Damage to Attacks";
    let original = run(&base, &[fire]);
    let converted = run(&base, &[fire, conversion]);
    let mh_original = original.main_hand.as_ref().unwrap();
    let mh_converted = converted.main_hand.as_ref().unwrap();
    let fire_total: f64 = mh_original
        .damage_components
        .iter()
        .filter(|c| c.damage_type == DamageType::Fire)
        .map(|c| c.min)
        .sum();
    assert!(fire_total > 0.0);
    assert!((cold(mh_converted).0 - fire_total).abs() < 1e-9);
    assert!(
        mh_converted
            .damage_components
            .iter()
            .all(|c| c.damage_type != DamageType::Fire || c.max == 0.0)
    );
    assert_eq!(
        original.off_hand.as_ref().unwrap().damage_components,
        converted.off_hand.as_ref().unwrap().damage_components
    );

    let mut spell = mh;
    spell.socket_groups = vec![SocketGroup::new().with_active_skill("FireballPlayer", 1)];
    let spell_plain = run(&spell, &[]);
    let spell_converted = run(&spell, &[conversion]);
    assert_eq!(
        spell_plain.damage_components,
        spell_converted.damage_components
    );
    assert!(
        spell_plain
            .damage_components
            .iter()
            .all(|c| c.damage_type != DamageType::Cold || c.max == 0.0)
    );
}

/// Dual-wield assembly + combineStat: both MH/OH sub-tables present, combined
/// DPS = (MH+OH)/2, Speed = harmonic mean (vendor :2541-2545 / :3026); a
/// single-hand build has no OH sub-table.
#[test]
fn dual_wield_produces_both_hands_and_combines_per_vendor_modes() {
    let mut data = load_build_data().clone();
    std::sync::Arc::make_mut(&mut data.constants).poe_1_0_enemy_rules = false;

    let single = calculate_with_data(&dual_build(None), &data, &opts(&[])).expect("single calc");
    assert!(
        single.main_hand.is_some(),
        "a single-hand attack build must have an MH sub-table"
    );
    assert!(
        single.off_hand.is_none(),
        "no Weapon2 weapon means no OH pass should be produced"
    );

    let dual = calculate_with_data(
        &dual_build(Some(weapon("Shortsword", &[]))),
        &data,
        &opts(&[]),
    )
    .expect("dual calc");
    let mh = dual.main_hand.as_ref().expect("dual-wield MH sub-table");
    let oh = dual.off_hand.as_ref().expect("dual-wield OH sub-table");

    // Different bases per hand (6-10@690ms vs 6-9@645ms) -> the two legs' speed/hit differ.
    assert!(
        (mh.speed - oh.speed).abs() > 1e-6,
        "the two hands' attack speed bases should differ: MH={} OH={}",
        mh.speed,
        oh.speed
    );
    // combineStat: DPS is averaged (not doubleHits), Speed is the harmonic mean.
    let eps = 1e-6;
    assert!(
        (dual.dps - (mh.total_dps + oh.total_dps) / 2.0).abs() < eps,
        "TotalDPS = (MH+OH)/2: {} vs ({}+{})/2",
        dual.dps,
        mh.total_dps,
        oh.total_dps
    );
    let harmonic = 2.0 / (1.0 / mh.speed + 1.0 / oh.speed);
    assert!(
        (dual.action_rate - harmonic).abs() < 1e-4,
        "Speed harmonic mean: {} vs {harmonic}",
        dual.action_rate
    );
    // The OH leg uses the Shortsword base (average 7.5 < Wooden Club 8) -> both legs' hit are non-zero.
    assert!(mh.average_hit > 0.0 && oh.average_hit > 0.0);

    // Under 1.0 dual-wield cadence rules, each hand's total_dps already carries its
    // alternating cadence share so combined DPS is MH + OH.
    std::sync::Arc::make_mut(&mut data.constants).poe_1_0_enemy_rules = true;
    let dual_1_0 = calculate_with_data(
        &dual_build(Some(weapon("Shortsword", &[]))),
        &data,
        &opts(&[]),
    )
    .expect("dual 1.0 calc");
    let mh_1_0 = dual_1_0.main_hand.as_ref().expect("1.0 MH");
    let oh_1_0 = dual_1_0.off_hand.as_ref().expect("1.0 OH");
    assert!(
        (dual_1_0.dps - (mh_1_0.total_dps + oh_1_0.total_dps)).abs() < eps,
        "1.0 TotalDPS = MH+OH: {} vs {}+{}",
        dual_1_0.dps,
        mh_1_0.total_dps,
        oh_1_0.total_dps
    );
}

/// Weapon2's local mod folds into the OH weapon source (an independent
/// multiplier bucket) without leaking into the global additive bucket: a
/// local "increased Physical Damage" on the OH item only scales the OH leg,
/// leaving MH untouched.
#[test]
fn offhand_local_phys_mod_scales_only_offhand_leg() {
    let data = load_build_data();

    let plain = calculate_with_data(
        &dual_build(Some(weapon("Shortsword", &[]))),
        &data,
        &opts(&[]),
    )
    .expect("plain calc");
    let boosted = calculate_with_data(
        &dual_build(Some(weapon(
            "Shortsword",
            &["40% increased Physical Damage"],
        ))),
        &data,
        &opts(&[]),
    )
    .expect("boosted calc");

    let (p_mh, p_oh) = (
        plain.main_hand.as_ref().unwrap(),
        plain.off_hand.as_ref().unwrap(),
    );
    let (b_mh, b_oh) = (
        boosted.main_hand.as_ref().unwrap(),
        boosted.off_hand.as_ref().unwrap(),
    );

    // MH leg's values are unchanged (the local mod didn't reach the global bucket).
    assert!(
        (b_mh.average_hit - p_mh.average_hit).abs() < 1e-9,
        "an OH local mod must not affect the MH leg: {} vs {}",
        b_mh.average_hit,
        p_mh.average_hit
    );
    // OH leg scales ×1.4 via its own local multiplier bucket.
    let ratio = b_oh.average_hit / p_oh.average_hit;
    assert!(
        (ratio - 1.4).abs() < 1e-6,
        "OH local 40% inc should be ×1.4, got ×{ratio}"
    );
}

/// Per-hand weapon-slot routing: the `with maces` mod only reaches the MH
/// (mace) leg, leaving the OH (sword) leg's attack speed unchanged (vendor
/// isolates weapon1Cfg/weapon2Cfg flags per hand).
#[test]
fn with_maces_mod_routes_to_main_hand_only_under_pob2_bits() {
    let data = load_build_data();
    let build = || dual_build(Some(weapon("Shortsword", &[])));

    let plain = calculate_with_data(&build(), &data, &opts(&[])).expect("plain calc");
    let routed = calculate_with_data(
        &build(),
        &data,
        &opts(&["20% increased attack speed with maces"]),
    )
    .expect("routed calc");

    let speed_ratio_mh =
        routed.main_hand.as_ref().unwrap().speed / plain.main_hand.as_ref().unwrap().speed;
    let speed_ratio_oh =
        routed.off_hand.as_ref().unwrap().speed / plain.off_hand.as_ref().unwrap().speed;
    assert!(
        (speed_ratio_mh - 1.2).abs() < 1e-6,
        "MH (mace) leg picks up with-maces attack speed: ×{speed_ratio_mh}"
    );
    assert!(
        (speed_ratio_oh - 1.0).abs() < 1e-9,
        "OH (sword) leg must not pick up with-maces attack speed: ×{speed_ratio_oh}"
    );
}

// Golden baseline (§4.2 acceptance item 2: dual-wield mismatched-weapon
// fixture added to the golden gate).
//
// The 18-build corpus has no dual-wielding gear (Weapon2 is always
// sceptre/focus/quiver/shield), so this file's synthetic fixture (Warrior
// L50 + AxeChopPlayer L1 + MH Wooden Club + OH Shortsword, real ingested
// data) establishes the baseline. The baseline values are the actual output
// at establishment time (after the ModFlags switch commit); if a behaviour
// fix changes these values, update them explicitly in a dedicated commit per
// baseline discipline.
//
// Hand-calculated anchor: MH avg_hit = (6+10)/2 × 1.4(baseMultiplier) ×
// 1.05(crit 5%×2.0) = 11.76; combined DPS = (MH+OH)/2 (not doubleHits);
// Speed = harmonic mean.

const GOLDEN_COMBINED_DPS: f64 = 17.068_250_757;
const GOLDEN_COMBINED_ACTION_RATE: f64 = 1.498_127_341;
const GOLDEN_COMBINED_HIT_AVG: f64 = 11.392_5;
const GOLDEN_MH_DPS: f64 = 17.043_478_257;
const GOLDEN_MH_SPEED: f64 = 1.449_275_362;
const GOLDEN_MH_AVG_HIT: f64 = 11.76;
const GOLDEN_OH_DPS: f64 = 17.093_023_257;
const GOLDEN_OH_SPEED: f64 = 1.550_387_597;
const GOLDEN_OH_AVG_HIT: f64 = 11.025;
const GOLDEN_CRIT_CHANCE: f64 = 0.05;

/// Dual-wield golden: combined and per-hand sub-table fields are pinned field-by-field (relative tolerance 1e-6).
#[test]
fn dual_wield_golden_baseline() {
    let near = |label: &str, expected: f64, actual: f64| {
        let rel = (actual - expected).abs() / expected.abs().max(1e-12);
        assert!(
            rel < 1e-6,
            "{label}: expected {expected}, got {actual} (relative error {rel:.2e})"
        );
    };
    let mut data = load_build_data().clone();
    // The golden baseline pins the pre-1.0 vendor combine mode and a level-1 target.
    std::sync::Arc::make_mut(&mut data.constants).poe_1_0_enemy_rules = false;
    let mut options = opts(&[]);
    options.enemy_level = 1;
    let out = calculate_with_data(
        &dual_build(Some(weapon("Shortsword", &[]))),
        &data,
        &options,
    )
    .expect("dual wield golden calc");
    let mh = out.main_hand.as_ref().expect("MH sub-table");
    let oh = out.off_hand.as_ref().expect("OH sub-table");

    near("combined.dps", GOLDEN_COMBINED_DPS, out.dps);
    near(
        "combined.action_rate",
        GOLDEN_COMBINED_ACTION_RATE,
        out.action_rate,
    );
    near(
        "combined.total_hit_avg",
        GOLDEN_COMBINED_HIT_AVG,
        out.total_hit_avg,
    );
    near("combined.crit_chance", GOLDEN_CRIT_CHANCE, out.crit_chance);
    near("mh.total_dps", GOLDEN_MH_DPS, mh.total_dps);
    near("mh.speed", GOLDEN_MH_SPEED, mh.speed);
    near("mh.average_hit", GOLDEN_MH_AVG_HIT, mh.average_hit);
    near("oh.total_dps", GOLDEN_OH_DPS, oh.total_dps);
    near("oh.speed", GOLDEN_OH_SPEED, oh.speed);
    near("oh.average_hit", GOLDEN_OH_AVG_HIT, oh.average_hit);
}

/// Legacy of Northpaw replaces weapon base crit, before added crit and increases.
#[test]
fn weapon_base_crit_override_preserves_source_scope_and_added_crit() {
    let data = load_build_data();
    let attack = dual_build(Some(weapon("Shortsword", &[]))).set_item(
        EquipmentSlot::Weapon1,
        weapon("Wooden Club", &["50% increased Critical Hit Chance"]),
    );
    let modifiers = [
        "Base Critical Hit Chance for Attacks with Weapons is 7%",
        "+1% to Critical Hit Chance",
        "100% increased Critical Hit Chance",
    ];
    let out = calculate_with_data(&attack, data, &opts(&modifiers)).unwrap();
    // The 7% replaces both the mace's local 7.5% and the sword's 5%,
    // before added crit and global increases: (7 + 1) * 2 = 16%.
    for hand in [out.main_hand.unwrap(), out.off_hand.unwrap()] {
        assert!((hand.crit_chance - 0.16).abs() < 1e-9, "{hand:?}");
    }

    let mut unarmed = dual_build(None);
    unarmed.items.remove(&EquipmentSlot::Weapon1);
    let spell = Build::new()
        .add_socket_group(SocketGroup::new().with_gem_skill("FireballPlayer", 20))
        .set_item(EquipmentSlot::Weapon1, weapon("Wooden Club", &[]));
    let shield = Build::new()
        .add_socket_group(SocketGroup::new().with_gem_skill("ShieldWallPlayer", 20))
        .set_item(EquipmentSlot::Weapon1, weapon("Wooden Club", &[]))
        .set_item(EquipmentSlot::Weapon2, weapon("Crucible Tower Shield", &[]));
    let own_crit = Build::new()
        .add_socket_group(SocketGroup::new().with_active_skill("AcidicConcoctionPlayer", 20))
        .set_item(EquipmentSlot::Weapon1, weapon("Wooden Club", &[]));
    for build in [unarmed, spell, shield, own_crit] {
        let baseline = calculate_with_data(&build, data, &opts(&modifiers[1..])).unwrap();
        let overridden = calculate_with_data(&build, data, &opts(&modifiers)).unwrap();
        assert!(baseline.crit_chance > 0.0);
        assert_eq!(overridden.crit_chance, baseline.crit_chance);
        assert_eq!(overridden.dps, baseline.dps);
    }
}

/// Local weapon critical chance is folded before global increases and applies
/// only to the weapon supplying each attack pass. Item.lua's weaponData formula.
#[test]
fn weapon_local_critical_chance_is_scoped_and_multiplicative() {
    let data = load_build_data();
    let local = weapon("Wooden Club", &["50% increased Critical Hit Chance"]);
    let attack =
        dual_build(Some(weapon("Shortsword", &[]))).set_item(EquipmentSlot::Weapon1, local.clone());
    let out = calculate_with_data(
        &attack,
        &data,
        &opts(&["100% increased Critical Hit Chance"]),
    )
    .unwrap();
    assert!((out.main_hand.unwrap().crit_chance - 0.15).abs() < 1e-9);
    assert!((out.off_hand.unwrap().crit_chance - 0.10).abs() < 1e-9);
    let swapped =
        dual_build(Some(local)).set_item(EquipmentSlot::Weapon1, weapon("Shortsword", &[]));
    let swapped_out = calculate_with_data(
        &swapped,
        &data,
        &opts(&["100% increased Critical Hit Chance"]),
    )
    .unwrap();
    assert!((swapped_out.main_hand.unwrap().crit_chance - 0.10).abs() < 1e-9);
    assert!((swapped_out.off_hand.unwrap().crit_chance - 0.15).abs() < 1e-9);
    assert_eq!(out.dps, swapped_out.dps);

    let flat_and_reduced = dual_build(None).set_item(
        EquipmentSlot::Weapon1,
        weapon(
            "Wooden Club",
            &[
                "+2% to Critical Hit Chance",
                "50% reduced Critical Hit Chance",
            ],
        ),
    );
    let reduced = calculate_with_data(
        &flat_and_reduced,
        &data,
        &opts(&["100% increased Critical Hit Chance"]),
    )
    .unwrap();
    // (5 + 2) * 0.5 local * 2 global = 7%.
    assert!((reduced.crit_chance - 0.07).abs() < 1e-9);

    let spell =
        Build::new().add_socket_group(SocketGroup::new().with_gem_skill("FireballPlayer", 20));
    let baseline = calculate_with_data(&spell, &data, &opts(&[])).unwrap();
    for slot in [EquipmentSlot::Weapon1, EquipmentSlot::Weapon2] {
        for line in [
            "50% increased Critical Hit Chance",
            "50% reduced Critical Hit Chance",
            "+2% to Critical Hit Chance",
            "50% increased Critical Strike Chance",
        ] {
            let modified = spell.clone().set_item(slot, weapon("Wooden Club", &[line]));
            let actual = calculate_with_data(&modified, &data, &opts(&[])).unwrap();
            assert_eq!(actual.crit_chance, baseline.crit_chance, "{slot:?}: {line}");
            assert_eq!(actual.dps, baseline.dps, "{slot:?}: {line}");
        }
    }
    // Explicitly global or spell-specific mods on a weapon still affect spells.
    for line in [
        "50% increased Global Critical Hit Chance",
        "50% increased Critical Hit Chance for Spells",
    ] {
        let modified = spell
            .clone()
            .set_item(EquipmentSlot::Weapon1, weapon("Wooden Club", &[line]));
        let actual = calculate_with_data(&modified, &data, &opts(&[])).unwrap();
        assert!(
            (actual.crit_chance - baseline.crit_chance * 1.5).abs() < 1e-9,
            "{line}"
        );
    }
    // Outside weapons, the same bare wording remains global.
    let ring = spell.set_item(
        EquipmentSlot::Ring1,
        weapon("Sapphire Ring", &["50% increased Critical Hit Chance"]),
    );
    let ring_out = calculate_with_data(&ring, &data, &opts(&[])).unwrap();
    assert!((ring_out.crit_chance - baseline.crit_chance * 1.5).abs() < 1e-9);
}

/// A bare elemental or chaos "Adds N to M" line on a weapon is that weapon's
/// own damage (Item.lua weaponData), like the physical one: only the hand
/// attacking with it gains the damage.
#[test]
fn intrinsic_lightning_stays_with_its_source_hand() {
    let data = load_build_data();
    let mut plain = data.clone();
    let id = plain.base_item("Storm Dagger").unwrap().id.clone();
    let implicit = plain.intrinsic_weapon_damage.remove(&id).unwrap();
    assert_eq!(implicit.physical, [10.0, 60.0]);
    let dagger = plain
        .base_items
        .get_mut("Storm Dagger")
        .unwrap()
        .weapon
        .as_mut()
        .unwrap();
    dagger.physical_min = 10;
    dagger.physical_max = 60;
    let run = |lines: &[&str], data: &pobr_build::BuildData| {
        calculate_with_data(
            &dual_build(Some(weapon("Storm Dagger", lines))),
            data,
            &opts(&[]),
        )
        .unwrap()
    };
    let actual = run(&[], &data);
    let control = run(&["Adds 4 to 25 Lightning Damage"], &plain);
    let physical = run(&[], &plain);
    let other = actual.off_hand.unwrap().average_hit;
    assert_eq!(other, control.off_hand.unwrap().average_hit);
    assert!(other > physical.off_hand.unwrap().average_hit);
    assert_eq!(
        actual.main_hand.unwrap().average_hit,
        physical.main_hand.unwrap().average_hit
    );
}

#[test]
fn weapon_local_added_damage_stays_on_its_own_hand() {
    let data = load_build_data();
    let plain = calculate_with_data(
        &dual_build(Some(weapon("Shortsword", &[]))),
        &data,
        &opts(&[]),
    )
    .unwrap();
    let (plain_mh, plain_oh) = (
        plain.main_hand.unwrap().average_hit,
        plain.off_hand.unwrap().average_hit,
    );
    // Exercise the same parser as imported builds, not just pre-filled items.
    let imported_weapon = |base: &str, line: &str| {
        pobr_rules::ingest::item_text::parse_pob_xml_item(&format!(
            "Rarity: NORMAL\n{base}\nImplicits: 0\n{line}"
        ))
        .unwrap()
    };
    for kind in ["Physical", "Fire", "Cold", "Lightning", "Chaos"] {
        let line = format!("Adds 10 to 20 {kind} Damage");
        let on_main = dual_build(Some(weapon("Shortsword", &[]))).set_item(
            EquipmentSlot::Weapon1,
            imported_weapon("Wooden Club", &line),
        );
        let out = calculate_with_data(&on_main, &data, &opts(&[])).unwrap();
        assert!(out.main_hand.unwrap().average_hit > plain_mh, "{line}");
        assert_eq!(out.off_hand.unwrap().average_hit, plain_oh, "{line}");

        let on_off = dual_build(Some(imported_weapon("Shortsword", &line)));
        let out = calculate_with_data(&on_off, &data, &opts(&[])).unwrap();
        assert_eq!(out.main_hand.unwrap().average_hit, plain_mh, "{line}");
        assert!(out.off_hand.unwrap().average_hit > plain_oh, "{line}");
    }
    // The same wording with an attack scope is global, regardless of slot.
    let line = "Adds 10 to 20 Fire Damage to Attacks";
    for (slot, base) in [
        (EquipmentSlot::Weapon1, "Wooden Club"),
        (EquipmentSlot::Weapon2, "Shortsword"),
    ] {
        let global =
            dual_build(Some(weapon("Shortsword", &[]))).set_item(slot, imported_weapon(base, line));
        let out = calculate_with_data(&global, &data, &opts(&[])).unwrap();
        assert!(out.main_hand.unwrap().average_hit > plain_mh, "{slot:?}");
        assert!(out.off_hand.unwrap().average_hit > plain_oh, "{slot:?}");
    }
}

/// "N% reduced Attack Speed" on a weapon is the weapon's own attack speed
/// (`local_attack_speed_+%` with a negative value), like the "increased" line:
/// it scales that weapon's attacks before the character's increased Attack
/// Speed instead of adding to it. On a ring the same line stays global.
#[test]
fn weapon_local_reduced_attack_speed_is_the_weapons_own() {
    let data = load_build_data();
    let global = opts(&["50% increased Attack Speed"]);
    // The main hand's attacks per second with `weapon_lines` on its Wooden
    // Club and `ring_lines` on a ring.
    let speed = |weapon_lines: &[&str], ring_lines: &[&str]| {
        let build = dual_build(None)
            .set_item(EquipmentSlot::Weapon1, weapon("Wooden Club", weapon_lines))
            .set_item(EquipmentSlot::Ring1, weapon("Sapphire Ring", ring_lines));
        let out = calculate_with_data(&build, &data, &global).unwrap();
        out.main_hand.unwrap().speed
    };
    let plain = speed(&[], &[]);
    // 0.8 on the weapon, then 1.5 from the character: not 1.3 / 1.5.
    let reduced = speed(&["20% reduced Attack Speed"], &[]);
    assert!((reduced / plain - 0.8).abs() < 1e-9, "{reduced} / {plain}");
    let increased = speed(&["20% increased Attack Speed"], &[]);
    assert!(
        (increased / plain - 1.2).abs() < 1e-9,
        "{increased} / {plain}"
    );
    let on_ring = speed(&[], &["20% reduced Attack Speed"]);
    assert!(
        (on_ring / plain - 1.3 / 1.5).abs() < 1e-9,
        "{on_ring} / {plain}"
    );
}

/// `skill_double_hits_when_dual_wielding`: Mace Strike hits once with each
/// weapon. DPS counts both hits; crit chance and average hit describe one hit.
#[test]
fn mace_strike_counts_both_weapon_hits() {
    let mut data = load_build_data().clone();
    // 1.0.0.1 removed `skill_double_hits_when_dual_wielding` from MeleeMaceMacePlayer;
    // restore the implicit stat on a cloned pack to exercise simultaneous dual-wielding.
    data.skill_stat_sets
        .get_mut("MeleeMaceMacePlayer")
        .unwrap()
        .sets[0]
        .implicit_stats
        .push("skill_double_hits_when_dual_wielding".into());
    let build = |off_hand| {
        let mut build = dual_build(off_hand);
        build.socket_groups = vec![SocketGroup::new().with_active_skill("MeleeMaceMacePlayer", 20)];
        build
    };
    let dual = calculate_with_data(&build(Some(weapon("Wooden Club", &[]))), &data, &opts(&[]))
        .expect("dual mace strike");
    let mh = dual.main_hand.as_ref().expect("main hand");
    let oh = dual.off_hand.as_ref().expect("off hand");
    assert!((dual.dps - 2.0 * mh.average_hit * mh.speed * mh.hit_chance).abs() < 1e-6);
    assert!((dual.crit_chance - mh.crit_chance).abs() < 1e-9);
    assert!((mh.average_hit - oh.average_hit).abs() < 1e-9);
    let single = calculate_with_data(&build(None), &data, &opts(&[])).expect("single mace strike");
    let hand = single.main_hand.as_ref().expect("single hand");
    assert!((single.dps - hand.average_hit * hand.speed * hand.hit_chance).abs() < 1e-6);
}

#[test]
fn dual_wield_1_0_counts_hits_on_each_weapons_actual_cadence() {
    let mut data = load_build_data().clone();
    // Restore simultaneous dual-wielding on MeleeMaceMacePlayer after 1.0.0.1 removed it.
    data.skill_stat_sets
        .get_mut("MeleeMaceMacePlayer")
        .unwrap()
        .sets[0]
        .implicit_stats
        .push("skill_double_hits_when_dual_wielding".into());
    // 1/s main hand, 2/s off hand before the off-hand's 50% local attack speed.
    for (name, milliseconds) in [("Wooden Club", 1000), ("Slim Mace", 500)] {
        data.base_items
            .get_mut(name)
            .unwrap()
            .weapon
            .as_mut()
            .unwrap()
            .speed_ms = milliseconds;
    }
    let base = dual_build(Some(weapon("Slim Mace", &["50% increased Attack Speed"])));
    let near = |actual: f64, expected: f64| {
        assert!((actual - expected).abs() < 1e-6, "{actual} vs {expected}");
    };
    for (skill, level, simultaneous) in [
        ("AxeChopPlayer", 1, false),
        ("MeleeMaceMacePlayer", 20, true),
    ] {
        let mut build = base.clone();
        build.socket_groups = vec![SocketGroup::new().with_active_skill(skill, level)];
        std::sync::Arc::make_mut(&mut data.constants).poe_1_0_enemy_rules = false;
        let mut options = opts(&[]);
        options.enemy_level = 1;
        let legacy = calculate_with_data(&build, &data, &options).unwrap();
        let old_mh = legacy.main_hand.as_ref().unwrap();
        let old_oh = legacy.off_hand.as_ref().unwrap();
        assert!(old_mh.speed > 0.0 && old_mh.speed < old_oh.speed);
        let alternating_rate = 2.0 / (1.0 / old_mh.speed + 1.0 / old_oh.speed);
        near(legacy.action_rate, alternating_rate);
        near(legacy.dps, (old_mh.total_dps + old_oh.total_dps) / 2.0);
        assert!(old_oh.average_damage > old_mh.average_damage);

        std::sync::Arc::make_mut(&mut data.constants).poe_1_0_enemy_rules = true;
        let session = pobr_build::calculate_with_data_session(&build, &data, &options).unwrap();
        let out = session.output();
        let mh = out.main_hand.as_ref().unwrap();
        let oh = out.off_hand.as_ref().unwrap();
        let cadence = if simultaneous {
            (old_mh.speed + old_oh.speed) / 2.0
        } else {
            alternating_rate
        };
        let hand_cadence = cadence * if simultaneous { 1.0 } else { 0.5 };
        near(out.action_rate, cadence);
        near(out.effective_action_rate, cadence);
        near(session.own_skill_use_rate(), cadence);
        near(mh.speed, if simultaneous { cadence } else { old_mh.speed });
        near(oh.speed, if simultaneous { cadence } else { old_oh.speed });
        near(mh.average_damage, old_mh.average_damage);
        near(oh.average_damage, old_oh.average_damage);
        near(mh.total_dps, mh.average_damage * hand_cadence);
        near(oh.total_dps, oh.average_damage * hand_cadence);
        near(
            out.dps,
            (mh.average_damage + oh.average_damage) * hand_cadence,
        );
        for (stat, total, main, off) in [
            ("ActionRate", out.action_rate, mh.speed, oh.speed),
            ("TotalDPS", out.dps, mh.total_dps, oh.total_dps),
        ] {
            near(session.stat_formula(stat).unwrap().value, total);
            near(session.hand_stat_formula(stat, 0).unwrap().value, main);
            near(session.hand_stat_formula(stat, 1).unwrap().value, off);
        }
    }
}

/// Giant's Blood permits a second two-handed mace without changing either
/// weapon's two-handed damage identity.
#[test]
fn giants_blood_mace_strike_includes_the_second_two_handed_weapon() {
    let mut data = load_build_data().clone();
    data.skill_stat_sets
        .get_mut("MeleeMaceMacePlayer")
        .unwrap()
        .sets[0]
        .implicit_stats
        .push("skill_double_hits_when_dual_wielding".into());
    let mut build = dual_build(Some(weapon("Felled Greatclub", &[])))
        .set_item(EquipmentSlot::Weapon1, weapon("Felled Greatclub", &[]));
    build.socket_groups = vec![SocketGroup::new().with_active_skill("MeleeMaceMacePlayer", 20)];
    let single = calculate_with_data(&build, &data, &opts(&[])).expect("without keystone");
    assert!(single.off_hand.is_none());
    build
        .tree
        .allocated_nodes
        .push(pobr_data::passive_tree::NodeId(32349));
    let dual = calculate_with_data(&build, &data, &opts(&[])).expect("Giant's Blood");
    let mh = dual.main_hand.as_ref().expect("main hand");
    let oh = dual.off_hand.as_ref().expect("Giant's Blood off hand");
    assert!((oh.average_hit - mh.average_hit).abs() < 1e-9);
    assert!((dual.dps - 2.0 * mh.average_hit * mh.speed * mh.hit_chance).abs() < 1e-6);
    assert!(dual.dps > single.dps, "{} > {}", dual.dps, single.dps);

    let two_handed = calculate_with_data(
        &build,
        &data,
        &opts(&["100% increased Damage with Two Handed Weapons"]),
    )
    .unwrap();
    assert!(two_handed.main_hand.unwrap().average_hit > mh.average_hit);
    assert!(two_handed.off_hand.unwrap().average_hit > oh.average_hit);
    let one_handed = calculate_with_data(
        &build,
        &data,
        &opts(&["100% increased Damage with One Handed Weapons"]),
    )
    .unwrap();
    assert_eq!(one_handed.dps, dual.dps);
    let condition = calculate_with_data(
        &build,
        &data,
        &opts(&["100% increased Attack Speed while Dual Wielding"]),
    )
    .unwrap();
    assert!(condition.action_rate > dual.action_rate);
    assert_eq!(dual.limit_views.global_weapon_attribute_requirements, 3.0);
    assert_eq!(single.limit_views.global_weapon_attribute_requirements, 1.0);
    let more_strength = calculate_with_data(&build, &data, &opts(&["+100 to Strength"])).unwrap();
    assert_eq!(more_strength.life - dual.life, 100.0);
}

#[test]
fn giants_blood_grip_accepts_only_eligible_weapon_bases_in_either_hand() {
    let data = load_build_data();
    let bases = [
        ("Felled Greatclub", true),
        ("Splitting Greataxe", true),
        ("Corroded Longsword", true),
        ("Wooden Club", true),
        ("Wrapped Quarterstaff", false),
        ("Ashen Staff", false),
        ("Crude Bow", false),
        ("Makeshift Crossbow", false),
        ("Changeling Talisman", false),
        ("Golden Shield", false),
        ("Twig Focus", false),
        ("Broadhead Quiver", false),
    ];
    for (base, eligible) in bases {
        assert!(data.base_items.contains_key(base), "real base {base}");
        for offhand in [false, true] {
            let (main, off) = if offhand {
                ("Felled Greatclub", base)
            } else {
                (base, "Wooden Club")
            };
            let mut build = dual_build(Some(weapon(off, &[])))
                .set_item(EquipmentSlot::Weapon1, weapon(main, &[]));
            let ordinary = main == "Wooden Club" && off == "Wooden Club";
            assert_eq!(
                pobr_rules::skill_env::can_dual_wield(&build, data, true),
                eligible,
                "equipment grip: {main} / {off}"
            );
            assert_eq!(
                pobr_rules::skill_env::can_dual_wield(&build, data, false),
                ordinary
            );
            // The current skill data does not expose weapon allowlists.
            // Axes/swords test grip only; positive attack pairs use maces.
            if matches!(base, "Splitting Greataxe" | "Corroded Longsword") {
                continue;
            }
            build.socket_groups =
                vec![SocketGroup::new().with_active_skill("MeleeMaceMacePlayer", 20)];
            let enabled = calculate_with_data(&build, &data, &opts(&["Giant's Blood"])).unwrap();
            assert_eq!(enabled.off_hand.is_some(), eligible, "{main} / {off}");
            let absent = calculate_with_data(&build, &data, &opts(&[])).unwrap();
            assert_eq!(
                absent.off_hand.is_some(),
                ordinary,
                "no keystone: {main} / {off}"
            );
        }
    }
    let shield = dual_build(Some(weapon("Crucible Tower Shield", &[])))
        .set_item(EquipmentSlot::Weapon1, weapon("Felled Greatclub", &[]));
    let plain = calculate_with_data(&shield, &data, &opts(&["Giant's Blood"])).unwrap();
    let dual_bonus = calculate_with_data(
        &shield,
        &data,
        &opts(&[
            "Giant's Blood",
            "100% increased Attack Speed while Dual Wielding",
        ]),
    )
    .unwrap();
    assert!(plain.block_chance > 0.0);
    assert_eq!(plain.dps, dual_bonus.dps);
}

#[test]
fn giants_blood_sources_and_local_offhand_mods_do_not_leak() {
    let data = load_build_data();
    let build = dual_build(Some(weapon("Felled Greatclub", &[])))
        .set_item(EquipmentSlot::Weapon1, weapon("Felled Greatclub", &[]));
    let local = build.clone().set_item(
        EquipmentSlot::Weapon2,
        weapon(
            "Felled Greatclub",
            &[
                "100% increased Physical Damage",
                "50% increased Attack Speed",
                "50% increased Critical Hit Chance",
                "Adds 10 to 20 Fire Damage",
            ],
        ),
    );
    let run =
        |build: &Build, extra: &[&str]| calculate_with_data(build, &data, &opts(extra)).unwrap();
    let absent = run(&build, &[]);
    assert_eq!(run(&local, &[]).dps, absent.dps);
    let excluded = dual_build(Some(weapon("Wrapped Quarterstaff", &[])));
    let excluded_local = dual_build(Some(weapon(
        "Wrapped Quarterstaff",
        &[
            "100% increased Physical Damage",
            "50% increased Attack Speed",
        ],
    )));
    assert_eq!(run(&excluded_local, &[]).dps, run(&excluded, &[]).dps);
    let excluded_global = dual_build(Some(weapon(
        "Wrapped Quarterstaff",
        &["100% increased Damage"],
    )));
    let global = run(&excluded_global, &[]);
    assert!(global.off_hand.is_none());
    assert!(global.dps > run(&excluded, &[]).dps);
    let plain = run(&build, &["Giant's Blood"]);
    let boosted = run(&local, &["Giant's Blood"]);
    // Under 1.0 alternating cadence, off-hand local attack speed increases the shared
    // alternating cadence (and thus main-hand total_dps), but must never leak into
    // main-hand's own weapon speed, hit damage, accuracy, or crit stats.
    let plain_mh = plain.main_hand.as_ref().unwrap();
    let mut boosted_mh = boosted.main_hand.as_ref().unwrap().clone();
    assert!(boosted_mh.total_dps > plain_mh.total_dps);
    boosted_mh.total_dps = plain_mh.total_dps;
    assert_eq!(&boosted_mh, plain_mh);
    assert!(boosted.off_hand.unwrap().total_dps > plain.off_hand.unwrap().total_dps);

    let grant = build.clone().set_item(
        EquipmentSlot::Ring1,
        weapon("Iron Ring", &["Giant's Blood"]),
    );
    assert!(run(&grant, &[]).off_hand.is_some());
    // Native conditional flags are evaluated, not accepted merely because
    // their name exists in the modifier store.
    for enabled in [false, true] {
        use pobr_calc::calc::{HandSource, WeaponBase};
        use pobr_rules::session::CalculationSession;
        let mut session = CalculationSession::new(MinimalInput::default())
            .with_config(pobr_calc::CalcConfig::default().with_condition("TestGrip", enabled));
        session.add_modifiers([pobr_calc::Modifier::flag("GiantsBlood")
            .with_tag(pobr_calc::ModTag::condition("TestGrip", false))]);
        session.set_hand_sources(
            vec![
                HandSource::main_hand(WeaponBase::default()),
                HandSource::off_hand(WeaponBase::default()),
            ],
            false,
        );
        session.prepare_giants_blood_dual_wielding();
        session.perform_minimal().unwrap();
        assert_eq!(session.config().condition("DualWielding"), enabled);
        assert_eq!(session.output().off_hand.is_some(), enabled);
    }
    // A spell retains the equipment's dual-wield condition, but no weapon
    // hand pass or local weapon damage.
    let mut spell = local;
    spell.socket_groups = vec![SocketGroup::new().with_active_skill("FireballPlayer", 20)];
    let spell_out = run(&spell, &["Giant's Blood"]);
    assert!(spell_out.main_hand.is_none() && spell_out.off_hand.is_none());
}

#[test]
fn giants_blood_grants_follow_active_jewel_sockets_and_weapon_sets() {
    let data = load_build_data();
    let socket = data
        .passive_nodes
        .values()
        .find(|node| node.kind == pobr_data::catalog::PassiveNodeKind::JewelSocket)
        .unwrap()
        .skill;
    let xml = |allocated: bool, second: bool| {
        let nodes = if allocated {
            socket.to_string()
        } else {
            String::new()
        };
        format!(
            r#"<PathOfBuilding2>
<Build level="50" className="Warrior" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec nodes="{nodes}"><Sockets><Socket nodeId="{socket}" itemId="3"/></Sockets></Spec></Tree>
<Skills><Skill><Gem skillId="MeleeMaceMacePlayer" level="20"/></Skill></Skills>
<Items activeItemSet="1">
<Item id="1">Rarity: NORMAL
Felled Greatclub
Implicits: 0</Item>
<Item id="2">Rarity: NORMAL
Wooden Club
Implicits: 0</Item>
<Item id="3">Rarity: UNIQUE
Test Keystone Jewel
Ruby
Implicits: 0
Giant's Blood</Item>
<ItemSet id="1" useSecondWeaponSet="{second}">
<Slot name="Weapon 1" itemId="1"/><Slot name="Weapon 2" itemId="1"/>
<Slot name="Weapon 1 Swap" itemId="2"/><Slot name="Weapon 2 Swap" itemId="2"/>
</ItemSet></Items></PathOfBuilding2>"#
        )
    };
    for allocated in [false, true] {
        for second in [false, true] {
            let build = pobr_build::parse_build(&xml(allocated, second)).unwrap();
            let out = calculate_with_data(&build, &data, &opts(&[])).unwrap();
            assert_eq!(out.off_hand.is_some(), allocated || second);
        }
    }
    // A grant on the inactive weapon set cannot enable the held two-handers.
    let source_on_swap = xml(false, false).replace(
        "Wooden Club\nImplicits: 0",
        "Wooden Club\nImplicits: 0\nGiant's Blood",
    );
    let build = pobr_build::parse_build(&source_on_swap).unwrap();
    assert!(
        calculate_with_data(&build, &data, &opts(&[]))
            .unwrap()
            .off_hand
            .is_none()
    );
}

#[test]
fn hammer_of_the_gods_dual_wielding_applies_damage_penalty_and_double_hits() {
    let data = load_build_data();
    let mut build =
        dual_build(None).set_item(EquipmentSlot::Weapon1, weapon("Felled Greatclub", &[]));
    build.socket_groups = vec![SocketGroup::new().with_active_skill("HammerOfTheGodsPlayer", 20)];
    build
        .tree
        .allocated_nodes
        .push(pobr_data::passive_tree::NodeId(32349));
    let single = calculate_with_data(&build, &data, &opts(&[])).expect("single Hammer");
    let dual_build = build.set_item(EquipmentSlot::Weapon2, weapon("Felled Greatclub", &[]));
    let dual = calculate_with_data(&dual_build, &data, &opts(&[])).expect("dual Hammer");
    assert!(dual.off_hand.is_some());
    assert!(
        (dual.average_damage / single.average_damage - 0.7).abs() < 1e-6,
        "{} / {}",
        dual.average_damage,
        single.average_damage
    );
    assert!(
        (dual.dps / single.dps - 1.4).abs() < 1e-6,
        "{} / {}",
        dual.dps,
        single.dps
    );
}

#[test]
fn dual_wield_1_0_preserves_combined_cadence_for_finite_ailments_and_per_hand_for_single_weapon() {
    let mut data = load_build_data().clone();
    for name in ["Wooden Club", "Shortsword"] {
        data.base_items
            .get_mut(name)
            .unwrap()
            .weapon
            .as_mut()
            .unwrap()
            .speed_ms = 1000;
    }
    std::sync::Arc::make_mut(&mut data.constants).poe_1_0_enemy_rules = true;
    data.skill_stat_sets
        .get_mut("MeleeMaceMacePlayer")
        .unwrap()
        .sets[0]
        .implicit_stats
        .push("skill_double_hits_when_dual_wielding".into());

    // Alternating dual-wield (1.0/s combined, 0.5/s per hand): finite-cap ailments
    // apply at 1.0/s (4 active stacks over 4s 1.0 Poison duration, not halved to 2.0 stacks).
    let alternating = dual_build(Some(weapon("Wooden Club", &[])));
    let alt_options = opts(&[
        "Your Hits can't be Evaded",
        "100% chance to Poison on Hit",
        "Targets can be affected by +5 of your Poisons at the same time",
    ]);
    let alt_session = pobr_build::calculate_with_data_session(&alternating, &data, &alt_options)
        .expect("alternating finite ailments");
    assert!(
        alt_session.unsupported_modifier_texts().is_empty(),
        "unsupported: {:?}",
        alt_session.unsupported_modifier_texts()
    );
    let poison_stage = alt_session.ailment_stage_terms("PoisonDPS").unwrap();
    assert_eq!(poison_stage.passes.len(), 2);
    assert!(
        (poison_stage.passes[0].1.hits_per_second - alt_session.output().action_rate).abs() < 1e-6
    );
    assert!(
        (alt_session.output().poison_active_stacks - 4.0).abs() < 1e-6,
        "got {}",
        alt_session.output().poison_active_stacks
    );

    // Also verify finite-cap Bleed and Ignite under alternating dual-wield.
    let bleed_ignite_alt = opts(&[
        "Your Hits can't be Evaded",
        "100% chance to cause Bleeding on Hit",
        "100% chance to Ignite",
        "Adds 10 to 10 Fire Damage to Attacks",
    ]);
    let bi_session =
        pobr_build::calculate_with_data_session(&alternating, &data, &bleed_ignite_alt)
            .expect("alternating bleed/ignite");
    assert!(
        bi_session.unsupported_modifier_texts().is_empty(),
        "unsupported: {:?}",
        bi_session.unsupported_modifier_texts()
    );
    for stat in ["BleedDPS", "IgniteDPS"] {
        let stage = bi_session.ailment_stage_terms(stat).unwrap();
        assert_eq!(stage.passes.len(), 2, "{stat}");
        assert!(
            (stage.passes[0].1.hits_per_second - bi_session.output().action_rate).abs() < 1e-6,
            "{stat}: {} vs {}",
            stage.passes[0].1.hits_per_second,
            bi_session.output().action_rate
        );
    }

    // Simultaneous dual-wield (MeleeMaceMacePlayer, 1.0/s action -> 2.0/s combined hits).
    let mut simultaneous = dual_build(Some(weapon("Wooden Club", &[])));
    simultaneous.socket_groups = vec![
        SocketGroup::new()
            .with_slot("weapon1")
            .with_active_skill("MeleeMaceMacePlayer", 20),
    ];
    let sim_options = opts(&[
        "Your Hits can't be Evaded",
        "100% chance to Poison on Hit",
        "Targets can be affected by +12 of your Poisons at the same time",
    ]);
    let sim_session = pobr_build::calculate_with_data_session(&simultaneous, &data, &sim_options)
        .expect("simultaneous finite poison");
    assert!(
        sim_session.unsupported_modifier_texts().is_empty(),
        "unsupported: {:?}",
        sim_session.unsupported_modifier_texts()
    );
    let sim_stage = sim_session.ailment_stage_terms("PoisonDPS").unwrap();
    assert_eq!(sim_stage.passes.len(), 2);
    assert!(
        (sim_stage.passes[0].1.hits_per_second - 2.0 * sim_session.output().action_rate).abs()
            < 1e-6
    );
    // 1.0.0.1 MeleeMaceMacePlayer has +30% attack speed multiplier (1.3/s action -> 2.6/s
    // combined hits over 4.0s Poison duration = 10.4 active stacks).
    let expected_sim_stacks =
        2.0 * sim_session.output().action_rate * sim_stage.passes[0].1.duration;
    assert!(
        (expected_sim_stacks - 10.4).abs() < 1e-6,
        "expected 10.4, got {expected_sim_stacks}"
    );
    assert!(
        (sim_session.output().poison_active_stacks - expected_sim_stacks).abs() < 1e-6,
        "got {} vs expected {expected_sim_stacks}",
        sim_session.output().poison_active_stacks
    );

    // Single-weapon finite ailment under alternating dual-wield keeps per-hand rate (0.5x action_rate).
    let mh_only = dual_build(Some(weapon("Shortsword", &[]))).set_item(
        EquipmentSlot::Weapon1,
        weapon("Wooden Club", &["Always Poison on Hit with this weapon"]),
    );
    let mh_session = pobr_build::calculate_with_data_session(&mh_only, &data, &opts(&[]))
        .expect("mh-only finite poison");
    let mh_stage = mh_session.ailment_stage_terms("PoisonDPS").unwrap();
    assert_eq!(mh_stage.passes.len(), 1);
    assert!(
        (mh_stage.passes[0].1.hits_per_second - 0.5 * mh_session.output().action_rate).abs() < 1e-6,
        "single-weapon finite poison should use per-hand cadence: {} vs {}",
        mh_stage.passes[0].1.hits_per_second,
        0.5 * mh_session.output().action_rate
    );
}
